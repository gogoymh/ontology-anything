//! Replay cassettes: real model responses recorded once, keyed by a BLAKE3 hash of the
//! full request, and replayed offline so benchmarks are deterministic and free.
//!
//! * `Replay` never touches the network. A request without a recorded response fails
//!   with an explicit "cassette miss" error; it never falls back to a mock answer.
//! * `Record` replays what exists and calls the wrapped live provider for the rest,
//!   refusing new calls once the USD budget is spent.

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use std::collections::{BTreeMap, BTreeSet};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex};
use std::time::{Duration, Instant};
use tracing::{info, warn};

use crate::bench::prices::PriceTable;
use crate::error::{EngineError, Result};
use crate::ir::Modality;
use crate::provider::{
    CompletionRequest, CompletionResponse, DecisionRequest, DecisionResponse, ModelProvider,
    ProviderCapabilities, StructuredDecisionAnswer, StructuredDecisionRequest,
    StructuredDecisionResponse, TokenLogprob,
};

/// Bump when the hashing scheme changes; old cassettes then miss loudly.
const KEY_VERSION: &str = "cassette-v1";
const DECISION_KEY_VERSION: &str = "decision-v1";
const STRUCTURED_DECISION_KEY_VERSION: &str = "sdecision-v1";

#[derive(Debug, Clone, Copy, PartialEq)]
pub enum CassetteMode {
    Replay,
    Record { budget_usd: f64 },
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Cassette {
    pub key: String,
    pub model_requested: String,
    pub model_used: String,
    /// BLAKE3 of system + user prompt, to tell a prompt change from a model change.
    pub prompt_hash: String,
    pub content: String,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub token_logprobs: Vec<TokenLogprob>,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub structured_answers: BTreeMap<String, StructuredDecisionAnswer>,
    pub prompt_tokens: u64,
    #[serde(default)]
    pub cached_tokens: u64,
    pub completion_tokens: u64,
    pub latency_ms: u64,
    #[serde(default)]
    pub reported_cost_usd: Option<f64>,
    pub recorded_at: String,
}

/// Token and cost totals since the last `take_usage`.
#[derive(Debug, Clone, Default, Serialize)]
pub struct UsageLedger {
    pub calls: u64,
    pub prompt_tokens: u64,
    pub cached_tokens: u64,
    pub completion_tokens: u64,
    pub cost_usd: f64,
    /// Sum of recorded provider latencies of the calls (not wall time).
    pub provider_latency_ms: u64,
    pub unpriced_models: BTreeSet<String>,
    pub misses: Vec<String>,
}

pub struct CassetteProvider {
    name: String,
    dir: PathBuf,
    mode: CassetteMode,
    /// Supplies default models and capabilities; called only in `Record` mode.
    inner: Arc<dyn ModelProvider>,
    simulate_latency: bool,
    prices: PriceTable,
    usage: Mutex<UsageLedger>,
    live_spent_usd: Mutex<f64>,
}

impl CassetteProvider {
    pub fn new(dir: impl Into<PathBuf>, mode: CassetteMode, inner: Arc<dyn ModelProvider>) -> Self {
        Self {
            name: inner.name().to_string(),
            dir: dir.into(),
            mode,
            inner,
            simulate_latency: true,
            prices: PriceTable::frozen(),
            usage: Mutex::new(UsageLedger::default()),
            live_spent_usd: Mutex::new(0.0),
        }
    }

    /// When true (default) a replayed call waits for its recorded latency, so cold-path
    /// latency measured on replay matches what the live provider took.
    pub fn with_simulated_latency(mut self, on: bool) -> Self {
        self.simulate_latency = on;
        self
    }

    pub fn take_usage(&self) -> UsageLedger {
        std::mem::take(&mut *self.usage.lock().unwrap())
    }

    pub fn live_spent_usd(&self) -> f64 {
        *self.live_spent_usd.lock().unwrap()
    }

    pub fn resolve_model(&self, req: &CompletionRequest) -> String {
        req.model_override
            .clone()
            .unwrap_or_else(|| self.inner.default_model_for(req.modality))
    }

