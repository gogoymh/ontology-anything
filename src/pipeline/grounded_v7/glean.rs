//! Document-level relation gleaning for `grounded_v7`.
//!
//! One extra model call per short prose document (one that fits a single v5 batch). The
//! model sees the numbered sentences, the verified entities and relations, and lists only
//! the relations that are missing: mostly document-level facts such as a place's state or
//! country, an organization's country, or a nationality given by an adjective.
//!
//! Rust accepts an answer line only when:
//! * the relation type is in the schema and its endpoint types fit the definition;
//! * both endpoints are known entities, different from each other;
//! * some mention of the source and some mention of the target sit at most two sentences
//!   apart in the source text (the same locality the verifier and the benchmark use);
//! * the relation is not already in the graph.

use std::collections::HashSet;

use crate::ir::{Entity, Modality, OntologyIR, Provenance, Relation};
use crate::pipeline::grounded_v2::verify::{find_exact, normalize, split_sentences};
use crate::schema::OntologySchema;

/// Bump when the prompt changes: it is part of the request, so of the cassette key.
pub const PROMPT_VERSION_V7: &str = "grounded-v7.1";
/// Mentions further apart than this many sentences do not support a relation.
pub const MAX_SENTENCE_GAP: usize = 2;
/// Confidence given to a gleaned relation: below a stated one, above the threshold.
pub const GLEANED_CONFIDENCE: f32 = 0.85;

pub fn system_prompt(schema: &OntologySchema) -> String {
    let mut s = String::from(
        "You complete a knowledge graph built from one document. You get the document as \
numbered sentences (S1, S2, ...), the entities already found (E1, E2, ...) and the \
relations already found. List only the relations that are MISSING.\n\nRelation types \
(source type -> target type):\n",
    );
    for rt in &schema.relation_types {
        s.push_str(&format!("- {}({} -> {})", rt.name, rt.source, rt.target));
        if let Some(ref d) = rt.description {
            s.push_str(&format!(": {d}"));
        }
        s.push('\n');
    }
    s.push_str(
        "\nRules:\n\
- Use only the relation types above, only entity ids from the list, and only the endpoint \
types each relation allows. Never invent entities.\n\
- A relation must be stated or clearly implied where both entities are mentioned at most two \
sentences apart. Typical missed facts: a place written as \"City, State\" or \"in X, Y\" lies \
within Y; a place, institution or organization described as being of, in or from a country, \
state or city belongs there; a nationality adjective (\"an Italian painter\") gives a \
person's country; a person born, educated, employed or dying somewhere as the text says.\n\
- Containment chains count: if A is within B and B is within C, A is within C too, when the \
text mentions A and C at most two sentences apart.\n\
- World knowledge may only confirm a link the text already suggests between two nearby \
mentions; do not add facts the text gives no hint of.\n\
- Do not repeat a relation already listed. Keep each relation's direction (source first).\n\
\nOutput one line per missing relation, no prose, no code fences:\n\
R|<TYPE>|<source E id>|<target E id>|<sentence ids>\n\
Output NONE when nothing is missing.\n",
    );
    s
}

pub fn user_prompt(
    sentences: &[String],
    entities: &[(String, String, Vec<String>)],
    relations: &[(String, usize, usize)],
) -> String {
    let mut u = String::from("Sentences:\n");
    for (i, t) in sentences.iter().enumerate() {
        u.push_str(&format!("S{}|{}\n", i + 1, t.replace('\n', " ")));
    }
    u.push_str("\nEntities:\n");
    for (i, (ty, name, aliases)) in entities.iter().enumerate() {
        u.push_str(&format!("E{}|{}|{}", i + 1, ty, name));
        if !aliases.is_empty() {
            u.push_str(&format!("|aka {}", aliases.join("; ")));
        }
        u.push('\n');
    }
    u.push_str("\nRelations already found:\n");
    if relations.is_empty() {
        u.push_str("(none)\n");
    }
    for (ty, s, t) in relations {
        u.push_str(&format!("R|{}|E{}|E{}\n", ty, s + 1, t + 1));
    }
    u
}

