//! Snippet-mode (`RED-FM`, multilingual encyclopedic lead snippets) algorithm for `grounded_v17`.
//!
//! Strictly uses fixed `google/gemini-3-flash-preview` + TypeSafe `Jev` (`typesafe/jev-1.14`):
//! 1. **Translate-and-Align (English Gloss)**: translates non-ASCII snippets into literal English
//!    keeping every original proper name in parentheses so both extraction and Jev operate with
//!    English-level semantic calibration (critical for `zh`, `de`, `es`, `fr`, `it`).
//! 2. **Zero-Call Multilingual Hygiene**: merges bilingual parentheticals (`A（B）`), corporate
//!    suffixes (`DirecTV` / `DirecTV Group`), adds leading-article aliases, removes celestial
//!    bodies and purely parenthetical life-date places (`(* ... in X; † ... in Y)`).
//! 3. **Translate-and-Align Core-Graph Extraction (View B)**: extracts core Wikidata-level
//!    entities and direct triples from Original + English gloss.
//! 4. **Jev `Score` Rubric Entity Salience + Dual-Model Relation Fusion**: scores disputed
//!    entities with TypeSafe Jev `Score` (1..4 salience rubric) and `Choice` on the English-glossed
//!    text, and recovers missed in-window `WITHIN`/`CITIZEN_OF` relations with Jev `Noul`.

use std::collections::{BTreeMap, HashSet};

use crate::ir::OntologyIR;
use crate::pipeline::grounded_v14::decision::{
    is_grounded_name, norm_name, share_sentence_window, JEV_BATCH_SIZE,
};
use crate::pipeline::grounded_v15::entities as entities_v15;
use crate::pipeline::grounded_v16::snippet as snippet_v16;
use crate::pipeline::grounded_v7::glean::{entity_name, MAX_SENTENCE_GAP};
use crate::provider::{StructuredDecisionQuestion, StructuredDecisionRequest};
use crate::schema::OntologySchema;

pub const PROMPT_VERSION_SNIPPET_TA_V17: &str = "grounded-v17.1-snippet-ta";
pub const PROMPT_VERSION_SNIPPET_ADJUDICATE_V17: &str = "grounded-v17.3-snippet-adjudicate";

