//! PDF: text per page from `pdf-extract`'s glyph positions laid out in reading order
//! (columns, tables; see `pdf_layout`), falling back to its plain text and then to
//! `lopdf`'s own reader. A page without text (a scan) yields its embedded images instead:
//! JPEG streams as they are, and 8-bit gray/RGB Flate images re-encoded as PNG.
//!
//! A page with text also yields the pictures drawn on it (charts, diagrams, photos) as
//! image segments, so the vision model reads what the text does not say. Icons, bullets,
//! rules and pictures repeated on several pages (logos, watermarks) are left out. Each
//! picture names its page, its 1-based index on the page and, when the page's drawing
//! commands place it, its box in PDF points.

use pdf_extract::{Document as Pdf, Object, ObjectId};
use std::collections::{HashMap, HashSet};
use std::panic::{catch_unwind, AssertUnwindSafe};
use tracing::{debug, info};

use crate::pdf_layout::Collector;
use crate::{Document, Format, Locator, Segment};

/// A page whose text has fewer visible characters than this is treated as scanned.
const MIN_PAGE_CHARS: usize = 3;
/// Images smaller than this on either side are icons or rules, not page scans.
const MIN_IMAGE_SIDE: i64 = 32;
/// Pictures on a text page smaller than this on either side are icons, bullets or rules.
const MIN_FIGURE_SIDE: i64 = 64;
/// A picture this many times wider than tall (or taller than wide) is a rule or a banner.
const MAX_FIGURE_ASPECT: i64 = 8;
/// At most this many pictures of one text page go to the vision model.
const MAX_FIGURES_PER_PAGE: usize = 6;

/// Text of one page. `table` holds the columns of the last table on the previous page
/// and is set to this page's (so a table running over the page break stays a table).
fn page_text(pdf: &Pdf, page: u32, table: &mut Option<crate::pdf_layout::TableSlots>) -> String {
    let carry = table.take();
    let laid_out = catch_unwind(AssertUnwindSafe(|| {
        let mut dev = Collector::default();
        dev.carry = carry;
        pdf_extract::output_doc_page(pdf, &mut dev, page).map(|_| dev)
    }));
    match laid_out {
        Ok(Ok(dev)) if dev.has_text() => {
            let (s, last) = dev.text_and_table();
            if visible_chars(&s) >= MIN_PAGE_CHARS {
                *table = last;
                return s;
            }
        }
        Ok(Err(e)) => debug!(page, error = %e, "pdf layout failed on page; trying plain text"),
        Err(_) => debug!(page, "pdf layout panicked on page; trying plain text"),
        _ => {}
    }
    plain_page_text(pdf, page)
}

/// `pdf-extract`'s own plain-text output, in content-stream order, then `lopdf`'s reader.
fn plain_page_text(pdf: &Pdf, page: u32) -> String {
    let primary = catch_unwind(AssertUnwindSafe(|| {
        let mut s = String::new();
        {
            let mut out = pdf_extract::PlainTextOutput::new(&mut s);
            pdf_extract::output_doc_page(pdf, &mut out, page).map(|_| ())?;
        }
        Ok::<_, pdf_extract::OutputError>(s)
    }));
    match primary {
        Ok(Ok(s)) if visible_chars(&s) >= MIN_PAGE_CHARS => return s,
        Ok(Err(e)) => debug!(page, error = %e, "pdf-extract failed on page; trying lopdf"),
        Err(_) => debug!(page, "pdf-extract panicked on page; trying lopdf"),
        _ => {}
    }
    catch_unwind(AssertUnwindSafe(|| {
        pdf.extract_text(&[page]).unwrap_or_default()
    }))
    .unwrap_or_default()
}

fn visible_chars(s: &str) -> usize {
    s.chars().filter(|c| !c.is_whitespace()).count()
}

