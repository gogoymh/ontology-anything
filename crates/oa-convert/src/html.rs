//! A forgiving HTML/XHTML to text reader. It does not build a DOM: it scans tags,
//! drops `script`/`style`/`head`, breaks lines at block elements and keeps headings.

/// One block of visible text. `heading` is 1..=6 for `<h1>`..`<h6>`.
#[derive(Debug, Clone, PartialEq, Eq)]
pub struct Block {
    pub heading: Option<u8>,
    pub text: String,
    /// A table row; its cells are joined with ` | `.
    pub row: bool,
}

const BLOCK_TAGS: &[&str] = &[
    "p", "div", "br", "li", "tr", "table", "section", "article", "header", "footer", "blockquote", "pre", "ul", "ol",
    "dt", "dd", "hr", "figure", "figcaption", "aside", "nav", "main", "body", "title",
];
const SKIP_TAGS: &[&str] = &["script", "style", "head", "noscript", "template", "svg"];
/// Elements whose body is raw text: a `<` inside them never opens a tag.
const RAW_TEXT_TAGS: &[&str] = &["script", "style"];

/// Splits HTML into text blocks with heading levels. Whitespace is collapsed.
pub fn html_to_blocks(html: &str) -> Vec<Block> {
    let mut blocks: Vec<Block> = Vec::new();
    let mut cur = String::new();
    let mut cur_heading: Option<u8> = None;
    let mut skip_depth = 0usize;
    let mut cur_row = false;
    // Open `<td>`/`<th>` cells: block tags inside a cell only separate words, so a
    // `<td><p>Alice</p></td>` row stays one row.
    let mut cell_depth = 0usize;
    let bytes = html.as_bytes();
    let mut i = 0usize;

    let flush = |cur: &mut String, heading: Option<u8>, row: &mut bool, blocks: &mut Vec<Block>| {
        let text = collapse(&decode_entities(cur));
        if !text.is_empty() {
            blocks.push(Block { heading, text, row: *row });
        }
        cur.clear();
        *row = false;
    };

    while i < bytes.len() {
        if bytes[i] == b'<' {
            // Comments and doctype.
            if html[i..].starts_with("<!--") {
                i = html[i..].find("-->").map(|e| i + e + 3).unwrap_or(bytes.len());
                continue;
            }
            // A `<` not followed by a tag name, `/`, `!` or `?` is plain text (`a < b`).
            if !matches!(bytes.get(i + 1), Some(c) if c.is_ascii_alphabetic() || matches!(c, b'/' | b'!' | b'?')) {
                if skip_depth == 0 {
                    cur.push('<');
                }
                i += 1;
                continue;
            }
            let Some(end) = html[i..].find('>').map(|e| i + e) else { break };
            let tag = &html[i + 1..end];
            i = end + 1;
            let closing = tag.starts_with('/');
            let name: String = tag
                .trim_start_matches('/')
                .chars()
                .take_while(|c| c.is_ascii_alphanumeric() || *c == ':')
                .collect::<String>()
                .to_ascii_lowercase();
            let name = name.rsplit(':').next().unwrap_or("").to_string();
            if name.is_empty() {
                continue;
            }
            let self_closing = tag.ends_with('/');
            if SKIP_TAGS.contains(&name.as_str()) {
                if closing {
                    skip_depth = skip_depth.saturating_sub(1);
                } else if !self_closing {
                    if RAW_TEXT_TAGS.contains(&name.as_str()) {
                        // Jump to the matching close tag; the body is not markup.
                        let close = format!("</{name}");
                        match find_ascii_ci(&html[i..], &close) {
                            Some(e) => i = html[i + e..].find('>').map(|g| i + e + g + 1).unwrap_or(bytes.len()),
                            None => i = bytes.len(),
                        }
                        continue;
                    }
                    skip_depth += 1;
                }
                continue;
            }
            if skip_depth > 0 {
                continue;
            }
            let heading = match name.as_bytes() {
                [b'h', d @ b'1'..=b'6'] => Some(d - b'0'),
                _ => None,
            };
            if let Some(level) = heading {
                flush(&mut cur, cur_heading, &mut cur_row, &mut blocks);
                cur_heading = if closing { None } else { Some(level) };
            } else if matches!(name.as_str(), "tr" | "table") {
                cell_depth = 0;
                flush(&mut cur, cur_heading, &mut cur_row, &mut blocks);
            } else if BLOCK_TAGS.contains(&name.as_str()) {
                if cell_depth > 0 {
                    cur.push(' ');
                } else {
                    flush(&mut cur, cur_heading, &mut cur_row, &mut blocks);
                }
            } else if matches!(name.as_str(), "td" | "th") {
                if closing {
                    cell_depth = cell_depth.saturating_sub(1);
                    cur.push_str(" | ");
                    cur_row = true;
                } else {
                    cell_depth += 1;
                }
            } else {
                // Inline elements do not add text, but keep words apart across tags.
                if matches!(name.as_str(), "img" | "input") {
                    cur.push(' ');
                }
            }
            continue;
        }
        let next = html[i..].find('<').map(|e| i + e).unwrap_or(bytes.len());
        if skip_depth == 0 {
            cur.push_str(&html[i..next]);
        }
        i = next;
    }
    flush(&mut cur, cur_heading, &mut cur_row, &mut blocks);
    for b in &mut blocks {
        let t = b.text.trim_end_matches(" |").trim().to_string();
        b.text = t;
    }
    blocks.retain(|b| !b.text.is_empty());
    blocks
}

