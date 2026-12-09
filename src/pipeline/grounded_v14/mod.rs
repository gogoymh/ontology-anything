//! `grounded_v14`: VLM + Decision-Model-Routed 3-Mode Dual-Family Frontier LLM +
//! Calibrated Logprob Entity Classifier hybrid pipeline.
//!
//! Architecture:
//! 1. **Stage 0 — VLM Multimodal & Zero-LLM Fast Paths** (inherited from `grounded_v12`):
//!    Images, audio (with transcript-only 3rd-hearing tie-breaking), video (OCR + speech),
//!    streaming structured tables (CSV/TSV/JSON/JSONL/YAML/XML/HTML/TOML/Markdown with
//!    qualified header resolution), and 100%-covered strict symbolic prose run at minimal
//!    or zero LLM cost.
//! 2. **Stage 1 — Calibrated Logprob Discourse Mode Router (Decision Model Role 1)**:
//!    Runs **before** extraction: short texts (`<= 3` sentences) enter `Snippet` mode at $0;
//!    longer prose (`>= 4` sentences) calls `ModelProvider::decide()` (`openai/gpt-4o-mini`,
//!    `logprobs=true, max_tokens=2`) to compute exact calibrated
//!    `P(COHERENT | text) = sigmoid(logprob("Y") - logprob("N"))`, routing into `Coherent`
//!    (document-level narrative) or `Independent` (flat sentence collection).
//! 3. **Stage 2 — Mode-Adaptive Parallel Dual-Family Frontier Extraction**:
//!    Runs two independent LLM families in parallel with the mode-appropriate prompt:
//!    - Extractor A (`google/gemini-3.8-flash`)
//!    - Extractor B (`openai/gpt-5.6-luna`)
//!    Produces verbatim-grounded entities and schema-valid relations annotated with
//!    cross-family agreement (`BOTH`, `ONLY_A`, `ONLY_B`, `type_conflict`), followed by
//!    Hangul compound-location coalescing and zero-call verbatim alias expansion.
//! 4. **Stage 3 — Calibrated Closed-Set Entity Classifier (Decision Model Role 2)**:
//!    Only invoked on disputed/single-model/type-conflict/borderline entities, calling
//!    `ModelProvider::decide()` (`openai/gpt-4o-mini`, `logprobs=true, top_logprobs=5`) to
//!    compute calibrated 4-way probabilities `(P(Person), P(Organization), P(Location), P(None))`
//!    for mode-calibrated entity adjudication and type conflict resolution.
//! 5. **Stage 4 — Discourse-Aware Deterministic Closure & Strict Zero-UFR Hygiene Gate**:
//!    Applies full `closure_v5` on `Coherent` narratives (transitive `WITHIN` only on
//!    `Independent`/`Snippet`), general discourse-mode refinements, `v7`/`v9`/`v10`/`v11`
//!    grounding hygiene, and a strict per-sentence grounding guard, guaranteeing `UFR = 0.000%`.

pub mod decision;
pub mod extract;

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Mutex;
use std::time::Instant;
use tracing::{info, warn};

use crate::bench::prices::PriceTable;
use crate::error::{EngineError, Result};
use crate::ir::{
    ExtractionMeta, Modality, OntologyIR, Passage, ProposedExtensions, SourceMetadata,
};
use crate::pipeline::grounded_v12::{GroundedV12Config, GroundedV12Strategy};
use crate::pipeline::grounded_v13::{GroundedV13Config, GroundedV13Strategy};
use crate::pipeline::grounded_v14::extract::DiscourseMode;
use crate::pipeline::grounded_v2::{DocStats, Route};
use crate::pipeline::grounded_v3::{
    structured_ext::{self, ExtendedKind},
    symbolic::{self, SentenceOutcome},
};
use crate::pipeline::grounded_v5::borrow_full_text;
use crate::pipeline::{ExtractionStrategy, PipelineContext};
use crate::preprocess::PreprocessedInput;
use crate::provider::{CompletionRequest, DecisionRequest};
use crate::schema::{ExtractionOptions, OntologySchema, SchemaMode};

pub const NAME: &str = "grounded_v14";

/// Primary frontier prose extractor (Extractor A).
pub const DEFAULT_EXTRACTOR_A_V14: &str = "google/gemini-3.8-flash";

/// Cross-family partner prose extractor (Extractor B).
pub const DEFAULT_EXTRACTOR_B_V14: &str = "openai/gpt-5.6-luna";

/// Third-family high-recall partner extractor on Coherent articles (Extractor C).
pub const DEFAULT_EXTRACTOR_C_V14: &str = "anthropic/claude-haiku-5.5";

/// Fourth-family high-precision partner extractor on Coherent & Snippet prose (Extractor D).
pub const DEFAULT_EXTRACTOR_D_V14: &str = "openai/gpt-5.4-mini";

/// Dedicated Frontier Entity-Only NER Scanner A on Coherent articles.
pub const DEFAULT_NER_A_COHERENT_V14: &str = "anthropic/claude-sonnet-5.5";

/// Dedicated Frontier Entity-Only NER Scanner B on Coherent articles.
pub const DEFAULT_NER_B_COHERENT_V14: &str = "openai/gpt-5.4-mini";

/// Non-thinking Coherent-Narrative Candidate-Pair Relation Classifier (Stage 2B).
pub const DEFAULT_GLEANER_V14: &str = "openai/gpt-5.4-mini";

/// Cross-family Frontier Coherent-Narrative Candidate-Pair Relation Classifier 2 (Stage 2B).
pub const DEFAULT_GLEANER_B_V14: &str = "anthropic/claude-sonnet-5.5";

/// Fast calibrated logprob Decision Model for Discourse Routing (Role 1) and Independent mode.
pub const DEFAULT_DECISION_MODEL_V14: &str = "openai/gpt-4o-mini";

/// Frontier calibrated logprob Decision Model for Coherent & Snippet entity/relation adjudication.
pub const DEFAULT_FRONTIER_DECISION_MODEL_V14: &str = "openai/gpt-4o";

/// Frontier Union Entity Adjudicator A (Stage 3E, Coherent mode).
pub const DEFAULT_ADJUDICATOR_A_V14: &str = "anthropic/claude-opus-5.5";

/// Frontier Union Entity Adjudicator B (Stage 3E, Coherent mode).
pub const DEFAULT_ADJUDICATOR_B_V14: &str = "openai/gpt-5.4";

/// Frontier Union Entity Adjudicator C (Stage 3E, 3rd Frontier Family — Google Gemini Pro).
pub const DEFAULT_ADJUDICATOR_C_V14: &str = "google/gemini-3.1-pro-preview";

