//! Deterministic evidence verifier.
//!
//! Text is compared after NFC, case folding, whitespace collapsing and punctuation
//! stripping, so `1,000` matches `1000` and `ACME  Corp.` matches `acme corp`. A name
//! is accepted when it occurs exactly in the cited evidence, then within a bounded edit
//! distance, then in an adjacent evidence unit. Anything else is rejected.

use unicode_normalization::UnicodeNormalization;

/// How a name was matched against its evidence. Feeds the confidence score.
#[derive(Debug, Clone, Copy, PartialEq, Eq, PartialOrd, Ord)]
pub enum MatchKind {
    Exact,
    Fuzzy,
    Neighbor,
}

impl MatchKind {
    pub fn quality(&self) -> f32 {
        match self {
            MatchKind::Exact => 1.0,
            MatchKind::Fuzzy => 0.8,
            MatchKind::Neighbor => 0.7,
        }
    }
}

/// Normalized text with a map from each normalized char back to its source char index.
#[derive(Debug, Clone)]
pub struct NormText {
    pub chars: Vec<char>,
    /// `origin[i]` = char index in the source string of normalized char `i`.
    pub origin: Vec<u32>,
}

impl NormText {
    pub fn as_string(&self) -> String {
        self.chars.iter().collect()
    }
}

fn fold_char(c: char, out: &mut Vec<char>) {
    for lc in c.to_lowercase() {
        out.push(lc);
    }
}

/// NFC + lowercase + punctuation removal + whitespace collapse, with an origin map.
pub fn normalize_with_map(s: &str) -> NormText {
    let src: Vec<char> = s.nfc().collect();
    let mut chars = Vec::with_capacity(src.len());
    let mut origin = Vec::with_capacity(src.len());
    let mut pending_space = false;
    let mut buf = Vec::with_capacity(4);
    for (idx, &c) in src.iter().enumerate() {
        let between_digits = idx > 0
            && src[idx - 1].is_ascii_digit()
            && src
                .get(idx + 1)
                .map(|n| n.is_ascii_digit())
                .unwrap_or(false);
        if c.is_alphanumeric() {
            if pending_space && !chars.is_empty() {
                chars.push(' ');
                origin.push(idx as u32);
            }
            pending_space = false;
            buf.clear();
            fold_char(c, &mut buf);
            for &lc in &buf {
                chars.push(lc);
                origin.push(idx as u32);
            }
        } else if (c == ',' || c == '.') && between_digits {
            // `1,000` == `1000`, `2.5` == `25`: digit grouping never splits a number.
        } else if c.is_whitespace() || is_separator_punct(c) {
            pending_space = true;
        }
        // Remaining punctuation (`.` after a word, `!`, `?`) is dropped without a gap.
    }
    chars.shrink_to_fit();
    origin.shrink_to_fit();
    NormText { chars, origin }
}

fn is_separator_punct(c: char) -> bool {
    matches!(
        c,
        '-' | '_'
            | '/'
            | '|'
            | '('
            | ')'
            | '['
            | ']'
            | '{'
            | '}'
            | ':'
            | ';'
            | '"'
            | '“'
            | '”'
            | '·'
            | '•'
            | '–'
            | '—'
            | '\u{3001}'
            | '\u{3002}'
            | '\''
            | '’'
            | ','
    )
}

pub fn normalize(s: &str) -> String {
    normalize_with_map(s).as_string()
}

/// Finds `needle` in `hay` (both normalized) on token boundaries for ASCII-alphanumeric
/// edges, so `Ann` does not match inside `Annual`. Returns the normalized start index.
pub fn find_exact(hay: &[char], needle: &[char]) -> Option<usize> {
    if needle.is_empty() || needle.len() > hay.len() {
        return None;
    }
    let first = needle[0];
    let mut i = 0;
    while i + needle.len() <= hay.len() {
        if hay[i] == first
            && hay[i..i + needle.len()] == *needle
            && boundary_ok(hay, i, i + needle.len())
        {
            return Some(i);
        }
        i += 1;
    }
    None
}

fn boundary_ok(hay: &[char], start: usize, end: usize) -> bool {
    let left_ok = start == 0
        || !(hay[start - 1].is_ascii_alphanumeric() && hay[start].is_ascii_alphanumeric());
    let right_ok = end >= hay.len()
        || !(hay[end].is_ascii_alphanumeric() && hay[end - 1].is_ascii_alphanumeric());
    left_ok && right_ok
}

/// Allowed edit distance for a normalized needle of `len` chars.
pub fn fuzzy_budget(len: usize) -> usize {
    match len {
        0..=4 => 0,
        5..=8 => 1,
        _ => (len / 8).min(3),
    }
}