/// Multilingual English-Glossed Core-Graph Joint Adjudicator prompt for `RED-FM` (`Snippet`).
/// Audits View A's entities (`MERGE`, `-E<n>`), existing relations (`-R<n>`), and Jev-shortlisted
/// unlinked `WITHIN`/`CITIZEN_OF`/`LOCATED_IN`/`SUBSIDIARY_OF` candidates (`+C<n>`), with BOTH
/// the original snippet and its literal English translation in context!
pub fn snippet_adjudicator_system_prompt(schema: &OntologySchema) -> String {
    let mut s = String::with_capacity(2800);
    s.push_str(
        "You are a precision Multilingual Wikidata Core-Graph Adjudicator for a short Wikipedia lead snippet (de, es, fr, it, zh, en).\n\
You are given the ORIGINAL snippet (plus a literal English translation if non-English), extracted entities E1..Ek, existing relations R1..Rr, and Jev-shortlisted candidate relations C1..Cm.\n\
Output ONLY high-precision graph edits:\n\n\
Schema relation types (source -> target):\n",
    );
    for rt in &schema.relation_types {
        s.push_str(&format!("- {}({} -> {})", rt.name, rt.source, rt.target));
        if let Some(ref d) = rt.description {
            s.push_str(&format!(": {d}"));
        }
        s.push('\n');
    }
    s.push_str(
        "\n1. `MERGE|E<a>|E<b>`: merge two same-type entities referring to the exact same real-world entity (e.g. `DirecTV` and `DirecTV Group`, `Inditex` and `Industria de Diseño Textil, Sociedad Anónima`, or bilingual `A（B）`).\n\
2. `-E<n>`: DROP clearly non-core or invalid entities:\n\
   - Inflected European nationality/regional ADJECTIVES (`US-amerikanische`, `spanischer`, `asturischen`, `japanischen`, `anglaise`, `américain`, `allemand`, `argentino`) when used as adjectives rather than proper country/region nouns.\n\
   - Minor birth/death places inside parenthetical life-dates `(* ... in X; † ... in Y)`.\n\
   - Fictional characters (e.g. novel protagonists), celestial bodies (`Terre`, `Lune`, `Tierra`), creative works, awards, events, or peripheral incidental mentions.\n\
   - KEEP ALL genuine core subjects, people, organizations, countries, cities, and regions.\n\
3. `+C<n>`: ADMIT core, directly supported Wikidata triples (especially Chinese/European `WITHIN` like `City -> Province`, `City -> Country`, `Province -> Country`, `Peninsula/Region`, and `CITIZEN_OF` like `Person -> Country` e.g. `Lady Gaga -> 美國`, `Person -> 意大利王国`, `DirecTV -> AT&T`).\n\
   - NEVER admit `WITHIN` or `CITIZEN_OF` targeting an inflected nationality adjective (`Oviedo -> asturischen`, `Karlie Kloss -> US-amerikanische`).\n\
   - NEVER admit `SUBSIDIARY_OF`/`WITHIN` for mergers (`A merged with B to form C`).\n\
4. `-R<n>`: DROP clearly noisy, peripheral, or wrong existing relations:\n\
   - `WORKS_FOR` in short biographical leads (usually peripheral unless explicitly a core Wikidata employer fact).\n\
   - `WITHIN`/`CITIZEN_OF` targeting an inflected nationality adjective (`asturischen`, `argentino`, `US-amerikanische`).\n\
   - `WITHIN`/`BORN_IN`/`DIED_IN` from parenthetical life dates.\n\
   - Peripheral `LOCATED_IN` or `SUBSIDIARY_OF` (e.g. sports team -> city, merger -> successor, software product -> parent).\n\
   - Reversed direction or unsupported relations.\n\
\nOutput ONLY lines `MERGE|E<a>|E<b>`, `-E<n>|<reason>`, `+C<n>|<reason>`, `-R<n>|<reason>` (or `OK` if no edits). No other prose.\n",
    );
    s
}

pub fn parse_snippet_adjudicate(raw: &str) -> snippet_v16::ParsedSnippetJoint {
    snippet_v16::parse_snippet_joint(raw)
}

