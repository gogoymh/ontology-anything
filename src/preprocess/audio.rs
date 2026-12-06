use std::process::Command;

use crate::config::PreprocessingConfig;
use crate::error::{EngineError, Result};
use crate::ir::{Modality, Provenance};
use crate::preprocess::{AudioPayload, MultimodalChunk, PreprocessedInput};

pub fn preprocess_audio(
    data: &[u8],
    detected_mime: String,
    cfg: &PreprocessingConfig,
) -> Result<PreprocessedInput> {
    if detected_mime == "audio/wav" {
        return preprocess_wav(data, detected_mime, cfg);
    }

    // For MP3 / M4A / FLAC, transcode/validate via ffmpeg to 16kHz mono PCM WAV and reuse WAV splitter.
    let tmp = tempfile::tempdir()
        .map_err(|e| EngineError::Internal(format!("tempdir error: {e}")))?;
    let in_path = tmp.path().join("input_audio");
    let out_path = tmp.path().join("normalized.wav");
    std::fs::write(&in_path, data)
        .map_err(|e| EngineError::Internal(format!("write temp audio failed: {e}")))?;

    let output = Command::new("ffmpeg")
        .args([
            "-y",
            "-v",
            "error",
            "-i",
            in_path.to_str().unwrap_or_default(),
            "-ac",
            "1",
            "-ar",
            "16000",
            "-f",
            "wav",
            out_path.to_str().unwrap_or_default(),
        ])
        .output()
        .map_err(|e| EngineError::Internal(format!("failed to invoke ffmpeg: {e}")))?;

    if !output.status.success() {
        let stderr = String::from_utf8_lossy(&output.stderr);
        return Err(EngineError::InvalidMedia(format!(
            "corrupted or undecodable audio stream: {}",
            stderr.trim()
        )));
    }

    let wav_bytes = std::fs::read(&out_path)
        .map_err(|e| EngineError::Internal(format!("read normalized wav failed: {e}")))?;
    preprocess_wav(&wav_bytes, detected_mime, cfg)
}

#[derive(Debug)]
struct WavInfo {
    channels: u16,
    sample_rate: u32,
    bits_per_sample: u16,
    data_offset: usize,
    data_len: usize,
}

fn parse_wav(data: &[u8]) -> Result<WavInfo> {
    if data.len() < 44 || &data[0..4] != b"RIFF" || &data[8..12] != b"WAVE" {
        return Err(EngineError::InvalidMedia("invalid WAV header".to_string()));
    }

    let mut pos = 12usize;
    let mut channels = 0u16;
    let mut sample_rate = 0u32;
    let mut bits_per_sample = 0u16;
    let mut found_fmt = false;
    let mut data_offset = 0usize;
    let mut data_len = 0usize;
    let mut found_data = false;

    while pos + 8 <= data.len() {
        let chunk_id = &data[pos..pos + 4];
        let chunk_size = u32::from_le_bytes([
            data[pos + 4],
            data[pos + 5],
            data[pos + 6],
            data[pos + 7],
        ]) as usize;
        pos += 8;

        if pos + chunk_size > data.len() && chunk_id != b"data" {
            return Err(EngineError::InvalidMedia(
                "truncated WAV chunk".to_string(),
            ));
        }

        if chunk_id == b"fmt " {
            if chunk_size < 16 {
                return Err(EngineError::InvalidMedia(
                    "invalid WAV fmt chunk".to_string(),
                ));
            }
            channels = u16::from_le_bytes([data[pos + 2], data[pos + 3]]);
            sample_rate = u32::from_le_bytes([
                data[pos + 4],
                data[pos + 5],
                data[pos + 6],
                data[pos + 7],
            ]);
            bits_per_sample = u16::from_le_bytes([data[pos + 14], data[pos + 15]]);
            found_fmt = true;
        } else if chunk_id == b"data" {
            data_offset = pos;
            data_len = chunk_size.min(data.len().saturating_sub(pos));
            found_data = true;
            break;
        }

        pos = pos.saturating_add(chunk_size);
        if chunk_size % 2 == 1 {
            pos = pos.saturating_add(1);
        }
    }

    if !found_fmt || !found_data || channels == 0 || sample_rate == 0 || bits_per_sample == 0 {
        return Err(EngineError::InvalidMedia(
            "incomplete or corrupted WAV metadata".to_string(),
        ));
    }

    Ok(WavInfo {
        channels,
        sample_rate,
        bits_per_sample,
        data_offset,
        data_len,
    })
}