/// CJK Radicals Supplement → the unified ideograph that looks the same, from Unicode's
/// `EquivalentUnifiedIdeograph.txt` (NFKC folds only two of them).
const RADICALS_SUPPLEMENT: &[(char, char)] = &[
    ('\u{2E81}', '\u{5382}'),
    ('\u{2E82}', '\u{4E5B}'),
    ('\u{2E83}', '\u{4E5A}'),
    ('\u{2E84}', '\u{4E59}'),
    ('\u{2E85}', '\u{4EBB}'),
    ('\u{2E86}', '\u{5182}'),
    ('\u{2E87}', '\u{20628}'),
    ('\u{2E88}', '\u{5200}'),
    ('\u{2E89}', '\u{5202}'),
    ('\u{2E8A}', '\u{535C}'),
    ('\u{2E8B}', '\u{353E}'),
    ('\u{2E8C}', '\u{5C0F}'),
    ('\u{2E8D}', '\u{5C0F}'),
    ('\u{2E8E}', '\u{5140}'),
    ('\u{2E8F}', '\u{5C23}'),
    ('\u{2E90}', '\u{5C22}'),
    ('\u{2E91}', '\u{21BC2}'),
    ('\u{2E92}', '\u{5DF3}'),
    ('\u{2E93}', '\u{5E7A}'),
    ('\u{2E94}', '\u{5F51}'),
    ('\u{2E95}', '\u{2B739}'),
    ('\u{2E96}', '\u{5FC4}'),
    ('\u{2E97}', '\u{5FC3}'),
    ('\u{2E98}', '\u{624C}'),
    ('\u{2E99}', '\u{6535}'),
    ('\u{2E9B}', '\u{65E1}'),
    ('\u{2E9C}', '\u{65E5}'),
    ('\u{2E9D}', '\u{6708}'),
    ('\u{2E9E}', '\u{6B7A}'),
    ('\u{2E9F}', '\u{6BCD}'),
    ('\u{2EA0}', '\u{6C11}'),
    ('\u{2EA1}', '\u{6C35}'),
    ('\u{2EA2}', '\u{6C3A}'),
    ('\u{2EA3}', '\u{706C}'),
    ('\u{2EA4}', '\u{722B}'),
    ('\u{2EA5}', '\u{722B}'),
    ('\u{2EA6}', '\u{4E2C}'),
    ('\u{2EA7}', '\u{725B}'),
    ('\u{2EA8}', '\u{72AD}'),
    ('\u{2EA9}', '\u{738B}'),
    ('\u{2EAA}', '\u{24D14}'),
    ('\u{2EAB}', '\u{76EE}'),
    ('\u{2EAC}', '\u{793A}'),
    ('\u{2EAD}', '\u{793B}'),
    ('\u{2EAE}', '\u{25AD7}'),
    ('\u{2EAF}', '\u{7CF9}'),
    ('\u{2EB0}', '\u{7E9F}'),
    ('\u{2EB1}', '\u{7F53}'),
    ('\u{2EB2}', '\u{7F52}'),
    ('\u{2EB3}', '\u{34C1}'),
    ('\u{2EB4}', '\u{5197}'),
    ('\u{2EB5}', '\u{2626B}'),
    ('\u{2EB6}', '\u{7F8A}'),
    ('\u{2EB7}', '\u{2634C}'),
    ('\u{2EB8}', '\u{2634B}'),
    ('\u{2EB9}', '\u{8002}'),
    ('\u{2EBA}', '\u{8080}'),
    ('\u{2EBB}', '\u{807F}'),
    ('\u{2EBC}', '\u{8089}'),
    ('\u{2EBD}', '\u{26951}'),
    ('\u{2EBE}', '\u{8279}'),
    ('\u{2EBF}', '\u{8279}'),
    ('\u{2EC0}', '\u{8279}'),
    ('\u{2EC1}', '\u{864E}'),
    ('\u{2EC2}', '\u{8864}'),
    ('\u{2EC3}', '\u{8980}'),
    ('\u{2EC4}', '\u{897F}'),
    ('\u{2EC5}', '\u{89C1}'),
    ('\u{2EC6}', '\u{89D2}'),
    ('\u{2EC7}', '\u{278B2}'),
    ('\u{2EC8}', '\u{8BA0}'),
    ('\u{2EC9}', '\u{8D1D}'),
    ('\u{2ECA}', '\u{27FB7}'),
    ('\u{2ECB}', '\u{8F66}'),
    ('\u{2ECC}', '\u{8FB6}'),
    ('\u{2ECD}', '\u{8FB6}'),
    ('\u{2ECE}', '\u{8FB6}'),
    ('\u{2ECF}', '\u{9091}'),
    ('\u{2ED0}', '\u{9485}'),
    ('\u{2ED1}', '\u{9577}'),
    ('\u{2ED2}', '\u{9578}'),
    ('\u{2ED3}', '\u{957F}'),
    ('\u{2ED4}', '\u{95E8}'),
    ('\u{2ED5}', '\u{28E0F}'),
    ('\u{2ED6}', '\u{961D}'),
    ('\u{2ED7}', '\u{96E8}'),
    ('\u{2ED8}', '\u{9752}'),
    ('\u{2ED9}', '\u{97E6}'),
    ('\u{2EDA}', '\u{9875}'),
    ('\u{2EDB}', '\u{98CE}'),
    ('\u{2EDC}', '\u{98DE}'),
    ('\u{2EDD}', '\u{98DF}'),
    ('\u{2EDE}', '\u{2967F}'),
    ('\u{2EDF}', '\u{98E0}'),
    ('\u{2EE0}', '\u{9963}'),
    ('\u{2EE1}', '\u{29810}'),
    ('\u{2EE2}', '\u{9A6C}'),
    ('\u{2EE3}', '\u{9AA8}'),
    ('\u{2EE4}', '\u{9B3C}'),
    ('\u{2EE5}', '\u{9C7C}'),
    ('\u{2EE6}', '\u{9E1F}'),
    ('\u{2EE7}', '\u{5364}'),
    ('\u{2EE8}', '\u{9EA6}'),
    ('\u{2EE9}', '\u{9EC4}'),
    ('\u{2EEA}', '\u{9EFE}'),
    ('\u{2EEB}', '\u{6589}'),
    ('\u{2EEC}', '\u{9F50}'),
    ('\u{2EED}', '\u{6B6F}'),
    ('\u{2EEE}', '\u{9F7F}'),
    ('\u{2EEF}', '\u{7ADC}'),
    ('\u{2EF0}', '\u{9F99}'),
    ('\u{2EF1}', '\u{9F9C}'),
    ('\u{2EF2}', '\u{4E80}'),
    ('\u{2EF3}', '\u{9F9F}'),
];

