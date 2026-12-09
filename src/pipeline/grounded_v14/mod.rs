//! `grounded_v14`: Fixed-model (`google/gemini-3-flash-preview` + TypeSafe `Jev`)
//! discourse-routed hybrid ontology extraction pipeline.
//!
//! Strictly pins ALL generative LLM/VLM/audio extraction to `google/gemini-3-flash-preview`
//! and ALL System One classification/verification decisions to TypeSafe `Jev`
//! (`typesafe/jev-1.14` via OpenRouter `POST /api/alpha/decisions`).
//!
//! Pipeline stages on residual prose (building on `grounded_v12` with all models pinned to
//! `google/gemini-3-flash-preview`):
//! 1. **Stage-5A Jev Discourse Mode Router (`typesafe/jev-1.14`, `choice`)**:
//!    Separates short `Snippet` paragraphs (zero-call heuristic), `Independent` standalone
//!    sentence collections, and `Coherent` multi-sentence narratives.
//! 2. **Stage-5B Mode-Adaptive Recall Refinement (`google/gemini-3-flash-preview`)**:
//!    - `Coherent`: document-level missed verbatim entity (`+E`) and missed relation (`+R`) recovery.
//!    - `Independent`: per-sentence missed verbatim entity (`+E`) recovery (no cross-sentence relations).
//!    - `Snippet`: skipped (high base recall; Jev focuses on precision).
//! 3. **Stage-5C Jev Calibrated Entity Classifier (`typesafe/jev-1.14`, `choice` batch)**:
//!    Scores existing and newly proposed entities over `[schema entity types..., None]`,
//!    admitting verified `+E` additions, pruning high-confidence non-entities, and fixing
//!    high-confidence schema type confusions.
//! 4. **Stage-5D Jev Calibrated Relation Verifier (`typesafe/jev-1.14`, `noul` batch)**:
//!    Drops cross-sentence relations on `Independent` collections with zero calls, then
//!    verifies all candidate relations in parallel `noul` batches, pruning speculative
//!    co-occurrences and admitting verified `+R` additions on `Coherent` narratives.
//! 5. **Stage-5E Zero-UFR Grounding Gate**:
//!    Re-runs `review_v11::apply` to guarantee 0.000% unsupported facts.

pub mod decision;

use async_trait::async_trait;
use std::collections::{BTreeMap, HashMap};
use std::time::Instant;
use tracing::{info, warn};

use crate::bench::prices::PriceTable;
use crate::error::{EngineError, Result};
use crate::ir::{Modality, OntologyIR};
use crate::pipeline::grounded_v11::review as review_v11;
use crate::pipeline::grounded_v12::{GroundedV12Config, GroundedV12Strategy};
use crate::pipeline::grounded_v2::{DocStats, Route};
use crate::pipeline::grounded_v5::borrow_full_text;
use crate::pipeline::grounded_v7::glean;
use crate::pipeline::{ExtractionStrategy, PipelineContext};
use crate::preprocess::PreprocessedInput;
use crate::provider::{
    CompletionRequest, StructuredDecisionAnswer, StructuredDecisionRequest,
    StructuredDecisionResponse,
};
use crate::schema::ExtractionOptions;

pub const NAME: &str = "grounded_v14";

/// Strictly fixed LLM/VLM/audio model for all generative extraction stages.
pub const FIXED_LLM_MODEL: &str = "google/gemini-3-flash-preview";

/// Strictly fixed System One Decision Model (TypeSafe Jev via OpenRouter Decisions API).
pub const FIXED_DECISION_MODEL: &str = "typesafe/jev-1.14";

#[derive(Debug, Clone)]
pub struct GroundedV14Config {
    pub v12: GroundedV12Config,
    pub enable_jev_pipeline: bool,
    pub max_chars: usize,
    pub max_entities: usize,
    pub thresholds: decision::DecisionThresholds,
}

