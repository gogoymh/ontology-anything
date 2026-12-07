//! Vertical writing (CID fonts on a `-V` CMap or a CMap with `/WMode 1`).
//!
//! `pdf-extract` always advances the pen to the right, so a column of vertical Japanese
//! or Chinese comes out as one horizontal run and the columns are read left to right.
//! Before reading, every page that shows text in a vertical font gets its content
//! rewritten: each vertical glyph is shown on its own, at the position the PDF reader
//! would put it (moving down by the vertical advance, `DW2`), with its text matrix
//! turned a quarter clockwise. The turn is the marker `pdf_layout` looks for: it lays
//! those glyphs out on the page turned back, where columns become lines read top to
//! bottom, the rightmost column first.
//!
//! Form XObjects that show vertical text are rewritten the same way.
//!
//! Text positioning in a rewritten page is made absolute (`Td`, `TD`, `T*`, `'` and `"`
//! become `Tm`), because the per-glyph `Tm`s move the line matrix `pdf-extract` keeps.

use std::collections::{HashMap, HashSet};

use pdf_extract::content::{Content, Operation};
use pdf_extract::{Dictionary, Document as Pdf, Object, ObjectId, Stream, StringFormat};
use tracing::{debug, info};

use crate::pdf_cjk::predefined;

/// A 2D affine matrix `[a b c d e f]` in PDF's row-vector convention.
type Matrix = [f64; 6];

const IDENTITY: Matrix = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0];
/// Text space turned a quarter clockwise: text runs down the page, glyph tops face right.
const TURN: Matrix = [0.0, -1.0, 1.0, 0.0, 0.0, 0.0];

/// `m1 × m2`: apply `m1`, then `m2`.
fn mul(m1: &Matrix, m2: &Matrix) -> Matrix {
    [
        m1[0] * m2[0] + m1[1] * m2[2],
        m1[0] * m2[1] + m1[1] * m2[3],
        m1[2] * m2[0] + m1[3] * m2[2],
        m1[2] * m2[1] + m1[3] * m2[3],
        m1[4] * m2[0] + m1[5] * m2[2] + m2[4],
        m1[4] * m2[1] + m1[5] * m2[3] + m2[5],
    ]
}

fn translate(tx: f64, ty: f64, m: &Matrix) -> Matrix {
    mul(&[1.0, 0.0, 0.0, 1.0, tx, ty], m)
}

/// A vertical font: how its strings split into codes, and its vertical advance.
#[derive(Debug, Clone)]
struct Vertical {
    /// Code space as (byte length, first code, last code).
    codespace: Vec<(u8, u32, u32)>,
    /// Vertical advance in thousandths of an em (negative: down), `DW2`'s second number.
    w1: f64,
}

impl Vertical {
    /// The string's codes, each as its bytes.
    fn codes<'a>(&self, s: &'a [u8]) -> Vec<&'a [u8]> {
        let mut out = Vec::new();
        let mut i = 0;
        while i < s.len() {
            let len = self
                .codespace
                .iter()
                .find(|&&(len, lo, hi)| {
                    let n = len as usize;
                    i + n <= s.len()
                        && (lo..=hi)
                            .contains(&s[i..i + n].iter().fold(0u32, |a, &b| a << 8 | u32::from(b)))
                })
                .map(|r| r.0 as usize)
                .unwrap_or_else(|| {
                    self.codespace
                        .iter()
                        .map(|r| r.0 as usize)
                        .max()
                        .unwrap_or(2)
                })
                .min(s.len() - i);
            out.push(&s[i..i + len]);
            i += len;
        }
        out
    }
}

fn num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(f64::from(*r)),
        _ => None,
    }
}

fn deref<'a>(pdf: &'a Pdf, o: &'a Object) -> &'a Object {
    match o {
        Object::Reference(r) => pdf.get_object(*r).unwrap_or(o),
        _ => o,
    }
}