    pub fn request_key(model: &str, req: &CompletionRequest) -> String {
        let mut h = blake3::Hasher::new();
        let mut field = |bytes: &[u8]| {
            h.update(&(bytes.len() as u64).to_le_bytes());
            h.update(bytes);
        };
        field(KEY_VERSION.as_bytes());
        field(model.as_bytes());
        field(req.modality.as_str().as_bytes());
        field(format!("{:?}", req.temperature).as_bytes());
        field(req.system_prompt.as_bytes());
        field(req.user_prompt.as_bytes());
        let schema = req
            .json_schema
            .as_ref()
            .map(|s| s.to_string())
            .unwrap_or_default();
        field(schema.as_bytes());
        for img in &req.images {
            field(img.mime_type.as_bytes());
            field(blake3::hash(&img.bytes).as_bytes());
        }
        if let Some(ref a) = req.audio {
            field(a.mime_type.as_bytes());
            field(blake3::hash(&a.bytes).as_bytes());
        }
        h.finalize().to_hex().to_string()
    }

    fn prompt_hash(req: &CompletionRequest) -> String {
        let mut h = blake3::Hasher::new();
        h.update(req.system_prompt.as_bytes());
        h.update(&[0]);
        h.update(req.user_prompt.as_bytes());
        h.finalize().to_hex().to_string()
    }

    pub fn decision_request_key(req: &DecisionRequest) -> String {
        let mut h = blake3::Hasher::new();
        let mut field = |bytes: &[u8]| {
            h.update(&(bytes.len() as u64).to_le_bytes());
            h.update(bytes);
        };
        field(DECISION_KEY_VERSION.as_bytes());
        field(req.model.as_bytes());
        field(&req.max_tokens.to_le_bytes());
        field(&[u8::from(req.logprobs)]);
        field(format!("{:?}", req.top_logprobs).as_bytes());
        field(format!("{:?}", req.temperature).as_bytes());
        field(req.system_prompt.as_bytes());
        field(req.user_prompt.as_bytes());
        h.finalize().to_hex().to_string()
    }

    fn decision_prompt_hash(req: &DecisionRequest) -> String {
        let mut h = blake3::Hasher::new();
        h.update(req.system_prompt.as_bytes());
        h.update(&[0]);
        h.update(req.user_prompt.as_bytes());
        h.finalize().to_hex().to_string()
    }

    pub fn structured_decision_request_key(req: &StructuredDecisionRequest) -> String {
        let mut h = blake3::Hasher::new();
        let mut field = |bytes: &[u8]| {
            h.update(&(bytes.len() as u64).to_le_bytes());
            h.update(bytes);
        };
        field(STRUCTURED_DECISION_KEY_VERSION.as_bytes());
        field(req.model.as_bytes());
        field(req.state.as_bytes());
        let questions_json = serde_json::to_string(&req.questions).unwrap_or_default();
        field(questions_json.as_bytes());
        h.finalize().to_hex().to_string()
    }

    fn structured_decision_prompt_hash(req: &StructuredDecisionRequest) -> String {
        let mut h = blake3::Hasher::new();
        h.update(req.state.as_bytes());
        h.update(&[0]);
        let questions_json = serde_json::to_string(&req.questions).unwrap_or_default();
        h.update(questions_json.as_bytes());
        h.finalize().to_hex().to_string()
    }

    fn path_for(&self, key: &str) -> PathBuf {
        self.dir.join(format!("{key}.json"))
    }

    pub fn load(dir: &Path, key: &str) -> Option<Cassette> {
        let raw = std::fs::read(dir.join(format!("{key}.json"))).ok()?;
        serde_json::from_slice(&raw).ok()
    }

    fn account(&self, model_used: &str, c: &Cassette) -> f64 {
        let cost = self.prices.cost(
            model_used,
            c.prompt_tokens,
            c.cached_tokens,
            c.completion_tokens,
        );
        let mut u = self.usage.lock().unwrap();
        u.calls += 1;
        u.prompt_tokens += c.prompt_tokens;
        u.cached_tokens += c.cached_tokens;
        u.completion_tokens += c.completion_tokens;
        u.provider_latency_ms += c.latency_ms;
        match cost {
            Some(v) => {
                u.cost_usd += v;
                v
            }
            None => {
                u.unpriced_models.insert(model_used.to_string());
                0.0
            }
        }
    }

    fn write_cassette(&self, c: &Cassette) -> Result<()> {
        std::fs::create_dir_all(&self.dir)
            .map_err(|e| EngineError::Internal(format!("create cassette dir failed: {e}")))?;
        let body = serde_json::to_vec_pretty(c)
            .map_err(|e| EngineError::Internal(format!("serialize cassette failed: {e}")))?;
        let tmp = self.dir.join(format!(".{}.tmp", c.key));
        std::fs::write(&tmp, body)
            .and_then(|_| std::fs::rename(&tmp, self.path_for(&c.key)))
            .map_err(|e| EngineError::Internal(format!("write cassette failed: {e}")))
    }
}

#[async_trait]
impl ModelProvider for CassetteProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn capabilities(&self, model: Option<&str>) -> ProviderCapabilities {
        self.inner.capabilities(model)
    }

