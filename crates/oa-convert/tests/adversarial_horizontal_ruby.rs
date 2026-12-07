//! Counterexamples to horizontal ruby (OA-77, fixed in OA-82), on a page Chrome printed
//! (`pdf-gold/src/horizontal-ruby-edges-ja.html`): five-kana ruby over one ideograph at
//! a line's start and end, and a small kanji chapter label right above a large heading.

use oa_convert::{convert_as, Format};

fn text() -> String {
    let pdf = include_bytes!("pdf-gold/chrome-horizontal-ruby-edges-ja.pdf");
    let doc = convert_as(pdf, Format::Pdf).expect("pdf converts");
    doc.segments
        .iter()
        .filter_map(|s| s.as_text())
        .collect::<Vec<_>>()
        .join("\n\n")
}

#[test]
fn long_ruby_at_line_edges_is_dropped_and_body_stays_unbroken() {
    let text = text();
    for ruby in ["こころざし", "やなぎ"] {
        assert!(
            !text.contains(ruby),
            "furigana {ruby:?} leaked into converted text:\n{text}"
        );
    }
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    for body in ["志を持って進む。", "これは志", "調査団は柳の木を見た。"] {
        assert!(lines.contains(&body), "body line {body:?} broken:\n{text}");
    }
}

#[test]
fn small_kanji_eyebrow_above_large_heading_is_not_dropped_as_ruby() {
    let text = text();
    let lines: Vec<&str> = text.lines().filter(|l| !l.trim().is_empty()).collect();
    assert_eq!(
        lines[..2],
        ["第三章", "河川の調査報告書"],
        "non-ruby 10pt kanji line above 24pt heading was dropped:\n{text}"
    );
}
