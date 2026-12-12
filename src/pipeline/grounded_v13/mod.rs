//! `grounded_v13`: VLM + LLM + Decision Model hybrid pipeline with Stage-5 cross-family
//! adjudication, confidence-routed calibrated logprob decision gating, and zero-UFR
//! relation recovery.
//!
//! Builds on `grounded_v12` (VLM multimodal extraction with transcript-only 3rd-hearing
//! audio tie-breaking, zero-LLM structured/symbolic fast paths, Pass 1-2 LLM extraction,
//! `closure_v5`, Pass 3 gleaning, nested/mention review, and Stage-4 adversarial critic)
//! by adding a two-stage **Decision Model** architecture:
//!
//! 1. **Stage-5A Cross-Family Decision Adjudicator (`openai/gpt-5.6-luna`).**
//!    An independent model family audits the grounded graph against the source text,
//!    flagging unsupported relations (`-R`), unmistakable non-entity organizations (`-E`),
//!    and recovering missed directly-evidenced relations (`+R`: `SUBSIDIARY_OF` coalitions/
//!    mergers/sub-units and `EDUCATED_AT` academic affiliations).
//! 2. **Stage-5B Confidence-Routed Calibrated Logprob Decision Model (`openai/gpt-4o-mini`,
//!    `logprobs=true, top_logprobs=5`).**
//!    Only invoked when Stage-5A raises disputed prunable relations (`-R`). Computes the
//!    exact calibrated probability `P(KEEP | text, R_k) = sigmoid(logprob("Y") - logprob("N"))`
//!    via `ModelProvider::decide()` and prunes a disputed relation **iff**
//!    `P(KEEP) < relation_drop_threshold` (dev-calibrated `0.10`), preventing single-model
//!    over-pruning while collapsing speculative co-occurrence false positives.
//! 3. **Zero-UFR Grounding Hygiene.**
//!    Every recovered `+R` relation is validated against the ontology schema and Rust's
//!    strict 3-sentence grounding locality gate (`review_v11::apply`), keeping `UFR = 0.000%`.

pub mod decision;

use async_trait::async_trait;
use std::collections::HashMap;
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
use crate::provider::{CompletionRequest, DecisionRequest};
use crate::schema::ExtractionOptions;

pub const NAME: &str = "grounded_v13";

/// Default cross-family adjudicator model for Stage-5A (`grounded_v13`).
pub const DEFAULT_ADJUDICATOR_MODEL_V13: &str = "openai/gpt-5.6-luna";

/// Default calibrated logprob Decision Model for Stage-5B (`grounded_v13`).
pub const DEFAULT_DECISION_MODEL_V13: &str = "openai/gpt-4o-mini";

/// Dev-calibrated `P(KEEP)` threshold below which a Stage-5A disputed relation is pruned.
pub const DEFAULT_RELATION_DROP_THRESHOLD_V13: f64 = 0.10;

#[derive(Debug, Clone)]
pub struct GroundedV13Config {
    /// Inherited VLM + LLM pipeline configuration from `grounded_v12`.
    pub v12: GroundedV12Config,
    /// Enable Stage-5 cross-family adjudication + calibrated logprob decision gate.
    pub enable_decision_stage: bool,
    /// Cross-family adjudicator model (Stage-5A).
    pub adjudicator_model: String,
    /// Calibrated logprob Decision Model (Stage-5B).
    pub decision_model: String,
    /// Calibrated `P(KEEP)` threshold below which a disputed relation is moved to `held`.
    pub relation_drop_threshold: f64,
    /// Longest document (in characters) that runs Stage-5.
    pub decision_max_chars: usize,
    /// Maximum entities listed in Stage-5 prompts.
    pub decision_max_entities: usize,
}

impl Default for GroundedV13Config {
    fn default() -> Self {
        let v12 = GroundedV12Config::default();
        let max_chars = v12.adjudicate_max_chars;
        Self {
            v12,
            enable_decision_stage: true,
            adjudicator_model: DEFAULT_ADJUDICATOR_MODEL_V13.to_string(),
            decision_model: DEFAULT_DECISION_MODEL_V13.to_string(),
            relation_drop_threshold: DEFAULT_RELATION_DROP_THRESHOLD_V13,
            decision_max_chars: max_chars,
            decision_max_entities: 60,
        }
    }
}

pub struct GroundedV13Strategy {
    cfg: GroundedV13Config,
    v12: GroundedV12Strategy,
    prices: PriceTable,
}

impl Default for GroundedV13Strategy {
    fn default() -> Self {
        Self::new(GroundedV13Config::default())
    }
}

impl GroundedV13Strategy {
    pub fn new(cfg: GroundedV13Config) -> Self {
        Self {
            v12: GroundedV12Strategy::new(cfg.v12.clone()),
            prices: PriceTable::frozen(),
            cfg,
        }
    }

    pub fn take_stats(&self) -> Vec<DocStats> {
        self.v12.take_stats()
    }

