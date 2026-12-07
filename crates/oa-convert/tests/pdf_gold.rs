//! PDF gold set: real producer output (Chrome's Skia/PDF and macOS Quartz) with
//! multi-column pages, tables and CID fonts, scored for text recall, reading order and
//! table rows against hand-written expected text. Rebuild the PDFs with
//! `tests/pdf-gold/build.sh`; run `cargo test -p oa-convert --test pdf_gold -- --nocapture`
//! for the score table.

use oa_convert::{convert_as, Format};
use serde_json::Value;
use std::path::PathBuf;

fn dir() -> PathBuf {
    PathBuf::from(env!("CARGO_MANIFEST_DIR")).join("tests/pdf-gold")
}

struct Doc {
    file: String,
    features: Vec<String>,
    order: Vec<String>,
    tables: Vec<Vec<Vec<String>>>,
    bytes: Vec<u8>,
}

fn strings(v: &Value) -> Vec<String> {
    v.as_array()
        .into_iter()
        .flatten()
        .filter_map(|s| s.as_str().map(str::to_string))
        .collect()
}

fn gold() -> Vec<Doc> {
    let raw = std::fs::read_to_string(dir().join("gold.json")).expect("gold.json");
    let v: Value = serde_json::from_str(&raw).expect("gold.json parses");
    v["documents"]
        .as_array()
        .expect("documents")
        .iter()
        .map(|d| {
            let file = d["file"].as_str().expect("file").to_string();
            Doc {
                bytes: std::fs::read(dir().join(&file)).unwrap_or_else(|e| panic!("{file}: {e}")),
                features: strings(&d["features"]),
                order: strings(&d["order"]),
                tables: d["tables"]
                    .as_array()
                    .into_iter()
                    .flatten()
                    .map(|t| t.as_array().into_iter().flatten().map(strings).collect())
                    .collect(),
                file,
            }
        })
        .collect()
}

fn squeeze(s: &str) -> String {
    s.split_whitespace().collect::<Vec<_>>().join(" ")
}

#[derive(Debug, Clone, Copy)]
struct Score {
    /// Expected passages found verbatim (spaces included).
    text: f64,
    /// Longest run of found passages already in the expected order, over all passages.
    order: f64,
    /// Expected table rows found as a `cell | cell` line with exactly those cells.
    table: Option<f64>,
}

impl Score {
    fn mean(&self) -> f64 {
        match self.table {
            Some(t) => (self.text + self.order + t) / 3.0,
            None => (self.text + self.order) / 2.0,
        }
    }
}

fn score(doc: &Doc, text: &str) -> Score {
    let flat = squeeze(text);
    let positions: Vec<usize> = doc
        .order
        .iter()
        .filter_map(|p| flat.find(&squeeze(p)))
        .collect();
    // Longest increasing subsequence of the found positions.
    let mut tails: Vec<usize> = Vec::new();
    for &p in &positions {
        match tails.binary_search(&p) {
            Ok(_) => {}
            Err(i) if i == tails.len() => tails.push(p),
            Err(i) => tails[i] = p,
        }
    }
    let n = doc.order.len().max(1) as f64;
    let rows: Vec<&Vec<String>> = doc.tables.iter().flatten().collect();
    let table = (!rows.is_empty()).then(|| {
        let lines: Vec<Vec<String>> = text
            .lines()
            .filter(|l| l.contains('|'))
            .map(|l| l.split('|').map(squeeze).collect())
            .collect();
        rows.iter()
            .filter(|r| lines.iter().any(|l| l == **r))
            .count() as f64
            / rows.len() as f64
    });
    Score {
        text: positions.len() as f64 / n,
        order: tails.len() as f64 / n,
        table,
    }
}

fn ours(doc: &Doc) -> String {
    let d = convert_as(&doc.bytes, Format::Pdf).unwrap_or_else(|e| panic!("{}: {e}", doc.file));
    d.segments
        .iter()
        .filter_map(|s| s.as_text())
        .collect::<Vec<_>>()
        .join("\n\n")
}

fn baseline(doc: &Doc) -> String {
    oa_convert::pdf_baseline_pages(&doc.bytes)
        .expect("baseline")
        .join("\n\n")
}

fn fmt(t: Option<f64>) -> String {
    t.map(|v| format!("{v:.2}")).unwrap_or_else(|| "-".into())
}

/// The file's bytes plus every Flate stream inflated, so object streams can be searched.
fn searchable(pdf: &[u8]) -> Vec<u8> {
    use std::io::Read;
    let mut out = pdf.to_vec();
    let mut at = 0;
    while let Some(i) = pdf[at..]
        .windows(6)
        .position(|w| w == b"stream")
        .map(|i| at + i + 6)
    {
        let start = i + if pdf.get(i) == Some(&b'\r') { 2 } else { 1 };
        let mut inflated = Vec::new();
        let _ = flate2::read::ZlibDecoder::new(pdf.get(start..).unwrap_or_default())
            .read_to_end(&mut inflated);
        out.extend(inflated);
        at = start;
    }
    out
}

