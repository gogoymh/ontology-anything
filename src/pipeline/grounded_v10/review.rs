//! General zero-call mention review for `grounded_v10`.
//!
//! 1. **Pronoun-only entities (all types).** `grounded_v6` holds pronoun-only `Person`
//!    entities; `grounded_v10` extends the rule to any entity type (`Project: "그"`, etc.)
//!    along with its incident relations.
//! 2. **Leading title aliases (`Person`).** When a `Person` name begins with a common
//!    leading title/role (`Engineer Ingrid Holm`, `Dr. Jane Smith`, `President Lincoln`),
//!    the bare name is copied from the source text as an alias.
//! 3. **Stacked place/org prefix aliases (all scripts).** When an extracted `Location` or
//!    `Organization` is immediately preceded in the text by another extracted `Location`
//!    or `Organization` (or one of its whitespace-separated tokens, such as `수원` from
//!    `경기 수원` before `팔달산`, or `U.S.` before `Air Force Institute of Technology`),
//!    the combined span is copied from the text as an alias.
//!
//! Every rule only removes facts or adds verbatim substrings of `text`, so it can never
//! introduce an unsupported fact.

use std::collections::{HashMap, HashSet};

use crate::ir::{HeldFact, HeldReason, OntologyIR};
use crate::pipeline::grounded_v4::closure::is_pronoun_alias;
use crate::pipeline::grounded_v7::glean::entity_name;

#[derive(Debug, Default, Clone, Copy)]
pub struct ReviewReport {
    pub pronouns_held: usize,
    pub held_relations: usize,
    pub leading_titles: usize,
    pub stacked: usize,
}

/// Common leading titles and roles written before a person's name.
/// Multi-word prefixes come before single-word ones.
const LEADING_TITLES: &[&str] = &[
    "prime minister ",
    "vice president ",
    "chief executive ",
    "chief technology ",
    "managing director ",
    "senior engineer ",
    "lead engineer ",
    "staff engineer ",
    "principal engineer ",
    "software engineer ",
    "engineer ",
    "director ",
    "professor ",
    "prof. ",
    "prof ",
    "doctor ",
    "dr. ",
    "dr ",
    "president ",
    "senator ",
    "sen. ",
    "governor ",
    "gov. ",
    "representative ",
    "rep. ",
    "secretary ",
    "minister ",
    "chancellor ",
    "mayor ",
    "general ",
    "gen. ",
    "colonel ",
    "col. ",
    "captain ",
    "capt. ",
    "commander ",
    "admiral ",
    "major ",
    "lieutenant ",
    "sergeant ",
    "judge ",
    "justice ",
    "chief ",
    "ceo ",
    "cto ",
    "cfo ",
    "coo ",
    "king ",
    "queen ",
    "prince ",
    "princess ",
    "emperor ",
    "pope ",
    "saint ",
    "st. ",
    "sir ",
    "lord ",
    "lady ",
    "mr. ",
    "mrs. ",
    "ms. ",
    "miss ",
];

/// Strips one leading title from `name` (case-insensitive) when what remains is a non-empty
/// personal name.
pub fn strip_leading_title(name: &str) -> Option<String> {
    let trimmed = name.trim();
    let lower = trimmed.to_lowercase();
    for title in LEADING_TITLES {
        if lower.starts_with(title) {
            let rest = trimmed[title.len()..].trim();
            if rest.chars().count() >= 2 && rest.chars().any(char::is_alphabetic) {
                return Some(rest.to_string());
            }
        }
    }
    None
}

fn push_alias(aliases: &mut Vec<String>, name: &str, alias: String) -> bool {
    if alias == name || aliases.iter().any(|a| a == &alias) {
        return false;
    }
    aliases.push(alias);
    true
}

/// True when `needle` appears in `text` at a word boundary (neither preceded nor followed
/// by an alphanumeric character of the same script).
fn has_bounded_occurrence(text: &str, needle: &str) -> bool {
    if needle.is_empty() {
        return false;
    }
    let mut from = 0;
    while let Some(pos) = text[from..].find(needle) {
        let start = from + pos;
        let end = start + needle.len();
        let before_ok = text[..start]
            .chars()
            .next_back()
            .map(|c| !c.is_alphanumeric())
            .unwrap_or(true);
        let after_ok = text[end..]
            .chars()
            .next()
            .map(|c| !c.is_alphanumeric() || is_ko_particle_start(c))
            .unwrap_or(true);
        if before_ok && after_ok {
            return true;
        }
        from = start + needle.chars().next().map(char::len_utf8).unwrap_or(1);
    }
    false
}

fn is_ko_particle_start(c: char) -> bool {
    matches!(
        c,
        '은' | '는' | '이' | '가' | '을' | '를' | '의' | '에' | '도' | '와' | '과' | '로' | '만'
    )
}

