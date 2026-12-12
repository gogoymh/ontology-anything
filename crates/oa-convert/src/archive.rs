//! Plain ZIP archives: their files are read into memory (never written to disk) under
//! limits on entry count, total and per-entry size, compression ratio and nesting depth,
//! so a zip bomb or a `../` path cannot do harm. The engine then reads each file as if it
//! had been uploaded alone.

use std::io::{Cursor, Read};

use tracing::{debug, info, warn};
use zip::ZipArchive;

/// Limits for reading an archive (and the archives nested in it).
#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub struct ZipLimits {
    /// An archive with more entries than this is refused.
    pub max_entries: usize,
    /// Uncompressed bytes read across the archive and everything nested in it.
    pub max_total_bytes: u64,
    /// Uncompressed bytes of one entry.
    pub max_entry_bytes: u64,
    /// Uncompressed ÷ compressed size above this (for entries over
    /// [`RATIO_MIN_BYTES`]) marks a zip bomb; the entry is skipped.
    pub max_ratio: u64,
    /// Archives inside archives are opened this many levels deep.
    pub max_depth: usize,
}

/// Entries smaller than this are never treated as bombs, whatever their ratio.
pub const RATIO_MIN_BYTES: u64 = 1 << 20;

impl Default for ZipLimits {
    fn default() -> Self {
        ZipLimits {
            max_entries: 10_000,
            max_total_bytes: 512 << 20,
            max_entry_bytes: 256 << 20,
            max_ratio: 250,
            max_depth: 3,
        }
    }
}

/// What is left of the limits while an archive tree is read.
#[derive(Debug, Clone, Copy)]
pub struct Budget {
    pub bytes_left: u64,
    pub entries_left: usize,
}

impl Budget {
    pub fn new(l: &ZipLimits) -> Self {
        Budget {
            bytes_left: l.max_total_bytes,
            entries_left: l.max_entries,
        }
    }
}

#[derive(Debug, Clone)]
pub struct Entry {
    /// Normalized path inside the archive (`docs/a.txt`), never absolute or with `..`.
    pub path: String,
    pub data: Vec<u8>,
}

#[derive(Debug, Clone, Default)]
pub struct Unpacked {
    pub entries: Vec<Entry>,
    /// Plain-English notes on entries that were not read, for the result's warnings.
    pub skipped: Vec<String>,
}

/// True for a ZIP local file header.
pub fn is_zip(data: &[u8]) -> bool {
    data.starts_with(b"PK\x03\x04")
}

/// A safe relative path, or `None` for absolute paths, drive letters and `..`.
pub fn safe_path(name: &str) -> Option<String> {
    let n = name.replace('\\', "/");
    if n.starts_with('/') || n.contains('\0') {
        return None;
    }
    let mut parts = Vec::new();
    for (i, seg) in n.split('/').enumerate() {
        match seg {
            "" | "." => {}
            ".." => return None,
            s if i == 0 && s.len() >= 2 && s.as_bytes()[1] == b':' => return None,
            s => parts.push(s),
        }
    }
    (!parts.is_empty()).then(|| parts.join("/"))
}

/// OS metadata that is never content: `__MACOSX/`, `.DS_Store`, hidden files.
fn is_junk(path: &str) -> bool {
    path.split('/')
        .any(|s| s == "__MACOSX" || s.starts_with('.') || s == "Thumbs.db" || s == "desktop.ini")
}

fn skip(out: &mut Unpacked, path: &str, why: String) {
    warn!(entry = path, reason = %why, "zip entry skipped");
    out.skipped.push(format!("zip entry {path} skipped: {why}"));
}