fn build_wav(channels: u16, sample_rate: u32, bits_per_sample: u16, pcm: &[u8]) -> Vec<u8> {
    let byte_rate = sample_rate * (channels as u32) * (bits_per_sample as u32) / 8;
    let block_align = channels * (bits_per_sample / 8);
    let data_size = pcm.len() as u32;
    let riff_size = 36 + data_size;

    let mut out = Vec::with_capacity(44 + pcm.len());
    out.extend_from_slice(b"RIFF");
    out.extend_from_slice(&riff_size.to_le_bytes());
    out.extend_from_slice(b"WAVE");
    out.extend_from_slice(b"fmt ");
    out.extend_from_slice(&16u32.to_le_bytes());
    out.extend_from_slice(&1u16.to_le_bytes()); // PCM
    out.extend_from_slice(&channels.to_le_bytes());
    out.extend_from_slice(&sample_rate.to_le_bytes());
    out.extend_from_slice(&byte_rate.to_le_bytes());
    out.extend_from_slice(&block_align.to_le_bytes());
    out.extend_from_slice(&bits_per_sample.to_le_bytes());
    out.extend_from_slice(b"data");
    out.extend_from_slice(&data_size.to_le_bytes());
    out.extend_from_slice(pcm);
    out
}

fn preprocess_wav(
    data: &[u8],
    detected_mime: String,
    cfg: &PreprocessingConfig,
) -> Result<PreprocessedInput> {
    let info = parse_wav(data)?;
    let bytes_per_sample = ((info.bits_per_sample / 8) as usize).max(1);
    let frame_size = (info.channels as usize) * bytes_per_sample;
    let bytes_per_sec = (info.sample_rate as usize) * frame_size;

    if bytes_per_sec == 0 || info.data_len == 0 {
        return Err(EngineError::InvalidMedia(
            "WAV audio contains no PCM frames".to_string(),
        ));
    }

    let total_duration_ms = ((info.data_len as u128 * 1000) / bytes_per_sec as u128) as u64;
    let window_secs = cfg.audio_window_secs.max(1) as usize;
    let overlap_secs = (cfg.audio_overlap_secs as usize).min(window_secs.saturating_sub(1));

    let window_bytes = window_secs * bytes_per_sec;
    let step_bytes = (window_secs - overlap_secs).max(1) * bytes_per_sec;
    let pcm_all = &data[info.data_offset..info.data_offset + info.data_len];

    let mut chunks = Vec::new();
    let mut offset = 0usize;
    let mut chunk_id = 0usize;

    while offset < pcm_all.len() {
        let end = (offset + window_bytes).min(pcm_all.len());
        // Align to frame_size
        let aligned_end = offset + ((end - offset) / frame_size) * frame_size;
        let segment = &pcm_all[offset..aligned_end.max(offset)];
        if segment.is_empty() {
            break;
        }

        let start_ms = ((offset as u128 * 1000) / bytes_per_sec as u128) as u64;
        let end_ms = ((aligned_end as u128 * 1000) / bytes_per_sec as u128) as u64;
        let seg_wav = build_wav(
            info.channels,
            info.sample_rate,
            info.bits_per_sample,
            segment,
        );

        chunks.push(MultimodalChunk {
            chunk_id,
            modality: Modality::Audio,
            text: None,
            images: Vec::new(),
            audio: Some(AudioPayload {
                mime_type: "audio/wav".to_string(),
                bytes: seg_wav,
                duration_ms: end_ms.saturating_sub(start_ms),
            }),
            provenance: Provenance {
                modality: Modality::Audio,
                chunk_id: Some(chunk_id),
                char_start: None,
                char_end: None,
                frame_index: None,
                start_ms: Some(start_ms),
                end_ms: Some(end_ms.max(start_ms + 1)),
                evidence: None,
                bbox: None,
                verified: None,
            },
        });

        chunk_id += 1;
        if aligned_end >= pcm_all.len() {
            break;
        }
        offset = offset.saturating_add(step_bytes);
    }

    Ok(PreprocessedInput {
        modality: Modality::Audio,
        detected_mime,
        duration_ms: Some(total_duration_ms),
        chunks,
    })
}