    fn default_model_for(&self, modality: Modality) -> String {
        self.inner.default_model_for(modality)
    }

    fn decision_model(&self) -> Option<String> {
        self.inner.decision_model()
    }

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse> {
        let model = self.resolve_model(&request);
        let key = Self::request_key(&model, &request);

        if let Some(c) = Self::load(&self.dir, &key) {
            self.account(&c.model_used, &c);
            info!(cassette = %key, model = %c.model_used, "cassette replay hit");
            if self.simulate_latency && c.latency_ms > 0 {
                tokio::time::sleep(Duration::from_millis(c.latency_ms)).await;
            }
            return Ok(CompletionResponse {
                content: c.content,
                model_used: c.model_used,
                prompt_tokens: c.prompt_tokens,
                completion_tokens: c.completion_tokens,
                cached_tokens: c.cached_tokens,
                reported_cost_usd: c.reported_cost_usd,
            });
        }

        let budget = match self.mode {
            CassetteMode::Replay => {
                self.usage.lock().unwrap().misses.push(key.clone());
                warn!(cassette = %key, model = %model, "cassette miss in replay mode");
                return Err(EngineError::Provider(format!(
                    "cassette miss: no recorded response for request {key} (model {model}, prompt {}); \
                     re-record with `ontology_bench --live --budget-usd 5`",
                    &Self::prompt_hash(&request)[..16]
                )));
            }
            CassetteMode::Record { budget_usd } => budget_usd,
        };

        let spent = self.live_spent_usd();
        if spent >= budget {
            return Err(EngineError::Provider(format!(
                "live recording budget exhausted: spent ${spent:.4} of ${budget:.2}"
            )));
        }

        let prompt_hash = Self::prompt_hash(&request);
        let started = Instant::now();
        let resp = self.inner.complete(request).await?;
        let latency_ms = started.elapsed().as_millis() as u64;

        let cassette = Cassette {
            key: key.clone(),
            model_requested: model,
            model_used: resp.model_used.clone(),
            prompt_hash,
            content: resp.content.clone(),
            token_logprobs: Vec::new(),
            structured_answers: BTreeMap::new(),
            prompt_tokens: resp.prompt_tokens,
            cached_tokens: resp.cached_tokens,
            completion_tokens: resp.completion_tokens,
            latency_ms,
            reported_cost_usd: resp.reported_cost_usd,
            recorded_at: chrono::Utc::now().to_rfc3339(),
        };
        self.write_cassette(&cassette)?;
        let table_cost = self.account(&cassette.model_used, &cassette);
        let charged = resp.reported_cost_usd.unwrap_or(0.0).max(table_cost);
        *self.live_spent_usd.lock().unwrap() += charged;
        info!(
            cassette = %key,
            model = %cassette.model_used,
            latency_ms,
            cost_usd = charged,
            "cassette recorded from live provider"
        );
        Ok(resp)
    }

