use crate::config::PreprocessingConfig;
use crate::error::{EngineError, Result};
use crate::ir::{Modality, Provenance};
use crate::preprocess::{MultimodalChunk, PreprocessedInput};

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
