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
    let input = in_path.to_str().unwrap_or_default();
    let frame_args = ["-y", "-v", "error", "-i", input, "-vf", &vf];

    // One run writes both outputs: the keyframes and the audio track as compact 64 kbps
    // mono MP3 (~8x smaller in RAM and over the wire than 16kHz PCM WAV). Each output picks
    // its own stream exactly as a separate run would, so the bytes match two runs while
    // ffmpeg starts once and decodes the input once.
    let audio_path = tmp.path().join("audio.mp3");
    let frames_out = frame_pattern.to_str().unwrap_or_default();
    let mut args = frame_args.to_vec();
    args.push(frames_out);
    args.extend_from_slice(&[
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
    let combined = ffmpeg::run(&args)
        .map_err(|e| EngineError::Internal(format!("failed to invoke ffmpeg: {e}")))?;
    let has_audio = combined.status.success();
    if !has_audio {
        // A video without an audio stream fails while opening the audio output, before
        // anything is decoded, so the frame-only run below is the only one that decodes.
        tracing::debug!(
            stderr = %String::from_utf8_lossy(&combined.stderr).trim(),
            "ffmpeg combined run failed, retrying frames only"
        );
        let _ = std::fs::remove_dir_all(&frames_dir);
        std::fs::create_dir_all(&frames_dir)
            .map_err(|e| EngineError::Internal(format!("create frames dir failed: {e}")))?;
        let mut args = frame_args.to_vec();
        args.push(frames_out);
        let frames_only = ffmpeg::run(&args)
            .map_err(|e| EngineError::Internal(format!("failed to invoke ffmpeg: {e}")))?;
        if !frames_only.status.success() {
            let stderr = String::from_utf8_lossy(&frames_only.stderr);
            return Err(EngineError::InvalidMedia(format!(
                "corrupted or undecodable video file: {}",
                stderr.trim()
            )));
        }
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
            input,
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

    let mut extracted_audio: Option<bytes::Bytes> = if has_audio && audio_path.exists() {
        std::fs::read(&audio_path)
            .ok()
            .filter(|b| b.len() > 64)
            .map(bytes::Bytes::from)
    } else {
        None
    };
    tracing::debug!(
        frames = frame_paths.len(),
        audio = extracted_audio.is_some(),
        "video preprocessed"
    );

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
    // Exactly one run decodes the whole input: the combined run, or the frame-only run
    // for a silent video. The first-frame fallback decodes one frame and only costs its
    // start-up.
    ffmpeg::charge_media(total_duration_ms);
    Ok(PreprocessedInput {
        modality: Modality::Video,
        detected_mime,
        duration_ms: Some(total_duration_ms),
        chunks,
    })
}

#[cfg(test)]
mod tests {
    use super::*;

    const PICTURE: &str = "testsrc=duration=20:size=160x120:rate=5";

    fn make(dir: &std::path::Path, with_audio: bool) -> Vec<u8> {
        let path = dir.join(format!("in_{with_audio}.mp4"));
        let mut a = vec!["-y", "-v", "error", "-f", "lavfi", "-i", PICTURE];
        if with_audio {
            a.extend(["-f", "lavfi", "-i", "sine=frequency=440:duration=20"]);
            a.extend(["-c:a", "aac", "-shortest"]);
        }
        a.extend(["-c:v", "mpeg4", path.to_str().unwrap()]);
        let st = std::process::Command::new("ffmpeg")
            .args(&a)
            .status()
            .unwrap();
        assert!(st.success(), "ffmpeg could not make the test video");
        std::fs::read(&path).unwrap()
    }

    fn frames(input: &PreprocessedInput) -> Vec<Vec<u8>> {
        input
            .chunks
            .iter()
            .map(|c| c.images[0].bytes.to_vec())
            .collect()
    }

    fn audio(input: &PreprocessedInput) -> Option<Vec<u8>> {
        input.chunks[0].audio.as_ref().map(|a| a.bytes.to_vec())
    }

    /// The single run writes the same keyframes and audio track, byte for byte, as the two
    /// separate runs it replaced.
    #[test]
    fn one_run_matches_two_separate_runs() {
        let _lock = ffmpeg::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = PreprocessingConfig::default();
        let dir = tempfile::tempdir().unwrap();
        let data = make(dir.path(), true);
        let got = preprocess_video(&data, "video/mp4".into(), &cfg).unwrap();

        let input = dir.path().join("in_true.mp4");
        let interval = cfg.video_keyframe_interval_secs.max(1);
        let max_dim = cfg.image_max_dimension.max(64);
        let vf = format!(
            "fps=1/{interval},scale='min({max_dim},iw)':'min({max_dim},ih)':force_original_aspect_ratio=decrease"
        );
        let old = dir.path().join("old");
        std::fs::create_dir_all(&old).unwrap();
        let run = |extra: &[&str]| {
            let mut a = vec!["-y", "-v", "error", "-i", input.to_str().unwrap()];
            a.extend_from_slice(extra);
            assert!(std::process::Command::new("ffmpeg")
                .args(&a)
                .status()
                .unwrap()
                .success());
        };
        let pattern = old.join("frame_%04d.png");
        run(&["-vf", &vf, pattern.to_str().unwrap()]);
        let mp3 = old.join("audio.mp3");
        let mp3s = mp3.to_str().unwrap();
        run(&[
            "-vn",
            "-ac",
            "1",
            "-ar",
            "16000",
            "-c:a",
            "libmp3lame",
            "-b:a",
            "64k",
            mp3s,
        ]);
        let mut paths: Vec<_> = std::fs::read_dir(&old)
            .unwrap()
            .map(|e| e.unwrap().path())
            .filter(|p| p.extension().is_some_and(|e| e == "png"))
            .collect();
        paths.sort();
        let want: Vec<Vec<u8>> = paths.iter().map(|p| std::fs::read(p).unwrap()).collect();
        assert_eq!(want.len(), 4);
        assert_eq!(frames(&got), want, "keyframes differ from a separate run");
        assert_eq!(
            audio(&got),
            Some(std::fs::read(&mp3).unwrap()),
            "audio differs"
        );
        assert_eq!(got.duration_ms, Some(20_000));
    }

    /// A video without sound takes the frame-only fallback and gets the same keyframes as
    /// the same picture with a soundtrack, and no audio.
    #[test]
    fn silent_video_fallback_matches_frames() {
        let _lock = ffmpeg::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = PreprocessingConfig::default();
        let dir = tempfile::tempdir().unwrap();
        let with = preprocess_video(&make(dir.path(), true), "video/mp4".into(), &cfg).unwrap();
        let without = preprocess_video(&make(dir.path(), false), "video/mp4".into(), &cfg).unwrap();
        assert_eq!(frames(&with).len(), 4);
        assert_eq!(frames(&without), frames(&with));
        assert!(audio(&with).is_some());
        assert_eq!(audio(&without), None);
        assert_eq!(without.duration_ms, with.duration_ms);
        let p = |i: &PreprocessedInput| -> Vec<_> {
            i.chunks
                .iter()
                .map(|c| (c.provenance.start_ms, c.provenance.end_ms))
                .collect()
        };
        assert_eq!(p(&without), p(&with));
        assert!(preprocess_video(b"not a video", "video/mp4".into(), &cfg).is_err());
    }
}