    pub fn config(&self) -> &GroundedV13Config {
        &self.cfg
    }

    fn adjudicator_model(&self, options: &ExtractionOptions) -> String {
        options
            .provider
            .as_ref()
            .and_then(|p| p.model.clone())
            .unwrap_or_else(|| self.cfg.adjudicator_model.clone())
    }

    async fn run_decision_stage(
        &self,
        ir: &mut OntologyIR,
        text: &str,
        options: &ExtractionOptions,
        ctx: &PipelineContext,
    ) -> Result<()> {
        let t0 = Instant::now();
        let schema = ir.schema.clone();
        let (raw, norm) = glean::sentences(text);
        if raw.is_empty() {
            return Ok(());
        }

        let mut order: Vec<(usize, usize)> = ir
            .entities
            .iter()
            .enumerate()
            .filter_map(|(i, e)| {
                glean::mention_sentences(&norm, e)
                    .first()
                    .map(|&first| (first, i))
            })
            .collect();
        order.sort_unstable();
        order.truncate(self.cfg.decision_max_entities);
        let ent_order: Vec<usize> = order.into_iter().map(|(_, i)| i).collect();
        if ent_order.len() < 2 {
            return Ok(());
        }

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

        let mut rel_order: Vec<usize> = Vec::new();
        let mut listed_rels: Vec<(String, usize, usize)> = Vec::new();
        for (ri, r) in ir.relations.iter().enumerate() {
            if let (Some(&si), Some(&ti)) =
                (pos.get(r.source_id.as_str()), pos.get(r.target_id.as_str()))
            {
                rel_order.push(ri);
                listed_rels.push((r.relation_type.clone(), si, ti));
            }
        }

        // Stage-5A: Cross-family adjudicator call.
        let adj_model = self.adjudicator_model(options);
        let adj_req = CompletionRequest {
            max_tokens: None,
            modality: Modality::Text,
            system_prompt: format!(
                "[{}]\n{}",
                decision::PROMPT_VERSION_ADJUDICATE_V13,
                decision::adjudicator_system_prompt(&schema)
            ),
            user_prompt: decision::adjudicator_user_prompt(text, &listed_ents, &listed_rels),
            images: vec![],
            audio: None,
            json_schema: None,
            model_override: Some(adj_model),
            temperature: Some(0.0),
        };
        let adj_resp = {
            let _permit = ctx
                .ai_semaphore
                .acquire()
                .await
                .map_err(|_| EngineError::Internal("AI semaphore closed".to_string()))?;
            ctx.provider.complete(adj_req).await
        };
        let adj = match adj_resp {
            Ok(r) => r,
            Err(e) => {
                ctx.metrics.record_ai_call(0, 0, false);
                warn!(
                    strategy = NAME,
                    file = %ctx.filename,
                    error = %e,
                    "grounded_v13 stage-5a adjudicator failed; keeping v12 graph"
                );
                return Ok(());
            }
        };
        ctx.metrics
            .record_ai_call(adj.prompt_tokens, adj.completion_tokens, true);
        let adj_cost = self
            .prices
            .cost(
                &adj.model_used,
                adj.prompt_tokens,
                adj.cached_tokens,
                adj.completion_tokens,
            )
            .or(adj.reported_cost_usd)
            .unwrap_or(0.0);
        ctx.metrics.record_route(Route::Small.as_str());
        ctx.metrics.record_cost(adj_cost);
        {
            let m = &mut ir.meta;
            m.ai_calls = Some(m.ai_calls.unwrap_or(0) + 1);
            m.tokens_in = Some(m.tokens_in.unwrap_or(0) + adj.prompt_tokens);
            m.tokens_out = Some(m.tokens_out.unwrap_or(0) + adj.completion_tokens);
            m.cost_usd = Some(m.cost_usd.unwrap_or(0.0) + adj_cost);
        }

        let parsed = decision::parse_delta(&adj.content);

        // Stage-5B: Confidence-routed calibrated logprob Decision Model (only when Stage-5A
        // flags at least one prunable relation `-R`).
        let mut seen_disputes = std::collections::HashSet::new();
        let mut dispute_rel_indices: Vec<usize> = Vec::new();
        let mut dispute_triples: Vec<(String, String, String)> = Vec::new();
        let id_to_name: HashMap<&str, String> = ir
            .entities
            .iter()
            .map(|e| (e.id.as_str(), glean::entity_name(e)))
            .collect();
        for &k in &parsed.remove_relations {
            if let Some(&ridx) = rel_order.get(k) {
                if let Some(r) = ir.relations.get(ridx) {
                    if decision::is_prunable_relation_type(&r.relation_type)
                        && seen_disputes.insert(ridx)
                    {
                        let sn = id_to_name
                            .get(r.source_id.as_str())
                            .cloned()
                            .unwrap_or_default();
                        let tn = id_to_name
                            .get(r.target_id.as_str())
                            .cloned()
                            .unwrap_or_default();
                        dispute_rel_indices.push(ridx);
                        dispute_triples.push((r.relation_type.clone(), sn, tn));
                    }
                }
            }
        }

        let mut dispute_scores: HashMap<usize, f64> = HashMap::new();
        if !dispute_triples.is_empty() {
            let max_tokens = (dispute_triples.len() as u32).saturating_mul(8).max(32);
            let dec_req = DecisionRequest {
                system_prompt: format!(
                    "[{}]\n{}",
                    decision::PROMPT_VERSION_DECISION_V13,
                    decision::logprob_decision_system_prompt(&schema)
                ),
                user_prompt: decision::logprob_decision_user_prompt(text, &dispute_triples),
                model: self.cfg.decision_model.clone(),
                max_tokens,
                logprobs: true,
                top_logprobs: Some(5),
                temperature: Some(0.0),
            };
            let dec_resp = {
                let _permit = ctx
                    .ai_semaphore
                    .acquire()
                    .await
                    .map_err(|_| EngineError::Internal("AI semaphore closed".to_string()))?;
                ctx.provider.decide(dec_req).await
            };
            match dec_resp {
                Ok(d) => {
                    ctx.metrics
                        .record_ai_call(d.prompt_tokens, d.completion_tokens, true);
                    let dec_cost = self
                        .prices
                        .cost(
                            &d.model_used,
                            d.prompt_tokens,
                            d.cached_tokens,
                            d.completion_tokens,
                        )
                        .or(d.reported_cost_usd)
                        .unwrap_or(0.0);
                    ctx.metrics.record_route(Route::Small.as_str());
                    ctx.metrics.record_cost(dec_cost);
                    {
                        let m = &mut ir.meta;
                        m.ai_calls = Some(m.ai_calls.unwrap_or(0) + 1);
                        m.tokens_in = Some(m.tokens_in.unwrap_or(0) + d.prompt_tokens);
                        m.tokens_out = Some(m.tokens_out.unwrap_or(0) + d.completion_tokens);
                        m.cost_usd = Some(m.cost_usd.unwrap_or(0.0) + dec_cost);
                    }
                    dispute_scores = decision::parse_logprob_scores(&d.content, &d.token_logprobs);
                }
                Err(e) => {
                    ctx.metrics.record_ai_call(0, 0, false);
                    warn!(
                        strategy = NAME,
                        file = %ctx.filename,
                        error = %e,
                        "grounded_v13 stage-5b logprob decision call failed; skipping -R drops"
                    );
                }
            }
        }

        let rep = decision::apply(
            ir,
            &schema,
            &norm,
            &raw,
            &ent_order,
            &rel_order,
            &parsed,
            &dispute_rel_indices,
            &dispute_scores,
            self.cfg.relation_drop_threshold,
        );
        // Re-apply strict zero-UFR grounding & demonym-WITHIN hygiene gate.
        let _ = review_v11::apply(ir, text, &norm);
        info!(
            strategy = NAME,
            file = %ctx.filename,
            routed_disputes = rep.routed_disputes,
            removed_entities = rep.removed_entities,
            removed_relations = rep.removed_relations,
            added_relations = rep.added_relations,
            elapsed_ms = t0.elapsed().as_millis() as u64,
            "grounded_v13 stage-5 dual-model decision"
        );
        Ok(())
    }
}