pub fn apply(ir: &mut OntologyIR, text: &str) -> ReviewReport {
    let mut report = ReviewReport::default();

    // 1. Hold pronoun-only entities of ANY type, together with their incident relations.
    let names: HashMap<String, String> = ir
        .entities
        .iter()
        .map(|e| (e.id.clone(), entity_name(e)))
        .collect();
    let mut dropped: HashSet<String> = HashSet::new();
    let mut held: Vec<HeldFact> = Vec::new();
    ir.entities.retain(|e| {
        let name = entity_name(e);
        if is_pronoun_alias(&name) {
            dropped.insert(e.id.clone());
            held.push(HeldFact {
                ends: Default::default(),
                detail: None,
                kind: "entity".into(),
                fact_type: e.entity_type.clone(),
                name,
                reason: HeldReason::InferredOnly,
                confidence: e.confidence,
                provenance: e.provenance.first().cloned(),
            });
            false
        } else {
            true
        }
    });
    report.pronouns_held = dropped.len();
    if !dropped.is_empty() {
        ir.relations.retain(|r| {
            if !dropped.contains(&r.source_id) && !dropped.contains(&r.target_id) {
                return true;
            }
            held.push(HeldFact {
                ends: Default::default(),
                detail: None,
                kind: "relation".into(),
                fact_type: r.relation_type.clone(),
                name: format!(
                    "{} -> {}",
                    names
                        .get(&r.source_id)
                        .map(String::as_str)
                        .unwrap_or_default(),
                    names
                        .get(&r.target_id)
                        .map(String::as_str)
                        .unwrap_or_default()
                ),
                reason: HeldReason::InferredOnly,
                confidence: r.confidence,
                provenance: r.provenance.first().cloned(),
            });
            report.held_relations += 1;
            false
        });
        ir.held.extend(held);
    }

    // 2. Leading title aliases for Person entities.
    for e in ir.entities.iter_mut() {
        if e.entity_type != "Person" {
            continue;
        }
        let name = entity_name(e);
        if let Some(bare) = strip_leading_title(&name) {
            if text.contains(bare.as_str()) && push_alias(&mut e.aliases, &name, bare) {
                report.leading_titles += 1;
            }
        }
    }

    // 3. General stacked place/org prefix aliases across all scripts.
    let mut prefixes: Vec<String> = Vec::new();
    let mut seen_prefix: HashSet<String> = HashSet::new();
    for e in &ir.entities {
        if e.entity_type != "Location" && e.entity_type != "Organization" {
            continue;
        }
        let n = entity_name(e);
        if n.chars().count() >= 2 && seen_prefix.insert(n.clone()) {
            prefixes.push(n.clone());
        }
        for tok in n.split_whitespace() {
            if tok.chars().count() >= 2 && seen_prefix.insert(tok.to_string()) {
                prefixes.push(tok.to_string());
            }
        }
    }
    let cur_names: Vec<String> = ir.entities.iter().map(entity_name).collect();
    for (e, name) in ir.entities.iter_mut().zip(&cur_names) {
        if e.entity_type != "Location" && e.entity_type != "Organization" {
            continue;
        }
        for p in &prefixes {
            if p == name || name.starts_with(p.as_str()) {
                continue;
            }
            let stacked = format!("{p} {name}");
            if has_bounded_occurrence(text, &stacked) && push_alias(&mut e.aliases, name, stacked) {
                report.stacked += 1;
            }
            // Also check dotted initialism variant (`U.S` -> `U.S.`)
            if !p.ends_with('.') && p.chars().all(|c| c.is_ascii_uppercase() || c == '.') {
                let dotted = format!("{p}. {name}");
                if has_bounded_occurrence(text, &dotted) && push_alias(&mut e.aliases, name, dotted)
                {
                    report.stacked += 1;
                }
            }
        }
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ir(entities: serde_json::Value, relations: serde_json::Value) -> OntologyIR {
        serde_json::from_value(serde_json::json!({
            "meta": {"input_modality": "text", "schema_mode": "strict",
                     "extraction_strategy": "grounded_v10", "cache_hit": false,
                     "provider": "", "model_used": "", "elapsed_ms": 0},
            "schema": {}, "entities": entities, "relations": relations
        }))
        .unwrap()
    }

    #[test]
    fn strips_leading_titles_and_holds_non_person_pronouns() {
        let mut g = ir(
            serde_json::json!([
                {"id": "p", "type": "Person", "properties": {"name": "Engineer Ingrid Holm"}},
                {"id": "x", "type": "Project", "properties": {"name": "그"}}
            ]),
            serde_json::json!([
                {"id": "r1", "type": "LEADS", "source_id": "p", "target_id": "x"}
            ]),
        );
        let r = apply(
            &mut g,
            "Engineer Ingrid Holm leads the project. 그는 그것을 맡았다.",
        );
        assert_eq!(r.pronouns_held, 1);
        assert_eq!(r.held_relations, 1);
        assert_eq!(r.leading_titles, 1);
        assert_eq!(g.entities.len(), 1);
        assert_eq!(g.entities[0].aliases, vec!["Ingrid Holm"]);
        assert!(g.relations.is_empty());
    }

    #[test]
    fn adds_stacked_place_and_org_aliases_across_scripts() {
        let mut g = ir(
            serde_json::json!([
                {"id": "a", "type": "Location", "properties": {"name": "경기 수원"}},
                {"id": "b", "type": "Location", "properties": {"name": "팔달산"}},
                {"id": "c", "type": "Location", "properties": {"name": "U.S"}},
                {"id": "d", "type": "Organization", "properties": {"name": "Air Force Institute of Technology"}}
            ]),
            serde_json::json!([]),
        );
        let r = apply(
            &mut g,
            "경기 수원 팔달산에서. The U.S. Air Force Institute of Technology opened.",
        );
        assert!(g.entities[1].aliases.contains(&"수원 팔달산".to_string()));
        assert!(g.entities[3]
            .aliases
            .contains(&"U.S. Air Force Institute of Technology".to_string()));
        assert!(r.stacked >= 2);
    }
}
