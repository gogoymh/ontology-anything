//! Rich Text Format: paragraphs become body segments and tables become Markdown tables,
//! so the engine's table reader sees them. Fonts, colors, pictures and field codes are
//! skipped; `\'hh` bytes are decoded with the document's code page and `\uN` as Unicode.

use tracing::{debug, info};

use crate::{Document, Format, Locator, Role, Segment};

/// Groups whose text is not document content.
const SKIP: &[&str] = &[
    "fonttbl",
    "colortbl",
    "stylesheet",
    "pict",
    "object",
    "header",
    "headerl",
    "headerr",
    "headerf",
    "footer",
    "footerl",
    "footerr",
    "footerf",
    "fldinst",
    "listtable",
    "listoverridetable",
    "revtbl",
    "rsidtbl",
    "generator",
    "themedata",
    "colorschememapping",
    "latentstyles",
    "datastore",
    "xmlnstbl",
    "mmathpr",
    "pgdsctbl",
    "filetbl",
    "bkmkstart",
    "bkmkend",
    "operator",
    "author",
    "company",
    "comment",
    "doccomm",
    "keywords",
    "subject",
    "creatim",
    "revtim",
    "printim",
    "buptim",
    "nonshppict",
    "shp",
    "shpinst",
    "sp",
    "sn",
    "sv",
    "atnid",
    "atnauthor",
    "annotation",
    "footnote",
    "private",
    "userprops",
];

fn encoding_for(cp: i32) -> &'static encoding_rs::Encoding {
    let label = match cp {
        949 => "euc-kr",
        932 => "shift_jis",
        936 => "gbk",
        950 => "big5",
        65001 => "utf-8",
        n if (1250..=1258).contains(&n) => {
            return encoding_rs::Encoding::for_label(format!("windows-{n}").as_bytes())
                .unwrap_or(encoding_rs::WINDOWS_1252)
        }
        _ => "windows-1252",
    };
    encoding_rs::Encoding::for_label(label.as_bytes()).unwrap_or(encoding_rs::WINDOWS_1252)
}

#[derive(Clone, Copy)]
struct State {
    skip: bool,
    title: bool,
    uc: usize,
}

struct Out {
    enc: &'static encoding_rs::Encoding,
    bytes: Vec<u8>,
    cur: String,
    title: String,
    in_table: bool,
    cells: Vec<String>,
    rows: Vec<Vec<String>>,
    segments: Vec<Segment>,
    index: u32,
}

impl Out {
    fn flush_bytes(&mut self, title: bool) {
        if self.bytes.is_empty() {
            return;
        }
        let (s, _, _) = self.enc.decode(&self.bytes);
        if title {
            self.title.push_str(&s);
        } else {
            self.cur.push_str(&s);
        }
        self.bytes.clear();
    }

    fn table(&mut self) {
        if self.rows.is_empty() {
            return;
        }
        let rows = std::mem::take(&mut self.rows);
        self.index += 1;
        self.segments.push(Segment::text(
            Role::Table,
            Locator {
                paragraph: Some(self.index),
                ..Locator::default()
            },
            crate::odt::markdown_table(&rows),
        ));
    }

    fn par(&mut self) {
        if self.in_table {
            self.cur.push(' ');
            return;
        }
        self.table();
        let text = self.cur.trim().to_string();
        self.cur.clear();
        if text.is_empty() {
            return;
        }
        self.index += 1;
        self.segments.push(Segment::text(
            Role::Body,
            Locator {
                paragraph: Some(self.index),
                ..Locator::default()
            },
            text,
        ));
    }
}