/// Folds radicals and compatibility ideographs into unified ideographs, so `比` finds the
/// `⽐` (U+2F50) some ToUnicode maps write: Kangxi radicals and CJK compatibility
/// ideographs by NFKC, the radicals supplement by its table. Other text stays as it is
/// (full NFKC would also rewrite full-width forms, circled numbers and units).
fn fold_cjk(s: &str) -> std::borrow::Cow<'_, str> {
    use unicode_normalization::UnicodeNormalization;
    let foldable = |c: char| matches!(c, '\u{2E80}'..='\u{2EFF}' | '\u{2F00}'..='\u{2FDF}' | '\u{F900}'..='\u{FAFF}' | '\u{2F800}'..='\u{2FA1F}');
    if !s.chars().any(foldable) {
        return s.into();
    }
    let mut out = String::with_capacity(s.len());
    let mut folded = 0usize;
    for c in s.chars() {
        if !foldable(c) {
            out.push(c);
            continue;
        }
        let before = out.len();
        match RADICALS_SUPPLEMENT.binary_search_by_key(&c, |&(r, _)| r) {
            Ok(i) => out.push(RADICALS_SUPPLEMENT[i].1),
            Err(_) => out.extend(std::iter::once(c).nfkc()),
        }
        folded += usize::from(out[before..].chars().ne([c]));
    }
    debug!(folded, "folded CJK radicals and compatibility ideographs");
    out.into()
}

/// Normalizes extracted text: trims each line, squeezes runs of blank lines and folds
/// CJK radicals and compatibility ideographs.
fn tidy(s: &str) -> String {
    tidy_lines(&fold_cjk(s))
}

fn tidy_lines(s: &str) -> String {
    let mut out = String::with_capacity(s.len());
    let mut blank = 0;
    for line in s.lines() {
        let l = line.trim_end();
        if l.trim().is_empty() {
            blank += 1;
            continue;
        }
        if !out.is_empty() {
            out.push_str(if blank > 0 { "\n\n" } else { "\n" });
        }
        blank = 0;
        out.push_str(l.trim_start());
    }
    out
}

fn page_images(pdf: &Pdf, page_id: ObjectId) -> Vec<(String, Vec<u8>)> {
    let Ok(images) = pdf.get_page_images(page_id) else {
        return Vec::new();
    };
    images
        .into_iter()
        .filter(|img| img.width >= MIN_IMAGE_SIDE && img.height >= MIN_IMAGE_SIDE)
        .filter_map(|img| decode_image(pdf, &img))
        .collect()
}

