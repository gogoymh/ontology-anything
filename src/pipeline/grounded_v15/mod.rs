//! `grounded_v15`: `grounded_v14` plus small, separately measured post-stages.
//!
//! `grounded_v15` does not replace any stage of `grounded_v14`. It runs the full v14
//! pipeline (same fixed models: `google/gemini-3-flash-preview` for generation, TypeSafe
//! `Jev` `typesafe/jev-1.14` for decisions) and then adds stages that each passed a dev-only
//! ablation (see `docs/benchmark-results.md`, "grounded_v15 ablations"):
//!
//! 1. **Stage 5A — Jev pair recall (`pair_recall`)**: schema-compatible entity pairs that v14
//!    extracted but left unlinked, inside the grounding window, are scored by one batched
//!    Jev `noul` question each and admitted above a calibrated per-relation threshold.
//! 2. **Stage 6 — zero-UFR grounding gate**: v14's strict verbatim/locality gate runs again
//!    over the final graph, so every added fact stays inside the 3-sentence window.
//!
//! Non-prose inputs (structured tables, media, symbolic-only text) take v14's path unchanged.

pub mod entities;
pub mod pair_recall;

use async_trait::async_trait;
use std::collections::HashMap;
use std::io::Write;
use std::path::PathBuf;
use tracing::info;

use crate::error::Result;
use crate::ir::{Modality, OntologyIR};
use crate::pipeline::grounded_v14::decision::DiscourseMode;
use crate::pipeline::grounded_v14::{
    extract as extract_v14, GroundedV14Config, GroundedV14Strategy, FIXED_DECISION_MODEL,
};
use crate::pipeline::grounded_v2::DocStats;
use crate::pipeline::grounded_v5::borrow_full_text;
use crate::pipeline::grounded_v7::glean::{self, entity_name};
use crate::pipeline::{ExtractionStrategy, PipelineContext};
use crate::preprocess::PreprocessedInput;
use crate::schema::{ExtractionOptions, OntologySchema};

pub const NAME: &str = "grounded_v15";

#[derive(Debug, Clone)]
pub struct GroundedV15Config {
    pub v14: GroundedV14Config,
    /// Stage 5B: split acronym aliases into their own entities (`Independent` only).
    pub acronym_split: bool,
    /// Stage 5C: drop Locations Jev reads as demonyms (`Independent`), with
    /// `P(demonym)` at least `demonym_drop_min`.
    pub demonym_drop: bool,
    pub demonym_drop_min: f64,
    /// Stage 5C: merge Location pairs Jev reads as one place (`Snippet`), with
    /// probability at least `same_place_min`, asking at most `same_place_max_pairs`.
    pub same_place_merge: bool,
    pub same_place_min: f64,
    pub same_place_max_pairs: usize,
    /// Stage 5A: Jev pair recall over unlinked, schema-compatible pairs.
    pub pair_recall: bool,
    /// Relation types Stage 5A asks about, per discourse mode.
    pub pair_types_coherent: Vec<String>,
    pub pair_types_independent: Vec<String>,
    pub pair_types_snippet: Vec<String>,
    /// Most candidates asked per document (nearest pairs first).
    pub pair_max: usize,
    /// Minimum Jev probability to admit a pair, by `"<mode>:<RELATION>"`, then `"<mode>"`.
    pub pair_threshold: HashMap<String, f64>,
    /// Existing relation types Stage 5A re-verifies in the same batches, per mode, and the
    /// minimum Jev probability to keep one (by `"<mode>:<RELATION>"`, then `"<mode>"`).
    pub verify_types: HashMap<String, Vec<String>>,
    pub keep_threshold: HashMap<String, f64>,
    /// Stage 5A asks Jev to judge each pair from the text together with well-known facts
    /// about the named entities, per mode (`false`: from the text alone).
    pub pair_world: HashMap<String, bool>,
    /// Development only: append every Stage 5A candidate and its probability to this
    /// JSON-lines file (`ontology_bench` sets it from `GROUNDED_V15_DUMP` on dev runs).
    pub dump: Option<PathBuf>,
}