/// Bounded Levenshtein: returns the distance when it is <= `max`, else `None`.
fn bounded_levenshtein(a: &[char], b: &[char], max: usize) -> Option<usize> {
    if a.len().abs_diff(b.len()) > max {
        return None;
    }
    let mut prev: Vec<usize> = (0..=b.len()).collect();
    let mut cur = vec![0usize; b.len() + 1];
    for i in 1..=a.len() {
        cur[0] = i;
        let mut row_min = cur[0];
        for j in 1..=b.len() {
            let cost = if a[i - 1] == b[j - 1] { 0 } else { 1 };
            cur[j] = (prev[j] + 1).min(cur[j - 1] + 1).min(prev[j - 1] + cost);
            row_min = row_min.min(cur[j]);
        }
        if row_min > max {
            return None;
        }
        std::mem::swap(&mut prev, &mut cur);
    }
    (prev[b.len()] <= max).then_some(prev[b.len()])
}

/// Best fuzzy window of `needle` in `hay` within the edit budget. Returns (start, end).
pub fn find_fuzzy(hay: &[char], needle: &[char]) -> Option<(usize, usize)> {
    let budget = fuzzy_budget(needle.len());
    if budget == 0 || hay.is_empty() {
        return None;
    }
    let mut best: Option<(usize, usize, usize)> = None;
    for start in 0..hay.len() {
        if start > 0 && hay[start - 1] != ' ' {
            continue; // windows start on token boundaries
        }
        for len in needle.len().saturating_sub(budget)..=(needle.len() + budget) {
            let end = start + len;
            if len == 0 || end > hay.len() {
                continue;
            }
            if end < hay.len() && hay[end] != ' ' {
                continue;
            }
            if let Some(d) = bounded_levenshtein(&hay[start..end], needle, budget) {
                if best.map(|b| d < b.2).unwrap_or(true) {
                    best = Some((start, end, d));
                }
            }
        }
    }
    best.map(|(s, e, _)| (s, e))
}

/// Result of matching a name against one or more evidence units.
#[derive(Debug, Clone)]
pub struct NameMatch {
    pub kind: MatchKind,
    /// Index into the unit list that held the match.
    pub unit: usize,
    /// Char range in that unit's source text.
    pub char_start: usize,
    pub char_end: usize,
    /// The matched source text (used as the grounded surface form).
    pub surface: String,
}

/// An evidence unit: a sentence, OCR line or transcript segment.
#[derive(Debug, Clone)]
pub struct Unit {
    pub text: String,
    pub norm: NormText,
}

impl Unit {
    pub fn new(text: impl Into<String>) -> Self {
        let text = text.into();
        let norm = normalize_with_map(&text);
        Self { text, norm }
    }
}

fn source_span(unit: &Unit, ns: usize, ne: usize) -> (usize, usize, String) {
    let cs = unit.norm.origin[ns] as usize;
    let ce = unit.norm.origin[ne - 1] as usize + 1;
    let surface: String = unit.text.chars().skip(cs).take(ce - cs).collect();
    (cs, ce, surface)
}

/// Matches `name` in the cited units, then fuzzy in the cited units, then exact in the
/// neighbors of the cited units (`neighbors` lists unit indices adjacent to the citation).
pub fn match_name(
    units: &[Unit],
    cited: &[usize],
    neighbors: &[usize],
    name: &str,
) -> Option<NameMatch> {
    let needle = normalize(name).chars().collect::<Vec<_>>();
    if needle.is_empty() {
        return None;
    }
    for &u in cited {
        let unit = units.get(u)?;
        if let Some(ns) = find_exact(&unit.norm.chars, &needle) {
            let (cs, ce, surface) = source_span(unit, ns, ns + needle.len());
            return Some(NameMatch {
                kind: MatchKind::Exact,
                unit: u,
                char_start: cs,
                char_end: ce,
                surface,
            });
        }
    }
    for &u in cited {
        let unit = &units[u];
        if let Some((ns, ne)) = find_fuzzy(&unit.norm.chars, &needle) {
            let (cs, ce, surface) = source_span(unit, ns, ne);
            return Some(NameMatch {
                kind: MatchKind::Fuzzy,
                unit: u,
                char_start: cs,
                char_end: ce,
                surface,
            });
        }
    }
    for &u in neighbors {
        let Some(unit) = units.get(u) else { continue };
        if let Some(ns) = find_exact(&unit.norm.chars, &needle) {
            let (cs, ce, surface) = source_span(unit, ns, ns + needle.len());
            return Some(NameMatch {
                kind: MatchKind::Neighbor,
                unit: u,
                char_start: cs,
                char_end: ce,
                surface,
            });
        }
    }
    None
}

