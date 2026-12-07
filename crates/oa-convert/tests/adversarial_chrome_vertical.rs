//! Counterexamples to Chrome's `writing-mode: vertical-rl` PDFs (OA-70, fixed in OA-76):
//! upright CJK glyphs drawn one under the other on an Identity-H font, with Latin and
//! digits turned sideways. A one-character table column was misread as a column, and
//! presentation-form parentheses, two-character headings and the CJK units of a date
//! fell out of their columns.

use oa_convert::{convert_as, Format};
use pdf_extract::{
    dictionary, Dictionary, Document, Object, Object::Reference, Stream, StringFormat,
};

const SIZE: f64 = 14.0;
/// Top of the em box of the first glyph in every column (PDF y, upwards).
const TOP: f64 = 760.0;

fn hex(s: &str) -> String {
    s.encode_utf16().map(|u| format!("{u:04X}")).collect()
}

fn to_unicode(texts: &[&str]) -> Vec<u8> {
    let mut units: Vec<u16> = texts.iter().flat_map(|t| t.encode_utf16()).collect();
    units.sort_unstable();
    units.dedup();
    let mut cmap = format!(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n{} beginbfchar\n",
        units.len()
    );
    for u in units {
        cmap.push_str(&format!("<{u:04X}> <{u:04X}>\n"));
    }
    cmap.push_str("endbfchar\nendcmap CMapName currentdict /CMap defineresource pop end end\n");
    cmap.into_bytes()
}

/// A one-page PDF: `/F1` is an Identity-H CID font one em wide, `/F2` Helvetica.
fn pdf(content: &str, texts: &[&str]) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let tu = doc.add_object(Stream::new(Dictionary::new(), to_unicode(texts)));
    let info = doc.add_object(dictionary! {
        "Registry" => Object::String(b"Adobe".to_vec(), StringFormat::Literal),
        "Ordering" => Object::String(b"Identity".to_vec(), StringFormat::Literal),
        "Supplement" => 0,
    });
    let fd = doc.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "Test", "Flags" => 4,
        "FontBBox" => vec![0.into(), (-120).into(), 1000.into(), 880.into()],
        "ItalicAngle" => 0, "Ascent" => 880, "Descent" => -120, "CapHeight" => 700, "StemV" => 80,
    });
    let cid = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "Test",
        "CIDSystemInfo" => Reference(info), "FontDescriptor" => Reference(fd), "DW" => 1000,
    });
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "Test", "Encoding" => "Identity-H",
        "DescendantFonts" => vec![Reference(cid)], "ToUnicode" => Reference(tu),
    });
    let latin = doc.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let resources =
        dictionary! { "Font" => dictionary! { "F1" => Reference(font), "F2" => Reference(latin) } };
    let contents = doc.add_object(Stream::new(Dictionary::new(), content.as_bytes().to_vec()));
    let pages = doc.new_object_id();
    let p = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => Reference(pages),
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Contents" => Reference(contents), "Resources" => resources,
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![Reference(p)], "Count" => 1 },
        ),
    );
    let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => Reference(pages) });
    doc.trailer.set("Root", Reference(catalog));
    let mut out = Vec::new();
    doc.save_to(&mut out).expect("save");
    out
}

/// One upright CJK glyph whose em box starts at `x` and whose baseline is `y`.
fn upright(x: f64, y: f64, size: f64, c: char) -> String {
    format!(
        "BT /F1 {size} Tf 1 0 0 1 {x:.2} {y:.2} Tm <{}> Tj ET\n",
        hex(&c.to_string())
    )
}

/// Glyphs of a column the way Chrome draws `vertical-rl`: CJK upright one under the
/// other, runs of ASCII (in `[..]`) turned a quarter clockwise. `x` is the left edge.
fn column(x: f64, size: f64, text: &str) -> String {
    let mut out = String::new();
    let mut top = TOP;
    let mut latin = String::new();
    let mut in_latin = false;
    for c in text.chars() {
        match c {
            '[' => in_latin = true,
            ']' => {
                // The baseline sits a little left of the column's centre.
                let base = x + 0.5 * size - 0.3 * size;
                out.push_str(&format!(
                    "BT /F2 {size} Tf 0 -1 1 0 {base:.2} {top:.2} Tm ({latin}) Tj ET\n"
                ));
                top -= 0.556 * size * latin.len() as f64;
                latin.clear();
                in_latin = false;
            }
            c if in_latin => latin.push(c),
            c => {
                out.push_str(&upright(x, top - 0.88 * size, size, c));
                top -= size;
            }
        }
    }
    out
}