fn all_relations() -> Vec<String> {
    strings(&[
        "LOCATED_IN",
        "WITHIN",
        "CITIZEN_OF",
        "BORN_IN",
        "DIED_IN",
        "WORKS_FOR",
        "EDUCATED_AT",
        "SUBSIDIARY_OF",
        "FOUNDED_BY",
    ])
}

fn strings(v: &[&str]) -> Vec<String> {
    v.iter().map(|s| s.to_string()).collect()
}

impl Default for GroundedV15Config {
    fn default() -> Self {
        let mut v14 = GroundedV14Config::default();
        // Ablation on dev: v14's Gemini recall audit on Independent collections is neutral
        // (+0.0004 dev mean F1 without it) and costs 7% of the budget.
        v14.independent_recall = false;
        let map = |v: &[(&str, f64)]| -> HashMap<String, f64> {
            v.iter().map(|(k, t)| (k.to_string(), *t)).collect()
        };
        // Calibrated on the extended dev split only (scripts/build_open_dev_ext.py):
        // a type is asked about, re-verified or admitted only where it raised dev F1.
        Self {
            v14,
            acronym_split: true,
            demonym_drop: true,
            demonym_drop_min: 0.95,
            same_place_merge: true,
            same_place_min: 0.9,
            same_place_max_pairs: 40,
            pair_recall: true,
            pair_types_coherent: strings(&["WITHIN"]),
            pair_types_independent: strings(&["LOCATED_IN", "SUBSIDIARY_OF"]),
            pair_types_snippet: strings(&["CITIZEN_OF", "SUBSIDIARY_OF", "WITHIN"]),
            pair_max: 80,
            pair_threshold: map(&[
                ("coherent:WITHIN", 0.8),
                ("independent:LOCATED_IN", 0.7),
                ("independent:SUBSIDIARY_OF", 0.4),
                ("snippet:CITIZEN_OF", 0.8),
                ("snippet:SUBSIDIARY_OF", 0.6),
                ("snippet:WITHIN", 0.9),
            ]),
            verify_types: [(
                "independent".to_string(),
                strings(&["SUBSIDIARY_OF", "WITHIN", "WORKS_FOR"]),
            )]
            .into_iter()
            .collect(),
            keep_threshold: map(&[
                ("independent:SUBSIDIARY_OF", 0.1),
                ("independent:WITHIN", 0.6),
                ("independent:WORKS_FOR", 0.3),
            ]),
            pair_world: [("coherent", true), ("independent", false), ("snippet", true)]
                .iter()
                .map(|(m, w)| (m.to_string(), *w))
                .collect(),
            dump: None,
        }
    }
}

impl GroundedV15Config {
    fn pair_types(&self, mode: DiscourseMode) -> Vec<&str> {
        let v = match mode {
            DiscourseMode::Coherent => &self.pair_types_coherent,
            DiscourseMode::Independent => &self.pair_types_independent,
            DiscourseMode::Snippet => &self.pair_types_snippet,
        };
        v.iter().map(String::as_str).collect()
    }

    fn verify_types(&self, mode: DiscourseMode) -> Vec<&str> {
        self.verify_types
            .get(mode.as_str())
            .map(|v| v.iter().map(String::as_str).collect())
            .unwrap_or_default()
    }

    fn keep(&self, mode: DiscourseMode, rel: &str) -> f64 {
        self.keep_threshold
            .get(&format!("{}:{rel}", mode.as_str()))
            .or_else(|| self.keep_threshold.get(mode.as_str()))
            .copied()
            .unwrap_or(0.0)
    }

    fn threshold(&self, mode: DiscourseMode, rel: &str) -> f64 {
        self.pair_threshold
            .get(&format!("{}:{rel}", mode.as_str()))
            .or_else(|| self.pair_threshold.get(mode.as_str()))
            .copied()
            .unwrap_or(1.1)
    }

