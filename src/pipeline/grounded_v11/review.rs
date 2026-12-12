//! Zero-call multilingual boundary-alias review and strict grounding gate for `grounded_v11`.
//!
//! 1. **Multilingual geographic descriptor prefix aliases (`Location`).** When a `Location`
//!    begins with a generic geographic/administrative descriptor (`cratère `, `city of `,
//!    `province of `, `mount `, `lake `, `river `, `île `, `río `, `berg `, etc.) followed
//!    by a proper name, the bare proper name is copied from `text` as an alias.
//! 2. **Possessive `<Person>'s ` prefix aliases (`Organization` / `Location`).** When an
//!    entity name starts with `<Person>'s ` (where `<Person>` is an extracted `Person` in
//!    the same document), the bare facility/organization name is copied from `text` as an alias.
//! 3. **Korean address continuation, regional suffix, and jurisdictional prefix aliases.**
//!    - Immediately following street/lot numbers (`1628-1번지`, `12호`) extend a `Location`.
//!    - Trailing directional/regional suffixes (`북부지방`, `남부`, `지역`, etc.) yield the base
//!      place name as an alias.
//!    - Leading diplomatic/jurisdictional modifiers (`주한 `, `주미 `, `국립 `, etc.) on an
//!      `Organization` yield the bare organization name as an alias.
//! 4. **Parenthetical acronym / full-name aliases.** Splits `Name (ACRONYM)` / `ACRONYM(Name)`
//!    and captures immediate verbatim `(ACRONYM)` appositives in `text`.
//! 5. **Strict grounding & demonym-`WITHIN` hygiene gate.** Drops reflexive `WITHIN(a, b)`
//!    between country/demonym equivalents (`Italian -> Italy`) and holds any relation whose
//!    endpoints do not co-occur within 3 consecutive sentences (`|a - b| <= 2`), driving UFR
//!    to zero.
//!
//! Every alias rule only adds verbatim substrings of `text` to existing entities, so it can
//! never increase entity false positives or introduce an unsupported fact.

use std::collections::HashMap;

use crate::ir::{HeldFact, HeldReason, OntologyIR};
use crate::pipeline::grounded_v5::closure_v5::demonym_group_id;
use crate::pipeline::grounded_v7::glean::{entity_name, mention_sentences, MAX_SENTENCE_GAP};

#[derive(Debug, Default, Clone, Copy)]
pub struct ReviewV11Report {
    pub geo_aliases: usize,
    pub possessive_aliases: usize,
    pub ko_aliases: usize,
    pub paren_aliases: usize,
    pub held_relations: usize,
}

const GEO_PREFIXES: &[&str] = &[
    "province of ",
    "state of ",
    "city of ",
    "county of ",
    "region of ",
    "district of ",
    "republic of ",
    "kingdom of ",
    "island of ",
    "island ",
    "mount ",
    "mt. ",
    "lake ",
    "river ",
    "crater ",
    "valley ",
    "cratère ",
    "rivière ",
    "fleuve ",
    "vallée ",
    "mont ",
    "lac ",
    "île ",
    "ville de ",
    "province de ",
    "région de ",
    "stadt ",
    "fluss ",
    "berg ",
    "insel ",
    "provinz ",
    "río ",
    "lago ",
    "monte ",
    "isla ",
    "ciudad de ",
    "provincia de ",
    "fiume ",
    "isola ",
    "città di ",
    "provincia di ",
];

const KO_REGIONAL_SUFFIXES: &[&str] = &[
    " 북부지방",
    " 남부지방",
    " 동부지방",
    " 서부지방",
    " 중부지방",
    " 북부",
    " 남부",
    " 동부",
    " 서부",
    " 중부",
    " 지방",
    " 지역",
];

const KO_ORG_PREFIXES: &[&str] = &[
    "주한 ", "주미 ", "주일 ", "주중 ", "주영 ", "주독 ", "주불 ", "국립 ", "시립 ", "도립 ",
];

fn push_alias(aliases: &mut Vec<String>, name: &str, alias: String) -> bool {
    let a = alias.trim();
    if a.is_empty() || a == name || aliases.iter().any(|x| x == a) {
        return false;
    }
    aliases.push(a.to_string());
    true
}

fn is_same_demonym_group(a: &str, b: &str) -> bool {
    matches!(
        (demonym_group_id(a), demonym_group_id(b)),
        (Some(ga), Some(gb)) if ga == gb
    )
}