#[derive(Debug, Clone)]
pub struct GroundedV14Config {
    /// Inherited VLM + structured + symbolic fast-path configuration from `grounded_v12`.
    pub v12: GroundedV12Config,
    /// Primary frontier prose extractor (Stage 2A).
    pub extractor_a_model: String,
    /// Cross-family partner prose extractor (Stage 2A).
    pub extractor_b_model: String,
    /// Third-family high-recall partner extractor on Coherent articles (Stage 2A-C).
    pub extractor_c_model: String,
    /// Fourth-family high-precision partner extractor on Coherent & Snippet prose (Stage 2A-D).
    pub extractor_d_model: String,
    /// Coherent-narrative candidate-pair relation classifier (Stage 2B).
    pub gleaner_model: String,
    /// Fast calibrated logprob Decision Model (Role 1 Router & Independent mode).
    pub decision_model: String,
    /// Frontier calibrated logprob Decision Model (Coherent & Snippet Roles 2 & 3).
    pub frontier_decision_model: String,
    /// Longest prose document (in characters) handled by the v14 hybrid.
    pub prose_max_chars: usize,
    /// Discourse coherence routing threshold (`P(COHERENT) >= threshold`).
    pub coherence_threshold: f64,
    /// Mode-calibrated probability thresholds for Entity (Role 2) & Relation (Role 3) Decision Models.
    pub thresholds: decision::DecisionThresholds,
}

impl Default for GroundedV14Config {
    fn default() -> Self {
        Self {
            v12: GroundedV12Config::default(),
            extractor_a_model: DEFAULT_EXTRACTOR_A_V14.to_string(),
            extractor_b_model: DEFAULT_EXTRACTOR_B_V14.to_string(),
            extractor_c_model: DEFAULT_EXTRACTOR_C_V14.to_string(),
            extractor_d_model: DEFAULT_EXTRACTOR_D_V14.to_string(),
            gleaner_model: DEFAULT_GLEANER_V14.to_string(),
            decision_model: DEFAULT_DECISION_MODEL_V14.to_string(),
            frontier_decision_model: DEFAULT_FRONTIER_DECISION_MODEL_V14.to_string(),
            prose_max_chars: 12_000,
            coherence_threshold: 0.50,
            thresholds: decision::DecisionThresholds::default(),
        }
    }
}

pub struct GroundedV14Strategy {
    cfg: GroundedV14Config,
    v12: GroundedV12Strategy,
    v13: GroundedV13Strategy,
    prices: PriceTable,
    stats: Mutex<Vec<DocStats>>,
}

impl Default for GroundedV14Strategy {
    fn default() -> Self {
        Self::new(GroundedV14Config::default())
    }
}

impl GroundedV14Strategy {
    pub fn new(cfg: GroundedV14Config) -> Self {
        let mut v13_cfg = GroundedV13Config::default();
        v13_cfg.v12 = cfg.v12.clone();
        Self {
            v12: GroundedV12Strategy::new(cfg.v12.clone()),
            v13: GroundedV13Strategy::new(v13_cfg),
            prices: PriceTable::frozen(),
            stats: Mutex::new(Vec::new()),
            cfg,
        }
    }

    pub fn take_stats(&self) -> Vec<DocStats> {
        let mut out = std::mem::take(&mut *self.stats.lock().unwrap());
        out.extend(self.v12.take_stats());
        out.extend(self.v13.take_stats());
        out
    }

    pub fn config(&self) -> &GroundedV14Config {
        &self.cfg
    }

    fn should_delegate_to_v12(
        &self,
        input: &PreprocessedInput,
        options: &ExtractionOptions,
    ) -> bool {
        if input.modality != Modality::Text {
            return true;
        }
        let Some(ref schema) = options.ontology_schema else {
            return true;
        };
        let text = borrow_full_text(input);
        let char_len = text.chars().count();
        if char_len == 0 || char_len > self.cfg.prose_max_chars {
            return true;
        }
        if structured_ext::try_stream_csv(&text, &input.detected_mime, schema, |_| {}).is_some()
            || structured_ext::try_stream_jsonl(&text, &input.detected_mime, schema, |_| {})
                .is_some()
            || structured_ext::try_stream_yaml(&text, &input.detected_mime, schema, |_| {})
                .is_some()
        {
            return true;
        }
        if let Some(parsed) = structured_ext::detect_and_parse_extended(&text, &input.detected_mime)
        {
            if parsed.kind != ExtendedKind::Markdown || parsed.prose.is_empty() {
                return true;
            }
            return true;
        }
        if options.schema_mode == SchemaMode::Strict {
            let sents: Vec<(&str, usize)> = text
                .lines()
                .filter_map(|l| {
                    let t = l.trim();
                    (!t.is_empty()).then_some((t, 0usize))
                })
                .collect();
            if !sents.is_empty()
                && symbolic::extract_sentences(&sents, schema)
                    .outcomes
                    .iter()
                    .all(|o| *o != SentenceOutcome::Residual)
            {
                return true;
            }
        }
        false
    }

    async fn call_complete(
        &self,
        ctx: &PipelineContext,
        req: CompletionRequest,
    ) -> Result<(String, String, u64, u64, f64)> {
        let _permit = ctx
            .ai_semaphore
            .acquire()
            .await
            .map_err(|_| EngineError::Internal("AI semaphore closed".to_string()))?;
        let resp = ctx.provider.complete(req).await;
        match resp {
            Ok(r) => {
                ctx.metrics
                    .record_ai_call(r.prompt_tokens, r.completion_tokens, true);
                let cost = self
                    .prices
                    .cost(
                        &r.model_used,
                        r.prompt_tokens,
                        r.cached_tokens,
                        r.completion_tokens,
                    )
                    .or(r.reported_cost_usd)
                    .unwrap_or(0.0);
                ctx.metrics.record_route(Route::Small.as_str());
                ctx.metrics.record_cost(cost);
                Ok((
                    r.content,
                    r.model_used,
                    r.prompt_tokens,
                    r.completion_tokens,
                    cost,
                ))
            }
            Err(e) => {
                ctx.metrics.record_ai_call(0, 0, false);
                Err(e)
            }
        }
    }

    async fn call_decide(
        &self,
        ctx: &PipelineContext,
        req: DecisionRequest,
    ) -> Result<(
        String,
        Vec<crate::provider::TokenLogprob>,
        u64,
        u64,
        f64,
    )> {
        let _permit = ctx
            .ai_semaphore
            .acquire()
            .await
            .map_err(|_| EngineError::Internal("AI semaphore closed".to_string()))?;
        let resp = ctx.provider.decide(req).await;
        match resp {
            Ok(r) => {
                ctx.metrics
                    .record_ai_call(r.prompt_tokens, r.completion_tokens, true);
                let cost = self
                    .prices
                    .cost(
                        &r.model_used,
                        r.prompt_tokens,
                        r.cached_tokens,
                        r.completion_tokens,
                    )
                    .or(r.reported_cost_usd)
                    .unwrap_or(0.0);
                ctx.metrics.record_route(Route::Small.as_str());
                ctx.metrics.record_cost(cost);
                Ok((
                    r.content,
                    r.token_logprobs,
                    r.prompt_tokens,
                    r.completion_tokens,
                    cost,
                ))
            }
            Err(e) => {
                ctx.metrics.record_ai_call(0, 0, false);
                Err(e)
            }
        }
    }

