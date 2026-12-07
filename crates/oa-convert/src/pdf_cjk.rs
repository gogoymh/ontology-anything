//! CJK CID fonts that `pdf-extract` cannot decode on its own, rewritten before reading:
//!
//! - Type0 fonts on a predefined CMap (`UniJIS-UCS2-H`, `UniKS-UCS2-H`, `90ms-RKSJ-H`,
//!   `GBK-EUC-H`, ...) make `pdf-extract` panic. Their codes are Unicode or a legacy
//!   charset, so the font gets an embedded CMap that keeps each code as its CID, a
//!   ToUnicode decoded from that charset, and widths moved from CIDs to codes.
//! - Identity-H fonts on an Adobe collection (Japan1, GB1, CNS1, Korea1) without a
//!   ToUnicode decode to nothing (macOS Quartz writes these for CFF fonts such as
//!   Hiragino). They get a ToUnicode from the collection's legacy CMap ranges
//!   (`cid_tables`), each code decoded by its legacy charset.

use std::collections::HashMap;

use encoding_rs::{Encoding, BIG5, EUC_JP, EUC_KR, GBK, SHIFT_JIS};
use pdf_extract::{Dictionary, Document as Pdf, Object, ObjectId, Stream};
use tracing::{debug, info};

use crate::cid_tables;

/// The Adobe character collections with a legacy CMap in `cid_tables`.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
enum Collection {
    Japan1,
    Gb1,
    Cns1,
    Korea1,
}

impl Collection {
    fn from_ordering(o: &[u8]) -> Option<Self> {
        match o {
            b"Japan1" => Some(Self::Japan1),
            b"GB1" => Some(Self::Gb1),
            b"CNS1" => Some(Self::Cns1),
            b"Korea1" => Some(Self::Korea1),
            _ => None,
        }
    }

    /// (first code, last code, first CID) of the collection's legacy CMap.
    fn ranges(self) -> &'static [(u16, u16, u16)] {
        match self {
            Self::Japan1 => cid_tables::JAPAN1,
            Self::Gb1 => cid_tables::GB1,
            Self::Cns1 => cid_tables::CNS1,
            Self::Korea1 => cid_tables::KOREA1,
        }
    }

    fn charset(self) -> &'static Encoding {
        match self {
            Self::Japan1 => SHIFT_JIS,
            Self::Gb1 => GBK,
            Self::Cns1 => BIG5,
            Self::Korea1 => EUC_KR,
        }
    }
}

/// How the codes of a predefined CMap encode text.
#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash)]
pub(crate) enum Charset {
    /// `Uni*-UCS2-*` and `Uni*-UTF16-*`: two-byte UTF-16 code units.
    Utf16,
    /// One- and two-byte legacy codes of a national charset.
    Legacy(&'static Encoding),
}

/// The charset behind a predefined CMap name, for the ones whose codes we can decode.
pub(crate) fn predefined(name: &str) -> Option<Charset> {
    let n = name
        .strip_suffix("-H")
        .or_else(|| name.strip_suffix("-V"))?;
    if n.starts_with("Uni") && (n.contains("UCS2") || n.contains("UTF16")) {
        return Some(Charset::Utf16);
    }
    let enc = if n.contains("RKSJ") {
        SHIFT_JIS
    } else if n == "EUC" {
        EUC_JP
    } else if matches!(n, "GB-EUC" | "GBpc-EUC" | "GBK-EUC" | "GBKp-EUC") {
        GBK
    } else if n.starts_with("KSC") && !n.contains("Johab") {
        EUC_KR
    } else if n.ends_with("-B5") || n == "B5pc" {
        BIG5
    } else {
        return None;
    };
    Some(Charset::Legacy(enc))
}

impl Charset {
    /// A name safe inside a CMap (PostScript name characters only).
    fn name(self) -> String {
        match self {
            Charset::Utf16 => "UTF16".into(),
            Charset::Legacy(e) => e
                .name()
                .chars()
                .filter(char::is_ascii_alphanumeric)
                .collect(),
        }
    }

