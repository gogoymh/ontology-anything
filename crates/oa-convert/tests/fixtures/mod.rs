//! Tiny documents built in memory, so no binary fixtures are committed.
//! Shared with the engine tests through `#[path]`.
#![allow(dead_code)]

use std::io::{Cursor, Write};
use zip::write::SimpleFileOptions;
use zip::{CompressionMethod, ZipWriter};

fn esc(s: &str) -> String {
    s.replace('&', "&amp;").replace('<', "&lt;").replace('>', "&gt;").replace('"', "&quot;")
}

/// A ZIP with the given entries; `mimetype` is stored first and uncompressed (EPUB rule).
pub fn zip_of(entries: &[(&str, String)]) -> Vec<u8> {
    let mut w = ZipWriter::new(Cursor::new(Vec::new()));
    for (name, body) in entries {
        let method = if *name == "mimetype" { CompressionMethod::Stored } else { CompressionMethod::Deflated };
        w.start_file(*name, SimpleFileOptions::default().compression_method(method)).unwrap();
        w.write_all(body.as_bytes()).unwrap();
    }
    w.finish().unwrap().into_inner()
}

const CT_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><Types xmlns="http://schemas.openxmlformats.org/package/2006/content-types"><Default Extension="rels" ContentType="application/vnd.openxmlformats-package.relationships+xml"/><Default Extension="xml" ContentType="application/xml"/>"#;
const RELS_HEAD: &str = r#"<?xml version="1.0" encoding="UTF-8"?><Relationships xmlns="http://schemas.openxmlformats.org/package/2006/relationships">"#;