/// The code space ranges of an embedded CMap.
fn cmap_codespace(cmap: &[u8]) -> Vec<(u8, u32, u32)> {
    let text = String::from_utf8_lossy(cmap);
    let mut out = Vec::new();
    for block in text.split("begincodespacerange").skip(1) {
        let block = block.split("endcodespacerange").next().unwrap_or_default();
        let hex: Vec<&str> = block
            .split('<')
            .skip(1)
            .filter_map(|t| t.split('>').next())
            .collect();
        for pair in hex.as_chunks::<2>().0 {
            let (Ok(lo), Ok(hi)) = (
                u32::from_str_radix(pair[0], 16),
                u32::from_str_radix(pair[1], 16),
            ) else {
                continue;
            };
            let len = (pair[0].len() / 2).clamp(1, 4) as u8;
            out.push((len, lo, hi));
        }
    }
    out
}

/// A Type0 font that writes vertically, with what reading it needs.
fn vertical(pdf: &Pdf, font: &Dictionary) -> Option<Vertical> {
    if !font
        .get(b"Subtype")
        .and_then(Object::as_name)
        .is_ok_and(|n| n == b"Type0")
    {
        return None;
    }
    let codespace = match deref(pdf, font.get(b"Encoding").ok()?) {
        Object::Name(n) => {
            let name = String::from_utf8_lossy(n);
            if !name.ends_with("-V") {
                return None;
            }
            match predefined(&name) {
                Some(cs) => cs
                    .codespace()
                    .iter()
                    .map(|&(len, lo, hi)| (len, u32::from(lo), u32::from(hi)))
                    .collect(),
                None => vec![(2, 0, 0xFFFF)],
            }
        }
        Object::Stream(s) => {
            let content = s
                .decompressed_content()
                .unwrap_or_else(|_| s.content.clone());
            let wmode = s.dict.get(b"WMode").ok().and_then(num).map(|w| w == 1.0);
            let wmode = wmode.unwrap_or_else(|| {
                String::from_utf8_lossy(&content)
                    .split_whitespace()
                    .collect::<Vec<_>>()
                    .windows(3)
                    .any(|w| w == ["/WMode", "1", "def"])
            });
            if !wmode {
                return None;
            }
            cmap_codespace(&content)
        }
        _ => return None,
    };
    let codespace = if codespace.is_empty() {
        vec![(2, 0, 0xFFFF)]
    } else {
        codespace
    };
    let desc = match deref(pdf, font.get(b"DescendantFonts").ok()?) {
        Object::Array(a) => a
            .first()
            .map(|d| deref(pdf, d))
            .and_then(|d| d.as_dict().ok()),
        _ => None,
    };
    let w1 = desc
        .and_then(|d| d.get(b"DW2").ok())
        .map(|o| deref(pdf, o))
        .and_then(|o| o.as_array().ok())
        .and_then(|a| a.get(1).and_then(num))
        .filter(|w| *w != 0.0)
        .unwrap_or(-1000.0);
    Some(Vertical { codespace, w1 })
}

/// Every font object that writes vertically. Run before `pdf_cjk` swaps their encodings.
pub(crate) fn vertical_fonts(pdf: &Pdf) -> HashMap<ObjectId, VerticalFont> {
    pdf.objects
        .iter()
        .filter_map(|(id, o)| {
            o.as_dict()
                .ok()
                .and_then(|d| vertical(pdf, d))
                .map(|v| (*id, VerticalFont(v)))
        })
        .collect()
}

/// A vertical font found by [`vertical_fonts`].
#[derive(Debug, Clone)]
pub(crate) struct VerticalFont(Vertical);

/// The resource dictionaries in effect on a page, own resources first.
fn page_resources(pdf: &Pdf, page: ObjectId) -> Vec<Dictionary> {
    let Ok((own, inherited)) = pdf.get_page_resources(page) else {
        return Vec::new();
    };
    own.into_iter()
        .chain(
            inherited
                .iter()
                .filter_map(|id| pdf.get_dictionary(*id).ok()),
        )
        .cloned()
        .collect()
}

