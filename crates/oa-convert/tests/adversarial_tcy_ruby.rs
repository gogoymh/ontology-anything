//! Counterexamples to tate-chu-yoko and ruby in vertical-rl (OA-74, fixed in OA-78):
//! combined digits at the start or end of a column, columns where combined digits
//! stand between every other glyph, and ruby longer than its base at a column's end.

use oa_convert::{convert_as, Format};
use pdf_extract::{dictionary, Dictionary, Document, Object, Stream, StringFormat};

/// Body size, in points; a column's glyphs are one em apart.
const SIZE: f64 = 14.0;
/// Ruby size: half the body, as Chrome sets `rt`.
const RUBY: f64 = 7.0;
/// The top of the first cell of every column.
const TOP: f64 = 760.0;

/// One piece of a column, top to bottom.
enum Cell<'a> {
    /// Upright CJK glyphs, one em each.
    Cjk(&'a str),
    /// Digits combined upright in one em cell (`text-combine-upright`).
    Tcy(&'a str),
}

/// A ruby reading beside a column, centred on cells `from..to` of it.
struct Ruby<'a> {
    text: &'a str,
    from: usize,
    to: usize,
}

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

/// Content painting `cols` right to left, 40 pt apart, with their ruby on the right.
fn content(cols: &[(&[Cell], &[Ruby])]) -> (String, Vec<String>) {
    let mut out = String::new();
    let mut texts = Vec::new();
    for (n, (cells, ruby)) in cols.iter().enumerate() {
        let x = 400.0 - 40.0 * n as f64;
        let mut i = 0;
        for cell in cells.iter() {
            match cell {
                Cell::Cjk(s) => {
                    texts.push(s.to_string());
                    for c in s.chars() {
                        let base = TOP - SIZE * i as f64 - 0.88 * SIZE;
                        out.push_str(&format!(
                            "BT /F1 {SIZE} Tf 1 0 0 1 {x} {base} Tm <{}> Tj ET\n",
                            hex(&c.to_string())
                        ));
                        i += 1;
                    }
                }
                Cell::Tcy(d) => {
                    // Helvetica digits are 0.556 em; squeeze them into one em cell, on
                    // a baseline that sits a little lower than the ideographs'.
                    let pt = (SIZE / (0.556 * d.len() as f64)).min(SIZE) * 0.9;
                    let w = 0.556 * pt * d.len() as f64;
                    let base = TOP - SIZE * i as f64 - 0.95 * SIZE;
                    out.push_str(&format!(
                        "BT /F2 {pt:.2} Tf 1 0 0 1 {:.2} {base} Tm ({d}) Tj ET\n",
                        x + 0.5 * (SIZE - w)
                    ));
                    i += 1;
                }
            }
        }
        for r in ruby.iter() {
            texts.push(r.text.to_string());
            let n = r.text.chars().count() as f64;
            let mid = TOP - SIZE * 0.5 * (r.from + r.to) as f64;
            let top = mid + 0.5 * RUBY * n;
            for (k, c) in r.text.chars().enumerate() {
                let base = top - RUBY * k as f64 - 0.88 * RUBY;
                out.push_str(&format!(
                    "BT /F1 {RUBY} Tf 1 0 0 1 {} {base} Tm <{}> Tj ET\n",
                    x + SIZE + 1.0,
                    hex(&c.to_string())
                ));
            }
        }
    }
    (out, texts)
}

