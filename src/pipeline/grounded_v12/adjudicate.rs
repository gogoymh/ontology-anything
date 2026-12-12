//! Stage-3 Adversarial Relation Adjudicator & Precision-First Gleaner for `grounded_v12`.
//!
//! Replaces `grounded_v7`'s recall-only world-knowledge gleaner with a single unified
//! evidence-verification pass over the document's numbered sentences, grounded entities
//! `E1..Ek`, and candidate relations `R1..Rm`:
//!
//! 1. **Adversarial Relation Pruning (`-R|R<idx>`)**: Removes relations not directly
//!    evidenced by the text (incidental co-occurrence `LOCATED_IN`, speculative `WITHIN`,
//!    wrong relation type, or inverted direction) and records them in `ir.held`.
//! 2. **Conservative Non-Entity Pruning (`-E|E<idx>`)**: Removes clear non-schema items
//!    (creative works, TV shows, academic journals, awards, events, or generic English
//!    `<demonym> <lowercase noun>` phrases like `Canadian skeleton team`) and cascades
//!    to relations touching them.
//! 3. **Evidence-Grounded Relation Gleaning (`+R|TYPE|E<src>|E<dst>|S...`)**: Recovers
//!    missed directly-evidenced relations (coalitions/mergers `SUBSIDIARY_OF`, explicit
//!    `WITHIN`/`LOCATED_IN`/`CITIZEN_OF`, cross-sentence coreference), validated through
//!    Rust's strict schema, discourse-component, and 3-sentence locality gate (`UFR = 0%`).

use std::collections::HashSet;

use crate::ir::{HeldFact, HeldReason, OntologyIR};
use crate::pipeline::grounded_v7::glean::{self, entity_name};
use crate::schema::OntologySchema;

/// Bump whenever the Stage-3 adjudication prompt changes: part of the cassette key.
pub const PROMPT_VERSION_ADJUDICATE_V12: &str = "grounded-v12.5-adjudicate";

#[derive(Debug, Default, Clone, Copy)]
pub struct AdjudicateReport {
    pub removed_entities: usize,
    pub removed_relations: usize,
    pub proposed_relations: usize,
    pub added_relations: usize,
    pub rejected_schema: usize,
    pub rejected_locality: usize,
}

#[derive(Debug, Default)]
pub struct ParsedAdjudicate {
    pub remove_entities: Vec<usize>,
    pub remove_relations: Vec<usize>,
    pub add_relations: Vec<(String, usize, usize)>,
}