/// Translate-and-Align Core-Graph Extractor prompt for multilingual Wikipedia lead snippets.
/// Takes BOTH the original snippet and its literal English translation (when non-English).
pub fn snippet_ta_system_prompt(schema: &OntologySchema) -> String {
    let mut s = String::with_capacity(2800);
    s.push_str(
        "You are a high-precision Multilingual Wikidata Knowledge Graph Extractor for a short Wikipedia lead snippet (de, es, fr, it, zh, en).\n\
You are given the ORIGINAL snippet (and a literal English translation if non-English).\n\
Extract ONLY the core encyclopedic entities and direct Wikidata-level relations.\n\n\
Schema entity types:\n",
    );
    for et in &schema.entity_types {
        s.push_str(&format!("- {}", et.name));
        if let Some(ref d) = et.description {
            s.push_str(&format!(": {d}"));
        }
        s.push('\n');
    }
    s.push_str("\nSchema relation types (source -> target):\n");
    for rt in &schema.relation_types {
        s.push_str(&format!("- {}({} -> {})", rt.name, rt.source, rt.target));
        if let Some(ref d) = rt.description {
            s.push_str(&format!(": {d}"));
        }
        s.push('\n');
    }
    s.push_str(
        "\nStrict rules:\n\
1. EVERY entity name MUST be copied VERBATIM from the ORIGINAL snippet (never use an English translation if it does not appear verbatim in the original text).\n\
2. Merge bilingual parentheticals (`A（B）` / `A (B)`), corporate suffix variants (`DirecTV` / `DirecTV Group`, `Inditex` / `Inditex S.A.`), and leading articles into ONE entity with aliases (`E|Type|Name|alias1`).\n\
3. EXCLUDE non-core/noisy entities:\n\
   - Minor birth/death places inside parenthetical life-dates like `(* 7. November 1868 in Cristina; † 1. Juli 1920 in Santa Rita)`.\n\
   - Standalone nationality/regional adjectives (`US-amerikanische`, `spanischer`, `asturischen`, `anglaise`, `américain`, `italiano`) UNLESS they are the direct target of a core `CITIZEN_OF` or `LOCATED_IN` relation.\n\
   - Celestial bodies (`Earth`, `Moon`, `Terre`, `Lune`, `Tierra`), fictional characters, creative works (books, songs, albums, films), awards, events, dates, numbers.\n\
   - Peripheral incidental mentions that are NOT central to the snippet's main encyclopedic facts.\n\
4. Relations (DIRECTLY supported by the snippet, using exact verbatim entity names):\n\
   - `WITHIN(LocA -> LocB)`: city/town/municipality/region/state/peninsula inside a larger province/state/region/country. IMPORTANT: include BOTH direct and intermediate containment stated in the lead (e.g. `Town -> Province`, `Town -> Country`, `Province -> Country`, especially in Chinese/European geographic leads).\n\
   - `CITIZEN_OF(Person -> Country/Nationality)`: person's nationality/country directly stated in the lead (e.g. `Lady Gaga -> 美國`, `Person -> 意大利王国`).\n\
   - `LOCATED_IN(Org -> Loc)`: organization headquartered, based, or situated in a city/country.\n\
   - `SUBSIDIARY_OF(OrgA -> OrgB)`: OrgA is a subsidiary/division owned by parent OrgB (do NOT emit for mergers `A merged with B to form C`).\n\
   - `FOUNDED_BY`, `BORN_IN`, `DIED_IN`, `EDUCATED_AT`: ONLY when directly asserted in main prose (NOT from parenthetical life dates).\n\
   - Be VERY conservative on `WORKS_FOR` in short biographical leads: emit ONLY when employment/membership is a central Wikidata fact of the lead.\n\
\nOutput ONLY verbatim lines (or `NONE`):\n\
E|<EntityType>|<exact verbatim name>[|<alias1>; <alias2>]\n\
R|<RelationType>|<source name>|<target name>\n",
    );
    s
}

/// Returns true if `name` ONLY appears inside parenthetical life-date spans like
/// `(* 7. November 1868 in Cristina; † 1. Juli 1920 in Santa Rita)` in `text`.
pub fn is_only_in_life_date_parens(text: &str, name: &str) -> bool {
    if name.trim().is_empty() {
        return false;
    }
    let mut stripped = String::with_capacity(text.len());
    let mut rest = text;
    let mut found_life_paren = false;
    while let Some(open) = rest.find('(') {
        stripped.push_str(&rest[..open]);
        let after = &rest[open + 1..];
        if let Some(close) = after.find(')') {
            let inner = &after[..close];
            let is_life = inner.contains('*')
                || inner.contains('†')
                || inner.contains("born ")
                || inner.contains("né ")
                || inner.contains("née ")
                || inner.contains("nacido ");
            if is_life {
                found_life_paren = true;
                stripped.push(' ');
            } else {
                stripped.push('(');
                stripped.push_str(inner);
                stripped.push(')');
            }
            rest = &after[close + 1..];
        } else {
            stripped.push_str(&rest[open..]);
            rest = "";
            break;
        }
    }
    stripped.push_str(rest);
    if !found_life_paren {
        return false;
    }
    text.contains(name) && !stripped.contains(name)
}

/// Zero-call multilingual snippet hygiene:
/// runs `grounded_v16::snippet::clean_snippet_graph` plus parenthetical life-date place removal.
pub fn clean_snippet_graph_v17(
    ir: &mut OntologyIR,
    text: &str,
    norm_sents: &[Vec<char>],
) -> usize {
    let mut changes = snippet_v16::clean_snippet_graph(ir, text, norm_sents);

    // Drop Location entities that ONLY appear inside parenthetical life-date spans (* ... ; † ...).
    let drop_life: HashSet<usize> = ir
        .entities
        .iter()
        .enumerate()
        .filter(|(_, e)| {
            e.entity_type == "Location" && is_only_in_life_date_parens(text, &entity_name(e))
        })
        .map(|(i, _)| i)
        .collect();
    if !drop_life.is_empty() {
        changes += entities_v15::drop_entities(ir, &drop_life);
    }

    changes
}