/// True when the normalized `name` occurs anywhere in `units` (used to detect implied facts).
pub fn appears_anywhere(units: &[Unit], name: &str) -> bool {
    let needle: Vec<char> = normalize(name).chars().collect();
    !needle.is_empty()
        && units
            .iter()
            .any(|u| find_exact(&u.norm.chars, &needle).is_some())
}

/// Number of units that mention `name` exactly.
pub fn mention_count(units: &[Unit], name: &str) -> usize {
    let needle: Vec<char> = normalize(name).chars().collect();
    if needle.is_empty() {
        return 0;
    }
    units
        .iter()
        .filter(|u| find_exact(&u.norm.chars, &needle).is_some())
        .count()
}

/// Splits text into sentence units with their char offsets in `text`.
pub fn split_sentences(text: &str) -> Vec<(usize, usize)> {
    let chars: Vec<char> = text.chars().collect();
    let mut out = Vec::new();
    let mut start = 0usize;
    let mut i = 0usize;
    while i < chars.len() {
        let c = chars[i];
        let end_here = match c {
            '\n' => true,
            '.' | '!' | '?' | '。' | '？' | '！' => {
                // `3.5` or `v1.2` are not sentence ends.
                let next = chars.get(i + 1).copied();
                let prev = if i > 0 {
                    chars.get(i - 1).copied()
                } else {
                    None
                };
                !(c == '.'
                    && prev.map(|p| p.is_ascii_digit()).unwrap_or(false)
                    && next.map(|n| n.is_ascii_digit()).unwrap_or(false))
                    && next.map(|n| n.is_whitespace()).unwrap_or(true)
            }
            _ => false,
        };
        if end_here {
            push_trimmed(&chars, start, i + 1, &mut out);
            start = i + 1;
        }
        i += 1;
    }
    push_trimmed(&chars, start, chars.len(), &mut out);
    out
}

fn push_trimmed(chars: &[char], mut s: usize, mut e: usize, out: &mut Vec<(usize, usize)>) {
    while s < e && chars[s].is_whitespace() {
        s += 1;
    }
    while e > s && chars[e - 1].is_whitespace() {
        e -= 1;
    }
    if e > s && chars[s..e].iter().any(|c| c.is_alphanumeric()) {
        out.push((s, e));
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn normalization_handles_case_space_numbers_and_nfc() {
        assert_eq!(normalize("  ACME   Corp. "), "acme corp");
        assert_eq!(normalize("1,000 units"), "1000 units");
        // Decomposed Hangul (NFD) equals precomposed.
        let nfd: String = "김철수".nfd().collect();
        assert_eq!(normalize(&nfd), normalize("김철수"));
    }

    #[test]
    fn exact_match_respects_ascii_token_boundaries() {
        let hay: Vec<char> = normalize("Annual report by Ann Lee").chars().collect();
        let needle: Vec<char> = normalize("Ann").chars().collect();
        let at = find_exact(&hay, &needle).unwrap();
        assert_eq!(hay[at..at + 3].iter().collect::<String>(), "ann");
        assert!(at > 0);
        // Korean particles attach to names without a space and must still match.
        let ko: Vec<char> = normalize("김철수가 설계했다").chars().collect();
        assert!(find_exact(&ko, &normalize("김철수").chars().collect::<Vec<_>>()).is_some());
    }

    #[test]
    fn fuzzy_match_is_bounded() {
        let units = vec![Unit::new("Dr. Mina Parkk joined Lumen Labs in 2021.")];
        let m = match_name(&units, &[0], &[], "Mina Park").unwrap();
        assert_eq!(m.kind, MatchKind::Fuzzy);
        assert!(match_name(&units, &[0], &[], "Totally Different").is_none());
    }

    #[test]
    fn neighbor_match_only_when_cited_fails() {
        let units = vec![
            Unit::new("Mina Park joined Lumen Labs."),
            Unit::new("She leads Aurora."),
        ];
        let m = match_name(&units, &[1], &[0], "Mina Park").unwrap();
        assert_eq!(m.kind, MatchKind::Neighbor);
        assert_eq!(m.surface, "Mina Park");
    }

    #[test]
    fn sentences_keep_decimals_together() {
        let text = "Version 2.5 shipped. Next is 3.0!\nDone";
        let spans = split_sentences(text);
        assert_eq!(spans.len(), 3);
        let first: String = text
            .chars()
            .skip(spans[0].0)
            .take(spans[0].1 - spans[0].0)
            .collect();
        assert_eq!(first, "Version 2.5 shipped.");
    }
}
