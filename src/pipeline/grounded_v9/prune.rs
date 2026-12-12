//! Mention review for `grounded_v9` (zero model calls).
//!
//! **Nested names.** A name the text only ever writes inside a longer extracted name is
//! part of that name, not a mention of its own: `Canada` in `Liberal Party of Canada`,
//! `인천` in `인천국제공항`. Named-entity annotation is flat (the longest name wins), so
//! such an entity is held, with the relations that need it. An entity the text also
//! writes on its own anywhere is kept.
//!
//! The rule only removes facts, so it can never add an unsupported one.

use std::collections::HashSet;

use crate::ir::{HeldFact, HeldReason, OntologyIR};
use crate::pipeline::grounded_v7::glean::entity_name;

#[derive(Debug, Default, Clone, Copy)]
pub struct PruneReport {
    /// Entities held because every mention sits inside a longer extracted name.
    pub nested: usize,
    /// Relations held with them.
    pub relations: usize,
}

/// Byte spans of every occurrence of `name` in `text`.
fn occurrences(text: &str, name: &str) -> Vec<(usize, usize)> {
    if name.is_empty() {
        return Vec::new();
    }
    text.match_indices(name)
        .map(|(i, m)| (i, i + m.len()))
        .collect()
}

/// Indices of entities whose every occurrence lies strictly inside an occurrence of
/// another entity's (longer) name. An entity the text never writes verbatim is left to
/// the earlier verifiers.
pub fn nested_entities(ir: &OntologyIR, text: &str) -> Vec<usize> {
    let spans: Vec<Vec<(usize, usize)>> = ir
        .entities
        .iter()
        .map(|e| {
            let mut s: Vec<(usize, usize)> = std::iter::once(entity_name(e))
                .chain(e.aliases.iter().cloned())
                .flat_map(|n| occurrences(text, n.trim()))
                .collect();
            s.sort_unstable();
            s.dedup();
            s
        })
        .collect();
    (0..spans.len())
        .filter(|&i| {
            !spans[i].is_empty()
                && spans[i].iter().all(|&(a, b)| {
                    spans.iter().enumerate().any(|(j, other)| {
                        j != i
                            && other
                                .iter()
                                .any(|&(oa, ob)| oa <= a && b <= ob && ob - oa > b - a)
                    })
                })
        })
        .collect()
}

pub fn apply(ir: &mut OntologyIR, text: &str) -> PruneReport {
    let mut report = PruneReport::default();
    let nested = nested_entities(ir, text);
    if nested.is_empty() {
        return report;
    }
    let names: std::collections::HashMap<String, String> = ir
        .entities
        .iter()
        .map(|e| (e.id.clone(), entity_name(e)))
        .collect();
    let dropped: HashSet<String> = nested.iter().map(|&i| ir.entities[i].id.clone()).collect();
    let mut held = Vec::new();
    for &i in &nested {
        let e = &ir.entities[i];
        held.push(HeldFact {
            ends: Default::default(),
            detail: None,
            kind: "entity".into(),
            fact_type: e.entity_type.clone(),
            name: entity_name(e),
            reason: HeldReason::InferredOnly,
            confidence: e.confidence,
            provenance: e.provenance.first().cloned(),
        });
    }
    report.nested = nested.len();
    ir.entities.retain(|e| !dropped.contains(&e.id));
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
        report.relations += 1;
        false
    });
    ir.held.extend(held);
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    fn ir(entities: serde_json::Value, relations: serde_json::Value) -> OntologyIR {
        serde_json::from_value(serde_json::json!({
            "meta": {"input_modality": "text", "schema_mode": "strict",
                     "extraction_strategy": "grounded_v9", "cache_hit": false,
                     "provider": "", "model_used": "", "elapsed_ms": 0},
            "schema": {}, "entities": entities, "relations": relations
        }))
        .unwrap()
    }

    #[test]
    fn holds_a_name_written_only_inside_a_longer_name() {
        let mut g = ir(
            serde_json::json!([
                {"id": "p", "type": "Organization", "properties": {"name": "Liberal Party of Canada"}},
                {"id": "c", "type": "Location", "properties": {"name": "Canada"}},
                {"id": "o", "type": "Location", "properties": {"name": "Ottawa"}}
            ]),
            serde_json::json!([
                {"id": "r1", "type": "LOCATED_IN", "source_id": "p", "target_id": "c"},
                {"id": "r2", "type": "LOCATED_IN", "source_id": "p", "target_id": "o"}
            ]),
        );
        let r = apply(&mut g, "She sat for the Liberal Party of Canada in Ottawa.");
        assert_eq!((r.nested, r.relations), (1, 1));
        let ids: Vec<&str> = g.entities.iter().map(|e| e.id.as_str()).collect();
        assert_eq!(ids, ["p", "o"]);
        assert_eq!(g.relations.len(), 1);
        assert_eq!(g.relations[0].target_id, "o");
        assert_eq!(g.held.len(), 2);
    }

    #[test]
    fn keeps_a_name_the_text_also_writes_on_its_own() {
        let mut g = ir(
            serde_json::json!([
                {"id": "p", "type": "Organization", "properties": {"name": "Liberal Party of Canada"}},
                {"id": "c", "type": "Location", "properties": {"name": "Canada"}},
                {"id": "a", "type": "Location", "properties": {"name": "인천국제공항"}},
                {"id": "i", "type": "Location", "properties": {"name": "인천"}, "aliases": ["인천시"]}
            ]),
            serde_json::json!([]),
        );
        let r = apply(
            &mut g,
            "The Liberal Party of Canada governs Canada. 인천국제공항은 인천시에 있다.",
        );
        assert_eq!(r.nested, 0);
        assert_eq!(g.entities.len(), 4);
    }

    #[test]
    fn leaves_names_the_text_never_writes_to_the_verifier() {
        let g = ir(
            serde_json::json!([
                {"id": "a", "type": "Person", "properties": {"name": "Ann Lee"}},
                {"id": "b", "type": "Person", "properties": {"name": "A. Lee"}}
            ]),
            serde_json::json!([]),
        );
        assert!(nested_entities(&g, "Ann Lee spoke.").is_empty());
    }
}
