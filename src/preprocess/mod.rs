pub mod audio;
pub mod image;
pub mod text;
pub mod video;

use crate::config::PreprocessingConfig;
use crate::error::{EngineError, Result};
use crate::ir::{Modality, Provenance};

#[derive(Debug, Clone)]
pub struct ImagePayload {
    pub mime_type: String,
    /// Shared buffer: requests and work items clone the payload without copying it.
    pub bytes: bytes::Bytes,
    pub width: u32,
    pub height: u32,
    pub frame_index: usize,
}

#[derive(Debug, Clone)]
pub struct AudioPayload {
    pub mime_type: String,
    /// Shared buffer: requests and work items clone the payload without copying it.
    pub bytes: bytes::Bytes,
    pub duration_ms: u64,
}

#[derive(Debug, Clone)]
pub struct MultimodalChunk {
    pub chunk_id: usize,
    pub modality: Modality,
    pub text: Option<String>,
    pub images: Vec<ImagePayload>,
    pub audio: Option<AudioPayload>,
    pub provenance: Provenance,
}

#[derive(Debug, Clone)]
pub struct PreprocessedInput {
    pub modality: Modality,
    pub detected_mime: String,
    pub duration_ms: Option<u64>,
    pub chunks: Vec<MultimodalChunk>,
}

/// Detects the true modality and MIME type from magic bytes, rejecting spoofed or corrupted media.
pub fn detect_modality(
    data: &[u8],
    claimed_content_type: Option<&str>,
) -> Result<(Modality, String)> {
    if data.is_empty() {
        return Err(EngineError::InvalidMedia("empty input payload".to_string()));
    }

    let detected = detect_magic_bytes(data);
    let claimed_modality = claimed_content_type.and_then(modality_from_mime);

    match (detected, claimed_modality) {
        (Some((mod_det, mime)), Some(mod_claimed)) if mod_det != mod_claimed => {
            Err(EngineError::InvalidMedia(format!(
                "MIME spoofing or mismatch: claimed '{}' ({}) but magic bytes indicate '{}' ({})",
                claimed_content_type.unwrap_or_default(),
                mod_claimed.as_str(),
                mime,
                mod_det.as_str()
            )))
        }
        (Some((mod_det, mime)), _) => Ok((mod_det, mime)),
        (None, Some(Modality::Image | Modality::Audio | Modality::Video)) => {
            Err(EngineError::InvalidMedia(format!(
                "corrupted or unsupported media header for claimed type '{}'",
                claimed_content_type.unwrap_or_default()
            )))
        }
        (None, _) => {
            // Validate UTF-8 text without NUL bytes or excessive binary control chars.
            if data.contains(&0) {
                return Err(EngineError::InvalidMedia(
                    "unsupported binary format (unknown magic bytes)".to_string(),
                ));
            }
            let s = std::str::from_utf8(data).map_err(|_| {
                EngineError::InvalidMedia(
                    "input is neither a supported media format nor valid UTF-8 text".to_string(),
                )
            })?;
            let control_count = s
                .chars()
                .filter(|c| c.is_control() && !matches!(c, '\n' | '\r' | '\t'))
                .count();
            if control_count > 0 && control_count * 20 > s.chars().count().max(1) {
                return Err(EngineError::InvalidMedia(
                    "input contains too many binary control characters for text".to_string(),
                ));
            }
            let mime = claimed_content_type
                .filter(|ct| {
                    let ct = ct.to_ascii_lowercase();
                    ct.starts_with("text/") || ct.contains("json") || ct.contains("csv") || ct.contains("yaml")
                })
                .unwrap_or("text/plain")
                .to_string();
            Ok((Modality::Text, mime))
        }
    }
}

fn modality_from_mime(mime: &str) -> Option<Modality> {
    let base = mime.split(';').next().unwrap_or("").trim().to_lowercase();
    if base.starts_with("image/") {
        Some(Modality::Image)
    } else if base.starts_with("audio/") {
        Some(Modality::Audio)
    } else if base.starts_with("video/") {
        Some(Modality::Video)
    } else if base.starts_with("text/")
        || base == "application/json"
        || base == "application/yaml"
        || base == "application/x-yaml"
    {
        Some(Modality::Text)
    } else {
        None
    }
}

fn detect_magic_bytes(data: &[u8]) -> Option<(Modality, String)> {
    // PNG: 89 50 4E 47 0D 0A 1A 0A
    if data.len() >= 8 && data.starts_with(&[0x89, b'P', b'N', b'G', 0x0D, 0x0A, 0x1A, 0x0A]) {
        return Some((Modality::Image, "image/png".to_string()));
    }
    // JPEG: FF D8 FF
    if data.len() >= 3 && data.starts_with(&[0xFF, 0xD8, 0xFF]) {
        return Some((Modality::Image, "image/jpeg".to_string()));
    }
    // RIFF container: WebP (image) or WAV (audio)
    if data.len() >= 12 && &data[0..4] == b"RIFF" {
        if &data[8..12] == b"WEBP" {
            return Some((Modality::Image, "image/webp".to_string()));
        }
        if &data[8..12] == b"WAVE" {
            return Some((Modality::Audio, "audio/wav".to_string()));
        }
    }
    // FLAC: fLaC
    if data.len() >= 4 && &data[0..4] == b"fLaC" {
        return Some((Modality::Audio, "audio/flac".to_string()));
    }
    // MP3: ID3 tag or MPEG frame sync
    if data.len() >= 3 && &data[0..3] == b"ID3" {
        return Some((Modality::Audio, "audio/mpeg".to_string()));
    }
    if data.len() >= 2 && data[0] == 0xFF && matches!(data[1], 0xFB | 0xF3 | 0xF2 | 0xFA) {
        return Some((Modality::Audio, "audio/mpeg".to_string()));
    }
    // ISO Base Media File Format (MP4 / MOV / M4A): ....ftyp<brand>
    if data.len() >= 12 && &data[4..8] == b"ftyp" {
        let brand = &data[8..12];
        if brand == b"M4A " || brand == b"M4B " || brand == b"mp4a" {
            return Some((Modality::Audio, "audio/mp4".to_string()));
        }
        if brand == b"qt  " {
            return Some((Modality::Video, "video/quicktime".to_string()));
        }
        return Some((Modality::Video, "video/mp4".to_string()));
    }
    // WebM / Matroska: 1A 45 DF A3
    if data.len() >= 4 && data.starts_with(&[0x1A, 0x45, 0xDF, 0xA3]) {
        return Some((Modality::Video, "video/webm".to_string()));
    }

    None
}

pub fn preprocess_input(
    data: &[u8],
    claimed_content_type: Option<&str>,
    cfg: &PreprocessingConfig,
) -> Result<PreprocessedInput> {
    let (modality, detected_mime) = detect_modality(data, claimed_content_type)?;

    match modality {
        Modality::Text => text::preprocess_text(data, detected_mime, cfg),
        Modality::Image => image::preprocess_image(data, detected_mime, cfg),
        Modality::Audio => audio::preprocess_audio(data, detected_mime, cfg),
        Modality::Video => video::preprocess_video(data, detected_mime, cfg),
    }
}