/// True for a picture on a text page that is worth reading: big enough, not a thin rule.
fn is_figure(width: i64, height: i64) -> bool {
    let (w, h) = (width.max(1), height.max(1));
    w >= MIN_FIGURE_SIDE
        && h >= MIN_FIGURE_SIDE
        && w <= h * MAX_FIGURE_ASPECT
        && h <= w * MAX_FIGURE_ASPECT
}

/// A cheap fingerprint of an image stream, to find the same picture on several pages.
fn fingerprint(content: &[u8]) -> u64 {
    use std::hash::{Hash, Hasher};
    let mut h = std::collections::hash_map::DefaultHasher::new();
    content.hash(&mut h);
    h.finish()
}

/// Pictures drawn on more than one page: logos, letterheads, watermarks.
fn repeated_pictures(pdf: &Pdf, pages: &std::collections::BTreeMap<u32, ObjectId>) -> HashSet<u64> {
    let mut pages_of: HashMap<u64, usize> = HashMap::new();
    for &id in pages.values() {
        let Ok(images) = pdf.get_page_images(id) else {
            continue;
        };
        let on_page: HashSet<u64> = images
            .iter()
            .filter(|i| is_figure(i.width, i.height))
            .map(|i| fingerprint(i.content))
            .collect();
        for f in on_page {
            *pages_of.entry(f).or_default() += 1;
        }
    }
    pages_of
        .into_iter()
        .filter(|(_, n)| *n > 1)
        .map(|(f, _)| f)
        .collect()
}

/// Where each image XObject of a page is drawn: the unit square under the current
/// transformation matrix at its `Do`, as `[x, y, w, h]` in PDF points.
fn placements(pdf: &Pdf, page_id: ObjectId) -> HashMap<ObjectId, [u32; 4]> {
    let mut out = HashMap::new();
    let Ok(page) = pdf.get_dictionary(page_id) else {
        return out;
    };
    let names: HashMap<Vec<u8>, ObjectId> = pdf
        .get_dict_in_dict(page, b"Resources")
        .and_then(|r| pdf.get_dict_in_dict(r, b"XObject"))
        .map(|x| {
            x.iter()
                .filter_map(|(k, v)| v.as_reference().ok().map(|id| (k.clone(), id)))
                .collect()
        })
        .unwrap_or_default();
    if names.is_empty() {
        return out;
    }
    let Ok(content) = catch_unwind(AssertUnwindSafe(|| {
        pdf.get_and_decode_page_content(page_id)
    }))
    .unwrap_or_else(|_| Err(pdf_extract::Error::Syntax("content parser panicked".into()))) else {
        return out;
    };
    let num = |o: &Object| match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    };
    // [a b c d e f]: x' = a*x + c*y + e, y' = b*x + d*y + f.
    let mut ctm = [1.0, 0.0, 0.0, 1.0, 0.0, 0.0f64];
    let mut stack: Vec<[f64; 6]> = Vec::new();
    for op in &content.operations {
        match op.operator.as_str() {
            "q" => stack.push(ctm),
            "Q" => ctm = stack.pop().unwrap_or(ctm),
            "cm" if op.operands.len() == 6 => {
                let m: Vec<f64> = op.operands.iter().filter_map(num).collect();
                if m.len() == 6 {
                    let c = ctm;
                    ctm = [
                        m[0] * c[0] + m[1] * c[2],
                        m[0] * c[1] + m[1] * c[3],
                        m[2] * c[0] + m[3] * c[2],
                        m[2] * c[1] + m[3] * c[3],
                        m[4] * c[0] + m[5] * c[2] + c[4],
                        m[4] * c[1] + m[5] * c[3] + c[5],
                    ];
                }
            }
            "Do" => {
                let Some(id) = op
                    .operands
                    .first()
                    .and_then(|o| o.as_name().ok())
                    .and_then(|n| names.get(n))
                else {
                    continue;
                };
                let pts = [(0.0, 0.0), (1.0, 0.0), (0.0, 1.0), (1.0, 1.0)].map(|(x, y)| {
                    (
                        ctm[0] * x + ctm[2] * y + ctm[4],
                        ctm[1] * x + ctm[3] * y + ctm[5],
                    )
                });
                let (x0, x1) = pts
                    .iter()
                    .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.0), b.max(p.0)));
                let (y0, y1) = pts
                    .iter()
                    .fold((f64::MAX, f64::MIN), |(a, b), p| (a.min(p.1), b.max(p.1)));
                let r = |v: f64| v.max(0.0).round() as u32;
                out.entry(*id)
                    .or_insert([r(x0), r(y0), r(x1 - x0), r(y1 - y0)]);
            }
            _ => {}
        }
    }
    out
}

