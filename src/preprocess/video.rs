use crate::config::PreprocessingConfig;
use crate::error::{EngineError, Result};
use crate::ir::{Modality, Provenance};
use crate::preprocess::{ffmpeg, AudioPayload, ImagePayload, MultimodalChunk, PreprocessedInput};

pub fn preprocess_video(
    data: &[u8],
    detected_mime: String,
    cfg: &PreprocessingConfig,
) -> Result<PreprocessedInput> {
    let tmp =
        tempfile::tempdir().map_err(|e| EngineError::Internal(format!("tempdir error: {e}")))?;
    let in_path = tmp.path().join("input_video");
    let frames_dir = tmp.path().join("frames");
    std::fs::create_dir_all(&frames_dir)
        .map_err(|e| EngineError::Internal(format!("create frames dir failed: {e}")))?;
    std::fs::write(&in_path, data)
        .map_err(|e| EngineError::Internal(format!("write temp video failed: {e}")))?;

    let interval = cfg.video_keyframe_interval_secs.max(1);
    let max_dim = cfg.image_max_dimension.max(64);
    let vf = format!(
        "fps=1/{interval},scale='min({max_dim},iw)':'min({max_dim},ih)':force_original_aspect_ratio=decrease"
    );
    let frame_pattern = frames_dir.join("frame_%04d.png");

    let extract_frames = ffmpeg::run(&[
        "-y",
        "-v",
        "error",
        "-i",
        in_path.to_str().unwrap_or_default(),
        "-vf",
        &vf,
        frame_pattern.to_str().unwrap_or_default(),
    ])
    .map_err(|e| EngineError::Internal(format!("failed to invoke ffmpeg: {e}")))?;

    if !extract_frames.status.success() {
        let stderr = String::from_utf8_lossy(&extract_frames.stderr);
        return Err(EngineError::InvalidMedia(format!(
            "corrupted or undecodable video file: {}",
            stderr.trim()
        )));
    }

    let mut frame_paths: Vec<_> = std::fs::read_dir(&frames_dir)
        .map_err(|e| EngineError::Internal(format!("read frames dir failed: {e}")))?
        .filter_map(|e| e.ok().map(|entry| entry.path()))
        .filter(|p| p.extension().and_then(|s| s.to_str()) == Some("png"))
        .collect();
    frame_paths.sort();

    // If video is shorter than interval, fallback to extracting the first frame.
    if frame_paths.is_empty() {
        let single_frame = frames_dir.join("frame_0001.png");
        let fallback = ffmpeg::run(&[
            "-y",
            "-v",
            "error",
            "-i",
            in_path.to_str().unwrap_or_default(),
            "-vframes",
            "1",
            single_frame.to_str().unwrap_or_default(),
        ])
        .map_err(|e| EngineError::Internal(format!("failed to invoke ffmpeg: {e}")))?;
        if fallback.status.success() && single_frame.exists() {
            frame_paths.push(single_frame);
        }
    }

    if frame_paths.is_empty() {
        return Err(EngineError::InvalidMedia(
            "video contains no decodable frames".to_string(),
        ));
    }

    // Attempt to extract audio track as compact 32kbps mono MP3 (~8x smaller in RAM and over
    // the wire than uncompressed 16kHz PCM WAV; optional: silent videos may have no audio stream).
    let audio_path = tmp.path().join("audio.mp3");
    let audio_out = ffmpeg::run(&[
        "-y",
        "-v",
        "error",
        "-i",
        in_path.to_str().unwrap_or_default(),
        "-vn",
        "-ac",
        "1",
        "-ar",
        "16000",
        "-c:a",
        "libmp3lame",
        "-b:a",
        "64k",
        audio_path.to_str().unwrap_or_default(),
    ]);

    // Both the frame run and a successful audio run decode the whole input; the
    // first-frame fallback decodes one frame and only costs its start-up.
    let decoding_runs = 1 + matches!(&audio_out, Ok(out) if out.status.success()) as u64;
    let mut extracted_audio: Option<bytes::Bytes> = match audio_out {
        Ok(out) if out.status.success() && audio_path.exists() => std::fs::read(&audio_path)
            .ok()
            .filter(|b| b.len() > 64)
            .map(bytes::Bytes::from),
        _ => None,
    };

    let mut chunks = Vec::new();
    for (idx, path) in frame_paths.iter().enumerate() {
        let bytes = std::fs::read(path)
            .map_err(|e| EngineError::Internal(format!("read extracted frame failed: {e}")))?;
        // Header only: the frame is passed on as is, so its pixels are never decoded.
        let (width, height) = image::ImageReader::new(std::io::Cursor::new(&bytes))
            .with_guessed_format()
            .map_err(|e| EngineError::InvalidMedia(format!("decoded frame invalid: {e}")))?
            .into_dimensions()
            .map_err(|e| EngineError::InvalidMedia(format!("decoded frame invalid: {e}")))?;

        let start_ms = (idx as u64) * interval * 1000;
        let end_ms = ((idx as u64) + 1) * interval * 1000;

        let chunk_audio = if idx == 0 {
            extracted_audio.take().map(|b| AudioPayload {
                mime_type: "audio/mpeg".to_string(),
                bytes: b,
                duration_ms: (frame_paths.len() as u64) * interval * 1000,
            })
        } else {
            None
        };

        chunks.push(MultimodalChunk {
            chunk_id: idx,
            modality: Modality::Video,
            text: None,
            images: vec![ImagePayload {
                mime_type: "image/png".to_string(),
                bytes: bytes.into(),
                width,
                height,
                frame_index: idx,
            }],
            audio: chunk_audio,
            provenance: Provenance {
                modality: Modality::Video,
                chunk_id: Some(idx),
                char_start: None,
                char_end: None,
                frame_index: Some(idx),
                start_ms: Some(start_ms),
                end_ms: Some(end_ms),
                evidence: None,
                bbox: None,
                verified: None,
                doc: Default::default(),
            },
        });
    }

    let total_duration_ms = (frame_paths.len() as u64) * interval * 1000;
    ffmpeg::charge_media(decoding_runs * total_duration_ms);
    Ok(PreprocessedInput {
        modality: Modality::Video,
        detected_mime,
        duration_ms: Some(total_duration_ms),
        chunks,
    })
}