/// The font resource names in `resources` that point at a vertical font, first wins.
fn vertical_names(
    pdf: &Pdf,
    resources: &[Dictionary],
    fonts: &HashMap<ObjectId, VerticalFont>,
) -> HashMap<Vec<u8>, Vertical> {
    let mut out = HashMap::new();
    for res in resources {
        let Ok(font_dict) = res
            .get(b"Font")
            .map(|o| deref(pdf, o))
            .and_then(Object::as_dict)
        else {
            continue;
        };
        for (name, value) in font_dict.iter() {
            if let Object::Reference(id) = value {
                if let Some(v) = fonts.get(id) {
                    out.entry(name.clone()).or_insert_with(|| v.0.clone());
                }
            }
        }
    }
    out
}

/// Form XObjects drawn through `resources`, with the resources their content uses
/// (their own, else the ones they were drawn with).
fn forms(pdf: &Pdf, resources: &[Dictionary]) -> Vec<(ObjectId, Vec<Dictionary>)> {
    let mut out = Vec::new();
    for res in resources {
        let Ok(xobjects) = res
            .get(b"XObject")
            .map(|o| deref(pdf, o))
            .and_then(Object::as_dict)
        else {
            continue;
        };
        for (_, value) in xobjects.iter() {
            let Object::Reference(id) = value else {
                continue;
            };
            let Ok(Object::Stream(s)) = pdf.get_object(*id) else {
                continue;
            };
            if !s
                .dict
                .get(b"Subtype")
                .and_then(Object::as_name)
                .is_ok_and(|n| n == b"Form")
            {
                continue;
            }
            let own = s
                .dict
                .get(b"Resources")
                .map(|o| deref(pdf, o))
                .and_then(Object::as_dict)
                .ok()
                .cloned();
            out.push((
                *id,
                own.map(|d| vec![d]).unwrap_or_else(|| resources.to_vec()),
            ));
        }
    }
    out
}

/// Rewrites the vertical text of the forms drawn through `resources`, nested forms too.
fn rewrite_forms(
    pdf: &mut Pdf,
    resources: &[Dictionary],
    fonts: &HashMap<ObjectId, VerticalFont>,
    seen: &mut HashSet<ObjectId>,
    depth: usize,
) {
    if depth > 8 {
        return;
    }
    for (id, res) in forms(pdf, resources) {
        if !seen.insert(id) {
            continue;
        }
        let names = vertical_names(pdf, &res, fonts);
        if !names.is_empty() {
            let content = match pdf.get_object(id) {
                Ok(Object::Stream(s)) => s
                    .decompressed_content()
                    .unwrap_or_else(|_| s.content.clone()),
                _ => continue,
            };
            match Content::decode(&content) {
                Ok(c) => {
                    let (ops, glyphs) = rewrite(c.operations, &names);
                    if glyphs > 0 {
                        if let (Ok(bytes), Ok(Object::Stream(s))) = (
                            (Content { operations: ops }).encode(),
                            pdf.get_object_mut(id),
                        ) {
                            s.set_plain_content(bytes);
                            info!(form = ?id, glyphs, "rewrote vertical text in a form glyph by glyph");
                        }
                    }
                }
                Err(e) => {
                    debug!(form = ?id, error = %e, "content of a vertical form did not parse; left as is")
                }
            }
        }
        rewrite_forms(pdf, &res, fonts, seen, depth + 1);
    }
}

/// Text state that lives in the graphics state (saved by `q`, restored by `Q`).
#[derive(Debug, Clone, Default)]
struct TextState {
    font: Vec<u8>,
    size: f64,
    char_spacing: f64,
    word_spacing: f64,
    leading: f64,
}

fn tm_op(m: &Matrix) -> Operation {
    Operation::new("Tm", m.iter().map(|v| Object::Real(*v as f32)).collect())
}