#[test]
fn gold_set_covers_columns_tables_and_cid_fonts() {
    let docs = gold();
    assert!(docs.len() >= 6, "gold set has {} documents", docs.len());
    let has = |f: &str| {
        docs.iter()
            .filter(|d| d.features.iter().any(|x| x == f))
            .count()
    };
    for f in ["columns", "table", "cid"] {
        assert!(has(f) >= 2, "only {} documents with {f}", has(f));
    }
    let contains = |b: &[u8], n: &[u8]| b.windows(n.len()).any(|w| w == n);
    let mut producers = (0, 0);
    for d in &docs {
        assert!(d.bytes.starts_with(b"%PDF-"), "{} is not a PDF", d.file);
        assert!(!d.order.is_empty(), "{} has no expected text", d.file);
        if contains(&d.bytes, b"Skia/PDF") {
            producers.0 += 1;
        } else if contains(&d.bytes, b"Quartz PDFContext") {
            producers.1 += 1;
        } else {
            panic!("{} was not made by Chrome or Quartz", d.file);
        }
        if d.features.iter().any(|f| f == "cid") {
            assert!(
                contains(&searchable(&d.bytes), b"/Type0"),
                "{} claims a CID font but has no Type0 font",
                d.file
            );
        }
        if d.features.iter().any(|f| f == "table") {
            assert!(
                !d.tables.is_empty(),
                "{} claims a table but has no expected rows",
                d.file
            );
        }
    }
    assert!(
        producers.0 >= 2 && producers.1 >= 2,
        "producers: chrome {}, quartz {}",
        producers.0,
        producers.1
    );
}

#[test]
fn benchmark_beats_pdf_extract_baseline() {
    let docs = gold();
    println!(
        "\n{:<36} {:>17} {:>17} {:>17}",
        "document", "text old→new", "order old→new", "table old→new"
    );
    let (mut sum_old, mut sum_new) = (0.0, 0.0);
    let mut worse = Vec::new();
    for d in &docs {
        let (old, new) = (score(d, &baseline(d)), score(d, &ours(d)));
        println!(
            "{:<36} {:>8.2} → {:<6.2} {:>8.2} → {:<6.2} {:>8} → {:<6}",
            d.file,
            old.text,
            new.text,
            old.order,
            new.order,
            fmt(old.table),
            fmt(new.table)
        );
        if new.text < old.text
            || new.order < old.order
            || new.table.unwrap_or(1.0) < old.table.unwrap_or(1.0)
        {
            worse.push(d.file.clone());
        }
        sum_old += old.mean();
        sum_new += new.mean();
    }
    let n = docs.len() as f64;
    println!(
        "{:<36} {:>8.2} → {:<6.2}  (mean of all metrics)\n",
        "overall",
        sum_old / n,
        sum_new / n
    );
    assert!(worse.is_empty(), "worse than pdf-extract on {worse:?}");
    assert!(
        sum_new / n >= 0.95,
        "overall score {:.3} < 0.95",
        sum_new / n
    );
}

#[test]
fn interleaved_columns_read_in_column_order() {
    for d in gold()
        .iter()
        .filter(|d| d.features.iter().any(|f| f == "columns"))
    {
        let text = ours(d);
        let s = score(d, &text);
        assert_eq!(s.order, 1.0, "{} read out of order:\n{text}", d.file);
    }
}

#[test]
fn korean_cid_text_keeps_words_and_spaces() {
    // Korean pages: CID fonts (Chrome TrueType, Quartz CFF without ToUnicode) and Type3.
    let docs = gold();
    let korean: Vec<&Doc> = docs
        .iter()
        .filter(|d| d.features.iter().any(|f| f == "cid" || f == "korean"))
        .collect();
    assert!(korean.len() >= 3);
    for d in korean {
        let text = ours(d);
        let s = score(d, &text);
        assert_eq!(s.text, 1.0, "{} lost text or spaces:\n{text}", d.file);
    }
}

#[test]
fn tables_come_out_as_pipe_rows() {
    let (mut hit, mut all) = (0.0, 0.0);
    for d in gold().iter().filter(|d| !d.tables.is_empty()) {
        let rows = d.tables.iter().map(Vec::len).sum::<usize>() as f64;
        let text = ours(d);
        hit += score(d, &text).table.unwrap_or(0.0) * rows;
        all += rows;
        println!("{}:\n{text}\n", d.file);
    }
    assert!(
        all > 0.0 && hit / all >= 0.9,
        "table rows matched {hit}/{all}"
    );
}
