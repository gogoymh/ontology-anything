//! OpenDocument text (`.odt`): headings and paragraphs from `content.xml` become located
//! segments, and each table becomes one Markdown table segment for the table reader.

use tracing::info;

use crate::xml::{walk, Ev};
use crate::zipx::Archive;
use crate::{Document, Format, Locator, Role, Segment};

pub(crate) const ODT_MIMETYPE: &str = "application/vnd.oasis.opendocument.text";

/// Repeated empty cells beyond this are not expanded.
const MAX_REPEAT: usize = 64;

/// Rows as a Markdown table: the first row is the header. Pipes in cells become `/`.
pub(crate) fn markdown_table(rows: &[Vec<String>]) -> String {
    let width = rows.iter().map(Vec::len).max().unwrap_or(0).max(1);
    let line = |r: &[String]| {
        let mut s = String::from("|");
        for i in 0..width {
            let c = r.get(i).map(String::as_str).unwrap_or("");
            s.push(' ');
            s.push_str(&c.replace('|', "/").replace('\n', " "));
            s.push_str(" |");
        }
        s
    };
    let mut out = Vec::with_capacity(rows.len() + 1);
    for (i, r) in rows.iter().enumerate() {
        out.push(line(r));
        if i == 0 {
            out.push(format!("|{}", " --- |".repeat(width)));
        }
    }
    out.join("\n")
}

fn meta_title(zip: &mut Archive) -> Option<String> {
    let xml = zip.text("meta.xml").ok()?;
    let mut in_title = false;
    let mut title = String::new();
    let _ = walk(&xml, |ev| match ev {
        Ev::Start { name, .. } if name == "title" => in_title = true,
        Ev::End { name } if name == "title" => in_title = false,
        Ev::Text(t) if in_title => title.push_str(&t),
        _ => {}
    });
    let t = title.trim();
    (!t.is_empty()).then(|| t.to_string())
}

pub(crate) fn convert(data: &[u8]) -> crate::Result<Document> {
    let mut zip = Archive::open(data, "odt")?;
    let mut doc = Document::new(Format::Odt);
    doc.title = meta_title(&mut zip);
    let xml = zip.text("content.xml")?;

    let mut segments: Vec<Segment> = Vec::new();
    let mut index = 0u32;
    let mut section: Option<String> = None;
    let mut para = String::new();
    let mut heading = false;
    let mut skip = 0usize;
    let mut table_depth = 0usize;
    let mut cell = String::new();
    let mut repeat = 1usize;
    let mut row: Vec<String> = Vec::new();
    let mut rows: Vec<Vec<String>> = Vec::new();
    let mut in_body = false;

    let res = walk(&xml, |ev| match ev {
        Ev::Start { ref name, .. } => match name.as_str() {
            "text" if !in_body => in_body = true,
            "annotation" | "note" | "tracked-changes" => skip += 1,
            _ if skip > 0 => {}
            "h" | "p" if table_depth == 0 => {
                para.clear();
                heading = name == "h";
            }
            "s" => {
                let n = ev.attr("c").and_then(|c| c.parse().ok()).unwrap_or(1usize);
                let target = if table_depth > 0 {
                    &mut cell
                } else {
                    &mut para
                };
                target.push_str(&" ".repeat(n.min(64)));
            }
            "tab" => {
                if table_depth > 0 {
                    cell.push(' ')
                } else {
                    para.push('\t')
                }
            }
            "line-break" => {
                if table_depth > 0 {
                    cell.push(' ')
                } else {
                    para.push('\n')
                }
            }
            "table" => {
                table_depth += 1;
                if table_depth == 1 {
                    rows.clear();
                }
            }
            "table-row" if table_depth == 1 => row.clear(),
            "table-cell" | "covered-table-cell" if table_depth == 1 => {
                cell.clear();
                repeat = ev
                    .attr("number-columns-repeated")
                    .and_then(|c| c.parse().ok())
                    .unwrap_or(1);
            }
            _ => {}
        },
        Ev::Text(t) if skip == 0 && in_body => {
            if table_depth > 0 {
                cell.push_str(&t);
            } else {
                para.push_str(&t);
            }
        }
        Ev::Text(_) => {}
        Ev::End { ref name } => match name.as_str() {
            "annotation" | "note" | "tracked-changes" => skip = skip.saturating_sub(1),
            _ if skip > 0 => {}
            "p" | "h" if table_depth > 0 => {
                if !cell.is_empty() && !cell.ends_with(' ') {
                    cell.push(' ');
                }
            }
            "h" | "p" => {
                let text = para.trim().to_string();
                para.clear();
                if text.is_empty() {
                    return;
                }
                index += 1;
                let mut seg = Segment::text(
                    if heading { Role::Heading } else { Role::Body },
                    Locator {
                        paragraph: Some(index),
                        section: if heading { None } else { section.clone() },
                        ..Locator::default()
                    },
                    text.clone(),
                );
                if heading {
                    seg.level = Some(1);
                    section = Some(text);
                }
                segments.push(seg);
                heading = false;
            }
            "table-cell" | "covered-table-cell" if table_depth == 1 => {
                let c = cell.trim().to_string();
                let n = if c.is_empty() {
                    repeat.min(1)
                } else {
                    repeat.min(MAX_REPEAT)
                };
                for _ in 0..n {
                    row.push(c.clone());
                }
                cell.clear();
            }
            "table-row" if table_depth == 1 => {
                while row.last().is_some_and(String::is_empty) {
                    row.pop();
                }
                if !row.is_empty() {
                    rows.push(std::mem::take(&mut row));
                }
            }
            "table" => {
                table_depth = table_depth.saturating_sub(1);
                if table_depth == 0 && !rows.is_empty() {
                    index += 1;
                    segments.push(Segment::text(
                        Role::Table,
                        Locator {
                            paragraph: Some(index),
                            section: section.clone(),
                            ..Locator::default()
                        },
                        markdown_table(&rows),
                    ));
                    rows.clear();
                }
            }
            _ => {}
        },
    });
    if let Err(e) = res {
        if segments.is_empty() {
            return Err(crate::malformed("odt", e));
        }
        doc.warn(format!(
            "content.xml is damaged; kept the {} blocks read before the error: {e}",
            segments.len()
        ));
    }
    info!(
        blocks = segments.len(),
        tables = segments.iter().filter(|s| s.role == Role::Table).count(),
        "odt read"
    );
    doc.segments = segments;
    Ok(doc)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn markdown_tables() {
        let rows = vec![
            vec!["name".to_string(), "role".to_string()],
            vec!["Bob | Lee".to_string()],
        ];
        assert_eq!(
            markdown_table(&rows),
            "| name | role |\n| --- | --- |\n| Bob / Lee |  |"
        );
    }
}