/// Reads every file of a ZIP archive within `budget`. Fails only when the archive cannot
/// be opened or has more entries than allowed; other problems skip the entry and are
/// listed in [`Unpacked::skipped`].
pub fn unpack(data: &[u8], limits: &ZipLimits, budget: &mut Budget) -> crate::Result<Unpacked> {
    let started = std::time::Instant::now();
    let mut zip = ZipArchive::new(Cursor::new(data))
        .map_err(|e| crate::malformed("zip", format!("not a ZIP archive: {e}")))?;
    let count = zip.len();
    if count > budget.entries_left {
        warn!(
            entries = count,
            limit = budget.entries_left,
            "zip refused: too many entries"
        );
        return Err(crate::malformed(
            "zip",
            format!(
                "archive has {count} entries; the limit is {}",
                budget.entries_left
            ),
        ));
    }
    budget.entries_left -= count;
    let mut out = Unpacked::default();
    for i in 0..count {
        let mut f = match zip.by_index(i) {
            Ok(f) => f,
            Err(e) => {
                skip(&mut out, &format!("#{i}"), format!("unreadable ({e})"));
                continue;
            }
        };
        let raw = f
            .name()
            .map(|n| n.into_owned())
            .unwrap_or_else(|_| format!("#{i}"));
        if f.is_dir() {
            continue;
        }
        let Some(path) = safe_path(&raw) else {
            skip(&mut out, &raw, "unsafe path (absolute or `..`)".to_string());
            continue;
        };
        if is_junk(&path) {
            debug!(entry = %path, "zip metadata entry ignored");
            continue;
        }
        if f.is_symlink() {
            skip(&mut out, &path, "symbolic link".to_string());
            continue;
        }
        if f.encrypted() {
            skip(&mut out, &path, "encrypted".to_string());
            continue;
        }
        let size = f.size();
        let packed = f.compressed_size().max(1);
        if size > limits.max_entry_bytes {
            skip(
                &mut out,
                &path,
                format!(
                    "{size} bytes is over the {}-byte entry limit",
                    limits.max_entry_bytes
                ),
            );
            continue;
        }
        if size > RATIO_MIN_BYTES && size / packed > limits.max_ratio {
            skip(
                &mut out,
                &path,
                format!(
                    "compression ratio {}:1 is over {}:1 (zip bomb)",
                    size / packed,
                    limits.max_ratio
                ),
            );
            continue;
        }
        if size > budget.bytes_left {
            skip(
                &mut out,
                &path,
                format!(
                    "the archive's {}-byte total size limit is reached",
                    limits.max_total_bytes
                ),
            );
            budget.bytes_left = 0;
            continue;
        }
        // The declared size can lie: never read more than the budget allows.
        let cap = budget.bytes_left.min(limits.max_entry_bytes);
        let mut buf = Vec::with_capacity(size.min(cap) as usize);
        if let Err(e) = f.by_ref().take(cap + 1).read_to_end(&mut buf) {
            skip(&mut out, &path, format!("cannot decompress ({e})"));
            continue;
        }
        let real = buf.len() as u64;
        if real > cap || (real > size.max(RATIO_MIN_BYTES) && real / packed > limits.max_ratio) {
            skip(
                &mut out,
                &path,
                "inflates past its declared size (zip bomb)".to_string(),
            );
            budget.bytes_left = budget.bytes_left.saturating_sub(real.min(cap));
            continue;
        }
        budget.bytes_left -= real;
        out.entries.push(Entry { path, data: buf });
    }
    info!(
        entries = count,
        read = out.entries.len(),
        skipped = out.skipped.len(),
        bytes = out.entries.iter().map(|e| e.data.len()).sum::<usize>(),
        elapsed_ms = started.elapsed().as_millis() as u64,
        "zip unpacked"
    );
    Ok(out)
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn safe_paths() {
        assert_eq!(safe_path("a/./b.txt").as_deref(), Some("a/b.txt"));
        assert_eq!(safe_path("a\\b.txt").as_deref(), Some("a/b.txt"));
        assert_eq!(safe_path("../etc/passwd"), None);
        assert_eq!(safe_path("a/../../x"), None);
        assert_eq!(safe_path("/etc/passwd"), None);
        assert_eq!(safe_path("C:/win.ini"), None);
        assert!(is_junk("__MACOSX/a.txt") && is_junk("x/.DS_Store") && !is_junk("x/a.txt"));
    }
}
