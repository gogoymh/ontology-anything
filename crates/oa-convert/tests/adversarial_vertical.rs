//! Counterexamples to vertical writing (OA-67, fixed in OA-72): Identity-V pages whose
//! columns once came out bottom-up, left to right, or split into single glyphs.

use oa_convert::{convert_as, Format};
use pdf_extract::{dictionary, Dictionary, Document, Object, Object::*, Stream, StringFormat};

const RIGHT: &str = "右の列から読みます";
const LEFT: &str = "左の列が後です";

/// Hex string of `s` in an Identity-V font whose CIDs are the UTF-16 code units.
fn hex(s: &str) -> std::string::String {
    s.encode_utf16().map(|u| format!("{u:04X}")).collect()
}

/// A ToUnicode CMap mapping each CID back to itself, for the given characters.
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

/// A one-page PDF: `/F1` is an Identity-V font (with `DW2` when given), `/F2` Helvetica.
/// With `form`, the page paints `page` and then a Form XObject `/X1` holding `form`,
/// whose own resources carry the fonts.
fn pdf(page: &str, form: Option<&str>, dw2: Option<(i64, i64)>, texts: &[&str]) -> Vec<u8> {
    let mut doc = Document::with_version("1.5");
    let tu = doc.add_object(Stream::new(Dictionary::new(), to_unicode(texts)));
    let info = doc.add_object(dictionary! {
        "Registry" => String(b"Adobe".to_vec(), StringFormat::Literal),
        "Ordering" => String(b"Identity".to_vec(), StringFormat::Literal),
        "Supplement" => 0,
    });
    let fd = doc.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "Test", "Flags" => 4,
        "FontBBox" => vec![0.into(), 0.into(), 1000.into(), 1000.into()],
        "ItalicAngle" => 0, "Ascent" => 880, "Descent" => -120, "CapHeight" => 700, "StemV" => 80,
    });
    let mut cid = dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "Test",
        "CIDSystemInfo" => Reference(info), "FontDescriptor" => Reference(fd), "DW" => 1000,
    };
    if let Some((v, w1)) = dw2 {
        cid.set("DW2", vec![Integer(v), Integer(w1)]);
    }
    let cid = doc.add_object(cid);
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "Test", "Encoding" => "Identity-V",
        "DescendantFonts" => vec![Reference(cid)], "ToUnicode" => Reference(tu),
    });
    let latin = doc.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let fonts = || dictionary! { "F1" => Reference(font), "F2" => Reference(latin) };
    let mut resources = dictionary! { "Font" => fonts() };
    let mut content = page.to_string();
    if let Some(form) = form {
        let x = doc.add_object(Stream::new(
            dictionary! {
                "Type" => "XObject", "Subtype" => "Form",
                "BBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
                "Resources" => dictionary! { "Font" => fonts() },
            },
            form.as_bytes().to_vec(),
        ));
        resources = dictionary! { "XObject" => dictionary! { "X1" => Reference(x) } };
        content.push_str("\nq /X1 Do Q");
    }
    let contents = doc.add_object(Stream::new(Dictionary::new(), content.into_bytes()));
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

fn text_of(pdf: &[u8]) -> std::string::String {
    let d = convert_as(pdf, Format::Pdf).expect("pdf converts");
    let text = d
        .segments
        .iter()
        .filter_map(|s| s.as_text())
        .collect::<Vec<_>>()
        .join("\n\n");
    text.split_whitespace().collect::<Vec<_>>().join(" ")
}

/// Two columns, the left one painted first.
fn columns() -> std::string::String {
    format!(
        "BT /F1 12 Tf 1 0 0 1 300 700 Tm <{}> Tj ET\nBT /F1 12 Tf 1 0 0 1 330 700 Tm <{}> Tj ET",
        hex(LEFT),
        hex(RIGHT)
    )
}

fn assert_right_then_left(text: &str, ctx: &str) {
    let (r, l) = (text.find(RIGHT), text.find(LEFT));
    assert!(
        matches!((r, l), (Some(r), Some(l)) if r < l),
        "expected right column ({RIGHT}) before left column ({LEFT}){ctx}, got:\n{text}"
    );
}

#[test]
fn vertical_tj_positive_adjustment_moves_down_not_up() {
    // A positive TJ number moves the next glyph further down a vertical column.
    let page = format!(
        "BT /F1 12 Tf 1 0 0 1 300 700 Tm [<{}> 3000 <{}>] TJ ET",
        hex("上段"),
        hex("下段")
    );
    let text = text_of(&pdf(&page, None, None, &["上段下段"]));
    let (a, b) = (text.find("上段"), text.find("下段"));
    assert!(
        matches!((a, b), (Some(a), Some(b)) if a < b),
        "expected 上段 before 下段 with positive vertical TJ adjustment, got:\n{text}"
    );
}

#[test]
fn mixed_page_with_longer_horizontal_header_reads_vertical_rtl() {
    let header = "Quarterly Financial Summary Report 2026 - Vertical Edition";
    let page = format!("BT /F2 14 Tf 40 790 Td ({header}) Tj ET\n{}", columns());
    let text = text_of(&pdf(&page, None, None, &[RIGHT, LEFT]));
    assert!(text.starts_with(header), "header first, got:\n{text}");
    assert_right_then_left(&text, "");
    assert!(
        !text.contains(&format!("{LEFT}{RIGHT}")),
        "columns glued together:\n{text}"
    );
}

#[test]
fn vertical_dw2_advance_does_not_split_every_glyph() {
    let s = "縦書きの文章";
    let page = format!("BT /F1 10 Tf 1 0 0 1 300 700 Tm <{}> Tj ET", hex(s));
    let text = text_of(&pdf(&page, None, Some((880, -1250)), &[s]));
    assert!(
        text.contains(s),
        "expected contiguous '{s}' with DW2 [880 -1250], got:\n{text}"
    );
}

#[test]
fn vertical_text_in_form_xobject_reads_rtl() {
    let text = text_of(&pdf("", Some(&columns()), None, &[RIGHT, LEFT]));
    assert_right_then_left(&text, " in Form XObject");
}

#[test]
fn negative_tj_kern_keeps_a_column_whole() {
    let (a, b) = RIGHT.split_at(RIGHT.char_indices().nth(3).expect("long enough").0);
    let page = format!(
        "BT /F1 12 Tf 1 0 0 1 300 700 Tm [<{}> -40 <{}>] TJ ET",
        hex(a),
        hex(b)
    );
    let text = text_of(&pdf(&page, None, None, &[RIGHT]));
    assert_eq!(text, RIGHT);
}