/// Renders HTML as Markdown: `#` headings, paragraphs split by blank lines, and each
/// run of table rows as a pipe table whose first row is the header. Downstream table
/// parsing then reads HTML tables the same way it reads Markdown ones.
pub fn html_to_markdown(html: &str) -> String {
    let blocks = html_to_blocks(html);
    let mut out = String::with_capacity(html.len() / 2);
    let mut prev_row = false;
    for b in &blocks {
        if b.row {
            if prev_row {
                out.push('\n');
            } else if !out.is_empty() {
                out.push_str("\n\n");
            }
            out.push_str("| ");
            out.push_str(&b.text);
            out.push_str(" |");
            if !prev_row {
                let cols = b.text.matches(" | ").count() + 1;
                out.push_str("\n|");
                out.push_str(&"---|".repeat(cols));
            }
        } else {
            if !out.is_empty() {
                out.push_str("\n\n");
            }
            if let Some(l) = b.heading {
                out.push_str(&"#".repeat(l as usize));
                out.push(' ');
            }
            out.push_str(&b.text);
        }
        prev_row = b.row;
    }
    out
}

/// Byte offset of `needle` (ASCII) in `hay`, ignoring ASCII case.
fn find_ascii_ci(hay: &str, needle: &str) -> Option<usize> {
    let (h, n) = (hay.as_bytes(), needle.as_bytes());
    (0..=h.len().checked_sub(n.len())?).find(|&i| h[i..i + n.len()].eq_ignore_ascii_case(n))
}

fn collapse(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    for w in s.split_whitespace() {
        if !out.is_empty() {
            out.push(' ');
        }
        out.push_str(w);
    }
    out
}

/// Decodes `&amp;`, `&#39;`, `&#x27;` and the common named HTML entities.
pub(crate) fn decode_entities(s: &str) -> String {
    if !s.contains('&') {
        return s.to_string();
    }
    let mut out = String::with_capacity(s.len());
    let mut rest = s;
    while let Some(pos) = rest.find('&') {
        out.push_str(&rest[..pos]);
        rest = &rest[pos..];
        let end = rest[1..].find(|c: char| c == ';' || c == '&' || c.is_whitespace()).map(|e| e + 1);
        match end {
            Some(e) if rest.as_bytes()[e] == b';' && e <= 12 => {
                let name = &rest[1..e];
                let ch = if let Some(num) = name.strip_prefix('#') {
                    let n = match num.strip_prefix(['x', 'X']) {
                        Some(hex) => u32::from_str_radix(hex, 16).ok(),
                        None => num.parse::<u32>().ok(),
                    };
                    n.and_then(char::from_u32).map(|c| c.to_string())
                } else {
                    named_entity(name).map(|c| c.to_string())
                };
                match ch {
                    Some(c) => {
                        out.push_str(&c);
                        rest = &rest[e + 1..];
                    }
                    None => {
                        out.push('&');
                        rest = &rest[1..];
                    }
                }
            }
            _ => {
                out.push('&');
                rest = &rest[1..];
            }
        }
    }
    out.push_str(rest);
    out
}

pub(crate) fn named_entity(name: &str) -> Option<char> {
    Some(match name {
        "amp" => '&',
        "lt" => '<',
        "gt" => '>',
        "quot" => '"',
        "apos" => '\'',
        "nbsp" => ' ',
        "ndash" => '–',
        "mdash" => '—',
        "hellip" => '…',
        "lsquo" => '‘',
        "rsquo" => '’',
        "ldquo" => '“',
        "rdquo" => '”',
        "laquo" => '«',
        "raquo" => '»',
        "copy" => '©',
        "reg" => '®',
        "trade" => '™',
        "middot" => '·',
        "bull" => '•',
        "deg" => '°',
        "euro" => '€',
        "pound" => '£',
        "yen" => '¥',
        "times" => '×',
        "shy" => '\u{ad}',
        _ => return None,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_headings_and_drops_scripts() {
        let html = "<html><head><title>x</title><style>p{}</style></head><body><h2>Intro</h2><p>Hello &amp; <b>welcome</b></p><script>bad()</script><p>Bye&nbsp;now</p></body></html>";
        let b = html_to_blocks(html);
        assert_eq!(b[0], Block { heading: Some(2), text: "Intro".into(), row: false });
        assert_eq!(b[1].text, "Hello & welcome");
        assert_eq!(b[2].text, "Bye now");
        assert_eq!(b.len(), 3);
    }

    #[test]
    fn markdown_keeps_headings_and_tables() {
        let html = "<h1>Team</h1><p>Our people.</p><table><tr><th>name</th><th>role</th></tr><tr><td>Alice</td><td>Lead</td></tr></table><p>End.</p>";
        assert_eq!(html_to_markdown(html), "# Team\n\nOur people.\n\n| name | role |\n|---|---|\n| Alice | Lead |\n\nEnd.");
    }
}