    /// Dev ablations: `-<stage>` turns a stage off, `+<lever>` turns a lever on
    /// (comma-separated, e.g. `-pair_recall,+q_world`).
    pub fn apply_levers(&mut self, levers: &str) {
        let v12 = &mut self.v14.v12;
        for n in levers.split(',').map(str::trim) {
            if let Some((k, v)) = n.split_once('=') {
                let v: f64 = v.parse().unwrap_or(f64::NAN);
                match k {
                    "t_demonym" => self.demonym_drop_min = v,
                    "t_merge" => self.same_place_min = v,
                    _ => {}
                }
                continue;
            }
            let on = n.starts_with('+');
            match n.trim_start_matches(['-', '+']) {
                "explore" => {
                    // Ask about and re-verify every relation type, admit at 0.5: the
                    // candidate dump this writes is what the thresholds are fitted on.
                    let all = all_relations();
                    for m in ["coherent", "independent", "snippet"] {
                        self.verify_types.insert(m.to_string(), all.clone());
                    }
                    self.pair_types_coherent = all.clone();
                    self.pair_types_independent = all.clone();
                    self.pair_types_snippet = all;
                    self.keep_threshold.clear();
                    self.pair_threshold = ["coherent", "independent", "snippet"]
                        .iter()
                        .map(|m| (m.to_string(), 0.5))
                        .collect();
                }
                "acronym_split" => self.acronym_split = on,
                "independent_recall" => self.v14.independent_recall = on,
                "demonym_drop" => self.demonym_drop = on,
                "same_place_merge" => self.same_place_merge = on,
                "q_world" => {
                    for m in ["coherent", "independent", "snippet"] {
                        self.pair_world.insert(m.to_string(), n.starts_with('+'));
                    }
                }
                "pair_recall" => self.pair_recall = n.starts_with('+'),
                "adjudicate" => v12.enable_adjudicate = n.starts_with('+'),
                "glean" => v12.v11.v10.v9.v8.v7.enable_glean = n.starts_with('+'),
                "verify" => v12.v11.v10.v9.v8.v7.v6.v5.enable_verify_pass = n.starts_with('+'),
                _ => {}
            }
        }
    }
}

pub struct GroundedV15Strategy {
    cfg: GroundedV15Config,
    v14: GroundedV14Strategy,
}

impl Default for GroundedV15Strategy {
    fn default() -> Self {
        Self::new(GroundedV15Config::default())
    }
}

impl GroundedV15Strategy {
    pub fn new(cfg: GroundedV15Config) -> Self {
        Self {
            v14: GroundedV14Strategy::new(cfg.v14.clone()),
            cfg,
        }
    }

    pub fn take_stats(&self) -> Vec<DocStats> {
        self.v14.take_stats()
    }

    pub fn config(&self) -> &GroundedV15Config {
        &self.cfg
    }

    async fn pair_recall(
        &self,
        ir: &mut OntologyIR,
        mode: DiscourseMode,
        text: &str,
        schema: &OntologySchema,
        raw_sents: &[String],
        norm_sents: &[Vec<char>],
        ctx: &PipelineContext,
    ) -> usize {
        let types = self.cfg.pair_types(mode);
        let verify = self.cfg.verify_types(mode);
        let cands = pair_recall::candidates(
            ir,
            schema,
            norm_sents,
            mode,
            &types,
            &verify,
            self.cfg.pair_max,
        );
        if cands.is_empty() {
            return 0;
        }
        let mut probs: HashMap<usize, f64> = HashMap::new();
        let world = self.cfg.pair_world.get(mode.as_str()).copied().unwrap_or(false);
        for req in pair_recall::requests(world, FIXED_DECISION_MODEL, text, schema, ir, &cands) {
            if let Some(resp) = self.v14.call_jev(req, ir, ctx).await {
                for (k, a) in &resp.answers {
                    if let (Some(i), Some(p)) = (
                        k.strip_prefix("p_").and_then(|n| n.parse::<usize>().ok()),
                        a.as_noul(),
                    ) {
                        probs.insert(i, p);
                    }
                }
            }
        }
        if let Some(path) = &self.cfg.dump {
            self.dump(path, ir, mode, &cands, &probs, ctx);
        }
        let (added, dropped) = pair_recall::apply(
            ir,
            raw_sents,
            &cands,
            &probs,
            |rel| self.cfg.keep(mode, rel),
            |rel| self.cfg.threshold(mode, rel),
        );
        info!(
            strategy = NAME,
            file = %ctx.filename,
            mode = mode.as_str(),
            candidates = cands.len(),
            scored = probs.len(),
            added,
            dropped,
            "grounded_v15 stage 5A Jev pair recall and re-verification"
        );
        added
    }