/// TypeSafe Jev `Score` rubric (0..3 scale) evaluating entity centrality/salience in a
/// multilingual encyclopedic snippet (using the English-glossed state for calibrated scoring).
pub fn snippet_salience_score_requests(
    model: &str,
    glossed_text: &str,
    cands: &[(usize, String, String)],
) -> Vec<StructuredDecisionRequest> {
    let criteria = vec![
        "Not a valid encyclopedic entity here: a standalone nationality/regional adjective not acting as a country, a generic common noun, a creative work/award/event, a celestial body, a fictional character, or a minor birth/death place inside life-date parentheses.".to_string(),
        "Peripheral or incidental mention: technically a proper name, but only mentioned in passing and not a core encyclopedic entity of this snippet.".to_string(),
        "Genuine named entity (Person, Organization, or Location) that plays a clear factual role in the snippet.".to_string(),
        "Core encyclopedic subject or primary entity directly participating in the snippet's main Wikidata facts.".to_string(),
    ];

    let mut reqs = Vec::new();
    for (b, chunk) in cands.chunks(JEV_BATCH_SIZE).enumerate() {
        let mut questions = BTreeMap::new();
        for (j, (_, ty, nm)) in chunk.iter().enumerate() {
            questions.insert(
                format!("s_{}", b * JEV_BATCH_SIZE + j),
                StructuredDecisionQuestion::Score {
                    instructions: format!(
                        "Rate the encyclopedic salience and validity of '{nm}' as a {ty} entity in this Wikipedia lead snippet."
                    ),
                    criteria: criteria.clone(),
                },
            );
        }
        reqs.push(StructuredDecisionRequest {
            model: model.to_string(),
            state: glossed_text.to_string(),
            questions,
        });
    }
    reqs
}

/// TypeSafe Jev `Score` rubric (0..3 scale) evaluating whether a candidate relation is a core
/// Wikidata-level encyclopedic triple of the snippet (scored on English-glossed text).
pub fn snippet_rel_score_requests(
    model: &str,
    glossed_text: &str,
    schema: &OntologySchema,
    entities: &[crate::ir::Entity],
    rel_keys: &[(String, usize, usize)],
) -> Vec<StructuredDecisionRequest> {
    let desc: std::collections::HashMap<&str, &str> = schema
        .relation_types
        .iter()
        .map(|r| (r.name.as_str(), r.description.as_deref().unwrap_or("")))
        .collect();
    let criteria = vec![
        "False, reversed direction, unsupported, from parenthetical life dates, or a merger misread as subsidiary/containment.".to_string(),
        "Technically plausible or peripheral incidental fact, but NOT a core direct Wikidata triple of this snippet.".to_string(),
        "True, directly stated encyclopedic relation between genuine entities in this snippet.".to_string(),
        "Primary, core Wikidata triple directly asserted by this snippet (e.g. main subject's geographic containment, nationality, headquarters, parent company, or founder).".to_string(),
    ];

    let mut reqs = Vec::new();
    for (b, chunk) in rel_keys.chunks(JEV_BATCH_SIZE).enumerate() {
        let mut questions = BTreeMap::new();
        for (j, (rt, si, ti)) in chunk.iter().enumerate() {
            let d = desc.get(rt.as_str()).copied().unwrap_or("");
            let sn = entity_name(&entities[*si]);
            let tn = entity_name(&entities[*ti]);
            questions.insert(
                format!("rs_{}", b * JEV_BATCH_SIZE + j),
                StructuredDecisionQuestion::Score {
                    instructions: format!(
                        "Relation {rt} means: {d}. Rate how strongly '{sn}' -> '{tn}' ({rt}) is a true, core direct Wikidata triple of this snippet."
                    ),
                    criteria: criteria.clone(),
                },
            );
        }
        reqs.push(StructuredDecisionRequest {
            model: model.to_string(),
            state: glossed_text.to_string(),
            questions,
        });
    }
    reqs
}