impl Default for GroundedV14Config {
    fn default() -> Self {
        let mut v12 = GroundedV12Config::default();
        // Strictly pin every generative model slot in v12 to google/gemini-3-flash-preview.
        v12.v11.v10.v9.v8.v7.v6.v5.prose_model = Some(FIXED_LLM_MODEL.to_string());
        v12.v11.v10.v9.v8.v7.v6.v5.critic_model = Some(FIXED_LLM_MODEL.to_string());
        v12.v11.v10.v9.v8.v7.v6.v5.small_model = Some(FIXED_LLM_MODEL.to_string());
        v12.v11.v10.v9.v8.v7.v6.v5.audio_model = Some(FIXED_LLM_MODEL.to_string());
        v12.v11.v10.v9.v8.v7.v6.v5.tie_break_model = Some(FIXED_LLM_MODEL.to_string());
        let max_chars = v12.adjudicate_max_chars;
        Self {
            v12,
            enable_jev_pipeline: true,
            max_chars,
            max_entities: 80,
            thresholds: decision::DecisionThresholds::default(),
        }
    }
}

pub struct GroundedV14Strategy {
    cfg: GroundedV14Config,
    v12: GroundedV12Strategy,
    prices: PriceTable,
}

impl Default for GroundedV14Strategy {
    fn default() -> Self {
        Self::new(GroundedV14Config::default())
    }
}

impl GroundedV14Strategy {
    pub fn new(cfg: GroundedV14Config) -> Self {
        Self {
            v12: GroundedV12Strategy::new(cfg.v12.clone()),
            prices: PriceTable::frozen(),
            cfg,
        }
    }

    pub fn take_stats(&self) -> Vec<DocStats> {
        self.v12.take_stats()
    }

    pub fn config(&self) -> &GroundedV14Config {
        &self.cfg
    }

    fn record_usage_llm(
        &self,
        ir: &mut OntologyIR,
        ctx: &PipelineContext,
        model_used: &str,
        prompt_tokens: u64,
        cached_tokens: u64,
        completion_tokens: u64,
        reported_cost_usd: Option<f64>,
    ) {
        ctx.metrics
            .record_ai_call(prompt_tokens, completion_tokens, true);
        let cost = self
            .prices
            .cost(model_used, prompt_tokens, cached_tokens, completion_tokens)
            .or(reported_cost_usd)
            .unwrap_or(0.0);
        ctx.metrics.record_route(Route::Small.as_str());
        ctx.metrics.record_cost(cost);
        let m = &mut ir.meta;
        m.ai_calls = Some(m.ai_calls.unwrap_or(0) + 1);
        m.tokens_in = Some(m.tokens_in.unwrap_or(0) + prompt_tokens);
        m.tokens_out = Some(m.tokens_out.unwrap_or(0) + completion_tokens);
        m.cost_usd = Some(m.cost_usd.unwrap_or(0.0) + cost);
    }

    async fn call_jev(
        &self,
        req: StructuredDecisionRequest,
        ir: &mut OntologyIR,
        ctx: &PipelineContext,
    ) -> Option<StructuredDecisionResponse> {
        let resp = {
            let _permit = match ctx.ai_semaphore.acquire().await {
                Ok(p) => p,
                Err(_) => return None,
            };
            ctx.provider.decide_structured(req).await
        };
        match resp {
            Ok(r) => {
                self.record_usage_llm(
                    ir,
                    ctx,
                    &r.model_used,
                    r.prompt_tokens,
                    r.cached_tokens,
                    r.completion_tokens,
                    r.reported_cost_usd,
                );
                Some(r)
            }
            Err(e) => {
                ctx.metrics.record_ai_call(0, 0, false);
                warn!(
                    strategy = NAME,
                    file = %ctx.filename,
                    error = %e,
                    "grounded_v14 Jev Decisions API call failed; continuing conservatively"
                );
                None
            }
        }
    }