/// `R|TYPE|E3|E7|S2,S3` -> (TYPE, 2, 6). Malformed lines are skipped.
pub fn parse(response: &str) -> Vec<(String, usize, usize)> {
    let ent = |s: &str| -> Option<usize> {
        let s = s.trim().trim_start_matches(['E', 'e']);
        s.parse::<usize>().ok().filter(|&n| n > 0).map(|n| n - 1)
    };
    response
        .lines()
        .filter_map(|raw| {
            let line = raw.trim().trim_start_matches(['-', '*', '+', ' ']);
            let parts: Vec<&str> = line.split('|').map(str::trim).collect();
            if parts.len() < 4 || !parts[0].eq_ignore_ascii_case("R") || parts[1].is_empty() {
                return None;
            }
            Some((parts[1].to_string(), ent(parts[2])?, ent(parts[3])?))
        })
        .collect()
}

pub fn entity_name(e: &Entity) -> String {
    e.display_name().unwrap_or_else(|| e.id.clone())
}

/// Sentence indices that mention the entity by its name or any alias.
pub fn mention_sentences(sents: &[Vec<char>], e: &Entity) -> Vec<usize> {
    let names: Vec<Vec<char>> = std::iter::once(entity_name(e))
        .chain(e.aliases.iter().cloned())
        .map(|n| normalize(&n).chars().collect::<Vec<char>>())
        .filter(|n| !n.is_empty())
        .collect();
    sents
        .iter()
        .enumerate()
        .filter(|(_, s)| names.iter().any(|n| find_exact(s, n).is_some()))
        .map(|(i, _)| i)
        .collect()
}

/// Normalized sentences of `text`, with their original text.
pub fn sentences(text: &str) -> (Vec<String>, Vec<Vec<char>>) {
    let chars: Vec<char> = text.chars().collect();
    let mut raw = Vec::new();
    let mut norm = Vec::new();
    for (a, b) in split_sentences(text) {
        let s: String = chars[a..b].iter().collect();
        norm.push(normalize(&s).chars().collect());
        raw.push(s);
    }
    (raw, norm)
}

#[derive(Debug, Default, Clone, Copy)]
pub struct GleanReport {
    pub proposed: usize,
    pub added: usize,
    pub rejected_schema: usize,
    pub rejected_locality: usize,
    pub duplicates: usize,
}