pub(crate) fn convert(data: &[u8]) -> crate::Result<Document> {
    if !data.starts_with(b"{\\rtf") {
        return Err(crate::malformed("rtf", "missing {\\rtf header"));
    }
    let mut doc = Document::new(Format::Rtf);
    let mut out = Out {
        enc: encoding_rs::WINDOWS_1252,
        bytes: Vec::new(),
        cur: String::new(),
        title: String::new(),
        in_table: false,
        cells: Vec::new(),
        rows: Vec::new(),
        segments: Vec::new(),
        index: 0,
    };
    let mut st = State {
        skip: false,
        title: false,
        uc: 1,
    };
    let mut stack: Vec<State> = Vec::new();
    let mut pending_skip = 0usize;
    let mut i = 0;
    let n = data.len();
    // True right after `{`, so the group's first control word can name a destination.
    let mut group_start = false;
    while i < n {
        let c = data[i];
        match c {
            b'{' => {
                out.flush_bytes(st.title);
                stack.push(st);
                group_start = true;
                i += 1;
                continue;
            }
            b'}' => {
                out.flush_bytes(st.title);
                st = stack.pop().unwrap_or(st);
                group_start = false;
                i += 1;
                continue;
            }
            b'\r' | b'\n' => {
                i += 1;
                continue;
            }
            b'\\' => {}
            _ => {
                group_start = false;
                if pending_skip > 0 {
                    pending_skip -= 1;
                } else if !st.skip {
                    out.bytes.push(c);
                }
                i += 1;
                continue;
            }
        }
        // Control sequence.
        i += 1;
        let Some(&d) = data.get(i) else { break };
        if d == b'\'' {
            let hex = data
                .get(i + 1..i + 3)
                .and_then(|h| std::str::from_utf8(h).ok())
                .and_then(|h| u8::from_str_radix(h, 16).ok());
            i += 3;
            group_start = false;
            if pending_skip > 0 {
                pending_skip -= 1;
            } else if let (Some(b), false) = (hex, st.skip) {
                out.bytes.push(b);
            }
            continue;
        }
        if !d.is_ascii_alphabetic() {
            i += 1;
            let was_start = group_start;
            group_start = false;
            match d {
                b'*' if was_start => {
                    st.skip = true;
                    group_start = true;
                }
                b'\\' | b'{' | b'}' if !st.skip => out.bytes.push(d),
                b'~' if !st.skip => {
                    out.flush_bytes(st.title);
                    out.cur.push('\u{a0}');
                }
                b'_' if !st.skip => out.bytes.push(b'-'),
                b'\n' | b'\r' if !st.skip => {
                    out.flush_bytes(st.title);
                    out.par();
                }
                _ => {}
            }
            continue;
        }
        let start = i;
        while i < n && data[i].is_ascii_alphabetic() {
            i += 1;
        }
        let word = std::str::from_utf8(&data[start..i])
            .unwrap_or("")
            .to_ascii_lowercase();
        let num_start = i;
        if i < n && (data[i] == b'-' || data[i].is_ascii_digit()) {
            i += 1;
            while i < n && data[i].is_ascii_digit() {
                i += 1;
            }
        }
        let param: Option<i32> = std::str::from_utf8(&data[num_start..i])
            .ok()
            .and_then(|s| s.parse().ok());
        if i < n && data[i] == b' ' {
            i += 1;
        }
        let was_start = group_start;
        group_start = false;
        if was_start && SKIP.contains(&word.as_str()) {
            st.skip = true;
            continue;
        }
        if was_start && word == "title" {
            st.title = true;
            continue;
        }
        if st.skip {
            continue;
        }
        if pending_skip > 0 {
            pending_skip -= 1;
            continue;
        }
        match word.as_str() {
            "ansicpg" => {
                if let Some(cp) = param {
                    out.enc = encoding_for(cp);
                    debug!(codepage = cp, encoding = out.enc.name(), "rtf code page");
                }
            }
            "uc" => st.uc = param.unwrap_or(1).max(0) as usize,
            "u" => {
                out.flush_bytes(st.title);
                if let Some(v) = param {
                    let v = if v < 0 { v + 65536 } else { v } as u32;
                    if let Some(ch) = char::from_u32(v) {
                        if st.title {
                            out.title.push(ch);
                        } else {
                            out.cur.push(ch);
                        }
                    }
                }
                pending_skip = st.uc;
            }
            "par" | "sect" | "page" => {
                out.flush_bytes(st.title);
                out.par();
            }
            "line" => {
                out.flush_bytes(st.title);
                out.cur.push('\n');
            }
            "tab" => {
                out.flush_bytes(st.title);
                out.cur.push('\t');
            }
            "pard" => out.in_table = false,
            "intbl" => out.in_table = true,
            "cell" | "nestcell" => {
                out.flush_bytes(st.title);
                let cell = out.cur.trim().to_string();
                out.cur.clear();
                out.cells.push(cell);
            }
            "row" | "nestrow" => {
                let cells = std::mem::take(&mut out.cells);
                if cells.iter().any(|c| !c.is_empty()) {
                    out.rows.push(cells);
                }
            }
            w => {
                let sym = match w {
                    "emdash" => "—",
                    "endash" => "–",
                    "bullet" => "•",
                    "lquote" => "‘",
                    "rquote" => "’",
                    "ldblquote" => "“",
                    "rdblquote" => "”",
                    _ => "",
                };
                if !sym.is_empty() {
                    out.flush_bytes(st.title);
                    if st.title {
                        out.title.push_str(sym);
                    } else {
                        out.cur.push_str(sym);
                    }
                }
            }
        }
    }
    out.flush_bytes(false);
    out.in_table = false;
    out.par();
    out.table();
    let title = out.title.trim().to_string();
    if !title.is_empty() {
        doc.title = Some(title);
    }
    doc.segments = out.segments;
    info!(
        blocks = doc.segments.len(),
        tables = doc
            .segments
            .iter()
            .filter(|s| s.role == Role::Table)
            .count(),
        "rtf read"
    );
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_text_unicode_and_tables() {
        let rtf =
            br"{\rtf1\ansi\ansicpg1252{\fonttbl{\f0 Arial;}}{\info{\title Team}}{\*\generator x;}
\pard Alice Park leads \b Atlas\b0 .\par
Caf\'e9 \u54620?\u44397? done\par
\trowd\cellx1000\cellx2000\pard\intbl name\cell role\cell\row
\trowd\pard\intbl Bob Lee\cell Reviewer\cell\row
\pard After.\par}";
        let doc = convert(rtf).unwrap();
        let texts: Vec<&str> = doc.segments.iter().filter_map(|s| s.as_text()).collect();
        assert_eq!(texts[0], "Alice Park leads Atlas.");
        assert_eq!(texts[1], "Café 한국 done");
        assert_eq!(
            texts[2],
            "| name | role |\n| --- | --- |\n| Bob Lee | Reviewer |"
        );
        assert_eq!(texts[3], "After.");
        assert_eq!(doc.title.as_deref(), Some("Team"));
        assert_eq!(doc.segments[2].role, Role::Table);
    }
}