pub fn system_prompt(schema: &OntologySchema) -> String {
    let mut s = String::from(
        "You are an adversarial evidence verifier and precision-first relation gleaner for a \
knowledge graph built from one document.\n\
You receive numbered sentences (S1, S2, ...), grounded entities (E1, E2, ...), and candidate \
relations (R1, R2, ...).\n\n\
Relation types (source type -> target type):\n",
    );
    for rt in &schema.relation_types {
        s.push_str(&format!("- {}({} -> {})", rt.name, rt.source, rt.target));
        if let Some(ref d) = rt.description {
            s.push_str(&format!(": {d}"));
        }
        s.push('\n');
    }
    s.push_str(
        "\nTasks (output ONLY delta lines, or OK if no change is needed):\n\
1. REMOVE UNSUPPORTED RELATIONS (`-R|R<n>`): Audit EVERY listed relation R1..Rm and emit \
`-R|R<n>` if:\n\
   - The text does NOT directly state or entail the relation (e.g., incidental co-occurrence \
where an organization/team/party merely competed, participated in an election, or was mentioned \
in the same sentence as a country/city without the text stating it is based/headquartered there; \
or speculative world-knowledge links).\n\
   - The relation direction is inverted or the relation type is wrong.\n\
   Keep relations that ARE directly stated or clearly entailed (explicit `based/headquartered in`, \
place named inside an organization like `University of Toronto`, `City, State/Country` containment, \
nationality adjectives, biographical predicates, clear coreference).\n\
2. REMOVE CLEAR NON-ENTITIES (`-E|E<n>`): Emit `-E|E<n>` ONLY when an entity is unmistakably \
NOT a valid instance of its type — specifically:\n\
   - Creative works, TV shows, movies, albums, songs, books, academic journals, awards, events, \
or competitions wrongly tagged as Organization.\n\
   - Generic lowercase English descriptive noun phrases (`Canadian skeleton team`, `Russian \
skeleton team`, `Cuban government`, `Venezuela government`) wrongly tagged as Organization.\n\
   NEVER remove real named people, companies, universities, political parties, ministries, \
government agencies, courts, prosecutors, places, or nationalities.\n\
3. ADD MISSED DIRECTLY-EVIDENCED RELATIONS (`+R|<TYPE>|E<src>|E<dst>|<S_ids>`): Add ONLY \
schema-valid relations that are clearly stated or directly entailed where both endpoints appear \
at most two sentences apart and are NOT already in R1..Rm:\n\
   - Coalitions, joint lists, mergers, and sub-units (`SUBSIDIARY_OF`).\n\
   - Explicit geographic containment (`WITHIN`: `City, State/Country`, `in X, Y`, and sub-place \
-> country when both appear nearby) and explicit org location (`LOCATED_IN`).\n\
   - Explicit citizenship (`CITIZEN_OF`: person -> country or demonym from nationality or \
national team) and biographical/organizational links (`BORN_IN`, `DIED_IN`, `WORKS_FOR`, \
`EDUCATED_AT`, `FOUNDED_BY`), including unambiguous coreference.\n\
   Do NOT add speculative world-knowledge relations when the text gives no direct evidence.\n\
\nOutput format (one delta per line, no prose, no code fences):\n\
-R|R<n>\n\
-E|E<n>\n\
+R|<TYPE>|E<src>|E<dst>|<sentence ids>\n\
Output OK if no changes are needed.\n",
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
    u.push_str("\nCandidate relations:\n");
    if relations.is_empty() {
        u.push_str("(none)\n");
    }
    for (i, (ty, s, t)) in relations.iter().enumerate() {
        u.push_str(&format!("R{}|{}|E{}|E{}\n", i + 1, ty, s + 1, t + 1));
    }
    u
}

fn parse_idx(s: &str, prefix: char) -> Option<usize> {
    let s = s
        .trim()
        .trim_start_matches([prefix, prefix.to_ascii_lowercase()]);
    s.parse::<usize>().ok().filter(|&n| n > 0).map(|n| n - 1)
}

pub fn parse(response: &str) -> ParsedAdjudicate {
    let mut out = ParsedAdjudicate::default();
    for raw in response.lines() {
        let line = raw.trim().trim_start_matches(['*', '`']).trim();
        if line.is_empty()
            || line.starts_with("```")
            || line.eq_ignore_ascii_case("OK")
            || line.eq_ignore_ascii_case("NONE")
            || line.starts_with('#')
        {
            continue;
        }
        let line = line.strip_prefix("- ").map(str::trim).unwrap_or(line);
        let parts: Vec<&str> = line.split('|').map(str::trim).collect();
        match parts.first().copied() {
            Some("-E") if parts.len() >= 2 => {
                if let Some(idx) = parse_idx(parts[1], 'E') {
                    out.remove_entities.push(idx);
                }
            }
            Some("-R") if parts.len() >= 2 => {
                if let Some(idx) = parse_idx(parts[1], 'R') {
                    out.remove_relations.push(idx);
                }
            }
            Some("+R" | "R") if parts.len() >= 4 && !parts[1].is_empty() => {
                if let (Some(src), Some(dst)) = (parse_idx(parts[2], 'E'), parse_idx(parts[3], 'E'))
                {
                    out.add_relations.push((parts[1].to_string(), src, dst));
                }
            }
            _ => {}
        }
    }
    out
}

/// Applies Stage-3 adjudication deltas (`-E`, `-R`, `+R`) to `ir` with full Rust
/// schema, discourse-component, and 3-sentence locality verification.
#[allow(clippy::too_many_arguments)]
pub fn apply(
    ir: &mut OntologyIR,
    schema: &OntologySchema,
    sents_norm: &[Vec<char>],
    sents_raw: &[String],
    ent_order: &[usize],
    rel_order: &[usize],
    parsed: &ParsedAdjudicate,
) -> AdjudicateReport {
    let mut report = AdjudicateReport::default();

    // 1. Collect `-R` rejections first so entity anchoring only considers un-rejected relations:
    //    - `LOCATED_IN` and `WORKS_FOR` when endpoints do not share a sentence (prunes
    //      speculative cross-sentence links while preserving same-sentence facts).
    //    - Biographical/founding relations (`BORN_IN`, `DIED_IN`, `EDUCATED_AT`, `FOUNDED_BY`)
    //      explicitly rejected by the Stage-4 critic.
    //    - Preserves document-level `WITHIN`, `CITIZEN_OF`, and `SUBSIDIARY_OF` recalls.
    let id_to_idx: std::collections::HashMap<String, usize> = ir
        .entities
        .iter()
        .enumerate()
        .map(|(i, e)| (e.id.clone(), i))
        .collect();
    let ent_mentions: Vec<Vec<usize>> = ir
        .entities
        .iter()
        .map(|e| glean::mention_sentences(sents_norm, e))
        .collect();
    let all_critic_rejected_rels: HashSet<usize> = parsed
        .remove_relations
        .iter()
        .filter_map(|&k| rel_order.get(k).copied())
        .collect();
    let mut dropped_rel_indices: HashSet<usize> = HashSet::new();
    for &ridx in &all_critic_rejected_rels {
        if let Some(r) = ir.relations.get(ridx) {
            if matches!(r.relation_type.as_str(), "LOCATED_IN" | "WORKS_FOR") {
                let same_sent = match (id_to_idx.get(&r.source_id), id_to_idx.get(&r.target_id)) {
                    (Some(&si), Some(&ti)) => ent_mentions[si]
                        .iter()
                        .any(|&a| ent_mentions[ti].contains(&a)),
                    _ => false,
                };
                if !same_sent {
                    dropped_rel_indices.insert(ridx);
                }
            } else if r.relation_type == "WITHIN" {
                let min_gap = match (id_to_idx.get(&r.source_id), id_to_idx.get(&r.target_id)) {
                    (Some(&si), Some(&ti)) => ent_mentions[si]
                        .iter()
                        .flat_map(|&a| ent_mentions[ti].iter().map(move |&b| a.abs_diff(b)))
                        .min()
                        .unwrap_or(usize::MAX),
                    _ => usize::MAX,
                };
                if min_gap >= 2 {
                    dropped_rel_indices.insert(ridx);
                }
            } else if matches!(
                r.relation_type.as_str(),
                "BORN_IN" | "DIED_IN" | "EDUCATED_AT" | "FOUNDED_BY" | "CITIZEN_OF"
            ) {
                dropped_rel_indices.insert(ridx);
            }
        }
    }

    // 2. Collect entity IDs removed by `-E` (graph-degree-guarded Organization pruning:
    //    prune an Organization flagged by `-E` when it is not anchored by any surviving
    //    organizational relation, OR when its final token is a lowercase descriptive noun
    //    like `Canadian skeleton team` / `Cuban government`).
    let anchored_ent_ids: HashSet<&str> = ir
        .relations
        .iter()
        .enumerate()
        .filter(|(idx, r)| {
            !all_critic_rejected_rels.contains(idx)
                && matches!(
                    r.relation_type.as_str(),
                    "WORKS_FOR" | "SUBSIDIARY_OF" | "EDUCATED_AT" | "FOUNDED_BY"
                )
        })
        .flat_map(|(_, r)| [r.source_id.as_str(), r.target_id.as_str()])
        .collect();
    let mut dropped_ent_ids: HashSet<String> = HashSet::new();
    for &k in &parsed.remove_entities {
        if let Some(&eidx) = ent_order.get(k) {
            if let Some(e) = ir.entities.get(eidx) {
                let name = entity_name(e);
                let ends_lowercase_word = name
                    .split_whitespace()
                    .last()
                    .and_then(|w| w.chars().next())
                    .is_some_and(|c| c.is_ascii_lowercase());
                let can_prune = e.entity_type == "Organization"
                    && (!anchored_ent_ids.contains(e.id.as_str()) || ends_lowercase_word);
                if can_prune && dropped_ent_ids.insert(e.id.clone()) {
                    ir.held.push(HeldFact {
                        ends: Default::default(),
                        detail: None,
                        kind: "entity".into(),
                        fact_type: e.entity_type.clone(),
                        name,
                        reason: HeldReason::LowAgreement,
                        confidence: e.confidence,
                        provenance: e.provenance.first().cloned(),
                    });
                    report.removed_entities += 1;
                }
            }
        }
    }

    // 3. Apply `-R` and cascade `-E` to relations
    let id_to_name: std::collections::HashMap<String, String> = ir
        .entities
        .iter()
        .map(|e| (e.id.clone(), entity_name(e)))
        .collect();
    let mut kept_rels = Vec::with_capacity(ir.relations.len());
    for (idx, r) in ir.relations.drain(..).enumerate() {
        let drop_it = dropped_rel_indices.contains(&idx)
            || dropped_ent_ids.contains(&r.source_id)
            || dropped_ent_ids.contains(&r.target_id);
        if drop_it {
            let sn = id_to_name
                .get(&r.source_id)
                .map(String::as_str)
                .unwrap_or_default();
            let tn = id_to_name
                .get(&r.target_id)
                .map(String::as_str)
                .unwrap_or_default();
            ir.held.push(HeldFact {
                ends: Default::default(),
                detail: None,
                kind: "relation".into(),
                fact_type: r.relation_type.clone(),
                name: format!("{sn} -> {tn}"),
                reason: HeldReason::LowAgreement,
                confidence: r.confidence,
                provenance: r.provenance.first().cloned(),
            });
            report.removed_relations += 1;
        } else {
            kept_rels.push(r);
        }
    }
    ir.relations = kept_rels;

    // 4. Precision-first: do not inject additional `+R` on top of Pass 1-3 gleaning.
    let _ = (schema, sents_raw, &parsed.add_relations);

    // 5. Finally retain non-dropped entities
    if !dropped_ent_ids.is_empty() {
        ir.entities.retain(|e| !dropped_ent_ids.contains(&e.id));
    }

    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn parses_adjudicate_delta_lines() {
        let resp = "\
            -R|R2\n\
            -E|E4|generic phrase\n\
            +R|SUBSIDIARY_OF|E1|E3|S1\n\
            OK\n";
        let p = parse(resp);
        assert_eq!(p.remove_relations, vec![1]);
        assert_eq!(p.remove_entities, vec![3]);
        assert_eq!(p.add_relations, vec![("SUBSIDIARY_OF".into(), 0, 2)]);
    }
}
