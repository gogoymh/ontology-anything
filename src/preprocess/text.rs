use std::borrow::Cow;

use tracing::info;

use crate::config::PreprocessingConfig;
use crate::error::{EngineError, Result};
use crate::ir::{Modality, Provenance};
use crate::preprocess::{MultimodalChunk, PreprocessedInput};

/// Legacy encodings tried, in order, when text is not UTF-8. Each must decode the whole
/// input without a single invalid sequence, which multi-byte CJK encodings rarely do by
/// accident. `windows-1252` (Western Excel exports) comes last since it accepts almost
/// any byte; the caller still rejects results full of control characters.
const LEGACY: [&encoding_rs::Encoding; 5] =
    [encoding_rs::EUC_KR, encoding_rs::SHIFT_JIS, encoding_rs::GBK, encoding_rs::BIG5, encoding_rs::WINDOWS_1252];

/// Text bytes as a string: a UTF-8 BOM is dropped, UTF-16 with a BOM, a declared UTF-16
/// charset or a NUL pattern of BOM-less UTF-16 is decoded, and
/// other non-UTF-8 input is decoded with the `charset` of `claimed` (if any) or the
/// first [`LEGACY`] encoding that reads it without an invalid sequence. `None` when nothing fits.
pub fn decode_text<'a>(data: &'a [u8], claimed: Option<&str>) -> Option<Cow<'a, str>> {
    if let Some((enc, bom)) = encoding_rs::Encoding::for_bom(data) {
        let body = &data[bom..];
        if enc == encoding_rs::UTF_8 {
            return std::str::from_utf8(body).ok().map(Cow::Borrowed);
        }
        let text = enc.decode_without_bom_handling_and_without_replacement(body)?;
        info!(encoding = enc.name(), bytes = data.len(), "text decoded from BOM encoding");
        return Some(Cow::Owned(text.into_owned()));
    }
    let label = claimed.and_then(|c| {
        c.split(';').skip(1).find_map(|p| {
            let (k, v) = p.split_once('=')?;
            k.trim().eq_ignore_ascii_case("charset").then(|| v.trim().trim_matches('"').to_string())
        })
    });
    let named = label.and_then(|l| encoding_rs::Encoding::for_label(l.as_bytes()));
    if data.contains(&0) {
        // NUL bytes only occur in text as UTF-16 without a BOM: decode it with the
        // declared charset, or with the byte order its NUL pattern points to.
        let enc = named.filter(|e| *e == encoding_rs::UTF_16LE || *e == encoding_rs::UTF_16BE).or_else(|| utf16_by_nuls(data))?;
        let text = enc.decode_without_bom_handling_and_without_replacement(data)?;
        info!(encoding = enc.name(), bytes = data.len(), declared = named.is_some(), "text decoded as BOM-less UTF-16");
        return Some(Cow::Owned(text.into_owned()));
    }
    if let Ok(s) = std::str::from_utf8(data) {
        return Some(Cow::Borrowed(s));
    }
    for enc in named.into_iter().chain(LEGACY) {
        if let Some(text) = enc.decode_without_bom_handling_and_without_replacement(data) {
            info!(encoding = enc.name(), bytes = data.len(), "text decoded from legacy encoding");
            return Some(Cow::Owned(text.into_owned()));
        }
    }
    None
}

/// UTF-16 byte order guessed from where NULs fall, then confirmed by decoding. ASCII
/// in UTF-16 puts a NUL in the high byte of each code unit, so one parity carries
/// most NULs. Hangul or CJK text has few NULs (only its commas, digits and line
/// breaks), so the count alone proves nothing: the decoded text must also read as text.
fn utf16_by_nuls(data: &[u8]) -> Option<&'static encoding_rs::Encoding> {
    if data.len() < 4 || !data.len().is_multiple_of(2) {
        return None;
    }
    let (mut even, mut odd) = (0usize, 0usize);
    for (i, b) in data.iter().enumerate() {
        if *b == 0 {
            if i % 2 == 0 { even += 1 } else { odd += 1 }
        }
    }
    // Hangul and CJK code units can carry a NUL in either byte (U+AC00 is `00 AC` in
    // LE), so the parity only needs a clear majority; decoding decides the rest.
    let enc = if odd > even * 3 {
        encoding_rs::UTF_16LE
    } else if even > odd * 3 {
        encoding_rs::UTF_16BE
    } else {
        return None;
    };
    let text = enc.decode_without_bom_handling_and_without_replacement(data)?;
    let total = text.chars().count().max(1);
    let plausible = text.chars().filter(|c| is_texty(*c)).count();
    if plausible * 100 < total * 97 {
        tracing::debug!(encoding = enc.name(), plausible, total, even, odd, "NUL pattern looked like UTF-16 but text did not");
        return None;
    }
    Some(enc)
}