/// Adds the verified answer lines to `ir`. `order[i]` is the IR index of prompt entity `E{i+1}`.
/// `person_gap` is the widest sentence gap allowed when one endpoint is a Person
/// ([`MAX_SENTENCE_GAP`] in v7; `grounded_v8` asks for the same sentence).
pub fn apply(
    ir: &mut OntologyIR,
    schema: &OntologySchema,
    sents_norm: &[Vec<char>],
    sents_raw: &[String],
    order: &[usize],
    proposals: &[(String, usize, usize)],
    person_gap: usize,
) -> GleanReport {
    let mut report = GleanReport {
        proposed: proposals.len(),
        ..Default::default()
    };
    let mentions: Vec<Vec<usize>> = order
        .iter()
        .map(|&i| mention_sentences(sents_norm, &ir.entities[i]))
        .collect();
    let mut existing: HashSet<(String, String, String)> = ir
        .relations
        .iter()
        .map(|r| {
            (
                r.relation_type.clone(),
                r.source_id.clone(),
                r.target_id.clone(),
            )
        })
        .collect();
    let mut n = 0usize;
    for (ty, s, t) in proposals {
        let (Some(&si), Some(&ti)) = (order.get(*s), order.get(*t)) else {
            report.rejected_schema += 1;
            continue;
        };
        if si == ti {
            report.rejected_schema += 1;
            continue;
        }
        let (src, dst) = (&ir.entities[si], &ir.entities[ti]);
        let Some(def) = schema.relation_types.iter().find(|rt| {
            rt.name.eq_ignore_ascii_case(ty)
                && rt.source == src.entity_type
                && rt.target == dst.entity_type
        }) else {
            report.rejected_schema += 1;
            continue;
        };
        let gap = if def.source == "Person" || def.target == "Person" {
            person_gap.min(MAX_SENTENCE_GAP)
        } else {
            MAX_SENTENCE_GAP
        };
        let near = mentions[*s].iter().find_map(|&a| {
            mentions[*t]
                .iter()
                .find(|&&b| a.abs_diff(b) <= gap)
                .map(|&b| (a.min(b), a.max(b)))
        });
        let Some((lo, hi)) = near else {
            report.rejected_locality += 1;
            continue;
        };
        let key = (def.name.clone(), src.id.clone(), dst.id.clone());
        if !existing.insert(key) {
            report.duplicates += 1;
            continue;
        }
        let evidence = sents_raw[lo..=hi].join(" ");
        n += 1;
        ir.relations.push(Relation {
            id: format!("r_v7_glean_{n}"),
            relation_type: def.name.clone(),
            source_id: src.id.clone(),
            target_id: dst.id.clone(),
            properties: Default::default(),
            provenance: vec![Provenance {
                modality: Modality::Text,
                chunk_id: None,
                char_start: None,
                char_end: None,
                frame_index: None,
                start_ms: None,
                end_ms: None,
                evidence: Some(evidence),
                bbox: None,
                verified: Some(true),
                doc: Default::default(),
            }],
            confidence: Some(GLEANED_CONFIDENCE),
        });
        report.added += 1;
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::schema::RelationTypeDef;

    fn ent(id: &str, ty: &str, name: &str) -> Entity {
        let mut properties = std::collections::BTreeMap::new();
        properties.insert("name".to_string(), serde_json::json!(name));
        Entity {
            id: id.into(),
            entity_type: ty.into(),
            properties,
            aliases: vec![],
            provenance: vec![],
            confidence: None,
        }
    }

    fn schema() -> OntologySchema {
        OntologySchema {
            entity_types: vec![],
            relation_types: vec![RelationTypeDef {
                name: "WITHIN".into(),
                description: None,
                source: "Location".into(),
                target: "Location".into(),
                properties: Default::default(),
                cardinality: None,
            }],
            constraints: vec![],
        }
    }

    #[test]
    fn parses_answer_lines() {
        let p = parse("R|WITHIN|E2|E1|S1\nNONE\n- R|WITHIN|e3|E1|S2,S3\nR|X|E0|E1|S1\ngarbage");
        assert_eq!(p, vec![("WITHIN".into(), 1, 0), ("WITHIN".into(), 2, 0)]);
    }

    #[test]
    fn keeps_only_typed_local_new_relations() {
        let text = "Beaverton is a city. It lies in Oregon. Far away. Still far. Washington County is here too. Oregon again.";
        let (raw, norm) = sentences(text);
        let mut ir = OntologyIR {
            meta: crate::ir::ExtractionMeta {
                input_modality: Modality::Text,
                schema_mode: crate::schema::SchemaMode::Strict,
                extraction_strategy: "grounded_v7".into(),
                cache_hit: false,
                provider: String::new(),
                model_used: String::new(),
                elapsed_ms: 0,
                cost_usd: None,
                tokens_in: None,
                tokens_out: None,
                ai_calls: None,
                route: None,
            },
            schema: schema(),
            entities: vec![
                ent("a", "Location", "Beaverton"),
                ent("b", "Location", "Oregon"),
                ent("c", "Location", "Washington County"),
                ent("d", "Person", "Nobody"),
            ],
            relations: vec![],
            proposed_extensions: Default::default(),
            source: Default::default(),
            passages: vec![],
            glossary: vec![],
            held: vec![],
        };
        let order = vec![0, 1, 2, 3];
        let props = vec![
            ("WITHIN".to_string(), 0, 1), // local: kept
            ("WITHIN".to_string(), 0, 1), // duplicate
            ("WITHIN".to_string(), 0, 2), // 4 sentences apart: rejected
            ("WITHIN".to_string(), 3, 1), // Person source: schema mismatch
            ("WITHIN".to_string(), 1, 1), // self-loop
        ];
        let r = apply(
            &mut ir,
            &schema(),
            &norm,
            &raw,
            &order,
            &props,
            MAX_SENTENCE_GAP,
        );
        assert_eq!(r.added, 1);
        assert_eq!(r.duplicates, 1);
        assert_eq!(r.rejected_locality, 1);
        assert_eq!(r.rejected_schema, 2);
        assert_eq!(ir.relations.len(), 1);
        assert_eq!(ir.relations[0].source_id, "a");
        assert_eq!(ir.relations[0].target_id, "b");
    }
}