/// A one-page PDF: `/F1` an Identity-H CID font (one em per glyph), `/F2` Helvetica.
fn pdf(cols: &[(&[Cell], &[Ruby])]) -> Vec<u8> {
    let (page, texts) = content(cols);
    let texts: Vec<&str> = texts.iter().map(String::as_str).collect();
    let mut doc = Document::with_version("1.5");
    let tu = doc.add_object(Stream::new(Dictionary::new(), to_unicode(&texts)));
    let info = doc.add_object(dictionary! {
        "Registry" => Object::String(b"Adobe".to_vec(), StringFormat::Literal),
        "Ordering" => Object::String(b"Identity".to_vec(), StringFormat::Literal),
        "Supplement" => 0,
    });
    let fd = doc.add_object(dictionary! {
        "Type" => "FontDescriptor", "FontName" => "Test", "Flags" => 4,
        "FontBBox" => vec![0.into(), 0.into(), 1000.into(), 1000.into()],
        "ItalicAngle" => 0, "Ascent" => 880, "Descent" => -120, "CapHeight" => 700, "StemV" => 80,
    });
    let cid = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "Test",
        "CIDSystemInfo" => Object::Reference(info), "FontDescriptor" => Object::Reference(fd), "DW" => 1000,
    });
    let font = doc.add_object(dictionary! {
        "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "Test", "Encoding" => "Identity-H",
        "DescendantFonts" => vec![Object::Reference(cid)], "ToUnicode" => Object::Reference(tu),
    });
    let latin = doc.add_object(
        dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
    );
    let resources = dictionary! { "Font" => dictionary! { "F1" => Object::Reference(font), "F2" => Object::Reference(latin) } };
    let contents = doc.add_object(Stream::new(Dictionary::new(), page.into_bytes()));
    let pages = doc.new_object_id();
    let p = doc.add_object(dictionary! {
        "Type" => "Page", "Parent" => Object::Reference(pages),
        "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()],
        "Contents" => Object::Reference(contents), "Resources" => resources,
    });
    doc.objects.insert(
        pages,
        Object::Dictionary(
            dictionary! { "Type" => "Pages", "Kids" => vec![Object::Reference(p)], "Count" => 1 },
        ),
    );
    let catalog =
        doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => Object::Reference(pages) });
    doc.trailer.set("Root", Object::Reference(catalog));
    let mut out = Vec::new();
    doc.save_to(&mut out).expect("save");
    out
}

fn text_of(pdf: &[u8]) -> String {
    let d = convert_as(pdf, Format::Pdf).expect("pdf converts");
    d.segments
        .iter()
        .filter_map(|s| s.as_text())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn squeeze(s: &str) -> String {
    s.split_whitespace().collect()
}

fn assert_line(text: &str, line: &str, what: &str) {
    assert!(
        text.lines().any(|l| squeeze(l) == line),
        "{what}: expected {line:?} on its own column line, got:\n{text}"
    );
}

#[test]
fn tcy_at_column_start_and_end_stays_in_column() {
    let text = text_of(&pdf(&[
        (&[Cell::Tcy("12"), Cell::Cjk("月に雨が降りました。")], &[]),
        (&[Cell::Cjk("合計回数は"), Cell::Tcy("100")], &[]),
    ]));
    assert_line(
        &text,
        "12月に雨が降りました。",
        "start-of-column tcy fell out",
    );
    assert_line(&text, "合計回数は100", "end-of-column tcy fell out");
    assert!(
        text.find("12月").unwrap() < text.find("合計").unwrap(),
        "columns out of order:\n{text}"
    );
}

#[test]
fn tcy_interleaved_date_column_stays_intact() {
    let text = text_of(&pdf(&[
        (
            &[
                Cell::Cjk("調査は"),
                Cell::Tcy("10"),
                Cell::Cjk("時に始まりました。"),
            ],
            &[],
        ),
        (
            &[
                Cell::Cjk("令和"),
                Cell::Tcy("8"),
                Cell::Cjk("年"),
                Cell::Tcy("12"),
                Cell::Cjk("月"),
                Cell::Tcy("3"),
                Cell::Cjk("日"),
            ],
            &[],
        ),
    ]));
    assert_line(&text, "調査は10時に始まりました。", "first column");
    assert_line(&text, "令和8年12月3日", "date column");
}

#[test]
fn long_ruby_at_column_edges_is_dropped() {
    let text = text_of(&pdf(&[
        (
            &[
                Cell::Cjk("志を胸に"),
                Cell::Tcy("12"),
                Cell::Cjk("年歩みました。"),
            ],
            &[Ruby {
                text: "こころざし",
                from: 0,
                to: 1,
            }],
        ),
        (
            &[Cell::Cjk("長年守り続けた志")],
            &[
                Ruby {
                    text: "ながねん",
                    from: 0,
                    to: 2,
                },
                Ruby {
                    text: "こころざし",
                    from: 7,
                    to: 8,
                },
            ],
        ),
    ]));
    assert_line(&text, "志を胸に12年歩みました。", "ruby at column start");
    assert_line(&text, "長年守り続けた志", "ruby at column end");
    // Nothing but the two columns: no reading, nor any piece of one, is left over.
    assert_eq!(
        squeeze(&text),
        "志を胸に12年歩みました。長年守り続けた志",
        "long ruby at a column edge leaked into output:\n{text}"
    );
}
