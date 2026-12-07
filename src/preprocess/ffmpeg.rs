//! Every ffmpeg run of the audio and video preprocessors goes through `run`, which counts
//! it. ffmpeg is a separate process, so neither the heap counter nor the virtual clock sees
//! its work; these counters give a deterministic measure of it instead: how many times
//! ffmpeg started and how many milliseconds of media its runs decoded. The same input makes
//! the same counts on every run and every machine, unlike wall time.

use std::process::{Command, Output};
use std::sync::atomic::{AtomicU64, Ordering};

static RUNS: AtomicU64 = AtomicU64::new(0);
static MEDIA_MS: AtomicU64 = AtomicU64::new(0);

/// ffmpeg work since the process started.
#[derive(Debug, Clone, Copy, Default, PartialEq, Eq)]
pub struct Work {
    /// ffmpeg processes started.
    pub runs: u64,
    /// Milliseconds of media decoded by those runs.
    pub media_ms: u64,
}

impl Work {
    pub fn since(self, base: Work) -> Work {
        Work {
            runs: self.runs.saturating_sub(base.runs),
            media_ms: self.media_ms.saturating_sub(base.media_ms),
        }
    }
}

pub fn work() -> Work {
    Work {
        runs: RUNS.load(Ordering::Relaxed),
        media_ms: MEDIA_MS.load(Ordering::Relaxed),
    }
}

/// Runs `ffmpeg args` and counts the run, whether it succeeds or not.
pub fn run(args: &[&str]) -> std::io::Result<Output> {
    RUNS.fetch_add(1, Ordering::Relaxed);
    let t0 = std::time::Instant::now();
    let out = Command::new("ffmpeg").args(args).output();
    tracing::debug!(
        elapsed_ms = t0.elapsed().as_secs_f64() * 1000.0,
        ok = out.as_ref().map(|o| o.status.success()).unwrap_or(false),
        "ffmpeg run"
    );
    out
}

/// Records that a successful run decoded `ms` of media. Called by the preprocessor once
/// the length is known from ffmpeg's output, so it never depends on timing.
pub fn charge_media(ms: u64) {
    MEDIA_MS.fetch_add(ms, Ordering::Relaxed);
}

/// Held by every unit test that runs ffmpeg, so a test reading the global counters sees
/// only its own runs.
#[cfg(test)]
pub(crate) static TEST_LOCK: std::sync::Mutex<()> = std::sync::Mutex::new(());

#[cfg(test)]
mod tests {
    use crate::config::PreprocessingConfig;
    use crate::preprocess::{audio, video};

    fn make(args: &[&str], ext: &str) -> Vec<u8> {
        let dir = tempfile::tempdir().unwrap();
        let path = dir.path().join(format!("m.{ext}"));
        let mut a: Vec<&str> = vec!["-y", "-v", "error"];
        a.extend_from_slice(args);
        a.push(path.to_str().unwrap());
        let st = std::process::Command::new("ffmpeg")
            .args(&a)
            .status()
            .unwrap();
        assert!(st.success(), "ffmpeg could not make the test {ext}");
        std::fs::read(&path).unwrap()
    }

    /// One test for both media, holding `TEST_LOCK`, so no other test's ffmpeg run lands
    /// between the reads of the global counters.
    #[test]
    fn ffmpeg_work_counts_runs_and_media_length_deterministically() {
        let _lock = super::TEST_LOCK.lock().unwrap_or_else(|e| e.into_inner());
        let cfg = PreprocessingConfig::default();
        let mp3 = make(
            &["-f", "lavfi", "-i", "sine=frequency=440:duration=12"],
            "mp3",
        );
        let mp4 = make(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=20:size=160x120:rate=5",
                "-f",
                "lavfi",
                "-i",
                "sine=frequency=440:duration=20",
                "-c:v",
                "mpeg4",
                "-c:a",
                "aac",
                "-shortest",
            ],
            "mp4",
        );
        let measure = |f: &dyn Fn()
            -> crate::error::Result<crate::preprocess::PreprocessedInput>| {
            let base = super::work();
            let input = f().unwrap();
            (super::work().since(base), input.duration_ms.unwrap())
        };
        let a1 = measure(&|| audio::preprocess_audio(&mp3, "audio/mpeg".into(), &cfg));
        let a2 = measure(&|| audio::preprocess_audio(&mp3, "audio/mpeg".into(), &cfg));
        let v1 = measure(&|| video::preprocess_video(&mp4, "video/mp4".into(), &cfg));
        let v2 = measure(&|| video::preprocess_video(&mp4, "video/mp4".into(), &cfg));
        eprintln!("audio {a1:?}  video {v1:?}");
        assert_eq!(a1, a2, "same audio, same count");
        assert_eq!(v1, v2, "same video, same count");
        // Audio: one normalize run that decodes the whole track (mp3 pads a few ms).
        assert_eq!(a1.0.runs, 1);
        assert_eq!(a1.0.media_ms, a1.1);
        assert!((12_000..12_200).contains(&a1.1), "audio length {}", a1.1);
        // Video: one run writes the frames and the audio track, decoding the 20 s once.
        assert_eq!(v1.0.runs, 1);
        assert_eq!(v1.0.media_ms, 20_000);
        // A silent video: the same single run, with an empty filler track for the audio
        // output, decodes the 20 s once.
        let silent = make(
            &[
                "-f",
                "lavfi",
                "-i",
                "testsrc=duration=20:size=160x120:rate=5",
                "-c:v",
                "mpeg4",
            ],
            "mp4",
        );
        let s = measure(&|| video::preprocess_video(&silent, "video/mp4".into(), &cfg));
        assert_eq!(s.0.runs, 1);
        assert_eq!(s.0.media_ms, 20_000);
        // A WAV needs no ffmpeg.
        let wav = make(
            &["-f", "lavfi", "-i", "sine=frequency=440:duration=3"],
            "wav",
        );
        let w = measure(&|| audio::preprocess_audio(&wav, "audio/wav".into(), &cfg));
        assert_eq!(w.0, super::Work::default());
    }
}