    /// Code space as (byte length, first code, last code).
    pub(crate) fn codespace(self) -> &'static [(u8, u16, u16)] {
        match self {
            Charset::Utf16 => &[(2, 0x0000, 0xFFFF)],
            Charset::Legacy(e) if e == SHIFT_JIS => &[
                (1, 0x00, 0x80),
                (1, 0xA0, 0xDF),
                (1, 0xFD, 0xFF),
                (2, 0x8140, 0x9FFC),
                (2, 0xE040, 0xFCFC),
            ],
            Charset::Legacy(e) if e == EUC_JP => {
                &[(1, 0x00, 0x80), (2, 0x8EA0, 0x8EDF), (2, 0xA1A1, 0xFEFE)]
            }
            Charset::Legacy(_) => &[(1, 0x00, 0x80), (2, 0x8140, 0xFEFE)],
        }
    }

    /// Every code of the charset with the character it stands for.
    fn chars(self) -> Vec<(u16, char)> {
        let mut out = Vec::new();
        match self {
            Charset::Utf16 => {
                for u in (0x20..=0xFFFF_u32).filter(|u| !(0xD800..=0xDFFF).contains(u)) {
                    out.extend(char::from_u32(u).map(|c| (u as u16, c)));
                }
            }
            Charset::Legacy(enc) => {
                for &(len, lo, hi) in self.codespace() {
                    for code in lo..=hi {
                        if len == 2 && (code & 0xFF) < 0x40 {
                            continue;
                        }
                        out.extend(decode(enc, code).map(|c| (code, c)));
                    }
                }
            }
        }
        out
    }
}

/// One character from a one-byte (under 0x100) or two-byte legacy code.
fn decode(enc: &'static Encoding, code: u16) -> Option<char> {
    let be = code.to_be_bytes();
    let bytes = if code < 0x100 { &be[1..] } else { &be[..] };
    let s = enc.decode_without_bom_handling_and_without_replacement(bytes)?;
    let mut it = s.chars();
    match (it.next(), it.next()) {
        (Some(c), None) if !c.is_control() => Some(c),
        _ => None,
    }
}

/// CID → character for an Adobe collection: its proportional ASCII (CIDs 1-95), then
/// every code of its legacy CMap decoded by the legacy charset. The first mapping wins.
fn collection_chars(c: Collection) -> Vec<(u16, char)> {
    let mut map: HashMap<u16, char> = (1..=95u16)
        .map(|cid| (cid, char::from(0x1F + cid as u8)))
        .collect();
    for &(lo, hi, cid) in c.ranges() {
        for code in lo..=hi {
            if let Some(ch) = decode(c.charset(), code) {
                map.entry(cid + (code - lo)).or_insert(ch);
            }
        }
    }
    let mut out: Vec<(u16, char)> = map.into_iter().collect();
    out.sort_unstable();
    out
}

const CMAP_HEAD: &str = "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n";
const CMAP_TAIL: &str = "endcmap CMapName currentdict /CMap defineresource pop end end\n";

fn hex(code: u16, one_byte: bool) -> String {
    if one_byte {
        format!("<{code:02X}>")
    } else {
        format!("<{code:04X}>")
    }
}

