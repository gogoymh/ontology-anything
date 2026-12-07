//! Counterexamples to pinyin ruby (OA-81, fixed in OA-84), on a page Chrome printed
//! (`pdf-gold/src/horizontal-ruby-pinyin-edges-zh.html`): short pinyin narrower than its
//! two ideographs, and capitalised pinyin for proper nouns and a line's first word.

use oa_convert::{convert_as, Format};

fn lines() -> (String, Vec<String>) {
    let pdf = include_bytes!("pdf-gold/chrome-horizontal-ruby-pinyin-edges-zh.pdf");
    let doc = convert_as(pdf, Format::Pdf).expect("pdf converts");
    let text = doc
        .segments
        .iter()
        .filter_map(|s| s.as_text())
        .collect::<Vec<_>>()
        .join("\n\n");
    let lines = text
        .lines()
        .filter(|l| !l.trim().is_empty())
        .map(str::to_owned)
        .collect();
    (text, lines)
}

#[test]
fn narrow_pinyin_over_two_hanzi_is_left_out() {
    let (text, lines) = lines();
    for ruby in ["āyí", "yìyì"] {
        assert!(
            !text.contains(ruby),
            "short pinyin ruby {ruby:?} leaked:\n{text}"
        );
    }
    for body in ["阿姨调查报告", "这是阿姨和意义的说明。"] {
        assert!(
            lines.iter().any(|l| l == body),
            "body line {body:?} broken:\n{text}"
        );
    }
}

#[test]
fn capitalized_pinyin_proper_noun_is_left_out() {
    let (text, lines) = lines();
    for ruby in ["Běijīng", "Shànghǎi", "Èr", "Àomén"] {
        assert!(
            !text.contains(ruby),
            "capitalised pinyin ruby {ruby:?} leaked:\n{text}"
        );
    }
    for body in ["北京和上海的天气很好。", "二月的澳门很暖和。"] {
        assert!(
            lines.iter().any(|l| l == body),
            "body line {body:?} broken:\n{text}"
        );
    }
}