/// Renames the strategy in JSON written straight from an earlier version's arena.
fn rename_strategy(bytes: Vec<u8>) -> Vec<u8> {
    const FROM: &[u8] = b"\"extraction_strategy\":\"grounded_v12\"";
    const TO: &[u8] = b"\"extraction_strategy\":\"grounded_v13\"";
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
impl ExtractionStrategy for GroundedV13Strategy {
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
        if input.modality == Modality::Text && self.cfg.enable_decision_stage {
            let text = borrow_full_text(input);
            let model_path = ir.meta.ai_calls.unwrap_or(0) > 0;
            if model_path
                && !ir.schema.relation_types.is_empty()
                && ir.entities.len() >= 2
                && text.chars().count() <= self.cfg.decision_max_chars
            {
                self.run_decision_stage(&mut ir, &text, options, ctx)
                    .await?;
            }
        }
        Ok(ir)
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configures_v13_without_mutating_v12_defaults() {
        let c = GroundedV13Config::default();
        assert!(c.enable_decision_stage);
        assert_eq!(c.adjudicator_model, DEFAULT_ADJUDICATOR_MODEL_V13);
        assert_eq!(c.decision_model, DEFAULT_DECISION_MODEL_V13);
        assert!((c.relation_drop_threshold - DEFAULT_RELATION_DROP_THRESHOLD_V13).abs() < 1e-9);
        assert!(c.v12.enable_adjudicate);
    }

    #[test]
    fn renames_arena_json() {
        let b = br#"{"meta":{"extraction_strategy":"grounded_v12","x":1}}"#.to_vec();
        assert_eq!(
            rename_strategy(b),
            br#"{"meta":{"extraction_strategy":"grounded_v13","x":1}}"#.to_vec()
        );
    }
}