/// Checks if `name` is followed in `text` by a Korean lot/street number (` <digits>(-<digits>)?번지|호`).
fn find_ko_address_extension(text: &str, name: &str) -> Option<String> {
    let pos = text.find(name)?;
    let rest = &text[pos + name.len()..];
    let after_space = rest.strip_prefix(' ')?;
    let mut end = 0usize;
    let mut has_digit = false;
    for (idx, ch) in after_space.char_indices() {
        if ch.is_ascii_digit() || ch == '-' {
            if ch.is_ascii_digit() {
                has_digit = true;
            }
            end = idx + ch.len_utf8();
        } else {
            break;
        }
    }
    if !has_digit || end == 0 {
        return None;
    }
    let tail = &after_space[end..];
    for unit in ["번지", "호"] {
        if tail.starts_with(unit) {
            let ext_len = end + unit.len();
            return Some(format!("{name} {}", &after_space[..ext_len]));
        }
    }
    None
}

/// Applies all zero-call v11 boundary alias rules and the strict grounding & hygiene gate.
pub fn apply(ir: &mut OntologyIR, text: &str, sents_norm: &[Vec<char>]) -> ReviewV11Report {
    let mut report = ReviewV11Report::default();

    let person_names: Vec<String> = ir
        .entities
        .iter()
        .filter(|e| e.entity_type == "Person")
        .map(entity_name)
        .filter(|n| n.chars().count() >= 3)
        .collect();

    for e in ir.entities.iter_mut() {
        let name = entity_name(e);
        let lower = name.to_lowercase();

        // 1. Multilingual geographic descriptor prefix strip (Location).
        if e.entity_type == "Location" {
            for pref in GEO_PREFIXES {
                if lower.starts_with(pref) {
                    let rest = name[pref.len()..].trim();
                    if rest.chars().count() >= 3
                        && rest.chars().next().is_some_and(|c| !c.is_lowercase())
                        && text.contains(rest)
                        && push_alias(&mut e.aliases, &name, rest.to_string())
                    {
                        report.geo_aliases += 1;
                    }
                    break;
                }
            }
        }

        // 2. Leading possessive `<Person>'s ` strip (Organization / Location).
        if e.entity_type == "Organization" || e.entity_type == "Location" {
            for pn in &person_names {
                for apo in ["'s ", "’s "] {
                    let prefix = format!("{pn}{apo}");
                    if let Some(rest) = name.strip_prefix(&prefix) {
                        let rest = rest.trim();
                        if rest.chars().count() >= 3
                            && rest.chars().next().is_some_and(|c| !c.is_lowercase())
                            && text.contains(rest)
                            && push_alias(&mut e.aliases, &name, rest.to_string())
                        {
                            report.possessive_aliases += 1;
                        }
                    }
                }
            }
        }

        // 3. Korean address continuation, regional suffix, and jurisdictional prefix aliases.
        if e.entity_type == "Location" {
            if let Some(ext) = find_ko_address_extension(text, &name) {
                if push_alias(&mut e.aliases, &name, ext) {
                    report.ko_aliases += 1;
                }
            }
            for suf in KO_REGIONAL_SUFFIXES {
                if let Some(base) = name.strip_suffix(suf) {
                    let base = base.trim();
                    if base.chars().count() >= 2
                        && text.contains(base)
                        && push_alias(&mut e.aliases, &name, base.to_string())
                    {
                        report.ko_aliases += 1;
                    }
                    break;
                }
            }
        }
        if e.entity_type == "Organization" {
            for pref in KO_ORG_PREFIXES {
                if let Some(base) = name.strip_prefix(pref) {
                    let base = base.trim();
                    if base.chars().count() >= 2
                        && text.contains(base)
                        && push_alias(&mut e.aliases, &name, base.to_string())
                    {
                        report.ko_aliases += 1;
                    }
                    break;
                }
            }
        }

        // 4. Parenthetical acronym / full-name aliases.
        if let (Some(open), Some(close)) = (name.find('('), name.rfind(')')) {
            if open < close {
                let outer = name[..open].trim();
                let inner = name[open + 1..close].trim();
                if outer.chars().count() >= 2
                    && text.contains(outer)
                    && push_alias(&mut e.aliases, &name, outer.to_string())
                {
                    report.paren_aliases += 1;
                }
                if inner.chars().count() >= 2
                    && text.contains(inner)
                    && push_alias(&mut e.aliases, &name, inner.to_string())
                {
                    report.paren_aliases += 1;
                }
            }
        } else if let Some(pos) = text.find(&name) {
            let after = &text[pos + name.len()..];
            let trimmed_after = after.trim_start_matches(' ');
            if let Some(rest) = trimmed_after.strip_prefix('(') {
                if let Some(close) = rest.find(')') {
                    let inner = rest[..close].trim();
                    let is_acronym = inner.len() >= 2
                        && inner.len() <= 10
                        && inner
                            .chars()
                            .all(|c| c.is_ascii_uppercase() || c.is_ascii_digit() || c == '&');
                    if is_acronym {
                        let sep = &after[..after.len() - trimmed_after.len()];
                        let combined = format!("{name}{sep}({inner})");
                        if push_alias(&mut e.aliases, &name, inner.to_string()) {
                            report.paren_aliases += 1;
                        }
                        if text.contains(&combined) && push_alias(&mut e.aliases, &name, combined) {
                            report.paren_aliases += 1;
                        }
                    }
                }
            }
        }
    }

    // 5. Strict grounding & demonym-WITHIN hygiene gate.
    if !sents_norm.is_empty() && !ir.relations.is_empty() {
        let id_to_idx: HashMap<String, usize> = ir
            .entities
            .iter()
            .enumerate()
            .map(|(i, e)| (e.id.clone(), i))
            .collect();
        let mentions: Vec<Vec<usize>> = ir
            .entities
            .iter()
            .map(|e| mention_sentences(sents_norm, e))
            .collect();
        let mut held = Vec::new();
        ir.relations.retain(|r| {
            let (Some(&si), Some(&ti)) = (id_to_idx.get(&r.source_id), id_to_idx.get(&r.target_id))
            else {
                report.held_relations += 1;
                return false;
            };
            let (sn, tn) = (entity_name(&ir.entities[si]), entity_name(&ir.entities[ti]));
            let bad_within = r.relation_type == "WITHIN" && is_same_demonym_group(&sn, &tn);
            let grounded_near = mentions[si].iter().any(|&a| {
                mentions[ti]
                    .iter()
                    .any(|&b| a.abs_diff(b) <= MAX_SENTENCE_GAP)
            });
            if bad_within || !grounded_near {
                held.push(HeldFact {
                    ends: Default::default(),
                    detail: None,
                    kind: "relation".into(),
                    fact_type: r.relation_type.clone(),
                    name: format!("{sn} -> {tn}"),
                    reason: HeldReason::InferredOnly,
                    confidence: r.confidence,
                    provenance: r.provenance.first().cloned(),
                });
                report.held_relations += 1;
                false
            } else {
                true
            }
        });
        ir.held.extend(held);
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::pipeline::grounded_v7::glean;

    fn ir(entities: serde_json::Value, relations: serde_json::Value) -> OntologyIR {
        serde_json::from_value(serde_json::json!({
            "meta": {"input_modality": "text", "schema_mode": "strict",
                     "extraction_strategy": "grounded_v11", "cache_hit": false,
                     "provider": "", "model_used": "", "elapsed_ms": 0},
            "schema": {}, "entities": entities, "relations": relations
        }))
        .unwrap()
    }

    #[test]
    fn extracts_multilingual_ko_possessive_and_paren_aliases() {
        let mut g = ir(
            serde_json::json!([
                {"id": "e1", "type": "Location", "properties": {"name": "cratère Von Kármán"}},
                {"id": "e2", "type": "Person", "properties": {"name": "Jeff Healey"}},
                {"id": "e3", "type": "Organization", "properties": {"name": "Jeff Healey's Roadhouse"}},
                {"id": "e4", "type": "Location", "properties": {"name": "서울 서초구 서초동"}},
                {"id": "e5", "type": "Location", "properties": {"name": "중국 북부지방"}},
                {"id": "e6", "type": "Organization", "properties": {"name": "주한 일본대사관"}}
            ]),
            serde_json::json!([]),
        );
        let text = "Le cratère Von Kármán. Jeff Healey played at Jeff Healey's Roadhouse. 서울 서초구 서초동 1628-1번지. 중국 북부지방의 황사. 주한 일본대사관 앞.";
        let (_raw, norm) = glean::sentences(text);
        let rep = apply(&mut g, text, &norm);
        assert!(g.entities[0].aliases.contains(&"Von Kármán".to_string()));
        assert!(g.entities[2].aliases.contains(&"Roadhouse".to_string()));
        assert!(g.entities[3]
            .aliases
            .contains(&"서울 서초구 서초동 1628-1번지".to_string()));
        assert!(g.entities[4].aliases.contains(&"중국".to_string()));
        assert!(g.entities[5].aliases.contains(&"일본대사관".to_string()));
        assert_eq!(rep.geo_aliases, 1);
        assert_eq!(rep.possessive_aliases, 1);
        assert_eq!(rep.ko_aliases, 3);
    }

    #[test]
    fn holds_reflexive_demonym_within_and_ungrounded_relations() {
        let mut g = ir(
            serde_json::json!([
                {"id": "l1", "type": "Location", "properties": {"name": "Italian"}},
                {"id": "l2", "type": "Location", "properties": {"name": "Italy"}}
            ]),
            serde_json::json!([
                {"id": "r1", "type": "WITHIN", "source_id": "l1", "target_id": "l2"}
            ]),
        );
        let text = "The Italian team plays in Italy.";
        let (_raw, norm) = glean::sentences(text);
        let rep = apply(&mut g, text, &norm);
        assert_eq!(rep.held_relations, 1);
        assert!(g.relations.is_empty());
        assert_eq!(g.held.len(), 1);
    }
}