/// The charts, diagrams and photos of a text page, in drawing-resource order, with their
/// boxes. `repeated` holds the fingerprints of pictures found on several pages.
fn page_figures(
    pdf: &Pdf,
    page_id: ObjectId,
    repeated: &HashSet<u64>,
) -> Vec<(String, Vec<u8>, Option<[u32; 4]>)> {
    let Ok(images) = pdf.get_page_images(page_id) else {
        return Vec::new();
    };
    let candidates: Vec<_> = images
        .into_iter()
        .filter(|i| is_figure(i.width, i.height) && !repeated.contains(&fingerprint(i.content)))
        .collect();
    if candidates.is_empty() {
        return Vec::new();
    }
    let boxes = placements(pdf, page_id);
    let mut out = Vec::new();
    for img in candidates {
        // A picture the page never draws is a leftover resource, not a figure.
        if !boxes.is_empty() && !boxes.contains_key(&img.id) {
            debug!(image = ?img.id, "picture listed but never drawn; skipped");
            continue;
        }
        if out.len() == MAX_FIGURES_PER_PAGE {
            debug!(
                cap = MAX_FIGURES_PER_PAGE,
                "more pictures on the page than the cap; rest skipped"
            );
            break;
        }
        if let Some((mime, bytes)) = decode_image(pdf, &img) {
            out.push((mime, bytes, boxes.get(&img.id).copied()));
        }
    }
    out
}

/// One embedded image as a file the vision path reads: JPEG as is, 8-bit gray/RGB
/// Flate re-encoded as PNG. Other encodings are skipped.
fn decode_image(pdf: &Pdf, img: &pdf_extract::xobject::PdfImage) -> Option<(String, Vec<u8>)> {
    let filters = img.filters.clone().unwrap_or_default();
    if filters.iter().any(|f| f == "DCTDecode") {
        // A JPEG stream is a complete JPEG file; chained filters are rare and skipped.
        if filters.len() == 1 {
            return Some(("image/jpeg".to_string(), img.content.to_vec()));
        }
        debug!(filters = ?filters, "chained JPEG filters not supported; skipped");
        return None;
    }
    if filters
        .iter()
        .any(|f| matches!(f.as_str(), "JPXDecode" | "JBIG2Decode" | "CCITTFaxDecode"))
    {
        debug!(filters = ?filters, "embedded image format not decodable in pure Rust; skipped");
        return None;
    }
    let channels = match img.color_space.as_deref() {
        Some("DeviceGray") | Some("CalGray") => 1,
        Some("DeviceRGB") | Some("CalRGB") => 3,
        _ => {
            debug!(color_space = ?img.color_space, "embedded image color space not supported; skipped");
            return None;
        }
    };
    if img.bits_per_component.unwrap_or(8) != 8 {
        return None;
    }
    let raw = match pdf.get_object(img.id).and_then(Object::as_stream) {
        Ok(s) if filters.is_empty() => s.content.clone(),
        Ok(s) => match s.decompressed_content() {
            Ok(r) => r,
            Err(_) => return None,
        },
        Err(_) => return None,
    };
    let (w, h) = (img.width as u32, img.height as u32);
    if raw.len() < (w as usize) * (h as usize) * channels {
        return None;
    }
    let mut png_bytes = Vec::new();
    {
        let mut enc = png::Encoder::new(&mut png_bytes, w, h);
        enc.set_color(if channels == 1 {
            png::ColorType::Grayscale
        } else {
            png::ColorType::Rgb
        });
        enc.set_depth(png::BitDepth::Eight);
        let ok = enc.write_header().and_then(|mut wr| {
            wr.write_image_data(&raw[..(w as usize) * (h as usize) * channels])
                .and_then(|_| wr.finish())
        });
        if ok.is_err() {
            return None;
        }
    }
    Some(("image/png".to_string(), png_bytes))
}

