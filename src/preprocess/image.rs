use image::ImageFormat;
use std::io::Cursor;

use crate::config::PreprocessingConfig;
use crate::error::{EngineError, Result};
use crate::ir::{Modality, Provenance};
use crate::preprocess::{ImagePayload, MultimodalChunk, PreprocessedInput};

pub fn preprocess_image(
    data: &[u8],
    detected_mime: String,
    cfg: &PreprocessingConfig,
) -> Result<PreprocessedInput> {
    let img = image::load_from_memory(data)
        .map_err(|e| EngineError::InvalidMedia(format!("corrupted or undecodable image: {e}")))?;

    let max_dim = cfg.image_max_dimension.max(64);
    let resized = if img.width() > max_dim || img.height() > max_dim {
        img.thumbnail(max_dim, max_dim)
    } else {
        img
    };

    let width = resized.width();
    let height = resized.height();

    let mut out_bytes = Vec::new();
    resized
        .write_to(&mut Cursor::new(&mut out_bytes), ImageFormat::Png)
        .map_err(|e| EngineError::Internal(format!("failed to encode processed image: {e}")))?;

    let chunk = MultimodalChunk {
        chunk_id: 0,
        modality: Modality::Image,
        text: None,
        images: vec![ImagePayload {
            mime_type: "image/png".to_string(),
            bytes: out_bytes,
            width,
            height,
            frame_index: 0,
        }],
        audio: None,
        provenance: Provenance {
            modality: Modality::Image,
            chunk_id: Some(0),
            char_start: None,
            char_end: None,
            frame_index: Some(0),
            start_ms: None,
            end_ms: None,
            evidence: None,
            bbox: None,
            verified: None,
        },
    };

    Ok(PreprocessedInput {
        modality: Modality::Image,
        detected_mime,
        duration_ms: None,
        chunks: vec![chunk],
    })
}
