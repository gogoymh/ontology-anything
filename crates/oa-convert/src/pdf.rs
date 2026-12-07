//! PDF: text per page from `pdf-extract`'s glyph positions laid out in reading order
//! (columns, tables; see `pdf_layout`), falling back to its plain text and then to
//! `lopdf`'s own reader. A page without text (a scan) yields its embedded images instead:
//! JPEG streams as they are, and 8-bit gray/RGB Flate images re-encoded as PNG.

use pdf_extract::{Document as Pdf, Object, ObjectId};
use std::panic::{catch_unwind, AssertUnwindSafe};
use tracing::{debug, info};

use crate::pdf_layout::Collector;
use crate::{Document, Format, Locator, Segment};

/// A page whose text has fewer visible characters than this is treated as scanned.
const MIN_PAGE_CHARS: usize = 3;
/// Images smaller than this on either side are icons or rules, not page scans.
const MIN_IMAGE_SIDE: i64 = 32;

fn page_text(pdf: &Pdf, page: u32) -> String {
    let laid_out = catch_unwind(AssertUnwindSafe(|| {
        let mut dev = Collector::default();
        pdf_extract::output_doc_page(pdf, &mut dev, page).map(|_| dev)
    }));
    match laid_out {
        Ok(Ok(dev)) if dev.has_text() => {
            let s = dev.text();
            if visible_chars(&s) >= MIN_PAGE_CHARS {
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

/// Normalizes extracted text: trims each line and squeezes runs of blank lines.
fn tidy(s: &str) -> String {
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
    let mut out = Vec::new();
    for img in images {
        if img.width < MIN_IMAGE_SIDE || img.height < MIN_IMAGE_SIDE {
            continue;
        }
        let filters = img.filters.clone().unwrap_or_default();
        if filters.iter().any(|f| f == "DCTDecode") {
            // A JPEG stream is a complete JPEG file; chained filters are rare and skipped.
            if filters.len() == 1 {
                out.push(("image/jpeg".to_string(), img.content.to_vec()));
            } else {
                debug!(filters = ?filters, "chained JPEG filters not supported; skipped");
            }
            continue;
        }
        if filters
            .iter()
            .any(|f| matches!(f.as_str(), "JPXDecode" | "JBIG2Decode" | "CCITTFaxDecode"))
        {
            debug!(filters = ?filters, "embedded image format not decodable in pure Rust; skipped");
            continue;
        }
        let channels = match img.color_space.as_deref() {
            Some("DeviceGray") | Some("CalGray") => 1,
            Some("DeviceRGB") | Some("CalRGB") => 3,
            _ => {
                debug!(color_space = ?img.color_space, "embedded image color space not supported; skipped");
                continue;
            }
        };
        if img.bits_per_component.unwrap_or(8) != 8 {
            continue;
        }
        let raw = match pdf.get_object(img.id).and_then(Object::as_stream) {
            Ok(s) if filters.is_empty() => s.content.clone(),
            Ok(s) => match s.decompressed_content() {
                Ok(r) => r,
                Err(_) => continue,
            },
            Err(_) => continue,
        };
        let (w, h) = (img.width as u32, img.height as u32);
        if raw.len() < (w as usize) * (h as usize) * channels {
            continue;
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
                continue;
            }
        }
        out.push(("image/png".to_string(), png_bytes));
    }
    out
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
    add_korean_cid_unicode(&mut pdf);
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
    let (mut text_pages, mut image_pages) = (0usize, 0usize);
    for (&n, &id) in &pages {
        let text = tidy(&page_text(&pdf, n));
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
    info!(pages = pages.len(), text_pages, image_pages, "pdf read");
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
        .map(|&n| tidy(&plain_page_text(&pdf, n)))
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

/// First CID of the KS X 1001 Hangul syllables (가) in the Adobe-Korea1 collection; the
/// 2,350 syllables follow in KS X 1001 order. CIDs 1-95 are ASCII 0x20-0x7E.
const KOREA1_HANGUL: u32 = 1086;
const KSX1001_HANGUL: u32 = 2350;

/// Type0 fonts on Adobe-Korea1 CIDs with Identity-H and no ToUnicode (macOS Quartz writes
/// these) decode to nothing in `pdf-extract`. Give them a ToUnicode CMap built from the
/// collection's ASCII and KS X 1001 Hangul ranges, decoded with `encoding_rs`'s EUC-KR.
fn add_korean_cid_unicode(pdf: &mut Pdf) {
    let ids: Vec<ObjectId> = pdf
        .objects
        .iter()
        .filter(|(_, o)| {
            o.as_dict().is_ok_and(|d| {
                d.get(b"Subtype")
                    .and_then(Object::as_name)
                    .is_ok_and(|n| n == b"Type0")
                    && d.get(b"ToUnicode").is_err()
                    && d.get(b"Encoding")
                        .and_then(Object::as_name)
                        .is_ok_and(|n| n == b"Identity-H" || n == b"Identity-V")
            })
        })
        .map(|(id, _)| *id)
        .collect();
    let mut cmap: Option<ObjectId> = None;
    for id in ids {
        let ordering = (|| {
            let font = pdf.get_dictionary(id).ok()?;
            let desc = match font.get(b"DescendantFonts").ok()? {
                Object::Array(a) => a.first()?.clone(),
                Object::Reference(r) => pdf.get_object(*r).ok()?.as_array().ok()?.first()?.clone(),
                _ => return None,
            };
            let desc = match desc {
                Object::Reference(r) => pdf.get_dictionary(r).ok()?,
                _ => return None,
            };
            let info = match desc.get(b"CIDSystemInfo").ok()? {
                Object::Reference(r) => pdf.get_dictionary(*r).ok()?,
                Object::Dictionary(d) => d,
                _ => return None,
            };
            match info.get(b"Ordering").ok()? {
                Object::String(s, _) => Some(s.clone()),
                _ => None,
            }
        })();
        if ordering.as_deref() != Some(b"Korea1") {
            continue;
        }
        let stream = *cmap.get_or_insert_with(|| {
            let body = korea1_to_unicode();
            pdf.add_object(pdf_extract::Stream::new(
                pdf_extract::Dictionary::new(),
                body.into_bytes(),
            ))
        });
        if let Ok(Object::Dictionary(font)) = pdf.get_object_mut(id) {
            font.set("ToUnicode", Object::Reference(stream));
            info!(font = ?id, "added Adobe-Korea1 ToUnicode to a CID font without one");
        }
    }
}

fn korea1_to_unicode() -> String {
    let mut entries: Vec<(u32, u32)> = Vec::with_capacity(95 + KSX1001_HANGUL as usize);
    for cid in 1..=95u32 {
        entries.push((cid, cid + 0x1F));
    }
    for i in 0..KSX1001_HANGUL {
        let bytes = [0xB0 + (i / 94) as u8, 0xA1 + (i % 94) as u8];
        let (s, _, bad) = encoding_rs::EUC_KR.decode(&bytes);
        if let (false, Some(c)) = (bad, s.chars().next()) {
            entries.push((KOREA1_HANGUL + i, c as u32));
        }
    }
    let mut out = String::from(
        "/CIDInit /ProcSet findresource begin 12 dict begin begincmap\n/CMapName /Adobe-Korea1-UCS2 def /CMapType 2 def\n1 begincodespacerange <0000> <FFFF> endcodespacerange\n",
    );
    for chunk in entries.chunks(100) {
        out.push_str(&format!("{} beginbfchar\n", chunk.len()));
        for (cid, u) in chunk {
            out.push_str(&format!("<{cid:04X}> <{u:04X}>\n"));
        }
        out.push_str("endbfchar\n");
    }
    out.push_str("endcmap CMapName currentdict /CMap defineresource pop end end\n");
    out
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