pub(crate) fn convert(data: &[u8]) -> crate::Result<Document> {
    let mut pdf = catch_unwind(AssertUnwindSafe(|| Pdf::load_mem(data)))
        .map_err(|_| crate::malformed("pdf", "parser panicked"))?
        .map_err(|e| crate::malformed("pdf", e))?;
    if pdf.is_encrypted() {
        if let Err(e) = pdf.decrypt("") {
            return Err(crate::malformed(
                "pdf",
                format!("encrypted with a password: {e}"),
            ));
        }
    }
    expand_cid_width_ranges(&mut pdf);
    let vertical = crate::pdf_vertical::vertical_fonts(&pdf);
    crate::pdf_cjk::fix_cjk_fonts(&mut pdf);
    crate::pdf_vertical::rewrite_vertical_pages(&mut pdf, &vertical);
    let mut doc = Document::new(Format::Pdf);
    doc.title = pdf
        .trailer
        .get(b"Info")
        .and_then(|o| o.as_reference())
        .and_then(|id| pdf.get_dictionary(id))
        .and_then(|d| d.get(b"Title"))
        .ok()
        .and_then(|t| match t {
            Object::String(b, _) => Some(pdf_string(b)),
            _ => None,
        })
        .filter(|t| !t.trim().is_empty());

    let pages = pdf.get_pages();
    let repeated = repeated_pictures(&pdf, &pages);
    let (mut text_pages, mut image_pages, mut figures) = (0usize, 0usize, 0usize);
    let mut table = None;
    for (&n, &id) in &pages {
        let text = tidy(&page_text(&pdf, n, &mut table));
        if visible_chars(&text) >= MIN_PAGE_CHARS {
            text_pages += 1;
            doc.segments.push(Segment::text(
                crate::Role::Body,
                Locator {
                    page: Some(n),
                    ..Locator::default()
                },
                text,
            ));
            for (k, (mime, bytes, bbox)) in
                page_figures(&pdf, id, &repeated).into_iter().enumerate()
            {
                figures += 1;
                doc.segments.push(Segment::image(
                    Locator {
                        page: Some(n),
                        image: Some(k as u32 + 1),
                        image_bbox: bbox,
                        ..Locator::default()
                    },
                    mime,
                    bytes,
                ));
            }
            continue;
        }
        let images = page_images(&pdf, id);
        if images.is_empty() {
            doc.warn(format!(
                "page {n} skipped: no text and no image that could be decoded"
            ));
            continue;
        }
        image_pages += 1;
        for (mime, bytes) in images {
            doc.segments.push(Segment::image(
                Locator {
                    page: Some(n),
                    ..Locator::default()
                },
                mime,
                bytes,
            ));
        }
    }
    info!(
        pages = pages.len(),
        text_pages,
        image_pages,
        figures,
        repeated = repeated.len(),
        "pdf read"
    );
    Ok(doc)
}

/// Before this crate laid pages out itself, text came from `pdf-extract` in stream
/// order. Kept for the gold-set benchmark, which compares both.
#[doc(hidden)]
pub fn baseline_pages(data: &[u8]) -> crate::Result<Vec<String>> {
    let pdf = catch_unwind(AssertUnwindSafe(|| Pdf::load_mem(data)))
        .map_err(|_| crate::malformed("pdf", "parser panicked"))?
        .map_err(|e| crate::malformed("pdf", e))?;
    Ok(pdf
        .get_pages()
        .keys()
        .map(|&n| tidy_lines(&plain_page_text(&pdf, n)))
        .collect())
}

