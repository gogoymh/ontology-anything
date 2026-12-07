//! Near-duplicate filters: SimHash for text chunks, perceptual hash (pHash) for frames.

use super::verify::normalize;

/// 64-bit SimHash over normalized word 3-shingles.
pub fn simhash(text: &str) -> u64 {
    let norm = normalize(text);
    let words: Vec<&str> = norm.split(' ').filter(|w| !w.is_empty()).collect();
    let mut acc = [0i32; 64];
    let mut feed = |s: &[u8]| {
        let h = blake3::hash(s);
        let v = u64::from_le_bytes(h.as_bytes()[..8].try_into().unwrap());
        for (bit, slot) in acc.iter_mut().enumerate() {
            if v >> bit & 1 == 1 {
                *slot += 1;
            } else {
                *slot -= 1;
            }
        }
    };
    if words.len() < 3 {
        feed(norm.as_bytes());
    } else {
        for w in words.windows(3) {
            feed(w.join(" ").as_bytes());
        }
    }
    acc.iter()
        .enumerate()
        .fold(0u64, |h, (bit, &v)| if v > 0 { h | (1 << bit) } else { h })
}

pub fn hamming(a: u64, b: u64) -> u32 {
    (a ^ b).count_ones()
}

/// SimHash distance at or below which two text chunks count as the same content.
pub const SIMHASH_NEAR_DUP: u32 = 3;
/// pHash distance at or below which two frames count as the same picture.
pub const PHASH_NEAR_DUP: u32 = 6;

/// 32x32 grayscale box average of a PNG, decoded one row at a time: memory stays at a
/// couple of rows instead of the whole RGBA frame. `None` for other formats, interlaced
/// or tiny images, which take the full-decode path.
fn gray32_png_streaming(encoded: &[u8]) -> Option<Vec<f64>> {
    if !encoded.starts_with(b"\x89PNG\r\n\x1a\n") {
        return None;
    }
    let mut dec = png::Decoder::new(std::io::Cursor::new(encoded));
    dec.set_transformations(png::Transformations::EXPAND | png::Transformations::STRIP_16);
    let mut reader = dec.read_info().ok()?;
    let (w, h, interlaced) = {
        let info = reader.info();
        (info.width as usize, info.height as usize, info.interlaced)
    };
    if interlaced || w < 32 || h < 32 {
        return None;
    }
    let (color, _) = reader.output_color_type();
    let ch = color.samples();
    let mut sums = vec![0f64; 32 * 32];
    let mut counts = vec![0u32; 32 * 32];
    let mut y = 0usize;
    while let Some(row) = reader.next_row().ok()? {
        let data = row.data();
        let by = (y * 32 / h).min(31);
        for x in 0..w {
            let p = &data[x * ch..x * ch + ch];
            let luma = if ch >= 3 {
                0.2126 * p[0] as f64 + 0.7152 * p[1] as f64 + 0.0722 * p[2] as f64
            } else {
                p[0] as f64
            };
            let cell = by * 32 + (x * 32 / w).min(31);
            sums[cell] += luma;
            counts[cell] += 1;
        }
        y += 1;
    }
    if y != h {
        return None;
    }
    Some(
        sums.iter()
            .zip(&counts)
            .map(|(s, &c)| s / c.max(1) as f64)
            .collect(),
    )
}

/// 64-bit DCT perceptual hash of an encoded image. `None` if it cannot be decoded.
pub fn phash(encoded: &[u8]) -> Option<u64> {
    let px: Vec<f64> = match gray32_png_streaming(encoded) {
        Some(px) => px,
        None => {
            let img = image::load_from_memory(encoded).ok()?;
            let gray = img
                .resize_exact(32, 32, image::imageops::FilterType::Triangle)
                .to_luma8();
            gray.pixels().map(|p| p.0[0] as f64).collect()
        }
    };
    // 2-D DCT-II, keeping the 8x8 lowest frequencies.
    let n = 32usize;
    let cos: Vec<f64> = (0..8)
        .flat_map(|u| {
            (0..n).map(move |x| {
                ((2 * x + 1) as f64 * u as f64 * std::f64::consts::PI / (2 * n) as f64).cos()
            })
        })
        .collect();
    let mut coeffs = [0f64; 64];
    for u in 0..8 {
        for v in 0..8 {
            let mut s = 0.0;
            for y in 0..n {
                let cy = cos[v * n + y];
                for x in 0..n {
                    s += px[y * n + x] * cos[u * n + x] * cy;
                }
            }
            coeffs[v * 8 + u] = s;
        }
    }
    let mut ac: Vec<f64> = coeffs[1..].to_vec();
    ac.sort_by(|a, b| a.partial_cmp(b).unwrap_or(std::cmp::Ordering::Equal));
    let median = ac[ac.len() / 2];
    Some(
        coeffs
            .iter()
            .enumerate()
            .fold(0u64, |h, (i, &c)| if c > median { h | (1 << i) } else { h }),
    )
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn simhash_groups_near_duplicates() {
        let a = simhash("Confidential. Lumen Labs internal memo, page footer. Do not distribute outside the company.");
        let b = simhash("Confidential. Lumen Labs internal memo, page footer.  Do not distribute outside the company");
        let c =
            simhash("Mina Park leads Project Aurora from the Busan office starting next quarter.");
        assert!(hamming(a, b) <= SIMHASH_NEAR_DUP);
        assert!(hamming(a, c) > SIMHASH_NEAR_DUP);
    }

    #[test]
    fn phash_matches_identical_frames_and_separates_different_ones() {
        let mk = |f: fn(u32, u32) -> u8| {
            let img = image::GrayImage::from_fn(64, 64, |x, y| image::Luma([f(x, y)]));
            let mut out = Vec::new();
            image::DynamicImage::ImageLuma8(img)
                .write_to(&mut std::io::Cursor::new(&mut out), image::ImageFormat::Png)
                .unwrap();
            out
        };
        let a = phash(&mk(|x, _| (x * 4) as u8)).unwrap();
        let a2 = phash(&mk(|x, _| (x * 4) as u8)).unwrap();
        let b = phash(&mk(|_, y| if y < 32 { 0 } else { 255 })).unwrap();
        assert_eq!(hamming(a, a2), 0);
        assert!(hamming(a, b) > PHASH_NEAR_DUP);
    }
}
