//! Stage 5B/5C — entity refinement on top of `grounded_v14`'s graph.
//!
//! * **5B acronym split (`Independent` only)**: v14 folds a parenthesised acronym into the
//!   full name's aliases ("Socialist Party (PS)"). In a collection of standalone sentences
//!   each surface mention is its own entity, so a short all-capitals alias becomes a
//!   separate entity of the same type. Coherent narratives and snippets keep the merge,
//!   where one entity per referent is right.
//! * **5C location sense check (TypeSafe Jev)**: in `Independent` collections a nationality
//!   adjective ("Italian", "American") describes something else and is not a place, so
//!   Locations Jev reads as demonyms are dropped. In `Snippet`s a nationality adjective and
//!   the country it names ("canadien" / "Canada") are one referent, so pairs Jev reads as
//!   the same place are merged into one entity with both names.

use std::collections::{BTreeMap, HashMap, HashSet};

use crate::ir::{Entity, OntologyIR};
use crate::pipeline::grounded_v14::decision::{norm_name, JEV_BATCH_SIZE};
use crate::pipeline::grounded_v7::glean::{self, entity_name};
use crate::provider::{StructuredDecisionQuestion, StructuredDecisionRequest};

/// A short all-capitals token such as `PS`, `SDI`, `MpS`, `ADQ`: 2-6 alphanumeric
/// characters, starting with an upper-case letter, with at least two upper-case letters.
pub fn is_acronym(s: &str) -> bool {
    let n = s.chars().count();
    (2..=6).contains(&n)
        && s.chars().all(|c| c.is_alphanumeric())
        && s.chars().next().is_some_and(|c| c.is_uppercase())
        && s.chars().filter(|c| c.is_uppercase()).count() >= 2
}

/// 5B: split acronym aliases into their own entities. Returns how many were split.
pub fn split_acronyms(ir: &mut OntologyIR, norm_sents: &[Vec<char>]) -> usize {
    let mut taken: HashSet<String> = ir
        .entities
        .iter()
        .map(|e| norm_name(&entity_name(e)))
        .collect();
    let mut new = Vec::new();
    for e in &mut ir.entities {
        let own = norm_name(&entity_name(e));
        let mut keep = Vec::with_capacity(e.aliases.len());
        for a in std::mem::take(&mut e.aliases) {
            let na = norm_name(&a);
            if is_acronym(&a) && na != own && !taken.contains(&na) {
                taken.insert(na);
                let mut props = BTreeMap::new();
                props.insert("name".to_string(), serde_json::Value::String(a));
                new.push(Entity {
                    id: String::new(),
                    entity_type: e.entity_type.clone(),
                    properties: props,
                    aliases: Vec::new(),
                    confidence: e.confidence,
                    provenance: e.provenance.clone(),
                });
            } else {
                keep.push(a);
            }
        }
        e.aliases = keep;
    }
    let mut n = 0;
    for mut e in new {
        if glean::mention_sentences(norm_sents, &e).is_empty() {
            continue;
        }
        let mut k = ir.entities.len() + 1;
        let mut id = format!("ent_v15_{k}");
        while ir.entities.iter().any(|x| x.id == id) {
            k += 1;
            id = format!("ent_v15_{k}");
        }
        e.id = id;
        ir.entities.push(e);
        n += 1;
    }
    n
}

fn locations(ir: &OntologyIR) -> Vec<usize> {
    ir.entities
        .iter()
        .enumerate()
        .filter(|(_, e)| e.entity_type == "Location")
        .map(|(i, _)| i)
        .collect()
}

/// 5C (Independent): one Jev `choice` per Location, keyed `l_<k>` over [`locations`].
pub fn demonym_requests(model: &str, text: &str, ir: &OntologyIR) -> (Vec<usize>, Vec<StructuredDecisionRequest>) {
    let locs = locations(ir);
    let mut criteria = BTreeMap::new();
    criteria.insert(
        "place".to_string(),
        "A proper name of a geographic place or political territory (country, region, city, river, landmark) used to refer to that place.".to_string(),
    );
    criteria.insert(
        "demonym".to_string(),
        "A nationality, ethnic, or language adjective or noun derived from a place (for example Italian, American, Soviet), describing people or things rather than naming the place.".to_string(),
    );
    let mut reqs = Vec::new();
    for (b, chunk) in locs.chunks(JEV_BATCH_SIZE).enumerate() {
        let mut questions = BTreeMap::new();
        for (j, &i) in chunk.iter().enumerate() {
            questions.insert(
                format!("l_{}", b * JEV_BATCH_SIZE + j),
                StructuredDecisionQuestion::Choice {
                    instructions: format!(
                        "In this text, is '{}' the name of a place, or a nationality/ethnic adjective or demonym?",
                        entity_name(&ir.entities[i])
                    ),
                    criteria: criteria.clone(),
                },
            );
        }
        reqs.push(StructuredDecisionRequest {
            model: model.to_string(),
            state: text.to_string(),
            questions,
        });
    }
    (locs, reqs)
}