/// `pdf-extract` 0.12 reads the `cfirst clast w` form of a CID font's `W` array as an
/// empty range, so those glyphs fall back to the default width and word gaps come out
/// wrong (Chrome and Quartz both write that form). Rewrite each range as `cfirst [w ...]`.
fn expand_cid_width_ranges(pdf: &mut Pdf) {
    let ids: Vec<ObjectId> = pdf
        .objects
        .iter()
        .filter(|(_, o)| {
            o.as_dict().is_ok_and(|d| {
                d.get(b"Subtype")
                    .and_then(Object::as_name)
                    .is_ok_and(|n| n == b"CIDFontType0" || n == b"CIDFontType2")
            })
        })
        .map(|(id, _)| *id)
        .collect();
    let num = |o: &Object| match o {
        Object::Integer(i) => Some(*i as f64),
        Object::Real(r) => Some(*r as f64),
        _ => None,
    };
    for id in ids {
        let Ok(dict) = pdf.get_dictionary(id) else {
            continue;
        };
        let (target, w) = match dict.get(b"W") {
            Ok(Object::Array(a)) => (None, a.clone()),
            Ok(Object::Reference(r)) => match pdf.get_object(*r).and_then(Object::as_array) {
                Ok(a) => (Some(*r), a.clone()),
                Err(_) => continue,
            },
            _ => continue,
        };
        let mut out = Vec::with_capacity(w.len());
        let (mut i, mut changed) = (0, false);
        while i < w.len() {
            match (w.get(i), w.get(i + 1), w.get(i + 2)) {
                (Some(first), Some(Object::Array(list)), _) => {
                    out.push(first.clone());
                    out.push(Object::Array(list.clone()));
                    i += 2;
                }
                (Some(a), Some(b), Some(c)) => {
                    let (Some(first), Some(last), Some(width)) = (num(a), num(b), num(c)) else {
                        break;
                    };
                    let n = (last - first) as i64 + 1;
                    if !(1..=65536).contains(&n) {
                        break;
                    }
                    out.push(Object::Integer(first as i64));
                    out.push(Object::Array(
                        (0..n).map(|_| Object::Real(width as f32)).collect(),
                    ));
                    changed = true;
                    i += 3;
                }
                _ => break,
            }
        }
        if !changed || i < w.len() {
            continue;
        }
        let expanded = Object::Array(out);
        match target {
            Some(r) => {
                if let Ok(o) = pdf.get_object_mut(r) {
                    *o = expanded;
                }
            }
            None => {
                if let Ok(Object::Dictionary(d)) = pdf.get_object_mut(id) {
                    d.set("W", expanded);
                }
            }
        }
        debug!(font = ?id, "expanded W ranges of a CID font");
    }
}