    async fn run_jev_pipeline(
        &self,
        ir: &mut OntologyIR,
        text: &str,
        ctx: &PipelineContext,
    ) -> Result<()> {
        let t0 = Instant::now();
        let schema = ir.schema.clone();
        let (raw_sents, norm_sents) = glean::sentences(text);
        if raw_sents.is_empty() {
            return Ok(());
        }

        let mut report = decision::V14StageReport::default();

        // Stage-5A: Jev Discourse Mode Router
        let mode = if decision::is_snippet_heuristic(text, raw_sents.len()) {
            decision::DiscourseMode::Snippet
        } else {
            let req = decision::discourse_router_request(FIXED_DECISION_MODEL, text);
            match self.call_jev(req, ir, ctx).await {
                Some(resp) => decision::parse_discourse_mode(&resp.answers),
                None => decision::DiscourseMode::Coherent,
            }
        };
        report.mode = Some(mode);

        // Stage-5B: Mode-Adaptive Recall Refinement (google/gemini-3-flash-preview)
        let mut recall_delta = decision::ParsedRecallDelta::default();
        if mode == decision::DiscourseMode::Coherent || mode == decision::DiscourseMode::Independent
        {
            let mut order: Vec<(usize, usize)> = ir
                .entities
                .iter()
                .enumerate()
                .filter_map(|(i, e)| {
                    glean::mention_sentences(&norm_sents, e)
                        .first()
                        .map(|&first| (first, i))
                })
                .collect();
            order.sort_unstable();
            order.truncate(self.cfg.max_entities);
            let ent_order: Vec<usize> = order.into_iter().map(|(_, i)| i).collect();
            let pos: HashMap<&str, usize> = ent_order
                .iter()
                .enumerate()
                .map(|(k, &i)| (ir.entities[i].id.as_str(), k))
                .collect();
            let listed_ents: Vec<(String, String, Vec<String>)> = ent_order
                .iter()
                .map(|&i| {
                    let e = &ir.entities[i];
                    (
                        e.entity_type.clone(),
                        glean::entity_name(e),
                        e.aliases.clone(),
                    )
                })
                .collect();
            let mut listed_rels: Vec<(String, usize, usize)> = Vec::new();
            for r in &ir.relations {
                if let (Some(&si), Some(&ti)) = (
                    pos.get(r.source_id.as_str()),
                    pos.get(r.target_id.as_str()),
                ) {
                    listed_rels.push((r.relation_type.clone(), si, ti));
                }
            }

            let include_rels = mode == decision::DiscourseMode::Coherent
                && !schema.relation_types.is_empty();
            let (prompt_ver, sys_prompt) = if mode == decision::DiscourseMode::Coherent {
                (
                    decision::PROMPT_VERSION_RECALL_COHERENT_V14,
                    decision::coherent_recall_system_prompt(&schema),
                )
            } else {
                (
                    decision::PROMPT_VERSION_RECALL_INDEPENDENT_V14,
                    decision::independent_recall_system_prompt(&schema),
                )
            };
            let recall_req = CompletionRequest {
                modality: Modality::Text,
                system_prompt: format!("[{prompt_ver}]\n{sys_prompt}"),
                user_prompt: decision::recall_user_prompt(
                    &raw_sents,
                    &listed_ents,
                    &listed_rels,
                    include_rels,
                ),
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(FIXED_LLM_MODEL.to_string()),
                temperature: Some(0.0),
            };
            let recall_resp = {
                let _permit = ctx
                    .ai_semaphore
                    .acquire()
                    .await
                    .map_err(|_| EngineError::Internal("AI semaphore closed".to_string()))?;
                ctx.provider.complete(recall_req).await
            };
            match recall_resp {
                Ok(r) => {
                    self.record_usage_llm(
                        ir,
                        ctx,
                        &r.model_used,
                        r.prompt_tokens,
                        r.cached_tokens,
                        r.completion_tokens,
                        r.reported_cost_usd,
                    );
                    recall_delta = decision::parse_recall_delta(&r.content);
                }
                Err(e) => {
                    ctx.metrics.record_ai_call(0, 0, false);
                    warn!(
                        strategy = NAME,
                        file = %ctx.filename,
                        error = %e,
                        "grounded_v14 recall pass failed; continuing with base entities"
                    );
                }
            }
        }

        // Filter newly proposed +E to verbatim grounded, non-duplicate candidates.
        let mut known_names: std::collections::HashSet<String> = std::collections::HashSet::new();
        for e in &ir.entities {
            known_names.insert(decision::norm_name(&glean::entity_name(e)));
            for a in &e.aliases {
                known_names.insert(decision::norm_name(a));
            }
        }
        let mut new_ent_candidates: Vec<(String, String)> = Vec::new();
        for (ty, name) in recall_delta.add_entities {
            let nn = decision::norm_name(&name);
            if nn.is_empty() || known_names.contains(&nn) {
                continue;
            }
            if decision::is_grounded_name(&norm_sents, &name).is_some() {
                known_names.insert(nn);
                new_ent_candidates.push((ty, name));
            }
        }

        // Stage-5C: Jev Calibrated Entity Classifier (existing + new candidates)
        let existing_ent_indices: Vec<usize> = (0..ir.entities.len().min(self.cfg.max_entities)).collect();
        let mut ent_candidates: Vec<(usize, String, String)> = Vec::new();
        for (k, &eidx) in existing_ent_indices.iter().enumerate() {
            let e = &ir.entities[eidx];
            ent_candidates.push((k, e.entity_type.clone(), glean::entity_name(e)));
        }
        for (j, (ty, name)) in new_ent_candidates.iter().enumerate() {
            ent_candidates.push((existing_ent_indices.len() + j, ty.clone(), name.clone()));
        }

        if !ent_candidates.is_empty() && !schema.entity_types.is_empty() {
            let reqs = decision::entity_classifier_requests(
                FIXED_DECISION_MODEL,
                text,
                &schema,
                &ent_candidates,
            );
            let mut all_ent_answers: BTreeMap<String, StructuredDecisionAnswer> = BTreeMap::new();
            for req in reqs {
                if let Some(resp) = self.call_jev(req, ir, ctx).await {
                    all_ent_answers.extend(resp.answers);
                }
            }
            if !all_ent_answers.is_empty() {
                decision::apply_entity_decisions(
                    ir,
                    &schema,
                    &norm_sents,
                    &raw_sents,
                    mode,
                    &existing_ent_indices,
                    &new_ent_candidates,
                    &all_ent_answers,
                    &self.cfg.thresholds,
                    &mut report,
                );
            }
        }

        // Stage-5D: Relation Locality + Jev Calibrated Relation Verifier
        if !schema.relation_types.is_empty() {
            if mode == decision::DiscourseMode::Independent {
                decision::prune_cross_sentence_relations(ir, &norm_sents, &mut report);
            }

            let proposed_resolved = if mode == decision::DiscourseMode::Coherent {
                decision::resolve_proposed_relations(
                    ir,
                    &schema,
                    &norm_sents,
                    &recall_delta.add_relations,
                )
            } else {
                Vec::new()
            };

            let id_to_name: HashMap<&str, String> = ir
                .entities
                .iter()
                .map(|e| (e.id.as_str(), glean::entity_name(e)))
                .collect();
            let existing_rel_count = ir.relations.len();
            let mut rel_candidates: Vec<(usize, String, String, String)> = Vec::new();
            for (k, r) in ir.relations.iter().enumerate() {
                let sn = id_to_name
                    .get(r.source_id.as_str())
                    .cloned()
                    .unwrap_or_default();
                let tn = id_to_name
                    .get(r.target_id.as_str())
                    .cloned()
                    .unwrap_or_default();
                rel_candidates.push((k, r.relation_type.clone(), sn, tn));
            }
            for (j, (rt, _sid, _tid, sn, tn, _sidx)) in proposed_resolved.iter().enumerate() {
                rel_candidates.push((existing_rel_count + j, rt.clone(), sn.clone(), tn.clone()));
            }

            if !rel_candidates.is_empty() {
                let reqs = decision::relation_verifier_requests(
                    FIXED_DECISION_MODEL,
                    text,
                    &schema,
                    &rel_candidates,
                );
                let mut all_rel_answers: BTreeMap<String, StructuredDecisionAnswer> =
                    BTreeMap::new();
                for req in reqs {
                    if let Some(resp) = self.call_jev(req, ir, ctx).await {
                        all_rel_answers.extend(resp.answers);
                    }
                }
                if !all_rel_answers.is_empty() {
                    decision::apply_relation_decisions(
                        ir,
                        &raw_sents,
                        mode,
                        existing_rel_count,
                        &proposed_resolved,
                        &all_rel_answers,
                        &self.cfg.thresholds,
                        &mut report,
                    );
                }
            }
        }

        // Stage-5E: Strict zero-UFR grounding & demonym-WITHIN hygiene gate.
        let _ = review_v11::apply(ir, text, &norm_sents);

        info!(
            strategy = NAME,
            file = %ctx.filename,
            mode = mode.as_str(),
            added_entities = report.added_entities,
            pruned_entities = report.pruned_entities,
            retyped_entities = report.retyped_entities,
            cross_sent_pruned = report.cross_sent_pruned_relations,
            jev_pruned_rels = report.jev_pruned_relations,
            added_relations = report.added_relations,
            elapsed_ms = t0.elapsed().as_millis() as u64,
            "grounded_v14 fixed-model (gemini-3-flash-preview + Jev) pipeline complete"
        );
        Ok(())
    }
}