/// TypeSafe Jev `Choice` request distinguishing a primary core named entity (`CoreEntity`)
/// of the snippet from a peripheral/incidental mention, inflected adjective, or non-entity
/// (`PeripheralOrNonEntity`).
pub fn snippet_core_entity_choice_requests(
    model: &str,
    glossed_text: &str,
    entities: &[crate::ir::Entity],
) -> Vec<StructuredDecisionRequest> {
    let mut criteria = BTreeMap::new();
    criteria.insert(
        "CoreEntity".to_string(),
        "A core named entity (Person, Organization, or Location) that is the main subject or a primary encyclopedic referent of this Wikipedia lead snippet.".to_string(),
    );
    criteria.insert(
        "PeripheralOrNonEntity".to_string(),
        "An incidental/passing mention, fictional character, generic role/league/title, redundant legal expansion, or inflected nationality/regional adjective (e.g. 'US-amerikanische', 'asturischen') rather than a core named entity.".to_string(),
    );
    let mut reqs = Vec::new();
    for (b, chunk) in entities.chunks(JEV_BATCH_SIZE).enumerate() {
        let mut questions = BTreeMap::new();
        for (j, e) in chunk.iter().enumerate() {
            let nm = entity_name(e);
            let et = &e.entity_type;
            questions.insert(
                format!("ce_{}", b * JEV_BATCH_SIZE + j),
                StructuredDecisionQuestion::Choice {
                    instructions: format!(
                        "In this Wikipedia lead snippet, is '{nm}' (typed as {et}) a primary CoreEntity of the snippet, or a PeripheralOrNonEntity?"
                    ),
                    criteria: criteria.clone(),
                },
            );
        }
        reqs.push(StructuredDecisionRequest {
            model: model.to_string(),
            state: glossed_text.to_string(),
            questions,
        });
    }
    reqs
}