/// DOCX paragraphs as `(style, text)`; style `Heading1`, `Heading2`, or `""` for body.
/// `table` rows are appended after the paragraphs.
pub fn docx(paras: &[(&str, &str)], table: &[&[&str]]) -> Vec<u8> {
    let mut body = String::new();
    for (style, text) in paras {
        body.push_str("<w:p>");
        if !style.is_empty() {
            body.push_str(&format!(r#"<w:pPr><w:pStyle w:val="{style}"/></w:pPr>"#));
        }
        body.push_str(&format!(r#"<w:r><w:t xml:space="preserve">{}</w:t></w:r></w:p>"#, esc(text)));
    }
    if !table.is_empty() {
        body.push_str("<w:tbl>");
        for row in table {
            body.push_str("<w:tr>");
            for cell in *row {
                body.push_str(&format!("<w:tc><w:p><w:r><w:t>{}</w:t></w:r></w:p></w:tc>", esc(cell)));
            }
            body.push_str("</w:tr>");
        }
        body.push_str("</w:tbl>");
    }
    let document = format!(
        r#"<?xml version="1.0" encoding="UTF-8" standalone="yes"?><w:document xmlns:w="http://schemas.openxmlformats.org/wordprocessingml/2006/main"><w:body>{body}<w:sectPr/></w:body></w:document>"#
    );
    zip_of(&[
        ("[Content_Types].xml", format!(r#"{CT_HEAD}<Override PartName="/word/document.xml" ContentType="application/vnd.openxmlformats-officedocument.wordprocessingml.document.main+xml"/></Types>"#)),
        ("_rels/.rels", format!(r#"{RELS_HEAD}<Relationship Id="rId1" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/officeDocument" Target="word/document.xml"/></Relationships>"#)),
        ("word/document.xml", document),
    ])
}

fn drawing(paras: &[&str]) -> String {
    paras
        .iter()
        .map(|p| format!("<a:p><a:r><a:t>{}</a:t></a:r></a:p>", esc(p)))
        .collect::<String>()
}

/// PPTX slides as `(lines, notes)`. Slide parts are numbered in reverse so the
/// reader has to follow `presentation.xml` for the order.
pub fn pptx(slides: &[(&[&str], Option<&str>)]) -> Vec<u8> {
    let ns = r#"xmlns:a="http://schemas.openxmlformats.org/drawingml/2006/main" xmlns:p="http://schemas.openxmlformats.org/presentationml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships""#;
    let n = slides.len();
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut ids = String::new();
    let mut prels = String::from(RELS_HEAD);
    let mut ct = String::from(CT_HEAD);
    ct.push_str(r#"<Override PartName="/ppt/presentation.xml" ContentType="application/vnd.openxmlformats-officedocument.presentationml.presentation.main+xml"/>"#);
    for (i, (lines, notes)) in slides.iter().enumerate() {
        let file_no = n - i;
        ids.push_str(&format!(r#"<p:sldId id="{}" r:id="rId{}"/>"#, 256 + i, i + 1));
        prels.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/slide" Target="slides/slide{file_no}.xml"/>"#,
            i + 1
        ));
        entries.push((
            format!("ppt/slides/slide{file_no}.xml"),
            format!(r#"<?xml version="1.0"?><p:sld {ns}><p:cSld><p:spTree><p:sp><p:txBody>{}</p:txBody></p:sp></p:spTree></p:cSld></p:sld>"#, drawing(lines)),
        ));
        if let Some(note) = notes {
            entries.push((
                format!("ppt/slides/_rels/slide{file_no}.xml.rels"),
                format!(r#"{RELS_HEAD}<Relationship Id="rId9" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/notesSlide" Target="../notesSlides/notesSlide{file_no}.xml"/></Relationships>"#),
            ));
            entries.push((
                format!("ppt/notesSlides/notesSlide{file_no}.xml"),
                format!(
                    r#"<?xml version="1.0"?><p:notes {ns}><p:cSld><p:spTree><p:sp><p:txBody><a:p><a:fld type="slidenum"><a:t>{file_no}</a:t></a:fld></a:p>{}</p:txBody></p:sp></p:spTree></p:cSld></p:notes>"#,
                    drawing(&[note])
                ),
            ));
        }
    }
    prels.push_str("</Relationships>");
    ct.push_str("</Types>");
    entries.push(("ppt/presentation.xml".into(), format!(r#"<?xml version="1.0"?><p:presentation {ns}><p:sldIdLst>{ids}</p:sldIdLst></p:presentation>"#)));
    entries.push(("ppt/_rels/presentation.xml.rels".into(), prels));
    entries.push(("[Content_Types].xml".into(), ct));
    let refs: Vec<(&str, String)> = entries.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    zip_of(&refs)
}

/// XLSX sheets as `(name, rows)`. Numbers are stored as numbers, text as shared strings.
pub fn xlsx(sheets: &[(&str, &[&[&str]])]) -> Vec<u8> {
    let mut shared: Vec<String> = Vec::new();
    let mut entries: Vec<(String, String)> = Vec::new();
    let mut wb_sheets = String::new();
    let mut wrels = String::from(RELS_HEAD);
    for (si, (name, rows)) in sheets.iter().enumerate() {
        let mut data = String::new();
        for (ri, row) in rows.iter().enumerate() {
            data.push_str(&format!(r#"<row r="{}">"#, ri + 1));
            for (ci, v) in row.iter().enumerate() {
                if v.is_empty() {
                    continue;
                }
                let r = format!("{}{}", (b'A' + ci as u8) as char, ri + 1);
                if v.parse::<f64>().is_ok() {
                    data.push_str(&format!(r#"<c r="{r}"><v>{v}</v></c>"#));
                } else {
                    let idx = shared.iter().position(|s| s == v).unwrap_or_else(|| {
                        shared.push(v.to_string());
                        shared.len() - 1
                    });
                    data.push_str(&format!(r#"<c r="{r}" t="s"><v>{idx}</v></c>"#));
                }
            }
            data.push_str("</row>");
        }
        entries.push((
            format!("xl/worksheets/sheet{}.xml", si + 1),
            format!(r#"<?xml version="1.0"?><worksheet xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main"><sheetData>{data}</sheetData></worksheet>"#),
        ));
        wb_sheets.push_str(&format!(r#"<sheet name="{}" sheetId="{}" r:id="rId{}"/>"#, esc(name), si + 1, si + 1));
        wrels.push_str(&format!(
            r#"<Relationship Id="rId{}" Type="http://schemas.openxmlformats.org/officeDocument/2006/relationships/worksheet" Target="worksheets/sheet{}.xml"/>"#,
            si + 1,
            si + 1
        ));
    }
    wrels.push_str("</Relationships>");
    let sst: String = shared.iter().map(|s| format!("<si><t>{}</t></si>", esc(s))).collect();
    entries.push(("xl/sharedStrings.xml".into(), format!(r#"<?xml version="1.0"?><sst xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main">{sst}</sst>"#)));
    entries.push((
        "xl/workbook.xml".into(),
        format!(r#"<?xml version="1.0"?><workbook xmlns="http://schemas.openxmlformats.org/spreadsheetml/2006/main" xmlns:r="http://schemas.openxmlformats.org/officeDocument/2006/relationships"><sheets>{wb_sheets}</sheets></workbook>"#),
    ));
    entries.push(("xl/_rels/workbook.xml.rels".into(), wrels));
    entries.push((
        "[Content_Types].xml".into(),
        format!(r#"{CT_HEAD}<Override PartName="/xl/workbook.xml" ContentType="application/vnd.openxmlformats-officedocument.spreadsheetml.sheet.main+xml"/></Types>"#),
    ));
    let refs: Vec<(&str, String)> = entries.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    zip_of(&refs)
}

/// EPUB chapters as `(heading, paragraphs)`.
pub fn epub(title: &str, chapters: &[(&str, &[&str])]) -> Vec<u8> {
    let mut entries: Vec<(String, String)> = vec![
        ("mimetype".into(), "application/epub+zip".into()),
        (
            "META-INF/container.xml".into(),
            r#"<?xml version="1.0"?><container version="1.0" xmlns="urn:oasis:names:tc:opendocument:xmlns:container"><rootfiles><rootfile full-path="OEBPS/content.opf" media-type="application/oebps-package+xml"/></rootfiles></container>"#.into(),
        ),
    ];
    let mut manifest = String::new();
    let mut spine = String::new();
    for (i, (h, paras)) in chapters.iter().enumerate() {
        let body: String = paras.iter().map(|p| format!("<p>{}</p>", esc(p))).collect();
        entries.push((
            format!("OEBPS/text/ch{}.xhtml", i + 1),
            format!(r#"<?xml version="1.0"?><html xmlns="http://www.w3.org/1999/xhtml"><head><title>{0}</title></head><body><h1>{0}</h1>{body}</body></html>"#, esc(h)),
        ));
        manifest.push_str(&format!(r#"<item id="c{0}" href="text/ch{0}.xhtml" media-type="application/xhtml+xml"/>"#, i + 1));
        spine.push_str(&format!(r#"<itemref idref="c{}"/>"#, i + 1));
    }
    entries.push((
        "OEBPS/content.opf".into(),
        format!(
            r#"<?xml version="1.0"?><package xmlns="http://www.idpf.org/2007/opf" version="3.0"><metadata xmlns:dc="http://purl.org/dc/elements/1.1/"><dc:title>{}</dc:title></metadata><manifest>{manifest}</manifest><spine>{spine}</spine></package>"#,
            esc(title)
        ),
    ));
    let refs: Vec<(&str, String)> = entries.iter().map(|(a, b)| (a.as_str(), b.clone())).collect();
    zip_of(&refs)
}

/// One PDF page: `Some(text)` draws Helvetica text lines, `None` paints a 48x48 gray
/// image and no text, like a scanned page.
pub fn pdf(pages: &[Option<&[&str]>]) -> Vec<u8> {
    let mut objs: Vec<Vec<u8>> = Vec::new();
    // 1: catalog, 2: pages, 3: font; pages follow.
    let n = pages.len();
    let first_page = 4;
    let kids: Vec<String> = (0..n).map(|i| format!("{} 0 R", first_page + i * 3)).collect();
    objs.push(b"<< /Type /Catalog /Pages 2 0 R >>".to_vec());
    objs.push(format!("<< /Type /Pages /Kids [{}] /Count {n} >>", kids.join(" ")).into_bytes());
    objs.push(b"<< /Type /Font /Subtype /Type1 /BaseFont /Helvetica >>".to_vec());
    for (i, page) in pages.iter().enumerate() {
        let page_id = first_page + i * 3;
        let content_id = page_id + 1;
        let extra_id = page_id + 2;
        match page {
            Some(lines) => {
                let mut cs = String::from("BT /F1 12 Tf 72 720 Td 14 TL\n");
                for l in *lines {
                    let e = l.replace('\\', "\\\\").replace('(', "\\(").replace(')', "\\)");
                    cs.push_str(&format!("({e}) Tj T*\n"));
                }
                cs.push_str("ET");
                objs.push(
                    format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /Font << /F1 3 0 R >> >> /Contents {content_id} 0 R >>").into_bytes(),
                );
                objs.push(format!("<< /Length {} >>\nstream\n{cs}\nendstream", cs.len()).into_bytes());
                objs.push(b"<< >>".to_vec());
            }
            None => {
                let cs = "q 300 0 0 300 100 400 cm /Im1 Do Q";
                objs.push(
                    format!("<< /Type /Page /Parent 2 0 R /MediaBox [0 0 612 792] /Resources << /XObject << /Im1 {extra_id} 0 R >> >> /Contents {content_id} 0 R >>").into_bytes(),
                );
                objs.push(format!("<< /Length {} >>\nstream\n{cs}\nendstream", cs.len()).into_bytes());
                let (w, h) = (48usize, 48usize);
                let pixels: Vec<u8> = (0..w * h).map(|p| ((p % w) * 5) as u8).collect();
                let mut img = format!("<< /Type /XObject /Subtype /Image /Width {w} /Height {h} /ColorSpace /DeviceGray /BitsPerComponent 8 /Length {} >>\nstream\n", pixels.len()).into_bytes();
                img.extend_from_slice(&pixels);
                img.extend_from_slice(b"\nendstream");
                objs.push(img);
            }
        }
    }
    let mut out = b"%PDF-1.4\n%\xE2\xE3\xCF\xD3\n".to_vec();
    let mut offsets = Vec::new();
    for (i, o) in objs.iter().enumerate() {
        offsets.push(out.len());
        out.extend_from_slice(format!("{} 0 obj\n", i + 1).as_bytes());
        out.extend_from_slice(o);
        out.extend_from_slice(b"\nendobj\n");
    }
    let xref = out.len();
    out.extend_from_slice(format!("xref\n0 {}\n0000000000 65535 f \n", objs.len() + 1).as_bytes());
    for off in offsets {
        out.extend_from_slice(format!("{off:010} 00000 n \n").as_bytes());
    }
    out.extend_from_slice(format!("trailer\n<< /Size {} /Root 1 0 R >>\nstartxref\n{xref}\n%%EOF\n", objs.len() + 1).as_bytes());
    out
}

/// A multipart e-mail: quoted-printable plain text, an HTML alternative and a base64
/// attachment.
pub fn eml() -> String {
    [
        "Received: from mx.example.com by mail.example.org; Mon, 7 Dec 2026 09:00:00 +0000",
        "From: Alice Park <alice@example.com>",
        "To: Bob Lee <bob@example.com>",
        "Cc: =?UTF-8?B?7ZWc6rWt?= <kr@example.com>",
        "Date: Mon, 7 Dec 2026 09:00:00 +0000",
        "Subject: =?UTF-8?Q?Q4_roadmap_=E2=80=93_Atlas?=",
        "MIME-Version: 1.0",
        "Content-Type: multipart/mixed; boundary=\"outer\"",
        "",
        "This is a multi-part message in MIME format.",
        "--outer",
        "Content-Type: multipart/alternative; boundary=\"inner\"",
        "",
        "--inner",
        "Content-Type: text/plain; charset=utf-8",
        "Content-Transfer-Encoding: quoted-printable",
        "",
        "Alice Park leads Project Atlas. The caf=C3=A9 launch is set for Ja=",
        "nuary.",
        "--inner",
        "Content-Type: text/html; charset=utf-8",
        "",
        "<p>HTML version</p>",
        "--inner--",
        "--outer",
        "Content-Type: application/pdf; name=\"plan.pdf\"",
        "Content-Disposition: attachment; filename=\"plan.pdf\"",
        "Content-Transfer-Encoding: base64",
        "",
        "JVBERi0xLjQK",
        "--outer--",
        "",
    ]
    .join("\r\n")
}
