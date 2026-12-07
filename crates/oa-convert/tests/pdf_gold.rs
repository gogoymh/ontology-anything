//! PDF gold set: real producer output (Chrome's Skia/PDF, macOS Quartz and ReportLab)
//! with multi-column pages, tables, figures and CJK CID fonts, scored for text recall, reading order and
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
    /// Text inside figures that must never come out as a table cell.
    figure_labels: Vec<String>,
    /// Ruby (furigana) readings that must not come out inside the body text.
    ruby: Vec<String>,
    bytes: Vec<u8>,
}

impl Doc {
    fn has(&self, feature: &str) -> bool {
        self.features.iter().any(|f| f == feature)
    }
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
                figure_labels: strings(&d["figure_labels"]),
                order: strings(&d["order"]),
                ruby: strings(&d["ruby"]),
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
    let mut producers = (0, 0, 0);
    for d in &docs {
        assert!(d.bytes.starts_with(b"%PDF-"), "{} is not a PDF", d.file);
        assert!(!d.order.is_empty(), "{} has no expected text", d.file);
        if contains(&d.bytes, b"Skia/PDF") {
            producers.0 += 1;
        } else if contains(&d.bytes, b"Quartz PDFContext") {
            producers.1 += 1;
        } else if contains(&d.bytes, b"ReportLab") {
            producers.2 += 1;
        } else {
            panic!("{} was not made by Chrome, Quartz or ReportLab", d.file);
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
        producers.0 >= 2 && producers.1 >= 2 && producers.2 >= 1,
        "producers (chrome, quartz, reportlab): {producers:?}"
    );
    for f in [
        "figure",
        "line-numbers",
        "adobe-japan1",
        "adobe-gb1",
        "predefined-cmap",
    ] {
        assert!(has(f) >= 1, "no document with {f}");
    }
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

/// Lines written as table rows, split into trimmed cells.
fn pipe_rows(text: &str) -> Vec<Vec<String>> {
    text.lines()
        .filter(|l| l.contains(" | "))
        .map(|l| l.split('|').map(squeeze).collect())
        .collect()
}

#[test]
fn two_column_paper_tables_stay_in_their_column() {
    let docs = gold();
    let papers: Vec<&Doc> = docs
        .iter()
        .filter(|d| d.has("columns") && d.has("table"))
        .collect();
    assert!(!papers.is_empty());
    for d in papers {
        let text = ours(d);
        let s = score(d, &text);
        assert_eq!(
            s.table,
            Some(1.0),
            "{}: table rows missing:\n{text}",
            d.file
        );
        assert_eq!(s.order, 1.0, "{}: read out of order:\n{text}", d.file);
        // Only the expected rows are rows: no heading, prose or line number of the
        // other column joined a table.
        let expected: Vec<&Vec<String>> = d.tables.iter().flatten().collect();
        for row in pipe_rows(&text) {
            assert!(
                expected.contains(&&row),
                "{}: unexpected table row {row:?}:\n{text}",
                d.file
            );
        }
        if d.has("line-numbers") {
            let numbered = text
                .lines()
                .filter(|l| {
                    l.split_whitespace()
                        .any(|w| w.len() == 3 && w.bytes().all(|b| b.is_ascii_digit()))
                })
                .count();
            assert_eq!(
                numbered, 0,
                "{}: margin line numbers left in:\n{text}",
                d.file
            );
        }
    }
}

#[test]
fn figure_labels_are_not_tables() {
    let docs = gold();
    let figures: Vec<&Doc> = docs
        .iter()
        .filter(|d| !d.figure_labels.is_empty())
        .collect();
    assert!(!figures.is_empty());
    for d in figures {
        let text = ours(d);
        for row in pipe_rows(&text) {
            let label = row.iter().find(|c| d.figure_labels.contains(c));
            assert!(
                label.is_none(),
                "{}: figure label {label:?} read as a table cell in {row:?}:\n{text}",
                d.file
            );
        }
        assert_eq!(
            score(d, &text).table,
            Some(1.0),
            "{}: the real table was lost:\n{text}",
            d.file
        );
    }
}

#[test]
fn cjk_cid_fonts_and_predefined_cmaps_decode() {
    let docs = gold();
    let cjk: Vec<&Doc> = docs
        .iter()
        .filter(|d| {
            d.has("adobe-japan1")
                || d.has("adobe-gb1")
                || d.has("adobe-korea1")
                || d.has("predefined-cmap")
        })
        .collect();
    let all = cjk
        .iter()
        .map(|d| searchable(&d.bytes))
        .collect::<Vec<_>>()
        .concat();
    let contains = |n: &[u8]| all.windows(n.len()).any(|w| w == n);
    for needle in [
        &b"(Japan1)"[..],
        b"(GB1)",
        b"(Korea1)",
        b"/UniKS-UCS2-H",
        b"/UniJIS-UCS2-H",
        b"/UniGB-UCS2-H",
    ] {
        assert!(
            contains(needle),
            "gold set has no font with {}",
            String::from_utf8_lossy(needle)
        );
    }
    for d in cjk {
        let text = ours(d);
        let s = score(d, &text);
        assert!(
            s.text == 1.0 && s.order == 1.0,
            "{} decoded wrong:\n{text}",
            d.file
        );
    }
}

/// Every character of the text in one of the blocks that fold into unified ideographs.
fn unfolded(text: &str) -> Vec<char> {
    text.chars().filter(|c| matches!(c, '\u{2E80}'..='\u{2EFF}' | '\u{2F00}'..='\u{2FDF}' | '\u{F900}'..='\u{FAFF}' | '\u{2F800}'..='\u{2FA1F}')).collect()
}

#[test]
fn vertical_cmaps_read_columns_right_to_left() {
    let docs = gold();
    let vertical: Vec<&Doc> = docs.iter().filter(|d| d.has("vertical")).collect();
    assert!(
        vertical.len() >= 2,
        "only {} vertical documents",
        vertical.len()
    );
    let all = vertical
        .iter()
        .map(|d| searchable(&d.bytes))
        .collect::<Vec<_>>()
        .concat();
    for needle in [&b"/UniJIS-UCS2-V"[..], b"/UniGB-UCS2-V"] {
        assert!(
            all.windows(needle.len()).any(|w| w == needle),
            "gold set has no font with {}",
            String::from_utf8_lossy(needle)
        );
    }
    for d in vertical {
        let text = ours(d);
        let s = score(d, &text);
        assert!(
            s.text == 1.0 && s.order == 1.0,
            "{} read out of column order (text {:.2}, order {:.2}):\n{text}",
            d.file,
            s.text,
            s.order
        );
        // Each column is its own line: no column runs into the next one.
        for p in &d.order {
            assert!(
                text.lines().any(|l| squeeze(l) == squeeze(p)),
                "{}: {p:?} is not a line of its own:\n{text}",
                d.file
            );
        }
    }
}

#[test]
fn chrome_vertical_rl_reads_columns_right_to_left() {
    let docs = gold();
    let vertical: Vec<&Doc> = docs.iter().filter(|d| d.has("vertical-rl")).collect();
    assert!(
        vertical.len() >= 2,
        "only {} vertical-rl documents",
        vertical.len()
    );
    for d in vertical {
        // Chrome writes the columns with a horizontal CID font: no vertical CMap marks them.
        let raw = searchable(&d.bytes);
        let has = |n: &[u8]| raw.windows(n.len()).any(|w| w == n);
        assert!(has(b"Skia/PDF") && has(b"/Identity-H"), "{}", d.file);
        assert!(
            !has(b"/Identity-V") && !has(b"-UCS2-V") && !has(b"/WMode 1"),
            "{} uses a vertical CMap",
            d.file
        );
        let text = ours(d);
        let s = score(d, &text);
        assert!(
            s.text == 1.0 && s.order == 1.0,
            "{} read out of column order (text {:.2}, order {:.2}):\n{text}",
            d.file,
            s.text,
            s.order
        );
        // Each column is one line, never a character a line.
        for p in &d.order {
            assert!(
                text.lines().any(|l| squeeze(l) == squeeze(p)),
                "{}: {p:?} is not a line of its own:\n{text}",
                d.file
            );
        }
        assert!(
            text.lines()
                .filter(|l| l.trim().chars().count() == 1)
                .count()
                == 0,
            "{}: single-character lines left:\n{text}",
            d.file
        );
    }
}

#[test]
fn radicals_fold_to_unified_ideographs() {
    let docs = gold();
    let radicals: Vec<&Doc> = docs.iter().filter(|d| d.has("radicals")).collect();
    assert!(!radicals.is_empty());
    for d in &radicals {
        // The font really maps glyphs to radicals: its ToUnicode holds U+2F50 (⽐).
        let raw = searchable(&d.bytes);
        assert!(
            raw.windows(6).any(|w| w == b"<2F50>" || w == b"<2f50>"),
            "{}: no radical in the ToUnicode",
            d.file
        );
        let text = ours(d);
        assert!(
            text.contains('比') && text.contains('长'),
            "{}: '比' or '长' not found:\n{text}",
            d.file
        );
        assert_eq!(score(d, &text).text, 1.0, "{}: text lost:\n{text}", d.file);
    }
    for d in &docs {
        let text = ours(d);
        assert!(
            unfolded(&text).is_empty(),
            "{}: radicals left in: {:?}",
            d.file,
            unfolded(&text)
        );
    }
}

#[test]
fn chrome_vertical_rl_keeps_tate_chu_yoko_digits_and_drops_ruby() {
    let docs = gold();
    let docs: Vec<&Doc> = docs
        .iter()
        .filter(|d| d.has("tate-chu-yoko") && d.has("ruby"))
        .collect();
    assert!(
        docs.len() >= 2,
        "only {} tate-chu-yoko documents",
        docs.len()
    );
    for d in docs {
        assert!(!d.ruby.is_empty(), "{} lists no ruby", d.file);
        let text = ours(d);
        let s = score(d, &text);
        assert!(
            s.text == 1.0 && s.order == 1.0,
            "{} read out of column order (text {:.2}, order {:.2}):\n{text}",
            d.file,
            s.text,
            s.order
        );
        // Combined digits stay in their column's line, at their place in it.
        for p in &d.order {
            assert!(
                text.lines().any(|l| squeeze(l) == squeeze(p)),
                "{}: {p:?} is not a line of its own:\n{text}",
                d.file
            );
        }
        // No digit stands on a line of its own, outside every column.
        assert!(
            !text
                .lines()
                .any(|l| !l.trim().is_empty() && l.trim().chars().all(|c| c.is_ascii_digit())),
            "{}: digits fell out of their column:\n{text}",
            d.file
        );
        // Ruby never lands between body text: it is left out.
        for r in &d.ruby {
            assert!(
                !text.contains(r.as_str()),
                "{}: ruby {r:?} read into the text:\n{text}",
                d.file
            );
        }
    }
}

#[test]
fn chrome_horizontal_ruby_is_left_out() {
    let docs = gold();
    let docs: Vec<&Doc> = docs.iter().filter(|d| d.has("horizontal-ruby")).collect();
    // Over and under the line, and in Japanese, Korean (hangul over and under hanja) and
    // Chinese (pinyin in Latin letters, neutral-tone pinyin with no tone marks, and
    // Taiwanese bopomofo).
    for f in [
        "japanese",
        "korean",
        "chinese",
        "ruby-under",
        "pinyin",
        "neutral-tone",
        "bopomofo",
    ] {
        assert!(
            docs.iter().any(|d| d.has(f)),
            "no horizontal ruby document with {f}"
        );
    }
    for d in docs {
        assert!(!d.ruby.is_empty(), "{} lists no ruby", d.file);
        let text = ours(d);
        let s = score(d, &text);
        assert!(
            s.text == 1.0 && s.order == 1.0,
            "{} lost text or order (text {:.2}, order {:.2}):\n{text}",
            d.file,
            s.text,
            s.order
        );
        // Every body line comes out whole, base glyphs under long ruby included, and
        // nothing else is a line: ruby never stands as a line before the body.
        let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
        assert_eq!(lines, d.order, "{}:\n{text}", d.file);
        for r in &d.ruby {
            assert!(
                !text.contains(r.as_str()),
                "{}: ruby {r:?} read into the text:\n{text}",
                d.file
            );
        }
    }
}