/// TypeSafe Jev `Choice` request distinguishing a primary core Wikidata triple (`CoreTriple`)
/// about the snippet's main subject from a peripheral/incidental/redundant fact (`PeripheralOrFalse`).
pub fn snippet_core_triple_choice_requests(
    model: &str,
    text: &str,
    entities: &[crate::ir::Entity],
    rel_keys: &[(String, usize, usize)],
) -> Vec<StructuredDecisionRequest> {
    let mut criteria = BTreeMap::new();
    criteria.insert(
        "CoreTriple".to_string(),
        "Primary, directly stated Wikidata triple about the main subject or core geographic containment in this snippet (e.g. subject's nationality, headquarters, founder, subsidiary, or direct city->province->country containment).".to_string(),
    );
    criteria.insert(
        "PeripheralOrFalse".to_string(),
        "Peripheral, incidental, parenthetical life-date, employment/membership in passing, redundant transitive hop, or unsupported/wrong relation.".to_string(),
    );
    let mut reqs = Vec::new();
    for (b, chunk) in rel_keys.chunks(JEV_BATCH_SIZE).enumerate() {
        let mut questions = BTreeMap::new();
        for (j, (rt, si, ti)) in chunk.iter().enumerate() {
            let sn = entity_name(&entities[*si]);
            let tn = entity_name(&entities[*ti]);
            questions.insert(
                format!("ct_{}", b * JEV_BATCH_SIZE + j),
                StructuredDecisionQuestion::Choice {
                    instructions: format!(
                        "In this Wikipedia lead snippet, is {rt}('{sn}' -> '{tn}') a primary core Wikidata triple directly stated about the main subject, or a peripheral/incidental/false relation?"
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
    reqs
}

/// TypeSafe Jev `Choice` request distinguishing a proper country/city/region noun (`ProperPlace`)
/// from an inflected nationality/regional adjective (`AdjectivalModifier`, e.g. `US-amerikanische`,
/// `spanischer`, `asturischen`, `anglaise`, `américain`) on the English-glossed state.
pub fn snippet_demonym_choice_requests(
    model: &str,
    glossed_text: &str,
    loc_entities: &[(usize, String)],
) -> Vec<StructuredDecisionRequest> {
    let mut criteria = BTreeMap::new();
    criteria.insert(
        "ProperPlace".to_string(),
        "A proper noun naming a country, city, state, province, region, peninsula, landmark, or geographic territory (e.g. Germany, Hangzhou, 南荷兰省, 美國, Minas Gerais, Oviedo, Norvège).".to_string(),
    );
    criteria.insert(
        "AdjectivalModifier".to_string(),
        "An inflected nationality, ethnic, or regional adjective modifying a noun (e.g. US-amerikanische, spanischer, asturischen, japanischen, anglaise, américain, allemand, italiano, argentino).".to_string(),
    );
    let mut reqs = Vec::new();
    for (b, chunk) in loc_entities.chunks(JEV_BATCH_SIZE).enumerate() {
        let mut questions = BTreeMap::new();
        for (j, (_, nm)) in chunk.iter().enumerate() {
            questions.insert(
                format!("d_{}", b * JEV_BATCH_SIZE + j),
                StructuredDecisionQuestion::Choice {
                    instructions: format!(
                        "In the original snippet, is '{nm}' a proper geographic place noun (ProperPlace) or an inflected nationality/regional adjective (AdjectivalModifier)?"
                    ),
                    criteria: criteria.clone(),
                },
            );
        }
        reqs.push(StructuredDecisionRequest {
            model: model.to_string(),
            state: glossed_text.to_string(),
            questions,
        });
    }
    reqs
}

/// Enumerate unlinked in-window `WITHIN` and `CITIZEN_OF` pairs among fused snippet entities
/// so Jev (on English-glossed text) can recover missed multilingual/Chinese geographic &
/// nationality triples.
pub fn enumerate_snippet_within_citizen(
    entities: &[crate::ir::Entity],
    schema: &OntologySchema,
    norm_sents: &[Vec<char>],
    existing: &HashSet<(String, usize, usize)>,
) -> Vec<(String, usize, usize)> {
    let has_within = schema.relation_types.iter().any(|r| r.name == "WITHIN");
    let has_citizen = schema.relation_types.iter().any(|r| r.name == "CITIZEN_OF");
    let mut out = Vec::new();

    for si in 0..entities.len() {
        let sn = norm_name(&entity_name(&entities[si]));
        for ti in 0..entities.len() {
            if si == ti {
                continue;
            }
            let tn = norm_name(&entity_name(&entities[ti]));
            if sn == tn {
                continue;
            }
            let rt = if has_within
                && entities[si].entity_type == "Location"
                && entities[ti].entity_type == "Location"
            {
                "WITHIN"
            } else if has_citizen
                && entities[si].entity_type == "Person"
                && entities[ti].entity_type == "Location"
            {
                "CITIZEN_OF"
            } else {
                continue;
            };
            let key = (rt.to_string(), si, ti);
            if existing.contains(&key) {
                continue;
            }
            if share_sentence_window(norm_sents, &entities[si], &entities[ti], MAX_SENTENCE_GAP)
                .is_some()
                && is_grounded_name(norm_sents, &entity_name(&entities[si])).is_some()
                && is_grounded_name(norm_sents, &entity_name(&entities[ti])).is_some()
            {
                out.push(key);
            }
        }
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn detects_parenthetical_life_date_places() {
        let text = "Delfim Moreira (* 7. November 1868 in Cristina; † 1. Juli 1920 in Santa Rita do Sapucaí) war ein brasilianischer Politiker aus Minas Gerais.";
        assert!(is_only_in_life_date_parens(text, "Cristina"));
        assert!(is_only_in_life_date_parens(text, "Santa Rita do Sapucaí"));
        assert!(!is_only_in_life_date_parens(text, "Minas Gerais"));
        assert!(!is_only_in_life_date_parens(text, "Delfim Moreira"));
    }
}