/// A character common in real text: printable ASCII, whitespace, Latin, Greek,
/// Cyrillic, punctuation, Hangul, kana and CJK ideographs, fullwidth forms.
fn is_texty(c: char) -> bool {
    matches!(c as u32,
        0x09 | 0x0a | 0x0d | 0x20..=0x7e | 0xa0..=0x24f | 0x370..=0x52f | 0x2000..=0x206f
        | 0x20a0..=0x20cf | 0x2100..=0x27bf | 0x3000..=0x30ff | 0x3130..=0x318f | 0x3400..=0x4dbf
        | 0x4e00..=0x9fff | 0xac00..=0xd7a3 | 0xfe30..=0xfe4f | 0xff00..=0xffef | 0x1f300..=0x1faff)
}

/// True for an HTML MIME type (`text/html`, `application/xhtml+xml`).
pub fn is_html(mime: &str) -> bool {
    let base = mime.split(';').next().unwrap_or("").trim().to_ascii_lowercase();
    base == "text/html" || base == "application/xhtml+xml"
}

pub fn preprocess_text(
    data: &[u8],
    detected_mime: String,
    cfg: &PreprocessingConfig,
) -> Result<PreprocessedInput> {
    let text = std::str::from_utf8(data)
        .map_err(|e| EngineError::InvalidMedia(format!("invalid UTF-8 text: {e}")))?;

    if text.trim().is_empty() {
        return Err(EngineError::InvalidMedia(
            "text input is empty or whitespace only".to_string(),
        ));
    }

    let max_chars = cfg.text_chunk_chars.max(200);
    let overlap_ratio = cfg.text_overlap_ratio.clamp(0.0, 0.4);
    let overlap_chars = ((max_chars as f32) * overlap_ratio) as usize;

    let char_indices: Vec<(usize, char)> = text.char_indices().collect();
    let total_chars = char_indices.len();

    let mut chunks = Vec::new();
    let mut start_char = 0usize;
    let mut chunk_id = 0usize;

    while start_char < total_chars {
        let mut end_char = (start_char + max_chars).min(total_chars);

        // Prefer breaking at paragraph or sentence boundary if not at end of text
        if end_char < total_chars {
            let search_floor = start_char + (max_chars * 2 / 3);
            let mut best_break = None;
            for idx in (search_floor..end_char).rev() {
                let c = char_indices[idx].1;
                if c == '\n' || c == '.' || c == '!' || c == '?' || c == '。' {
                    best_break = Some(idx + 1);
                    break;
                }
            }
            if let Some(b) = best_break {
                end_char = b;
            }
        }

        let byte_start = char_indices[start_char].0;
        let byte_end = if end_char < total_chars {
            char_indices[end_char].0
        } else {
            text.len()
        };

        let slice = &text[byte_start..byte_end];
        chunks.push(MultimodalChunk {
            chunk_id,
            modality: Modality::Text,
            text: Some(slice.to_string()),
            images: Vec::new(),
            audio: None,
            provenance: Provenance {
                modality: Modality::Text,
                chunk_id: Some(chunk_id),
                char_start: Some(start_char),
                char_end: Some(end_char),
                frame_index: None,
                start_ms: None,
                end_ms: None,
                evidence: None,
                bbox: None,
                verified: None,
                doc: Default::default(),
            },
        });

        chunk_id += 1;
        if end_char >= total_chars {
            break;
        }
        let next_start = end_char.saturating_sub(overlap_chars);
        start_char = if next_start <= start_char {
            end_char
        } else {
            next_start
        };
    }

    Ok(PreprocessedInput {
        modality: Modality::Text,
        detected_mime,
        duration_ms: None,
        chunks,
    })
}