/// PDF text strings are UTF-16BE with a BOM, or PDFDocEncoding (close to Latin-1).
fn pdf_string(b: &[u8]) -> String {
    if b.starts_with(&[0xFE, 0xFF]) {
        let units: Vec<u16> = b[2..]
            .as_chunks::<2>()
            .0
            .iter()
            .map(|c| u16::from_be_bytes(*c))
            .collect();
        String::from_utf16_lossy(&units)
    } else {
        b.iter().map(|&c| c as char).collect()
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use pdf_extract::content::{Content, Operation};
    use pdf_extract::{dictionary, Stream};

    /// An 8-bit RGB Flate image `w` x `h` filled with `rgb`.
    fn rgb_image(doc: &mut Pdf, w: i64, h: i64, rgb: [u8; 3]) -> ObjectId {
        use std::io::Write;
        let raw: Vec<u8> = (0..w * h).flat_map(|_| rgb).collect();
        let mut z = flate2::write::ZlibEncoder::new(Vec::new(), flate2::Compression::fast());
        z.write_all(&raw).unwrap();
        let dict = dictionary! {
            "Type" => "XObject", "Subtype" => "Image", "Width" => w, "Height" => h,
            "ColorSpace" => "DeviceRGB", "BitsPerComponent" => 8, "Filter" => "FlateDecode",
        };
        doc.add_object(Stream::new(dict, z.finish().unwrap()))
    }

    /// A page with `text` and the named images drawn at `[x, y, w, h]`.
    fn page(
        doc: &mut Pdf,
        parent: ObjectId,
        font: ObjectId,
        text: &str,
        images: &[(&str, ObjectId, [i64; 4])],
    ) -> ObjectId {
        let mut ops = vec![
            Operation::new("BT", vec![]),
            Operation::new("Tf", vec!["F1".into(), 12.into()]),
            Operation::new("Td", vec![72.into(), 720.into()]),
            Operation::new("Tj", vec![Object::string_literal(text)]),
            Operation::new("ET", vec![]),
        ];
        let mut xobjects = pdf_extract::Dictionary::new();
        for (name, id, [x, y, w, h]) in images {
            ops.push(Operation::new("q", vec![]));
            ops.push(Operation::new(
                "cm",
                vec![
                    (*w).into(),
                    0.into(),
                    0.into(),
                    (*h).into(),
                    (*x).into(),
                    (*y).into(),
                ],
            ));
            ops.push(Operation::new(
                "Do",
                vec![Object::Name(name.as_bytes().to_vec())],
            ));
            ops.push(Operation::new("Q", vec![]));
            xobjects.set(name.as_bytes().to_vec(), Object::Reference(*id));
        }
        let content = Content { operations: ops }.encode().unwrap();
        let cid = doc.add_object(Stream::new(dictionary! {}, content));
        doc.add_object(dictionary! {
            "Type" => "Page", "Parent" => parent, "Contents" => cid,
            "MediaBox" => vec![0.into(), 0.into(), 612.into(), 792.into()],
            "Resources" => dictionary! {
                "Font" => dictionary! { "F1" => font },
                "XObject" => xobjects,
            },
        })
    }

    /// Two text pages: page 1 draws a chart, an icon and the logo; page 2 the logo only.
    fn report_pdf() -> Vec<u8> {
        let mut doc = Pdf::with_version("1.5");
        let pages_id = doc.new_object_id();
        let font = doc.add_object(dictionary! {
            "Type" => "Font", "Subtype" => "Type1", "BaseFont" => "Helvetica",
        });
        let chart = rgb_image(&mut doc, 240, 160, [30, 90, 200]);
        let icon = rgb_image(&mut doc, 16, 16, [0, 0, 0]);
        let rule = rgb_image(&mut doc, 600, 4, [0, 0, 0]);
        let logo = rgb_image(&mut doc, 120, 80, [200, 0, 0]);
        let p1 = page(
            &mut doc,
            pages_id,
            font,
            "Revenue by region grew in 2025.",
            &[
                ("Im1", chart, [72, 300, 360, 240]),
                ("Im2", icon, [40, 700, 12, 12]),
                ("Im3", rule, [72, 280, 468, 2]),
                ("Im4", logo, [500, 740, 60, 40]),
            ],
        );
        let p2 = page(
            &mut doc,
            pages_id,
            font,
            "Appendix with no figures.",
            &[("Im4", logo, [500, 740, 60, 40])],
        );
        doc.objects.insert(
            pages_id,
            Object::Dictionary(dictionary! {
                "Type" => "Pages", "Kids" => vec![p1.into(), p2.into()], "Count" => 2,
            }),
        );
        let catalog = doc.add_object(dictionary! { "Type" => "Catalog", "Pages" => pages_id });
        doc.trailer.set("Root", catalog);
        let mut out = Vec::new();
        doc.save_to(&mut out).unwrap();
        out
    }

    #[test]
    fn figure_on_a_text_page_becomes_an_image_segment_with_its_box() {
        let doc = convert(&report_pdf()).unwrap();
        let texts: Vec<_> = doc
            .segments
            .iter()
            .filter(|s| matches!(s.content, crate::Content::Text { .. }))
            .collect();
        assert_eq!(texts.len(), 2, "both pages keep their text");
        let images: Vec<_> = doc
            .segments
            .iter()
            .filter(|s| matches!(s.content, crate::Content::Image { .. }))
            .collect();
        assert_eq!(
            images.len(),
            1,
            "only the chart: no icon, rule or repeated logo"
        );
        let l = &images[0].locator;
        assert_eq!(l.page, Some(1));
        assert_eq!(l.image, Some(1));
        assert_eq!(l.image_bbox, Some([72, 300, 360, 240]));
        assert_eq!(l.describe(), "page 1, image 1");
        let crate::Content::Image { mime, data } = &images[0].content else {
            unreachable!()
        };
        assert_eq!(mime, "image/png");
        assert!(data.starts_with(b"\x89PNG"));
    }

    #[test]
    fn figure_filter_drops_icons_rules_and_banners() {
        assert!(is_figure(240, 160));
        assert!(!is_figure(16, 16), "icon");
        assert!(!is_figure(600, 4), "rule");
        assert!(!is_figure(1200, 100), "banner");
        assert!(!is_figure(63, 400), "narrow strip");
    }

    #[test]
    fn radicals_and_compatibility_ideographs_fold() {
        assert!(
            RADICALS_SUPPLEMENT.windows(2).all(|w| w[0].0 < w[1].0),
            "table must stay sorted"
        );
        // Kangxi radical, radicals supplement, compatibility ideographs (BMP and plane 2).
        assert_eq!(
            fold_cjk("\u{2F50}较 \u{2ED3}期\u{2EC5} \u{F900}\u{2F800}"),
            "比较 长期见 豈丽"
        );
        // Everything else stays: full-width forms, circled numbers, units, kana.
        assert_eq!(fold_cjk("Ａ① ㎏ ｶﾅ 比"), "Ａ① ㎏ ｶﾅ 比");
    }
}