/// Remove entities (and their relations) by index. Returns how many were removed.
pub fn drop_entities(ir: &mut OntologyIR, drop: &HashSet<usize>) -> usize {
    if drop.is_empty() {
        return 0;
    }
    let ids: HashSet<String> = drop.iter().map(|&i| ir.entities[i].id.clone()).collect();
    ir.entities.retain(|e| !ids.contains(&e.id));
    ir.relations
        .retain(|r| !ids.contains(&r.source_id) && !ids.contains(&r.target_id));
    ids.len()
}

/// 5C (Snippet): Location pairs to ask "same place?", keyed `m_<k>`, at most `max`.
pub fn same_place_requests(
    model: &str,
    text: &str,
    ir: &OntologyIR,
    max: usize,
) -> (Vec<(usize, usize)>, Vec<StructuredDecisionRequest>) {
    let locs = locations(ir);
    let mut pairs = Vec::new();
    for (x, &a) in locs.iter().enumerate() {
        for &b in &locs[x + 1..] {
            if norm_name(&entity_name(&ir.entities[a])) != norm_name(&entity_name(&ir.entities[b])) {
                pairs.push((a, b));
            }
        }
    }
    pairs.truncate(max);
    let mut reqs = Vec::new();
    for (bi, chunk) in pairs.chunks(JEV_BATCH_SIZE).enumerate() {
        let mut questions = BTreeMap::new();
        for (j, &(a, b)) in chunk.iter().enumerate() {
            questions.insert(
                format!("m_{}", bi * JEV_BATCH_SIZE + j),
                StructuredDecisionQuestion::Noul {
                    instructions: format!(
                        "In this text, do '{}' and '{}' refer to the same country or place (for example a country and its nationality adjective, or two names of one country)? Answer no if one is only located inside the other.",
                        entity_name(&ir.entities[a]),
                        entity_name(&ir.entities[b])
                    ),
                },
            );
        }
        reqs.push(StructuredDecisionRequest {
            model: model.to_string(),
            state: text.to_string(),
            questions,
        });
    }
    (pairs, reqs)
}

/// Merge each accepted pair `(keep, gone)` into one entity: `gone`'s names become aliases
/// of `keep`, its relations move to `keep`, and duplicate or self relations are dropped.
pub fn merge_pairs(ir: &mut OntologyIR, pairs: &[(usize, usize)]) -> usize {
    let mut target: HashMap<usize, usize> = HashMap::new();
    let root = |t: &HashMap<usize, usize>, mut i: usize| {
        while let Some(&n) = t.get(&i) {
            i = n;
        }
        i
    };
    for &(a, b) in pairs {
        let (ra, rb) = (root(&target, a), root(&target, b));
        if ra != rb {
            target.insert(rb.max(ra), rb.min(ra));
        }
    }
    if target.is_empty() {
        return 0;
    }
    let mut id_map: HashMap<String, String> = HashMap::new();
    let mut gone: HashSet<usize> = HashSet::new();
    let keys: Vec<usize> = target.keys().copied().collect();
    for g in keys {
        let k = root(&target, g);
        let moved = ir.entities[g].clone();
        let keep = &mut ir.entities[k];
        let own = norm_name(&entity_name(keep));
        for n in std::iter::once(entity_name(&moved)).chain(moved.aliases.into_iter()) {
            let nn = norm_name(&n);
            if nn != own && !keep.aliases.iter().any(|a| norm_name(a) == nn) {
                keep.aliases.push(n);
            }
        }
        id_map.insert(moved.id.clone(), keep.id.clone());
        gone.insert(g);
    }
    for r in &mut ir.relations {
        if let Some(n) = id_map.get(&r.source_id) {
            r.source_id = n.clone();
        }
        if let Some(n) = id_map.get(&r.target_id) {
            r.target_id = n.clone();
        }
    }
    let mut seen = HashSet::new();
    ir.relations.retain(|r| {
        r.source_id != r.target_id
            && seen.insert((r.relation_type.clone(), r.source_id.clone(), r.target_id.clone()))
    });
    let n = gone.len();
    let mut i = 0;
    ir.entities.retain(|_| {
        i += 1;
        !gone.contains(&(i - 1))
    });
    n
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn acronyms_are_short_capitalised_tokens() {
        for a in ["PS", "SDI", "MpS", "UlS", "ADQ", "NDP"] {
            assert!(is_acronym(a), "{a}");
        }
        for a in ["Paris", "the PS", "S", "Socialist", "ABCDEFG", "pS"] {
            assert!(!is_acronym(a), "{a}");
        }
    }
}