    async fn decide(&self, request: DecisionRequest) -> Result<DecisionResponse> {
        let key = Self::decision_request_key(&request);

        if let Some(c) = Self::load(&self.dir, &key) {
            self.account(&c.model_used, &c);
            info!(cassette = %key, model = %c.model_used, "decision cassette replay hit");
            if self.simulate_latency && c.latency_ms > 0 {
                tokio::time::sleep(Duration::from_millis(c.latency_ms)).await;
            }
            return Ok(DecisionResponse {
                content: c.content,
                model_used: c.model_used,
                token_logprobs: c.token_logprobs,
                prompt_tokens: c.prompt_tokens,
                completion_tokens: c.completion_tokens,
                cached_tokens: c.cached_tokens,
                reported_cost_usd: c.reported_cost_usd,
            });
        }

        let budget = match self.mode {
            CassetteMode::Replay => {
                self.usage.lock().unwrap().misses.push(key.clone());
                warn!(cassette = %key, model = %request.model, "decision cassette miss in replay mode");
                return Err(EngineError::Provider(format!(
                    "cassette miss: no recorded decision response for request {key} (model {}, prompt {}); \
                     re-record with `ontology_bench --live --budget-usd 5`",
                    request.model,
                    &Self::decision_prompt_hash(&request)[..16]
                )));
            }
            CassetteMode::Record { budget_usd } => budget_usd,
        };

        let spent = self.live_spent_usd();
        if spent >= budget {
            return Err(EngineError::Provider(format!(
                "live recording budget exhausted: spent ${spent:.4} of ${budget:.2}"
            )));
        }

        let prompt_hash = Self::decision_prompt_hash(&request);
        let model_requested = request.model.clone();
        let started = Instant::now();
        let resp = self.inner.decide(request).await?;
        let latency_ms = started.elapsed().as_millis() as u64;

        let cassette = Cassette {
            key: key.clone(),
            model_requested,
            model_used: resp.model_used.clone(),
            prompt_hash,
            content: resp.content.clone(),
            token_logprobs: resp.token_logprobs.clone(),
            structured_answers: BTreeMap::new(),
            prompt_tokens: resp.prompt_tokens,
            cached_tokens: resp.cached_tokens,
            completion_tokens: resp.completion_tokens,
            latency_ms,
            reported_cost_usd: resp.reported_cost_usd,
            recorded_at: chrono::Utc::now().to_rfc3339(),
        };
        self.write_cassette(&cassette)?;
        let table_cost = self.account(&cassette.model_used, &cassette);
        let charged = resp.reported_cost_usd.unwrap_or(0.0).max(table_cost);
        *self.live_spent_usd.lock().unwrap() += charged;
        info!(
            cassette = %key,
            model = %cassette.model_used,
            latency_ms,
            cost_usd = charged,
            logprobs = cassette.token_logprobs.len(),
            "decision cassette recorded from live provider"
        );
        Ok(resp)
    }

    async fn decide_structured(
        &self,
        request: StructuredDecisionRequest,
    ) -> Result<StructuredDecisionResponse> {
        let key = Self::structured_decision_request_key(&request);

        if let Some(c) = Self::load(&self.dir, &key) {
            self.account(&c.model_used, &c);
            info!(cassette = %key, model = %c.model_used, "structured decision cassette replay hit");
            if self.simulate_latency && c.latency_ms > 0 {
                tokio::time::sleep(Duration::from_millis(c.latency_ms)).await;
            }
            return Ok(StructuredDecisionResponse {
                model_used: c.model_used,
                answers: c.structured_answers,
                prompt_tokens: c.prompt_tokens,
                completion_tokens: c.completion_tokens,
                cached_tokens: c.cached_tokens,
                reported_cost_usd: c.reported_cost_usd,
            });
        }

        let budget = match self.mode {
            CassetteMode::Replay => {
                self.usage.lock().unwrap().misses.push(key.clone());
                warn!(cassette = %key, model = %request.model, "structured decision cassette miss in replay mode");
                return Err(EngineError::Provider(format!(
                    "cassette miss: no recorded structured decision response for request {key} (model {}, prompt {}); \
                     re-record with `ontology_bench --live --budget-usd 5`",
                    request.model,
                    &Self::structured_decision_prompt_hash(&request)[..16]
                )));
            }
            CassetteMode::Record { budget_usd } => budget_usd,
        };

        let spent = self.live_spent_usd();
        if spent >= budget {
            return Err(EngineError::Provider(format!(
                "live recording budget exhausted: spent ${spent:.4} of ${budget:.2}"
            )));
        }

        let prompt_hash = Self::structured_decision_prompt_hash(&request);
        let model_requested = request.model.clone();
        let started = Instant::now();
        let resp = self.inner.decide_structured(request).await?;
        let latency_ms = started.elapsed().as_millis() as u64;

        let cassette = Cassette {
            key: key.clone(),
            model_requested,
            model_used: resp.model_used.clone(),
            prompt_hash,
            content: String::new(),
            token_logprobs: Vec::new(),
            structured_answers: resp.answers.clone(),
            prompt_tokens: resp.prompt_tokens,
            cached_tokens: resp.cached_tokens,
            completion_tokens: resp.completion_tokens,
            latency_ms,
            reported_cost_usd: resp.reported_cost_usd,
            recorded_at: chrono::Utc::now().to_rfc3339(),
        };
        self.write_cassette(&cassette)?;
        let table_cost = self.account(&cassette.model_used, &cassette);
        let charged = resp.reported_cost_usd.unwrap_or(0.0).max(table_cost);
        *self.live_spent_usd.lock().unwrap() += charged;
        info!(
            cassette = %key,
            model = %cassette.model_used,
            latency_ms,
            cost_usd = charged,
            answers = cassette.structured_answers.len(),
            "structured decision cassette recorded from live provider"
        );
        Ok(resp)
    }
}