    fn dump(
        &self,
        path: &PathBuf,
        ir: &OntologyIR,
        mode: DiscourseMode,
        cands: &[pair_recall::PairCandidate],
        probs: &HashMap<usize, f64>,
        ctx: &PipelineContext,
    ) {
        let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) else {
            return;
        };
        for (k, c) in cands.iter().enumerate() {
            let (s, t) = (&ir.entities[c.src], &ir.entities[c.dst]);
            let line = serde_json::json!({
                "doc": ctx.filename, "mode": mode.as_str(), "rel": c.rel_type, "gap": c.gap,
                "existing": c.existing.is_some(),
                "p": probs.get(&k), "src": entity_name(s), "src_aliases": s.aliases,
                "src_type": s.entity_type, "dst": entity_name(t), "dst_aliases": t.aliases,
                "dst_type": t.entity_type,
            });
            let _ = writeln!(f, "{line}");
        }
    }

    /// Jev answers to `reqs`, all batches merged.
    async fn ask_jev(
        &self,
        reqs: Vec<crate::provider::StructuredDecisionRequest>,
        ir: &mut OntologyIR,
        ctx: &PipelineContext,
    ) -> std::collections::BTreeMap<String, crate::provider::StructuredDecisionAnswer> {
        let mut all = std::collections::BTreeMap::new();
        for req in reqs {
            if let Some(resp) = self.v14.call_jev(req, ir, ctx).await {
                all.extend(resp.answers);
            }
        }
        all
    }

    fn dump_line(&self, line: serde_json::Value) {
        if let Some(path) = &self.cfg.dump {
            if let Ok(mut f) = std::fs::OpenOptions::new().create(true).append(true).open(path) {
                let _ = writeln!(f, "{line}");
            }
        }
    }

    async fn drop_demonyms(&self, ir: &mut OntologyIR, text: &str, ctx: &PipelineContext) -> usize {
        let (locs, reqs) = entities::demonym_requests(FIXED_DECISION_MODEL, text, ir);
        if locs.is_empty() {
            return 0;
        }
        let answers = self.ask_jev(reqs, ir, ctx).await;
        let mut drop = std::collections::HashSet::new();
        for (k, &i) in locs.iter().enumerate() {
            let p = answers
                .get(&format!("l_{k}"))
                .and_then(|a| a.as_choice())
                .and_then(|(_, probs)| probs.get("demonym").copied());
            self.dump_line(serde_json::json!({"kind": "demonym", "doc": ctx.filename,
                "name": entity_name(&ir.entities[i]), "p": p}));
            if p.is_some_and(|p| p >= self.cfg.demonym_drop_min) {
                drop.insert(i);
            }
        }
        entities::drop_entities(ir, &drop)
    }

    async fn merge_same_places(&self, ir: &mut OntologyIR, text: &str, ctx: &PipelineContext) -> usize {
        let (pairs, reqs) = entities::same_place_requests(
            FIXED_DECISION_MODEL,
            text,
            ir,
            self.cfg.same_place_max_pairs,
        );
        if pairs.is_empty() {
            return 0;
        }
        let answers = self.ask_jev(reqs, ir, ctx).await;
        let mut accept = Vec::new();
        for (k, &(a, b)) in pairs.iter().enumerate() {
            let p = answers.get(&format!("m_{k}")).and_then(|x| x.as_noul());
            self.dump_line(serde_json::json!({"kind": "merge", "doc": ctx.filename,
                "a": entity_name(&ir.entities[a]), "b": entity_name(&ir.entities[b]), "p": p}));
            if p.is_some_and(|p| p >= self.cfg.same_place_min) {
                accept.push((a, b));
            }
        }
        entities::merge_pairs(ir, &accept)
    }

    async fn post_stages(
        &self,
        ir: &mut OntologyIR,
        mode: DiscourseMode,
        text: &str,
        schema: &OntologySchema,
        ctx: &PipelineContext,
    ) {
        let (raw_sents, norm_sents) = glean::sentences(text);
        let mut acronyms = 0;
        if self.cfg.acronym_split && mode == DiscourseMode::Independent {
            acronyms = entities::split_acronyms(ir, &norm_sents);
        }
        let (mut demonyms, mut merged) = (0, 0);
        if self.cfg.demonym_drop && mode == DiscourseMode::Independent {
            demonyms = self.drop_demonyms(ir, text, ctx).await;
        }
        if self.cfg.same_place_merge && mode == DiscourseMode::Snippet {
            merged = self.merge_same_places(ir, text, ctx).await;
        }
        let mut pair_added = 0;
        if self.cfg.pair_recall && !schema.relation_types.is_empty() {
            pair_added = self
                .pair_recall(ir, mode, text, schema, &raw_sents, &norm_sents, ctx)
                .await;
        }
        // Stage 6: the same zero-UFR gate v14 ends with, over the final graph.
        extract_v14::enforce_strict_grounding(ir, schema, &norm_sents, mode);
        info!(
            strategy = NAME,
            file = %ctx.filename,
            mode = mode.as_str(),
            entities = ir.entities.len(),
            relations = ir.relations.len(),
            acronyms,
            demonyms,
            merged,
            pair_added,
            "grounded_v15 post-stages complete"
        );
    }
}