/// Rewrites one page's operations so vertical strings are shown glyph by glyph.
fn rewrite(ops: Vec<Operation>, fonts: &HashMap<Vec<u8>, Vertical>) -> (Vec<Operation>, usize) {
    let mut out = Vec::with_capacity(ops.len());
    let mut ts = TextState::default();
    let mut saved: Vec<TextState> = Vec::new();
    let (mut tm, mut tlm) = (IDENTITY, IDENTITY);
    // `pdf-extract`'s text matrix differs from `tm` after a per-glyph `Tm`.
    let mut moved = false;
    let mut glyphs = 0;
    let f = |ops: &[Object], i: usize| ops.get(i).and_then(num).unwrap_or(0.0);
    for op in ops {
        let o = &op.operands;
        match op.operator.as_str() {
            "q" => saved.push(ts.clone()),
            "Q" => ts = saved.pop().unwrap_or_default(),
            "BT" => {
                tm = IDENTITY;
                tlm = IDENTITY;
                moved = false;
            }
            "Tf" => {
                ts.font = o
                    .first()
                    .and_then(|n| n.as_name().ok())
                    .map(<[u8]>::to_vec)
                    .unwrap_or_default();
                ts.size = f(o, 1);
            }
            "Tc" => ts.char_spacing = f(o, 0),
            "Tw" => ts.word_spacing = f(o, 0),
            "TL" => ts.leading = f(o, 0),
            "Tm" if o.len() == 6 => {
                tm = [f(o, 0), f(o, 1), f(o, 2), f(o, 3), f(o, 4), f(o, 5)];
                tlm = tm;
                moved = false;
            }
            "Td" | "TD" | "T*" => {
                let (tx, ty) = if op.operator == "T*" {
                    (0.0, -ts.leading)
                } else {
                    (f(o, 0), f(o, 1))
                };
                if op.operator == "TD" {
                    ts.leading = -ty;
                }
                tlm = translate(tx, ty, &tlm);
                tm = tlm;
                moved = false;
                out.push(tm_op(&tm));
                continue;
            }
            "Tj" | "TJ" | "'" | "\"" => {
                let mut parts: Vec<Object> = match op.operator.as_str() {
                    "TJ" => o
                        .first()
                        .and_then(|a| a.as_array().ok())
                        .cloned()
                        .unwrap_or_default(),
                    "\"" => o.get(2).cloned().into_iter().collect(),
                    _ => o.first().cloned().into_iter().collect(),
                };
                if matches!(op.operator.as_str(), "'" | "\"") {
                    if op.operator == "\"" {
                        ts.word_spacing = f(o, 0);
                        ts.char_spacing = f(o, 1);
                        out.push(Operation::new("Tw", vec![o[0].clone()]));
                        out.push(Operation::new("Tc", vec![o[1].clone()]));
                    }
                    tlm = translate(0.0, -ts.leading, &tlm);
                    tm = tlm;
                    moved = true;
                }
                let Some(v) = fonts.get(&ts.font) else {
                    if moved {
                        out.push(tm_op(&tm));
                        moved = false;
                    }
                    let show = if op.operator == "TJ" {
                        op
                    } else {
                        Operation::new("Tj", std::mem::take(&mut parts))
                    };
                    out.push(show);
                    continue;
                };
                for part in parts {
                    match part {
                        Object::String(s, _) => {
                            for code in v.codes(&s) {
                                out.push(tm_op(&mul(&TURN, &tm)));
                                out.push(Operation::new(
                                    "Tj",
                                    vec![Object::String(code.to_vec(), StringFormat::Hexadecimal)],
                                ));
                                let space = if code == [32] { ts.word_spacing } else { 0.0 };
                                tm = translate(
                                    0.0,
                                    v.w1 / 1000.0 * ts.size - ts.char_spacing - space,
                                    &tm,
                                );
                                glyphs += 1;
                            }
                        }
                        // In vertical mode `ty = (w1 - n / 1000) * size`: a positive number
                        // moves the next glyph further down the column.
                        other => {
                            tm = translate(0.0, -num(&other).unwrap_or(0.0) / 1000.0 * ts.size, &tm)
                        }
                    }
                }
                moved = true;
                continue;
            }
            _ => {}
        }
        out.push(op);
    }
    (out, glyphs)
}