/// A ToUnicode CMap: runs of consecutive codes and characters become `bfrange` entries.
fn to_unicode_cmap(name: &str, chars: &[(u16, char)], one_byte: impl Fn(u16) -> bool) -> String {
    let mut runs: Vec<(u16, u16, u32)> = Vec::new();
    for &(code, ch) in chars {
        let u = ch as u32;
        if u > 0xFFFF {
            continue;
        }
        match runs.last_mut() {
            // A bfrange may only vary the last byte of its codes.
            Some(r)
                if code == r.1 + 1
                    && u == r.2 + u32::from(r.1 - r.0) + 1
                    && code >> 8 == r.0 >> 8
                    && one_byte(code) == one_byte(r.0) =>
            {
                r.1 = code
            }
            _ => runs.push((code, code, u)),
        }
    }
    let mut out = format!("{CMAP_HEAD}/CMapName /{name} def /CMapType 2 def\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n");
    for chunk in runs.chunks(100) {
        out.push_str(&format!("{} beginbfrange\n", chunk.len()));
        for &(lo, hi, u) in chunk {
            let b = one_byte(lo);
            out.push_str(&format!("{} {} <{u:04X}>\n", hex(lo, b), hex(hi, b)));
        }
        out.push_str("endbfrange\n");
    }
    out.push_str(CMAP_TAIL);
    out
}

/// An encoding CMap with the charset's code space that keeps every code as its CID.
///
/// `adobe-cmap-parser` 0.4 takes a code space entry's byte length as half its hex
/// string's byte count, so a one-byte range is written with two bytes (`<0080>`) and a
/// two-byte range with four (`<0000FFFF>`); the values stay the same.
fn encoding_cmap(charset: Charset) -> String {
    let space = charset.codespace();
    let mut out = format!(
        "{CMAP_HEAD}/CMapName /OA-{} def /CMapType 1 def\n{} begincodespacerange\n",
        charset.name(),
        space.len()
    );
    for &(len, lo, hi) in space {
        if len == 1 {
            out.push_str(&format!("<{lo:04X}> <{hi:04X}>\n"));
        } else {
            out.push_str(&format!("<{lo:08X}> <{hi:08X}>\n"));
        }
    }
    out.push_str("endcodespacerange\n1 begincidrange\n<0000> <FFFF> 0\nendcidrange\n");
    out.push_str(CMAP_TAIL);
    out
}

fn num(o: &Object) -> Option<f64> {
    match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(f64::from(*r)),
        _ => None,
    }
}

/// CID → width from a CIDFont's `W` array (both the list and the range form).
fn widths(pdf: &Pdf, desc: &Dictionary) -> HashMap<u32, f64> {
    let w = match desc.get(b"W") {
        Ok(Object::Array(a)) => a.clone(),
        Ok(Object::Reference(r)) => pdf
            .get_object(*r)
            .and_then(Object::as_array)
            .cloned()
            .unwrap_or_default(),
        _ => return HashMap::new(),
    };
    let mut out = HashMap::new();
    let mut i = 0;
    while i + 1 < w.len() {
        match (&w[i], &w[i + 1], w.get(i + 2)) {
            (first, Object::Array(list), _) => {
                let Some(first) = num(first) else { break };
                for (k, v) in list.iter().enumerate() {
                    out.extend(num(v).map(|v| (first as u32 + k as u32, v)));
                }
                i += 2;
            }
            (a, b, Some(c)) => {
                let (Some(first), Some(last), Some(width)) = (num(a), num(b), num(c)) else {
                    break;
                };
                for cid in first as u32..=(last as u32).min(first as u32 + 65535) {
                    out.insert(cid, width);
                }
                i += 3;
            }
            _ => break,
        }
    }
    out
}

/// The first descendant CIDFont of a Type0 font: its object id, or `None` when inline.
fn descendant(pdf: &Pdf, font: &Dictionary) -> Option<(Option<ObjectId>, Dictionary)> {
    let first = match font.get(b"DescendantFonts").ok()? {
        Object::Array(a) => a.first()?.clone(),
        Object::Reference(r) => pdf.get_object(*r).ok()?.as_array().ok()?.first()?.clone(),
        _ => return None,
    };
    match first {
        Object::Reference(r) => Some((Some(r), pdf.get_dictionary(r).ok()?.clone())),
        Object::Dictionary(d) => Some((None, d)),
        _ => None,
    }
}