fn rename_strategy(bytes: Vec<u8>) -> Vec<u8> {
    const FROM: &[u8] = b"\"extraction_strategy\":\"grounded_v12\"";
    const TO: &[u8] = b"\"extraction_strategy\":\"grounded_v14\"";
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
impl ExtractionStrategy for GroundedV14Strategy {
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
            .v12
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
        let mut ir = self.v12.extract(input, options, ctx).await?;
        ir.meta.extraction_strategy = NAME.to_string();
        if input.modality == Modality::Text && self.cfg.enable_jev_pipeline {
            let text = borrow_full_text(input);
            let model_path = ir.meta.ai_calls.unwrap_or(0) > 0;
            if model_path && text.chars().count() <= self.cfg.max_chars {
                self.run_jev_pipeline(&mut ir, &text, ctx).await?;
            }
        }
        Ok(ir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn pins_all_models_to_fixed_gemini_and_jev() {
        let cfg = GroundedV14Config::default();
        assert_eq!(
            cfg.v12.v11.v10.v9.v8.v7.v6.v5.prose_model.as_deref(),
            Some(FIXED_LLM_MODEL)
        );
        assert_eq!(
            cfg.v12.v11.v10.v9.v8.v7.v6.v5.critic_model.as_deref(),
            Some(FIXED_LLM_MODEL)
        );
        assert_eq!(
            cfg.v12.v11.v10.v9.v8.v7.v6.v5.small_model.as_deref(),
            Some(FIXED_LLM_MODEL)
        );
        assert_eq!(
            cfg.v12.v11.v10.v9.v8.v7.v6.v5.audio_model.as_deref(),
            Some(FIXED_LLM_MODEL)
        );
        assert_eq!(
            cfg.v12.v11.v10.v9.v8.v7.v6.v5.tie_break_model.as_deref(),
            Some(FIXED_LLM_MODEL)
        );
        assert_eq!(FIXED_LLM_MODEL, "google/gemini-3-flash-preview");
        assert!(FIXED_DECISION_MODEL.starts_with("typesafe/jev"));
    }
}