/// Rewrites every page that shows text in one of `fonts`.
pub(crate) fn rewrite_vertical_pages(pdf: &mut Pdf, fonts: &HashMap<ObjectId, VerticalFont>) {
    if fonts.is_empty() {
        return;
    }
    let mut seen = HashSet::new();
    for (n, page) in pdf.get_pages() {
        let resources = page_resources(pdf, page);
        rewrite_forms(pdf, &resources, fonts, &mut seen, 0);
        let names = vertical_names(pdf, &resources, fonts);
        if names.is_empty() {
            continue;
        }
        let Ok(content) = pdf.get_page_content(page) else {
            continue;
        };
        let ops = match Content::decode(&content) {
            Ok(c) => c.operations,
            Err(e) => {
                debug!(page = n, error = %e, "content of a vertical page did not parse; left as is");
                continue;
            }
        };
        let (ops, glyphs) = rewrite(ops, &names);
        if glyphs == 0 {
            continue;
        }
        let Ok(bytes) = (Content { operations: ops }).encode() else {
            continue;
        };
        let stream = pdf.add_object(Stream::new(Dictionary::new(), bytes));
        if let Ok(Object::Dictionary(d)) = pdf.get_object_mut(page) {
            d.set("Contents", Object::Reference(stream));
        }
        info!(
            page = n,
            glyphs,
            fonts = names.len(),
            "rewrote vertical text glyph by glyph"
        );
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn v2() -> Vertical {
        Vertical {
            codespace: vec![(2, 0, 0xFFFF)],
            w1: -1000.0,
        }
    }

    #[test]
    fn codes_follow_the_codespace() {
        let legacy = Vertical {
            codespace: vec![(1, 0x00, 0x80), (2, 0x8140, 0x9FFC)],
            w1: -1000.0,
        };
        assert_eq!(
            legacy.codes(b"A\x82\xa0B"),
            vec![&b"A"[..], b"\x82\xa0", b"B"]
        );
        assert_eq!(
            v2().codes(b"\x30\x42\x30\x44"),
            vec![&b"\x30\x42"[..], b"\x30\x44"]
        );
    }

    #[test]
    fn cmap_codespace_reads_ranges() {
        let cs = cmap_codespace(b"2 begincodespacerange <00> <80> <8140> <9FFC> endcodespacerange");
        assert_eq!(cs, vec![(1, 0, 0x80), (2, 0x8140, 0x9FFC)]);
    }

    #[test]
    fn glyphs_move_down_and_turn() {
        let fonts = HashMap::from([(b"F1".to_vec(), v2())]);
        let ops = vec![
            Operation::new("BT", vec![]),
            Operation::new(
                "Tf",
                vec![Object::Name(b"F1".to_vec()), Object::Integer(10)],
            ),
            Operation::new(
                "Tm",
                [1, 0, 0, 1, 500, 700]
                    .into_iter()
                    .map(Object::Integer)
                    .collect(),
            ),
            Operation::new(
                "Tj",
                vec![Object::String(
                    vec![0x30, 0x42, 0x30, 0x44],
                    StringFormat::Literal,
                )],
            ),
            Operation::new("ET", vec![]),
        ];
        let (out, glyphs) = rewrite(ops, &fonts);
        assert_eq!(glyphs, 2);
        let tms: Vec<Vec<f64>> = out
            .iter()
            .filter(|o| o.operator == "Tm")
            .map(|o| o.operands.iter().filter_map(num).collect())
            .collect();
        assert_eq!(tms[1], vec![0.0, -1.0, 1.0, 0.0, 500.0, 700.0]);
        assert_eq!(tms[2], vec![0.0, -1.0, 1.0, 0.0, 500.0, 690.0]);
    }

    /// A page with an Identity-V font and a ToUnicode: the left column is painted first,
    /// the right column second (with a `TJ` kern), under a Helvetica title.
    fn identity_v_pdf(right: &str, left: &str) -> Vec<u8> {
        use pdf_extract::{dictionary, Object::*};
        let mut chars: Vec<char> = right.chars().chain(left.chars()).collect();
        chars.sort_unstable();
        chars.dedup();
        let code = |c: char| chars.iter().position(|&x| x == c).expect("known") as u16 + 1;
        let hex = |s: &str| {
            s.chars()
                .map(|c| format!("{:04X}", code(c)))
                .collect::<std::string::String>()
        };
        let mut cmap = format!("/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n{} beginbfchar\n", chars.len());
        for &c in &chars {
            cmap.push_str(&format!("<{:04X}> <{:04X}>\n", code(c), c as u32));
        }
        cmap.push_str("endbfchar\nendcmap CMapName currentdict /CMap defineresource pop end end\n");
        let mut doc = Pdf::with_version("1.5");
        let to_unicode = doc.add_object(pdf_extract::Stream::new(
            pdf_extract::Dictionary::new(),
            cmap.into_bytes(),
        ));
        let info = doc.add_object(dictionary! { "Registry" => String(b"Adobe".to_vec(), StringFormat::Literal), "Ordering" => String(b"Identity".to_vec(), StringFormat::Literal), "Supplement" => 0 });
        let desc_font = doc.add_object(dictionary! { "Type" => "FontDescriptor", "FontName" => "Test", "Flags" => 4, "FontBBox" => vec![0.into(), 0.into(), 1000.into(), 1000.into()], "ItalicAngle" => 0, "Ascent" => 880, "Descent" => -120, "CapHeight" => 700, "StemV" => 80 });
        let cid = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "CIDFontType2", "BaseFont" => "Test", "CIDSystemInfo" => Reference(info), "FontDescriptor" => Reference(desc_font), "DW" => 1000 });
        let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "Test", "Encoding" => "Identity-V", "DescendantFonts" => vec![Reference(cid)], "ToUnicode" => Reference(to_unicode) });
        let latin = doc.add_object(
            dictionary! { "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica" },
        );
        let (r1, r2) = right.split_at(right.char_indices().nth(2).expect("long enough").0);
        let content = format!("BT /F2 16 Tf 60 790 Td (Report) Tj ET\nBT /F1 12 Tf 300 740 Td <{}> Tj 30 0 Td [<{}> -40 <{}>] TJ ET", hex(left), hex(r1), hex(r2));
        let contents = doc.add_object(pdf_extract::Stream::new(
            pdf_extract::Dictionary::new(),
            content.into_bytes(),
        ));
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => Reference(pages), "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()], "Contents" => Reference(contents), "Resources" => dictionary! { "Font" => dictionary! { "F1" => Reference(font), "F2" => Reference(latin) } } });
        doc.objects.insert(
            pages,
            Dictionary(
                dictionary! { "Type" => "Pages", "Kids" => vec![Reference(page)], "Count" => 1 },
            ),
        );
        let catalog =
            doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => Reference(pages) });
        doc.trailer.set("Root", Reference(catalog));
        let mut out = Vec::new();
        doc.save_to(&mut out).expect("save");
        out
    }

    #[test]
    fn identity_v_columns_read_right_to_left() {
        let pdf = identity_v_pdf("右の列から読みます", "左の列が後です");
        let d = crate::convert_as(&pdf, crate::Format::Pdf).expect("converts");
        let text: std::string::String = d.segments.iter().filter_map(|s| s.as_text()).collect();
        let flat = text.split_whitespace().collect::<Vec<_>>().join(" ");
        assert_eq!(flat, "Report 右の列から読みます 左の列が後です", "{text}");
    }
}