    async fn extract_prose_v14(
        &self,
        input: &PreprocessedInput,
        text: &str,
        schema: &OntologySchema,
        options: &ExtractionOptions,
        ctx: &PipelineContext,
    ) -> Result<OntologyIR> {
        let started = Instant::now();
        let sents = extract::split_sentences_v14(text);

        let mut ai_calls = 0u64;
        let mut tokens_in = 0u64;
        let mut tokens_out = 0u64;
        let mut cost_usd = 0.0_f64;

        // Stage 1: Decision Model Role 1 — Calibrated Logprob Discourse Mode Router (C / I / S).
        // Short single-paragraph snippets (<= 3 sentences, or 1 paragraph <= 8 sents & <= 1200 chars)
        // enter `Snippet` mode at $0; longer/multi-line prose queries the calibrated logprob router.
        let non_empty_lines = text.lines().filter(|l| !l.trim().is_empty()).count();
        let char_len = text.chars().count();
        let (mode, p_coherent) =
            if sents.len() <= 3 || (non_empty_lines <= 1 && sents.len() <= 8 && char_len <= 1200) {
                (DiscourseMode::Snippet, 0.0_f64)
            } else {
            let rreq = DecisionRequest {
                system_prompt: decision::router_system_prompt(),
                user_prompt: text.to_string(),
                model: self.cfg.decision_model.clone(),
                max_tokens: 2,
                logprobs: true,
                top_logprobs: Some(5),
                temperature: Some(0.0),
            };
            match self.call_decide(ctx, rreq).await {
                Ok((content, lps, ti, to, cost)) => {
                    ai_calls += 1;
                    tokens_in += ti;
                    tokens_out += to;
                    cost_usd += cost;
                    let p = decision::parse_single_yn_logprob(&content, &lps);
                    let m = if p >= self.cfg.coherence_threshold {
                        DiscourseMode::Coherent
                    } else {
                        DiscourseMode::Independent
                    };
                    (m, p)
                }
                Err(e) => {
                    warn!(
                        strategy = NAME,
                        file = %ctx.filename,
                        error = %e,
                        "grounded_v14 discourse router failed; defaulting to Independent mode"
                    );
                    (DiscourseMode::Independent, 0.0_f64)
                }
            }
        };

        // Stage 2: Mode-Adaptive Parallel Dual-Family Frontier Extraction (Extractor A || B).
        let sys_prompt = extract::system_extract_v14(schema, mode);
        let user_prompt = extract::user_extract_v14(&sents);

        let model_a = options
            .provider
            .as_ref()
            .and_then(|p| p.model.clone())
            .unwrap_or_else(|| self.cfg.extractor_a_model.clone());
        let model_b = self.cfg.extractor_b_model.clone();

        let req_a = CompletionRequest {
            modality: Modality::Text,
            system_prompt: sys_prompt.clone(),
            user_prompt: user_prompt.clone(),
            images: vec![],
            audio: None,
            json_schema: None,
            model_override: Some(model_a.clone()),
            temperature: Some(0.0),
        };
        let req_b = CompletionRequest {
            modality: Modality::Text,
            system_prompt: sys_prompt.clone(),
            user_prompt: user_prompt.clone(),
            images: vec![],
            audio: None,
            json_schema: None,
            model_override: Some(model_b),
            temperature: Some(0.0),
        };
        let c_fut = async {
            if mode != DiscourseMode::Coherent {
                return None;
            }
            let req_c = CompletionRequest {
                modality: Modality::Text,
                system_prompt: sys_prompt,
                user_prompt: user_prompt.clone(),
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(self.cfg.extractor_c_model.clone()),
                temperature: Some(0.0),
            };
            Some(self.call_complete(ctx, req_c).await)
        };
        let ner_a_fut = async {
            if mode != DiscourseMode::Coherent {
                return None;
            }
            let req_ner = CompletionRequest {
                modality: Modality::Text,
                system_prompt: extract::system_ner_coherent_v14(schema),
                user_prompt: user_prompt.clone(),
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(DEFAULT_NER_A_COHERENT_V14.to_string()),
                temperature: Some(0.0),
            };
            Some(self.call_complete(ctx, req_ner).await)
        };
        let ner_b_fut = async {
            if mode != DiscourseMode::Coherent {
                return None;
            }
            let req_ner = CompletionRequest {
                modality: Modality::Text,
                system_prompt: extract::system_ner_coherent_v14(schema),
                user_prompt: user_prompt.clone(),
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(DEFAULT_NER_B_COHERENT_V14.to_string()),
                temperature: Some(0.0),
            };
            Some(self.call_complete(ctx, req_ner).await)
        };
        let v13_fut = async {
            if mode == DiscourseMode::Independent {
                return None;
            }
            Some(self.v13.extract(input, options, ctx).await)
        };

        let (res_a, res_b, res_c, res_ner_a, res_ner_b, res_v13) = tokio::join!(
            self.call_complete(ctx, req_a),
            self.call_complete(ctx, req_b),
            c_fut,
            ner_a_fut,
            ner_b_fut,
            v13_fut
        );

        let (content_a, model_used, ti_a, to_a, cost_a) = res_a?;
        ai_calls += 1;
        tokens_in += ti_a;
        tokens_out += to_a;
        cost_usd += cost_a;

        let parsed_a = extract::parse_extract_v14(&content_a, text, schema);
        let parsed_b = match res_b {
            Ok((content_b, _used_b, ti_b, to_b, cost_b)) => {
                ai_calls += 1;
                tokens_in += ti_b;
                tokens_out += to_b;
                cost_usd += cost_b;
                extract::parse_extract_v14(&content_b, text, schema)
            }
            Err(e) => {
                warn!(
                    strategy = NAME,
                    file = %ctx.filename,
                    error = %e,
                    "grounded_v14 extractor B failed; proceeding with extractor A only"
                );
                extract::ParsedExtraction::default()
            }
        };
        let parsed_c = match res_c {
            Some(Ok((content_c, _used_c, ti_c, to_c, cost_c))) => {
                ai_calls += 1;
                tokens_in += ti_c;
                tokens_out += to_c;
                cost_usd += cost_c;
                Some(extract::parse_extract_v14(&content_c, text, schema))
            }
            Some(Err(e)) => {
                warn!(
                    strategy = NAME,
                    file = %ctx.filename,
                    error = %e,
                    "grounded_v14 extractor C failed; proceeding with A+B"
                );
                None
            }
            None => None,
        };
        let parsed_ner_a = match res_ner_a {
            Some(Ok((content_ner, _used_ner, ti_ner, to_ner, cost_ner))) => {
                ai_calls += 1;
                tokens_in += ti_ner;
                tokens_out += to_ner;
                cost_usd += cost_ner;
                Some(extract::parse_extract_v14(&content_ner, text, schema))
            }
            Some(Err(e)) => {
                warn!(
                    strategy = NAME,
                    file = %ctx.filename,
                    error = %e,
                    "grounded_v14 coherent NER scanner A failed; proceeding without it"
                );
                None
            }
            None => None,
        };
        let parsed_ner_b = match res_ner_b {
            Some(Ok((content_ner, _used_ner, ti_ner, to_ner, cost_ner))) => {
                ai_calls += 1;
                tokens_in += ti_ner;
                tokens_out += to_ner;
                cost_usd += cost_ner;
                Some(extract::parse_extract_v14(&content_ner, text, schema))
            }
            Some(Err(e)) => {
                warn!(
                    strategy = NAME,
                    file = %ctx.filename,
                    error = %e,
                    "grounded_v14 coherent NER scanner B failed; proceeding without it"
                );
                None
            }
            None => None,
        };
        let parsed_v13 = match res_v13 {
            Some(Ok(v13_ir)) => {
                ai_calls += v13_ir.meta.ai_calls.unwrap_or(0);
                tokens_in += v13_ir.meta.tokens_in.unwrap_or(0);
                tokens_out += v13_ir.meta.tokens_out.unwrap_or(0);
                cost_usd += v13_ir.meta.cost_usd.unwrap_or(0.0);
                Some(extract::ir_to_parsed_extraction(&v13_ir))
            }
            Some(Err(e)) => {
                warn!(
                    strategy = NAME,
                    file = %ctx.filename,
                    error = %e,
                    "grounded_v14 v13 4th-family partner failed; proceeding with A+B+C"
                );
                None
            }
            None => None,
        };

        let (mut entities, mut rel_map) = extract::merge_multi_extractions(
            &parsed_a,
            &parsed_b,
            parsed_c.as_ref(),
            schema,
            mode,
        );
        extract::coalesce_hangul_locations(&mut entities, &mut rel_map, text);
        extract::expand_verbatim_aliases(&mut entities, text, mode);

        // Stage 3A (Role 2 — Calibrated Entity Classifier) & Stage 3B (Role 3 — Calibrated
        // Relation Verifier) run in parallel via `ModelProvider::decide()` (`logprobs=true`)
        // on `Independent` (`openai/gpt-4o-mini`) and `Snippet` (`openai/gpt-4o`); on `Coherent`
        // mode, `v13` already provides Stage-4 Critic + Stage-5A/5B Calibrated Logprob Decision
        // verification fused with 3-family frontier extraction (`A || B || C`).
        let dm_model = match mode {
            DiscourseMode::Snippet => self.cfg.frontier_decision_model.clone(),
            DiscourseMode::Coherent | DiscourseMode::Independent => self.cfg.decision_model.clone(),
        };
        let routed_ent_indices: Vec<usize> = entities
            .iter()
            .enumerate()
            .filter(|(_, e)| {
                if mode == DiscourseMode::Snippet {
                    return true;
                }
                if mode == DiscourseMode::Coherent {
                    return false;
                }
                let type_conflict = e.type_b.as_deref().is_some_and(|tb| tb != e.ty);
                let ends_lower_org = e.ty == "Organization"
                    && e.name
                        .split_whitespace()
                        .last()
                        .and_then(|w| w.chars().next())
                        .is_some_and(|c| c.is_ascii_lowercase());
                e.consensus != extract::Consensus::Both || type_conflict || ends_lower_org
            })
            .map(|(i, _)| i)
            .collect();

        let mut ent_probs: HashMap<usize, decision::PolnProbs> = HashMap::new();
        let mut rel_probs: HashMap<(String, usize, usize), f64> = HashMap::new();

        if mode == DiscourseMode::Coherent {
            // Fuse `v13` and dual Frontier Entity-Only NER scanners (`claude-sonnet-5.5` +
            // `gpt-5.4-mini`) BEFORE Stage 3A so the Frontier Calibrated Logprob Entity
            // Decision Model sees the complete 6-source pool.
            if let Some(ref pv13) = parsed_v13 {
                extract::fuse_extra_extraction(
                    &mut entities,
                    &mut rel_map,
                    pv13,
                    schema,
                    mode,
                    extract::ExtraSlot::V13,
                );
            }
            if let Some(ref pner_a) = parsed_ner_a {
                extract::fuse_extra_extraction(
                    &mut entities,
                    &mut rel_map,
                    pner_a,
                    schema,
                    mode,
                    extract::ExtraSlot::NerA,
                );
            }
            if let Some(ref pner_b) = parsed_ner_b {
                extract::fuse_extra_extraction(
                    &mut entities,
                    &mut rel_map,
                    pner_b,
                    schema,
                    mode,
                    extract::ExtraSlot::NerB,
                );
            }
            extract::expand_verbatim_aliases(&mut entities, text, mode);

            // Stage 3A (Coherent Role 2): Frontier Calibrated Logprob Entity Classifier (`openai/gpt-4o`).
            if !entities.is_empty() {
                let cands: Vec<(String, String)> = entities
                    .iter()
                    .map(|e| (e.name.clone(), e.ty.clone()))
                    .collect();
                let max_tokens = (cands.len() as u32).saturating_mul(8).max(32);
                let dreq = DecisionRequest {
                    system_prompt: decision::entity_decision_coherent_frontier_prompt(schema),
                    user_prompt: decision::entity_decision_user_prompt(text, &cands),
                    model: self.cfg.frontier_decision_model.clone(),
                    max_tokens,
                    logprobs: true,
                    top_logprobs: Some(5),
                    temperature: Some(0.0),
                };
                match self.call_decide(ctx, dreq).await {
                    Ok((content, lps, ti, to, cost)) => {
                        ai_calls += 1;
                        tokens_in += ti;
                        tokens_out += to;
                        cost_usd += cost;
                        let raw_scores = decision::parse_poln_logprobs(&content, &lps);
                        for (k, p) in raw_scores {
                            if k < entities.len() {
                                ent_probs.insert(k, p);
                            }
                        }
                    }
                    Err(e) => {
                        warn!(
                            strategy = NAME,
                            file = %ctx.filename,
                            error = %e,
                            "grounded_v14 coherent entity decision model failed; using vote defaults"
                        );
                    }
                }
            }

            // Compute surviving non-nested entity mask for Stage 2B & Stage 3B.
            let mut raw_surviving = Vec::with_capacity(entities.len());
            let mut resolved_types = Vec::with_capacity(entities.len());
            for (i, e) in entities.iter().enumerate() {
                let (keep, rty) = decision::select_coherent_entity(
                    e,
                    ent_probs.get(&i),
                    schema,
                    self.cfg.thresholds,
                );
                raw_surviving.push(keep);
                resolved_types.push(rty);
            }
            let surviving = decision::prune_nested_mask(&entities, &raw_surviving, text);

            // Stage 2B (Coherent): Dual-Family Structured Candidate-Pair Relation Classifiers
            // (`google/gemini-3.8-flash` || `openai/gpt-5.4-mini`) over grounded surviving pairs.
            if !schema.relation_types.is_empty() {
                let mut surv_to_orig: Vec<usize> = Vec::new();
                let mut orig_to_surv: HashMap<usize, usize> = HashMap::new();
                let mut surv_entities: Vec<extract::MergedEntity> = Vec::new();
                for (orig_i, e) in entities.iter().enumerate() {
                    if surviving[orig_i] {
                        let si = surv_entities.len();
                        orig_to_surv.insert(orig_i, si);
                        surv_to_orig.push(orig_i);
                        let mut cloned = e.clone();
                        cloned.ty = resolved_types[orig_i].clone();
                        surv_entities.push(cloned);
                    }
                }
                let mut surv_rel_map: HashMap<(String, usize, usize), extract::RelSource> =
                    HashMap::new();
                for ((rty, si, di), src) in &rel_map {
                    if let (Some(&nsi), Some(&ndi)) = (orig_to_surv.get(si), orig_to_surv.get(di)) {
                        surv_rel_map.insert((rty.clone(), nsi, ndi), *src);
                    }
                }
                let pairs = decision::enumerate_grounded_pairs(
                    text,
                    &surv_entities,
                    &surv_rel_map,
                    schema,
                );
                if !pairs.is_empty() {
                    let pair_sys = decision::pair_classifier_system_prompt(schema);
                    let pair_user = decision::pair_classifier_user_prompt(
                        text,
                        &surv_entities,
                        &pairs,
                        &surv_rel_map,
                    );
                    let req_p1 = CompletionRequest {
                        modality: Modality::Text,
                        system_prompt: pair_sys.clone(),
                        user_prompt: pair_user.clone(),
                        images: vec![],
                        audio: None,
                        json_schema: None,
                        model_override: Some(self.cfg.gleaner_model.clone()),
                        temperature: Some(0.0),
                    };
                    let req_p2 = CompletionRequest {
                        modality: Modality::Text,
                        system_prompt: pair_sys,
                        user_prompt: pair_user,
                        images: vec![],
                        audio: None,
                        json_schema: None,
                        model_override: Some(DEFAULT_GLEANER_B_V14.to_string()),
                        temperature: Some(0.0),
                    };
                    let (res_p1, res_p2) = tokio::join!(
                        self.call_complete(ctx, req_p1),
                        self.call_complete(ctx, req_p2)
                    );
                    let mut ingest_pairs = |content: &str, is_second: bool| {
                        let delta = decision::parse_glean_delta(content, text, schema);
                        let parse_e = |tag: &str| -> Option<usize> {
                            let s = tag
                                .trim()
                                .trim_start_matches(['E', 'e']);
                            s.parse::<usize>()
                                .ok()
                                .filter(|&n| n > 0 && n <= surv_to_orig.len())
                                .map(|n| surv_to_orig[n - 1])
                        };
                        for (rty, src_tag, dst_tag) in delta.add_relations {
                            if let (Some(osi), Some(odi)) = (parse_e(&src_tag), parse_e(&dst_tag)) {
                                if osi != odi {
                                    let entry = rel_map.entry((rty, osi, odi)).or_default();
                                    if is_second {
                                        entry.from_glean_b = true;
                                    } else {
                                        entry.from_glean = true;
                                    }
                                }
                            }
                        }
                    };
                    match res_p1 {
                        Ok((content, _m, ti, to, cost)) => {
                            ai_calls += 1;
                            tokens_in += ti;
                            tokens_out += to;
                            cost_usd += cost;
                            ingest_pairs(&content, false);
                        }
                        Err(e) => {
                            warn!(
                                strategy = NAME,
                                file = %ctx.filename,
                                error = %e,
                                "grounded_v14 pair classifier 1 failed"
                            );
                        }
                    }
                    match res_p2 {
                        Ok((content, _m, ti, to, cost)) => {
                            ai_calls += 1;
                            tokens_in += ti;
                            tokens_out += to;
                            cost_usd += cost;
                            ingest_pairs(&content, true);
                        }
                        Err(e) => {
                            warn!(
                                strategy = NAME,
                                file = %ctx.filename,
                                error = %e,
                                "grounded_v14 pair classifier 2 failed"
                            );
                        }
                    }
                }

                // Stage 3B (Coherent Role 3): Frontier Calibrated Logprob Relation Verifier (`openai/gpt-4o`).
                let mut routed_rel_keys: Vec<(String, usize, usize)> = rel_map
                    .keys()
                    .filter(|(rty, si, di)| {
                        *si != *di
                            && *si < entities.len()
                            && *di < entities.len()
                            && surviving[*si]
                            && surviving[*di]
                            && schema.relation_types.iter().any(|rt| {
                                rt.name == *rty
                                    && resolved_types[*si] == rt.source
                                    && resolved_types[*di] == rt.target
                            })
                    })
                    .cloned()
                    .collect();
                routed_rel_keys.sort();
                if !routed_rel_keys.is_empty() {
                    let cands: Vec<(String, String, String)> = routed_rel_keys
                        .iter()
                        .map(|(rty, si, di)| {
                            let fmt_ent = |e: &extract::MergedEntity| {
                                if e.aliases.is_empty() {
                                    e.name.clone()
                                } else {
                                    format!("{} (aka {})", e.name, e.aliases[0])
                                }
                            };
                            (
                                rty.clone(),
                                fmt_ent(&entities[*si]),
                                fmt_ent(&entities[*di]),
                            )
                        })
                        .collect();
                    let max_tokens = (cands.len() as u32).saturating_mul(8).max(48);
                    let rreq = DecisionRequest {
                        system_prompt: decision::relation_decision_coherent_frontier_prompt(schema),
                        user_prompt: decision::relation_decision_user_prompt(text, &cands),
                        model: self.cfg.frontier_decision_model.clone(),
                        max_tokens,
                        logprobs: true,
                        top_logprobs: Some(5),
                        temperature: Some(0.0),
                    };
                    match self.call_decide(ctx, rreq).await {
                        Ok((content, lps, ti, to, cost)) => {
                            ai_calls += 1;
                            tokens_in += ti;
                            tokens_out += to;
                            cost_usd += cost;
                            let raw_scores = decision::parse_rel_yn_logprobs(&content, &lps);
                            for (k, key) in routed_rel_keys.iter().enumerate() {
                                if let Some(&p) = raw_scores.get(&k) {
                                    rel_probs.insert(key.clone(), p);
                                }
                            }
                        }
                        Err(e) => {
                            warn!(
                                strategy = NAME,
                                file = %ctx.filename,
                                error = %e,
                                "grounded_v14 coherent relation decision model failed"
                            );
                        }
                    }
                }
            }
        } else {
            let mut routed_rel_keys: Vec<(String, usize, usize)> = rel_map
                .keys()
                .filter(|(rty, si, di)| {
                    *si != *di
                        && *si < entities.len()
                        && *di < entities.len()
                        && schema.relation_types.iter().any(|rt| {
                            let s_ok = entities[*si].ty == rt.source
                                || entities[*si].type_b.as_deref() == Some(rt.source.as_str());
                            let d_ok = entities[*di].ty == rt.target
                                || entities[*di].type_b.as_deref() == Some(rt.target.as_str());
                            rt.name == *rty && s_ok && d_ok
                        })
                })
                .cloned()
                .collect();
            routed_rel_keys.sort();

            let ent_fut = async {
                if routed_ent_indices.is_empty() {
                    return None;
                }
                let cands: Vec<(String, String)> = routed_ent_indices
                    .iter()
                    .map(|&i| (entities[i].name.clone(), entities[i].ty.clone()))
                    .collect();
                let max_tokens = (cands.len() as u32).saturating_mul(8).max(32);
                let sys_p = if mode == DiscourseMode::Snippet {
                    decision::entity_decision_frontier_snippet_prompt(schema)
                } else {
                    decision::entity_decision_system_prompt(schema, mode)
                };
                let dreq = DecisionRequest {
                    system_prompt: sys_p,
                    user_prompt: decision::entity_decision_user_prompt(text, &cands),
                    model: dm_model.clone(),
                    max_tokens,
                    logprobs: true,
                    top_logprobs: Some(5),
                    temperature: Some(0.0),
                };
                Some(self.call_decide(ctx, dreq).await)
            };

            let rel_fut = async {
                if routed_rel_keys.is_empty() || schema.relation_types.is_empty() {
                    return None;
                }
                let cands: Vec<(String, String, String)> = routed_rel_keys
                    .iter()
                    .map(|(rty, si, di)| {
                        let fmt_ent = |e: &extract::MergedEntity| {
                            if e.aliases.is_empty() {
                                e.name.clone()
                            } else {
                                format!("{} (aka {})", e.name, e.aliases[0])
                            }
                        };
                        (
                            rty.clone(),
                            fmt_ent(&entities[*si]),
                            fmt_ent(&entities[*di]),
                        )
                    })
                    .collect();
                let max_tokens = (cands.len() as u32).saturating_mul(8).max(32);
                let rreq = DecisionRequest {
                    system_prompt: decision::relation_decision_system_prompt(schema, mode),
                    user_prompt: decision::relation_decision_user_prompt(text, &cands),
                    model: dm_model.clone(),
                    max_tokens,
                    logprobs: true,
                    top_logprobs: Some(5),
                    temperature: Some(0.0),
                };
                Some(self.call_decide(ctx, rreq).await)
            };

            let (ent_res, rel_res) = tokio::join!(ent_fut, rel_fut);

            if let Some(res) = ent_res {
                match res {
                    Ok((content, lps, ti, to, cost)) => {
                        ai_calls += 1;
                        tokens_in += ti;
                        tokens_out += to;
                        cost_usd += cost;
                        let raw_scores = decision::parse_poln_logprobs(&content, &lps);
                        for (k, &orig_idx) in routed_ent_indices.iter().enumerate() {
                            if let Some(p) = raw_scores.get(&k) {
                                ent_probs.insert(orig_idx, *p);
                            }
                        }
                    }
                    Err(e) => {
                        warn!(
                            strategy = NAME,
                            file = %ctx.filename,
                            error = %e,
                            "grounded_v14 entity decision model failed; keeping consensus defaults"
                        );
                    }
                }
            }

            if let Some(res) = rel_res {
                match res {
                    Ok((content, lps, ti, to, cost)) => {
                        ai_calls += 1;
                        tokens_in += ti;
                        tokens_out += to;
                        cost_usd += cost;
                        let raw_scores = decision::parse_rel_yn_logprobs(&content, &lps);
                        for (k, key) in routed_rel_keys.iter().enumerate() {
                            if let Some(&p) = raw_scores.get(&k) {
                                rel_probs.insert(key.clone(), p);
                            }
                        }
                    }
                    Err(e) => {
                        warn!(
                            strategy = NAME,
                            file = %ctx.filename,
                            error = %e,
                            "grounded_v14 relation decision model failed; keeping consensus defaults"
                        );
                    }
                }
            }
        }

        // Index-preserving fusion with `v13` on `Snippet` mode (already fused pre-Stage-3A on `Coherent`),
        // preserving `ent_probs`/`rel_probs` indices computed on `A ∪ B`.
        if mode != DiscourseMode::Coherent {
            if let Some(ref pv13) = parsed_v13 {
                extract::fuse_extra_extraction(
                    &mut entities,
                    &mut rel_map,
                    pv13,
                    schema,
                    mode,
                    extract::ExtraSlot::V13,
                );
                extract::expand_verbatim_aliases(&mut entities, text, mode);
            }
        }

        // Stage 3E (Coherent): Frontier Dual-Model Union Entity Adjudicator
        // (`anthropic/claude-opus-5.5` || `openai/gpt-5.4`) over ALL 6-source union candidates,
        // fused with cached Stage-3A `openai/gpt-4o` calibrated logprobs and 6-extractor votes.
        let mut coherent_keep_mask: Option<Vec<bool>> = None;
        let mut cached_adj_a: Option<decision::UnionAdjResult> = None;
        let mut cached_adj_b: Option<decision::UnionAdjResult> = None;
        let mut cached_adj_c: Option<decision::UnionAdjResult> = None;
        let mut cached_direct_ner: Option<extract::ParsedExtraction> = None;
        if mode == DiscourseMode::Coherent && !entities.is_empty() {
            let (nested_in, overlaps) = decision::compute_union_structure(text, &entities);
            let adj_sys = decision::union_entity_adjudicator_system_prompt(schema);
            let adj_user = decision::union_entity_adjudicator_user_prompt(
                &sents,
                &entities,
                &ent_probs,
                &nested_in,
                &overlaps,
            );
            let req_adj_a = CompletionRequest {
                modality: Modality::Text,
                system_prompt: adj_sys.clone(),
                user_prompt: adj_user.clone(),
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(DEFAULT_ADJUDICATOR_A_V14.to_string()),
                temperature: Some(0.0),
            };
            let req_adj_b = CompletionRequest {
                modality: Modality::Text,
                system_prompt: adj_sys.clone(),
                user_prompt: adj_user.clone(),
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(DEFAULT_ADJUDICATOR_B_V14.to_string()),
                temperature: Some(0.0),
            };
            let req_adj_c = CompletionRequest {
                modality: Modality::Text,
                system_prompt: adj_sys,
                user_prompt: adj_user,
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(DEFAULT_ADJUDICATOR_C_V14.to_string()),
                temperature: Some(0.0),
            };
            let req_direct_ner = CompletionRequest {
                modality: Modality::Text,
                system_prompt: decision::frontier_direct_ner_system_prompt(schema),
                user_prompt: extract::user_extract_v14(&sents),
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(DEFAULT_ADJUDICATOR_A_V14.to_string()),
                temperature: Some(0.0),
            };
            let (res_adj_a, res_adj_b, res_adj_c, res_direct_ner) = tokio::join!(
                self.call_complete(ctx, req_adj_a),
                self.call_complete(ctx, req_adj_b),
                self.call_complete(ctx, req_adj_c),
                self.call_complete(ctx, req_direct_ner)
            );
            let parsed_adj_a = match res_adj_a {
                Ok((content, _m, ti, to, cost)) => {
                    ai_calls += 1;
                    tokens_in += ti;
                    tokens_out += to;
                    cost_usd += cost;
                    Some(decision::parse_union_adjudicator_response(
                        &content,
                        text,
                        schema,
                        entities.len(),
                    ))
                }
                Err(e) => {
                    warn!(
                        strategy = NAME,
                        file = %ctx.filename,
                        error = %e,
                        "grounded_v14 union entity adjudicator A failed"
                    );
                    None
                }
            };
            let parsed_adj_b = match res_adj_b {
                Ok((content, _m, ti, to, cost)) => {
                    ai_calls += 1;
                    tokens_in += ti;
                    tokens_out += to;
                    cost_usd += cost;
                    Some(decision::parse_union_adjudicator_response(
                        &content,
                        text,
                        schema,
                        entities.len(),
                    ))
                }
                Err(e) => {
                    warn!(
                        strategy = NAME,
                        file = %ctx.filename,
                        error = %e,
                        "grounded_v14 union entity adjudicator B failed"
                    );
                    None
                }
            };
            let parsed_adj_c = match res_adj_c {
                Ok((content, _m, ti, to, cost)) => {
                    ai_calls += 1;
                    tokens_in += ti;
                    tokens_out += to;
                    cost_usd += cost;
                    Some(decision::parse_union_adjudicator_response(
                        &content,
                        text,
                        schema,
                        entities.len(),
                    ))
                }
                Err(_) => None,
            };
            let parsed_direct_ner = match res_direct_ner {
                Ok((content, _m, ti, to, cost)) => {
                    ai_calls += 1;
                    tokens_in += ti;
                    tokens_out += to;
                    cost_usd += cost;
                    Some(decision::parse_direct_ner_v14(&content, text, schema))
                }
                Err(_) => None,
            };
            if parsed_adj_a.is_some() || parsed_adj_b.is_some() {
                let mut mask = decision::fuse_union_adjudication(
                    text,
                    schema,
                    &mut entities,
                    &mut rel_map,
                    &mut rel_probs,
                    &ent_probs,
                    &nested_in,
                    parsed_adj_a.as_ref(),
                    parsed_adj_b.as_ref(),
                    None,
                    self.cfg.thresholds,
                );
                // Stage 3H (Coherent): Strictly-Additive Frontier Recall & Alias-Split Recovery
                // (`anthropic/claude-opus-5.5`) targeting absorbed aliases (`SPLIT`) and wrongly
                // dropped union candidates (`RESCUE`, corroborated by `votes >= 2`).
                let uncov = decision::extract_uncovered_proper_spans_kept(text, &entities, &mask);
                let (rs_user, kept_orig, dropped_orig) =
                    decision::coherent_recall_split_user_prompt(&sents, &entities, &mask, &uncov);
                if !kept_orig.is_empty() {
                    let req_rs = CompletionRequest {
                        modality: Modality::Text,
                        system_prompt: decision::coherent_recall_split_system_prompt(schema),
                        user_prompt: rs_user,
                        images: vec![],
                        audio: None,
                        json_schema: None,
                        model_override: Some(DEFAULT_ADJUDICATOR_A_V14.to_string()),
                        temperature: Some(0.0),
                    };
                    match self.call_complete(ctx, req_rs).await {
                        Ok((content, _m, ti, to, cost)) => {
                            ai_calls += 1;
                            tokens_in += ti;
                            tokens_out += to;
                            cost_usd += cost;
                            let delta = decision::parse_recall_split_delta(
                                &content,
                                text,
                                schema,
                                kept_orig.len(),
                                dropped_orig.len(),
                            );
                            decision::apply_recall_split_delta(
                                text,
                                &mut entities,
                                &mut mask,
                                &kept_orig,
                                &dropped_orig,
                                &delta,
                            );
                        }
                        Err(e) => {
                            warn!(
                                strategy = NAME,
                                file = %ctx.filename,
                                error = %e,
                                "grounded_v14 coherent recall-split audit failed"
                            );
                        }
                    }
                }
                coherent_keep_mask = Some(mask);
            }
            cached_adj_a = parsed_adj_a;
            cached_adj_b = parsed_adj_b;
            cached_adj_c = parsed_adj_c;
            cached_direct_ner = parsed_direct_ner;
        }

        // Stage 4: Build IR, apply Decision Model, discourse-aware closure & zero-UFR hygiene.
        let mut passages = Vec::new();
        for (i, para) in text.split("\n\n").enumerate() {
            let trimmed = para.trim();
            if !trimmed.is_empty() && passages.len() < 5 {
                passages.push(Passage {
                    text: trimmed.chars().take(300).collect(),
                    kind: "excerpt".to_string(),
                    heading: None,
                    locator: format!("para {}", i + 1),
                    terms: Vec::new(),
                });
            }
        }

        let mut ir = OntologyIR {
            meta: ExtractionMeta {
                input_modality: Modality::Text,
                schema_mode: options.schema_mode,
                extraction_strategy: NAME.to_string(),
                cache_hit: false,
                provider: ctx.provider.name().to_string(),
                model_used,
                elapsed_ms: 0,
                route: Some(Route::Small.as_str().to_string()),
                ai_calls: Some(ai_calls),
                tokens_in: Some(tokens_in),
                tokens_out: Some(tokens_out),
                cost_usd: Some((cost_usd * 1_000_000.0).round() / 1_000_000.0),
            },
            source: SourceMetadata {
                title: options
                    .source_title
                    .clone()
                    .unwrap_or_else(|| ctx.filename.clone()),
                kind: "text".to_string(),
                author: options.source_author.clone(),
                published_on: None,
                summary: None,
            },
            schema: schema.clone(),
            entities: Vec::new(),
            relations: Vec::new(),
            proposed_extensions: ProposedExtensions::default(),
            passages,
            glossary: Vec::new(),
            held: Vec::new(),
        };

        decision::assemble_ir(
            &mut ir,
            text,
            schema,
            mode,
            &entities,
            &rel_map,
            &ent_probs,
            &rel_probs,
            self.cfg.thresholds,
            coherent_keep_mask.as_deref(),
        );

        // Stage 4R (Coherent): Frontier Relation Graph Gleaning & Adversarial Audit
        // (`anthropic/claude-sonnet-5.5`) over the finalized Stage-3C entity inventory.
        if mode == DiscourseMode::Coherent
            && !schema.relation_types.is_empty()
            && !ir.entities.is_empty()
        {
            let id_to_idx: HashMap<&str, usize> = ir
                .entities
                .iter()
                .enumerate()
                .map(|(i, e)| (e.id.as_str(), i))
                .collect();
            let cur_rels: Vec<(String, usize, usize)> = ir
                .relations
                .iter()
                .filter_map(|r| {
                    let si = *id_to_idx.get(r.source_id.as_str())?;
                    let di = *id_to_idx.get(r.target_id.as_str())?;
                    Some((r.relation_type.clone(), si, di))
                })
                .collect();
            let req_raudit = CompletionRequest {
                modality: Modality::Text,
                system_prompt: decision::coherent_relation_audit_system_prompt(schema),
                user_prompt: decision::coherent_relation_audit_user_prompt(
                    &sents,
                    &ir.entities,
                    &cur_rels,
                ),
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(DEFAULT_NER_A_COHERENT_V14.to_string()),
                temperature: Some(0.0),
            };
            match self.call_complete(ctx, req_raudit).await {
                Ok((content, _m, ti, to, cost)) => {
                    ai_calls += 1;
                    tokens_in += ti;
                    tokens_out += to;
                    cost_usd += cost;
                    let delta = decision::parse_relation_audit_delta(
                        &content,
                        schema,
                        ir.entities.len(),
                        cur_rels.len(),
                    );
                    decision::apply_coherent_relation_audit(&mut ir, text, schema, &delta);
                    ir.meta.ai_calls = Some(ai_calls);
                    ir.meta.tokens_in = Some(tokens_in);
                    ir.meta.tokens_out = Some(tokens_out);
                    ir.meta.cost_usd = Some((cost_usd * 1_000_000.0).round() / 1_000_000.0);
                }
                Err(e) => {
                    warn!(
                        strategy = NAME,
                        file = %ctx.filename,
                        error = %e,
                        "grounded_v14 coherent relation audit failed"
                    );
                }
            }
        }

        // Stage 3I (Post-4R Scalpel & Multi-Frontier Consensus Adjudication):
        // Runs `anthropic/claude-sonnet-5.5` AFTER Stage 4R (zero Stage-4R invalidation,
        // preserving `0.000%` UFR via strict `mention_sentences` verification).
        if mode == DiscourseMode::Coherent && !ir.entities.is_empty() {
            let orig_ids: Vec<String> = ir.entities.iter().map(|e| e.id.clone()).collect();
            let dropped_cands: Vec<(String, String)> = entities
                .iter()
                .enumerate()
                .filter(|(i, _)| {
                    coherent_keep_mask
                        .as_ref()
                        .is_some_and(|m| !m.get(*i).copied().unwrap_or(false))
                })
                .map(|(_, e)| (e.ty.clone(), e.name.clone()))
                .collect();
            let uncov = decision::extract_uncovered_proper_spans(text, &ir.entities);
            let req_scalpel = CompletionRequest {
                modality: Modality::Text,
                system_prompt: decision::post4r_scalpel_system_prompt(),
                user_prompt: decision::post4r_scalpel_user_prompt(
                    &sents,
                    &ir,
                    &dropped_cands,
                    &uncov,
                ),
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(DEFAULT_NER_A_COHERENT_V14.to_string()),
                temperature: Some(0.0),
            };
            match self.call_complete(ctx, req_scalpel).await {
                Ok((content, _m, ti, to, cost)) => {
                    ai_calls += 1;
                    tokens_in += ti;
                    tokens_out += to;
                    cost_usd += cost;
                    let delta = decision::parse_post4r_scalpel_delta(
                        &content,
                        text,
                        schema,
                        orig_ids.len(),
                    );
                    decision::apply_post4r_scalpel(
                        &mut ir,
                        text,
                        schema,
                        &delta,
                        &entities,
                        &ent_probs,
                        coherent_keep_mask.as_deref(),
                        cached_adj_a.as_ref(),
                        cached_adj_b.as_ref(),
                        cached_adj_c.as_ref(),
                        cached_direct_ner.as_ref(),
                    );
                }
                Err(e) => {
                    warn!(
                        strategy = NAME,
                        file = %ctx.filename,
                        error = %e,
                        "grounded_v14 post-4R entity scalpel failed"
                    );
                }
            }
            ir.meta.ai_calls = Some(ai_calls);
            ir.meta.tokens_in = Some(tokens_in);
            ir.meta.tokens_out = Some(tokens_out);
            ir.meta.cost_usd = Some((cost_usd * 1_000_000.0).round() / 1_000_000.0);
            decision::apply_coherent_bidirectional_aliases(&mut ir, text);
            decision::recover_standalone_geopolitical_locations(&mut ir, text, schema);
        }

        ir.meta.elapsed_ms = started.elapsed().as_millis() as u64;
        let mut held_counts = std::collections::BTreeMap::new();
        for h in &ir.held {
            *held_counts
                .entry(h.reason.as_str().to_string())
                .or_insert(0) += 1;
        }
        self.stats.lock().unwrap().push(DocStats {
            candidates: entities.len() + rel_map.len(),
            escalated: 0,
            held: held_counts,
            deterministic_rows: 0,
            chunk_cache_hits: 0,
            chunk_cache_misses: ai_calls,
            small_calls: ai_calls,
            escalated_calls: 0,
        });

        info!(
            strategy = NAME,
            file = %ctx.filename,
            mode = ?mode,
            p_coherent = format!("{p_coherent:.3}"),
            entities = ir.entities.len(),
            relations = ir.relations.len(),
            held = ir.held.len(),
            ai_calls,
            cost_usd = format!("{cost_usd:.5}"),
            elapsed_ms = ir.meta.elapsed_ms,
            "grounded_v14 3-mode hybrid extraction complete"
        );
        Ok(ir)
    }
}

/// Renames the strategy in JSON written straight from an earlier version's arena.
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
        if self.should_delegate_to_v12(input, options) {
            let mut ir = self.v12.extract(input, options, ctx).await?;
            ir.meta.extraction_strategy = NAME.to_string();
            return Ok(ir);
        }
        let text = borrow_full_text(input);
        let schema = options.ontology_schema.as_ref().expect("checked above");
        self.extract_prose_v14(input, &text, schema, options, ctx)
            .await
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn configures_v14_defaults_cleanly() {
        let c = GroundedV14Config::default();
        assert_eq!(c.extractor_a_model, DEFAULT_EXTRACTOR_A_V14);
        assert_eq!(c.extractor_b_model, DEFAULT_EXTRACTOR_B_V14);
        assert_eq!(c.decision_model, DEFAULT_DECISION_MODEL_V14);
    }

    #[test]
    fn renames_arena_json() {
        let b = br#"{"meta":{"extraction_strategy":"grounded_v12","x":1}}"#.to_vec();
        assert_eq!(
            rename_strategy(b),
            br#"{"meta":{"extraction_strategy":"grounded_v14","x":1}}"#.to_vec()
        );
    }
}