fn lines_of(pdf: &[u8]) -> String {
    let d = convert_as(pdf, Format::Pdf).expect("pdf converts");
    d.segments
        .iter()
        .filter_map(|s| s.as_text())
        .collect::<Vec<_>>()
        .join("\n\n")
}

const BODY_1: &str = "川の水温は少しずつ上がりました。";
const BODY_2: &str = "夏には日陰がなくなりました。";

#[test]
fn horizontal_single_char_cjk_table_not_misread_as_vertical() {
    // A horizontal table: one-character cells left, words right, rows 1.3 em apart.
    let rows = [
        ('東', "東京電力"),
        ('西', "関西電力"),
        ('北', "北海道電力"),
        ('南', "九州電力"),
    ];
    let mut content = String::new();
    let mut texts = Vec::new();
    for (i, (cell, name)) in rows.iter().enumerate() {
        let y = 700.0 - 18.0 * i as f64;
        content.push_str(&upright(100.0, y, SIZE, *cell));
        for (j, c) in name.chars().enumerate() {
            content.push_str(&upright(200.0 + SIZE * j as f64, y, SIZE, c));
        }
        texts.push(cell.to_string());
        texts.push(name.to_string());
    }
    let refs: Vec<&str> = texts.iter().map(String::as_str).collect();
    let text = lines_of(&pdf(&content, &refs));
    for (cell, name) in rows {
        assert!(
            text.lines()
                .any(|l| { matches!((l.find(cell), l.find(name)), (Some(a), Some(b)) if a < b) }),
            "row ({cell}, {name}) should stay together on one horizontal line:\n{text}"
        );
    }
}

#[test]
fn vertical_rl_two_char_heading_stays_first_and_joined() {
    let content = [
        column(480.0, 20.0, "目次"),
        column(440.0, SIZE, BODY_1),
        column(415.0, SIZE, BODY_2),
    ]
    .concat();
    let text = lines_of(&pdf(&content, &["目次", BODY_1, BODY_2]));
    let (h, b) = (text.find("目次"), text.find(BODY_1));
    assert!(
        matches!((h, b), (Some(h), Some(b)) if h < b),
        "2-char vertical-rl heading \"目次\" should appear before body as one word:\n{text}"
    );
    assert!(
        text.find(BODY_1) < text.find(BODY_2),
        "columns right to left:\n{text}"
    );
}

#[test]
fn vertical_rl_presentation_form_parens_stay_in_column() {
    let content = [
        column(480.0, SIZE, "春の調査︵注︶"),
        column(455.0, SIZE, "夏には日陰がなくなりました︒"),
    ]
    .concat();
    let text = lines_of(&pdf(
        &content,
        &["春の調査︵注︶", "夏には日陰がなくなりました︒"],
    ));
    let (p, b) = (text.find("春の調査(注)"), text.find(BODY_2));
    assert!(
        matches!((p, b), (Some(p), Some(b)) if p < b),
        "vertical presentation form parens ︵ ︶ were detached from their column:\n{text}"
    );
}

#[test]
fn vertical_rl_mixed_date_column_keeps_cjk_units_inline() {
    let content = [
        column(480.0, SIZE, BODY_1),
        column(455.0, SIZE, "[2026]年[5]月[1]日"),
    ]
    .concat();
    let text = lines_of(&pdf(&content, &[BODY_1, "年月日"]));
    let (b, d) = (text.find(BODY_1), text.find("2026年5月1日"));
    assert!(
        matches!((b, d), (Some(b), Some(d)) if b < d),
        "vertical-rl date column lost upright CJK units:\n{text}"
    );
}