fn ordering(pdf: &Pdf, desc: &Dictionary) -> Option<Collection> {
    let info = match desc.get(b"CIDSystemInfo").ok()? {
        Object::Reference(r) => pdf.get_dictionary(*r).ok()?,
        Object::Dictionary(d) => d,
        _ => return None,
    };
    match info.get(b"Ordering").ok()? {
        Object::String(s, _) => Collection::from_ordering(s),
        _ => None,
    }
}

/// What a Type0 font needs before `pdf-extract` can read it.
enum Fix {
    /// Identity-H on an Adobe collection, without ToUnicode.
    Collection(Collection),
    /// A predefined CMap: new encoding, ToUnicode (unless it has one) and widths.
    Predefined(Charset, String),
}

/// Rewrites the CJK Type0 fonts of a document so `pdf-extract` decodes them.
pub(crate) fn fix_cjk_fonts(pdf: &mut Pdf) {
    let mut work: Vec<(ObjectId, Fix)> = Vec::new();
    for (id, o) in &pdf.objects {
        let Ok(font) = o.as_dict() else { continue };
        if !font
            .get(b"Subtype")
            .and_then(Object::as_name)
            .is_ok_and(|n| n == b"Type0")
        {
            continue;
        }
        let Ok(enc) = font.get(b"Encoding").and_then(Object::as_name) else {
            continue;
        };
        let enc = String::from_utf8_lossy(enc).into_owned();
        if enc == "Identity-H" || enc == "Identity-V" {
            if font.get(b"ToUnicode").is_ok() {
                continue;
            }
            if let Some(c) = descendant(pdf, font).and_then(|(_, d)| ordering(pdf, &d)) {
                work.push((*id, Fix::Collection(c)));
            }
        } else if let Some(cs) = predefined(&enc) {
            work.push((*id, Fix::Predefined(cs, enc)));
        } else {
            debug!(font = ?id, encoding = %enc, "predefined CMap we cannot decode");
        }
    }
    // One ToUnicode and one encoding stream per collection or charset, shared by fonts.
    let mut unicode: HashMap<String, ObjectId> = HashMap::new();
    let mut encodings: HashMap<Charset, ObjectId> = HashMap::new();
    let stream = |pdf: &mut Pdf, body: String| {
        pdf.add_object(Stream::new(Dictionary::new(), body.into_bytes()))
    };
    for (id, fix) in work {
        match fix {
            Fix::Collection(c) => {
                let key = format!("{c:?}");
                let cmap = match unicode.get(&key) {
                    Some(s) => *s,
                    None => {
                        let s = stream(
                            pdf,
                            to_unicode_cmap(
                                &format!("Adobe-{key}-UCS2"),
                                &collection_chars(c),
                                |_| false,
                            ),
                        );
                        *unicode.entry(key).or_insert(s)
                    }
                };
                if let Ok(Object::Dictionary(font)) = pdf.get_object_mut(id) {
                    font.set("ToUnicode", Object::Reference(cmap));
                }
                info!(font = ?id, collection = ?c, "added ToUnicode to a CID font without one");
            }
            Fix::Predefined(cs, name) => {
                let Ok(font) = pdf.get_dictionary(id) else {
                    continue;
                };
                let has_unicode = font.get(b"ToUnicode").is_ok();
                let Some((desc_id, desc)) = descendant(pdf, font) else {
                    continue;
                };
                let collection = ordering(pdf, &desc);
                let old = widths(pdf, &desc);
                // Codes are now CIDs: move the widths of the one-byte (Latin) glyphs over.
                let mut by_code: Vec<(u16, f64)> = Vec::new();
                match (cs, collection) {
                    (Charset::Utf16, _) => by_code.extend(
                        (1..=95u16)
                            .filter_map(|cid| old.get(&u32::from(cid)).map(|w| (cid + 0x1F, *w))),
                    ),
                    (Charset::Legacy(_), Some(c)) => {
                        for &(lo, hi, cid) in c.ranges().iter().filter(|r| r.1 < 0x100) {
                            by_code.extend((lo..=hi).filter_map(|code| {
                                old.get(&u32::from(cid + code - lo)).map(|w| (code, *w))
                            }));
                        }
                    }
                    _ => {}
                }
                let w = Object::Array(
                    by_code
                        .iter()
                        .flat_map(|&(code, w)| {
                            [
                                Object::Integer(code.into()),
                                Object::Array(vec![Object::Real(w as f32)]),
                            ]
                        })
                        .collect(),
                );
                match desc_id {
                    Some(d) => {
                        if let Ok(Object::Dictionary(desc)) = pdf.get_object_mut(d) {
                            desc.set("W", w);
                        }
                    }
                    None => {
                        if let Ok(Object::Dictionary(font)) = pdf.get_object_mut(id) {
                            if let Ok(Object::Array(a)) = font.get_mut(b"DescendantFonts") {
                                if let Some(Object::Dictionary(desc)) = a.first_mut() {
                                    desc.set("W", w);
                                }
                            }
                        }
                    }
                }
                let enc_stream = match encodings.get(&cs) {
                    Some(s) => *s,
                    None => {
                        let s = stream(pdf, encoding_cmap(cs));
                        *encodings.entry(cs).or_insert(s)
                    }
                };
                let key = cs.name();
                let to_unicode = if has_unicode {
                    None
                } else {
                    Some(match unicode.get(&key) {
                        Some(s) => *s,
                        None => {
                            let s = stream(
                                pdf,
                                to_unicode_cmap(&format!("OA-{key}-UCS2"), &cs.chars(), |c| {
                                    cs != Charset::Utf16 && c < 0x100
                                }),
                            );
                            *unicode.entry(key).or_insert(s)
                        }
                    })
                };
                if let Ok(Object::Dictionary(font)) = pdf.get_object_mut(id) {
                    font.set("Encoding", Object::Reference(enc_stream));
                    if let Some(u) = to_unicode {
                        font.set("ToUnicode", Object::Reference(u));
                    }
                }
                info!(font = ?id, encoding = %name, widths = by_code.len(), "rewrote a CID font on a predefined CMap");
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    fn lookup(c: Collection, cid: u16) -> Option<char> {
        collection_chars(c)
            .into_iter()
            .find(|(k, _)| *k == cid)
            .map(|(_, ch)| ch)
    }

    #[test]
    fn collections_decode_known_cids() {
        // Spot checks against Adobe's Uni*-UTF16-H CMaps.
        assert_eq!(lookup(Collection::Korea1, 1086), Some('가'));
        assert_eq!(lookup(Collection::Korea1, 34), Some('A'));
        assert_eq!(lookup(Collection::Japan1, 843), Some('あ'));
        assert_eq!(lookup(Collection::Japan1, 1200), Some('一'));
        assert_eq!(lookup(Collection::Gb1, 940), Some('啊'));
        assert_eq!(lookup(Collection::Cns1, 595), Some('一'));
    }

    #[test]
    fn predefined_names() {
        assert_eq!(predefined("UniKS-UCS2-H"), Some(Charset::Utf16));
        assert_eq!(predefined("UniJIS-UCS2-HW-V"), Some(Charset::Utf16));
        assert_eq!(predefined("UniGB-UTF16-H"), Some(Charset::Utf16));
        assert_eq!(predefined("90ms-RKSJ-H"), Some(Charset::Legacy(SHIFT_JIS)));
        assert_eq!(predefined("GBK-EUC-H"), Some(Charset::Legacy(GBK)));
        assert_eq!(predefined("KSCms-UHC-H"), Some(Charset::Legacy(EUC_KR)));
        assert_eq!(predefined("ETen-B5-H"), Some(Charset::Legacy(BIG5)));
        assert_eq!(predefined("KSC-Johab-H"), None);
        assert_eq!(predefined("Identity-H"), None);
    }

    /// A one-page PDF with a non-embedded Type0 font on a predefined CMap, showing `codes`.
    fn pdf_with(encoding: &str, ordering: &str, codes: &[u8]) -> Vec<u8> {
        use pdf_extract::{dictionary, Object::*};
        let mut doc = Pdf::with_version("1.5");
        let info = doc.add_object(dictionary! { "Registry" => String(b"Adobe".to_vec(), pdf_extract::StringFormat::Literal), "Ordering" => String(ordering.as_bytes().to_vec(), pdf_extract::StringFormat::Literal), "Supplement" => 2 });
        let desc_font = doc.add_object(dictionary! { "Type" => "FontDescriptor", "FontName" => "Test", "Flags" => 4, "FontBBox" => vec![0.into(), 0.into(), 1000.into(), 1000.into()], "ItalicAngle" => 0, "Ascent" => 880, "Descent" => -120, "CapHeight" => 700, "StemV" => 80 });
        let cid = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "CIDFontType0", "BaseFont" => "Test", "CIDSystemInfo" => Reference(info), "FontDescriptor" => Reference(desc_font), "DW" => 1000 });
        let font = doc.add_object(dictionary! { "Type" => "Font", "Subtype" => "Type0", "BaseFont" => "Test", "Encoding" => Name(encoding.as_bytes().to_vec()), "DescendantFonts" => vec![Reference(cid)] });
        let mut content = b"BT /F1 12 Tf 60 700 Td <".to_vec();
        content.extend(
            codes
                .iter()
                .map(|b| format!("{b:02X}"))
                .collect::<std::string::String>()
                .bytes(),
        );
        content.extend(b"> Tj ET");
        let contents = doc.add_object(pdf_extract::Stream::new(
            pdf_extract::Dictionary::new(),
            content,
        ));
        let pages = doc.new_object_id();
        let page = doc.add_object(dictionary! { "Type" => "Page", "Parent" => Reference(pages), "MediaBox" => vec![0.into(), 0.into(), 595.into(), 842.into()], "Contents" => Reference(contents), "Resources" => dictionary! { "Font" => dictionary! { "F1" => Reference(font) } } });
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

    fn text_of(pdf: &[u8]) -> std::string::String {
        let d = crate::convert_as(pdf, crate::Format::Pdf).expect("converts");
        d.segments.iter().filter_map(|s| s.as_text()).collect()
    }

    #[test]
    fn legacy_predefined_cmaps_decode() {
        let (sjis, _, _) = SHIFT_JIS.encode("東京の売上 total");
        assert_eq!(
            text_of(&pdf_with("90ms-RKSJ-H", "Japan1", &sjis)),
            "東京の売上 total"
        );
        let (uhc, _, _) = EUC_KR.encode("서울 판매 실적");
        assert_eq!(
            text_of(&pdf_with("KSCms-UHC-H", "Korea1", &uhc)),
            "서울 판매 실적"
        );
        let (gbk, _, _) = GBK.encode("北京销售");
        assert_eq!(text_of(&pdf_with("GBK-EUC-H", "GB1", &gbk)), "北京销售");
        let (big5, _, _) = BIG5.encode("台北銷售");
        assert_eq!(text_of(&pdf_with("ETen-B5-H", "CNS1", &big5)), "台北銷售");
    }

    #[test]
    fn unicode_predefined_cmap_decodes() {
        let utf16: Vec<u8> = "분기 보고서"
            .encode_utf16()
            .flat_map(u16::to_be_bytes)
            .collect();
        assert_eq!(
            text_of(&pdf_with("UniKS-UCS2-H", "Korea1", &utf16)),
            "분기 보고서"
        );
    }

    #[test]
    fn to_unicode_compresses_runs() {
        let cmap = to_unicode_cmap(
            "t",
            &[(0x20, ' '), (0x21, '!'), (0x8140, '\u{3000}')],
            |c| c < 0x100,
        );
        assert!(cmap.contains("<20> <21> <0020>"), "{cmap}");
        assert!(cmap.contains("<8140> <8140> <3000>"), "{cmap}");
    }
}