fn rename_strategy(bytes: Vec<u8>) -> Vec<u8> {
    const FROM: &[u8] = b"\"extraction_strategy\":\"grounded_v14\"";
    const TO: &[u8] = b"\"extraction_strategy\":\"grounded_v15\"";
    match bytes.windows(FROM.len()).position(|w| w == FROM) {
        Some(pos) => {
            let mut out = Vec::with_capacity(bytes.len());
            out.extend_from_slice(&bytes[..pos]);
            out.extend_from_slice(TO);
            out.extend_from_slice(&bytes[pos + FROM.len()..]);
            out
        }
        None => bytes,
    }
}

#[async_trait]
impl ExtractionStrategy for GroundedV15Strategy {
    fn name(&self) -> &str {
        NAME
    }

    async fn extract_json_direct(
        &self,
        input: &PreprocessedInput,
        options: &ExtractionOptions,
        ctx: &PipelineContext,
    ) -> Result<Option<Vec<u8>>> {
        Ok(self
            .v14
            .extract_json_direct(input, options, ctx)
            .await?
            .map(rename_strategy))
    }

    async fn extract(
        &self,
        input: &PreprocessedInput,
        options: &ExtractionOptions,
        ctx: &PipelineContext,
    ) -> Result<OntologyIR> {
        if input.modality == Modality::Text {
            let text = borrow_full_text(input);
            if !self.v14.should_delegate_to_v12(input, options, &text) {
                let schema = options.ontology_schema.as_ref().unwrap();
                let (mut ir, mode) = self
                    .v14
                    .extract_prose_moded(input, &text, schema, options, ctx)
                    .await?;
                self.post_stages(&mut ir, mode, &text, schema, ctx).await;
                ir.meta.extraction_strategy = NAME.to_string();
                return Ok(ir);
            }
        }
        let mut ir = self.v14.extract(input, options, ctx).await?;
        ir.meta.extraction_strategy = NAME.to_string();
        Ok(ir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn keeps_v14_fixed_models() {
        let c = GroundedV15Config::default();
        assert_eq!(
            c.v14.v12.v11.v10.v9.v8.v7.v6.v5.prose_model.as_deref(),
            Some(crate::pipeline::grounded_v14::FIXED_LLM_MODEL)
        );
        assert!(FIXED_DECISION_MODEL.starts_with("typesafe/jev"));
    }

    #[test]
    fn thresholds_fall_back_from_relation_to_mode() {
        let mut c = GroundedV15Config::default();
        c.pair_threshold.insert("coherent".into(), 0.5);
        assert_eq!(c.threshold(DiscourseMode::Coherent, "WITHIN"), 0.8);
        assert_eq!(c.threshold(DiscourseMode::Coherent, "LOCATED_IN"), 0.5);
        assert!(c.threshold(DiscourseMode::Snippet, "LOCATED_IN") > 1.0);
    }
}
