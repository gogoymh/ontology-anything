use async_trait::async_trait;
use base64::Engine as _;
use rand::Rng;
use reqwest::{Client, StatusCode};
use serde_json::{json, Value};
use std::sync::atomic::{AtomicBool, Ordering};
use std::time::Duration;
use tracing::{debug, warn};

use crate::config::OpenRouterConfig;
use crate::error::{EngineError, Result};
use crate::ir::Modality;
use crate::provider::{
    CompletionRequest, CompletionResponse, DecisionRequest, DecisionResponse, ModelProvider,
    ProviderCapabilities, StructuredDecisionAnswer, StructuredDecisionRequest,
    StructuredDecisionResponse, TokenLogprob, TopTokenLogprob,
};
use std::collections::BTreeMap;

pub struct OpenRouterProvider {
    config: OpenRouterConfig,
    client: Client,
    /// Set after the gateway answers a Decisions API call with "not available" (HTTP 400,
    /// 401, 403, 404, 405 or 501), so later calls fail fast instead of retrying.
    decisions_unavailable: AtomicBool,
}

impl OpenRouterProvider {
    pub fn new(config: OpenRouterConfig) -> Result<Self> {
        let client = Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs.max(1)))
            .build()
            .map_err(|e| EngineError::Config(format!("failed to build HTTP client: {e}")))?;
        Ok(Self {
            config,
            client,
            decisions_unavailable: AtomicBool::new(false),
        })
    }

    fn candidate_models(&self, req: &CompletionRequest) -> Vec<String> {
        let primary = req
            .model_override
            .clone()
            .unwrap_or_else(|| self.default_model_for(req.modality));
        let mut models = vec![primary.clone()];
        for fb in &self.config.fallback_models {
            if fb != &primary && !models.contains(fb) {
                models.push(fb.clone());
            }
        }
        models
    }

    fn build_payload(&self, model: &str, req: &CompletionRequest) -> Value {
        let mut user_content: Vec<Value> = vec![json!({
            "type": "text",
            "text": req.user_prompt
        })];

        for img in &req.images {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&img.bytes);
            let data_url = format!("data:{};base64,{}", img.mime_type, b64);
            user_content.push(json!({
                "type": "image_url",
                "image_url": { "url": data_url }
            }));
        }

        if let Some(ref audio) = req.audio {
            let b64 = base64::engine::general_purpose::STANDARD.encode(&audio.bytes);
            let format = match audio.mime_type.as_str() {
                "audio/mpeg" => "mp3",
                "audio/flac" => "flac",
                "audio/mp4" => "m4a",
                _ => "wav",
            };
            user_content.push(json!({
                "type": "input_audio",
                "input_audio": {
                    "data": b64,
                    "format": format
                }
            }));
        }

        let mut body = json!({
            "model": model,
            "temperature": req.temperature.unwrap_or(0.0),
            "max_tokens": req.max_tokens.unwrap_or(crate::provider::LEGACY_MAX_TOKENS),
            "messages": [
                { "role": "system", "content": req.system_prompt },
                { "role": "user", "content": user_content }
            ],
            "usage": { "include": true }
        });

        if let Some(ref schema) = req.json_schema {
            body["response_format"] = json!({
                "type": "json_schema",
                "json_schema": {
                    "name": "ontology_extraction",
                    "strict": false,
                    "schema": schema
                }
            });
        }

        body
    }

    async fn call_once(
        &self,
        model: &str,
        api_key: &str,
        req: &CompletionRequest,
    ) -> std::result::Result<CompletionResponse, CallFailure> {
        let url = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );
        let payload = self.build_payload(model, req);

        let resp = self
            .client
            .post(&url)
            .bearer_auth(api_key)
            .header("HTTP-Referer", "https://ontology-anything.local")
            .header("X-Title", "ontology-engine")
            .json(&payload)
            .send()
            .await
            .map_err(|e| CallFailure::Retryable(format!("network/timeout error: {e}")))?;

        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| CallFailure::Retryable(format!("failed reading response body: {e}")))?;

        if status == StatusCode::PAYMENT_REQUIRED && text.contains("in_flight_budget_exhausted") {
            return Err(CallFailure::InFlightBudget(format!(
                "OpenRouter HTTP 402 in_flight_budget_exhausted for model '{model}'"
            )));
        }

        if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            return Err(CallFailure::Retryable(format!(
                "OpenRouter HTTP {} for model '{}'",
                status.as_u16(),
                model
            )));
        }

        if !status.is_success() {
            return Err(CallFailure::Fatal(format!(
                "OpenRouter HTTP {} for model '{}': {}",
                status.as_u16(),
                model,
                truncate(&text, 300)
            )));
        }

        let parsed: Value = serde_json::from_str(&text)
            .map_err(|e| CallFailure::Fatal(format!("invalid JSON from OpenRouter: {e}")))?;

        let message = &parsed["choices"][0]["message"];
        if !message.is_object() {
            return Err(CallFailure::Fatal(
                "OpenRouter response missing choices[0].message".to_string(),
            ));
        }
        let content = match &message["content"] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            _ => {
                return Err(CallFailure::Fatal(
                    "OpenRouter response missing choices[0].message.content".to_string(),
                ))
            }
        };

        let prompt_tokens = parsed["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
        let completion_tokens = parsed["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        let cached_tokens = parsed["usage"]["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .unwrap_or(0);
        let reported_cost_usd = parsed["usage"]["cost"].as_f64();
        let model_used = parsed["model"].as_str().unwrap_or(model).to_string();
        let finish = parsed["choices"][0]["finish_reason"]
            .as_str()
            .or_else(|| parsed["choices"][0]["native_finish_reason"].as_str())
            .unwrap_or("");
        let truncated = matches!(
            finish.to_ascii_lowercase().as_str(),
            "length" | "max_tokens"
        );
        if truncated {
            warn!(model = %model_used, completion_tokens, "reply stopped at the output token limit");
        }

        Ok(CompletionResponse {
            content,
            model_used,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            reported_cost_usd,
            truncated,
        })
    }

    async fn decide_once(
        &self,
        model: &str,
        api_key: &str,
        req: &DecisionRequest,
    ) -> std::result::Result<DecisionResponse, CallFailure> {
        let url = format!(
            "{}/chat/completions",
            self.config.base_url.trim_end_matches('/')
        );
        let mut payload = json!({
            "model": model,
            "temperature": req.temperature.unwrap_or(0.0),
            "max_tokens": req.max_tokens,
            "messages": [
                { "role": "system", "content": req.system_prompt },
                { "role": "user", "content": req.user_prompt }
            ],
            "usage": { "include": true }
        });
        if req.logprobs {
            payload["logprobs"] = json!(true);
            if let Some(top_k) = req.top_logprobs {
                payload["top_logprobs"] = json!(top_k);
            }
        }

        let resp = self
            .client
            .post(&url)
            .bearer_auth(api_key)
            .header("HTTP-Referer", "https://ontology-anything.local")
            .header("X-Title", "ontology-engine")
            .json(&payload)
            .send()
            .await
            .map_err(|e| CallFailure::Retryable(format!("network/timeout error: {e}")))?;

        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| CallFailure::Retryable(format!("failed reading response body: {e}")))?;

        if status == StatusCode::PAYMENT_REQUIRED && text.contains("in_flight_budget_exhausted") {
            return Err(CallFailure::InFlightBudget(format!(
                "OpenRouter HTTP 402 in_flight_budget_exhausted for decision model '{model}'"
            )));
        }

        if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            return Err(CallFailure::Retryable(format!(
                "OpenRouter HTTP {} for decision model '{}'",
                status.as_u16(),
                model
            )));
        }

        if !status.is_success() {
            return Err(CallFailure::Fatal(format!(
                "OpenRouter HTTP {} for decision model '{}': {}",
                status.as_u16(),
                model,
                truncate(&text, 300)
            )));
        }

        let parsed: Value = serde_json::from_str(&text)
            .map_err(|e| CallFailure::Fatal(format!("invalid JSON from OpenRouter: {e}")))?;

        let choice = &parsed["choices"][0];
        let message = &choice["message"];
        if !message.is_object() {
            return Err(CallFailure::Fatal(
                "OpenRouter decision response missing choices[0].message".to_string(),
            ));
        }
        let content = match &message["content"] {
            Value::String(s) => s.clone(),
            Value::Null => String::new(),
            _ => {
                return Err(CallFailure::Fatal(
                    "OpenRouter decision response missing choices[0].message.content".to_string(),
                ))
            }
        };

        let mut token_logprobs = Vec::new();
        if let Some(arr) = choice["logprobs"]["content"].as_array() {
            for item in arr {
                let Some(tok) = item["token"].as_str() else {
                    continue;
                };
                let lp = item["logprob"].as_f64().unwrap_or(0.0);
                let top = item["top_logprobs"]
                    .as_array()
                    .map(|tops| {
                        tops.iter()
                            .filter_map(|t| {
                                Some(TopTokenLogprob {
                                    token: t["token"].as_str()?.to_string(),
                                    logprob: t["logprob"].as_f64()?,
                                })
                            })
                            .collect()
                    })
                    .unwrap_or_default();
                token_logprobs.push(TokenLogprob {
                    token: tok.to_string(),
                    logprob: lp,
                    top_logprobs: top,
                });
            }
        }

        let prompt_tokens = parsed["usage"]["prompt_tokens"].as_u64().unwrap_or(0);
        let completion_tokens = parsed["usage"]["completion_tokens"].as_u64().unwrap_or(0);
        let cached_tokens = parsed["usage"]["prompt_tokens_details"]["cached_tokens"]
            .as_u64()
            .unwrap_or(0);
        let reported_cost_usd = parsed["usage"]["cost"].as_f64();
        let model_used = parsed["model"].as_str().unwrap_or(model).to_string();

        Ok(DecisionResponse {
            content,
            model_used,
            token_logprobs,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            reported_cost_usd,
        })
    }

    fn decisions_url(&self) -> String {
        let base = self.config.base_url.trim_end_matches('/');
        if let Some(root) = base.strip_suffix("/api/v1") {
            format!("{root}/api/alpha/decisions")
        } else if let Some(root) = base.strip_suffix("/v1") {
            format!("{root}/alpha/decisions")
        } else {
            format!("{base}/decisions")
        }
    }

    async fn decide_structured_once(
        &self,
        api_key: &str,
        req: &StructuredDecisionRequest,
    ) -> std::result::Result<StructuredDecisionResponse, CallFailure> {
        let url = self.decisions_url();
        let model = &req.model;
        let payload = serde_json::to_value(req).map_err(|e| {
            CallFailure::Fatal(format!(
                "failed serializing structured decision request: {e}"
            ))
        })?;

        let resp = self
            .client
            .post(&url)
            .bearer_auth(api_key)
            .header("HTTP-Referer", "https://ontology-anything.local")
            .header("X-Title", "ontology-engine")
            .json(&payload)
            .send()
            .await
            .map_err(|e| CallFailure::Retryable(format!("network/timeout error: {e}")))?;

        let status = resp.status();
        let text = resp
            .text()
            .await
            .map_err(|e| CallFailure::Retryable(format!("failed reading response body: {e}")))?;

        if status == StatusCode::PAYMENT_REQUIRED && text.contains("in_flight_budget_exhausted") {
            return Err(CallFailure::InFlightBudget(format!(
                "OpenRouter HTTP 402 in_flight_budget_exhausted for structured decision model '{model}'"
            )));
        }

        if status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error() {
            return Err(CallFailure::Retryable(format!(
                "OpenRouter HTTP {} for structured decision model '{}'",
                status.as_u16(),
                model
            )));
        }

        if matches!(status.as_u16(), 400 | 401 | 403 | 404 | 405 | 501) {
            return Err(CallFailure::Unavailable(format!(
                "OpenRouter HTTP {} for structured decision model '{}': {}",
                status.as_u16(),
                model,
                truncate(&text, 300)
            )));
        }

        if !status.is_success() {
            return Err(CallFailure::Fatal(format!(
                "OpenRouter HTTP {} for structured decision model '{}': {}",
                status.as_u16(),
                model,
                truncate(&text, 300)
            )));
        }

        let parsed: Value = serde_json::from_str(&text).map_err(|e| {
            CallFailure::Fatal(format!("invalid JSON from OpenRouter decisions: {e}"))
        })?;

        let answers_val = parsed.get("answers").ok_or_else(|| {
            CallFailure::Fatal("OpenRouter decisions response missing 'answers'".to_string())
        })?;
        let answers: BTreeMap<String, StructuredDecisionAnswer> =
            serde_json::from_value(answers_val.clone()).map_err(|e| {
                CallFailure::Fatal(format!(
                    "failed parsing OpenRouter decisions 'answers': {e}"
                ))
            })?;

        let prompt_tokens = parsed["usage"]["input_tokens"]
            .as_u64()
            .or_else(|| parsed["usage"]["prompt_tokens"].as_u64())
            .unwrap_or(0);
        let completion_tokens = parsed["usage"]["output_tokens"]
            .as_u64()
            .or_else(|| parsed["usage"]["completion_tokens"].as_u64())
            .unwrap_or(0);
        let cached_tokens = parsed["usage"]["cached_tokens"].as_u64().unwrap_or(0);
        let reported_cost_usd = parsed["usage"]["cost"].as_f64();
        let model_used = parsed["model"].as_str().unwrap_or(model).to_string();

        Ok(StructuredDecisionResponse {
            model_used,
            answers,
            prompt_tokens,
            completion_tokens,
            cached_tokens,
            reported_cost_usd,
        })
    }
}

enum CallFailure {
    /// The Decisions API is not offered for this account, key or model.
    Unavailable(String),
    Retryable(String),
    InFlightBudget(String),
    Fatal(String),
}

fn truncate(s: &str, max: usize) -> String {
    if s.chars().count() <= max {
        s.to_string()
    } else {
        format!("{}...", s.chars().take(max).collect::<String>())
    }
}

#[async_trait]
impl ModelProvider for OpenRouterProvider {
    fn name(&self) -> &str {
        "openrouter"
    }

    fn capabilities(&self, model: Option<&str>) -> ProviderCapabilities {
        let m = model.unwrap_or(&self.config.text_model).to_lowercase();
        let audio = m.contains("gemini") || m.contains("gpt-4o-audio") || m.contains("audio");
        let vision = !m.contains("text-only");
        ProviderCapabilities {
            vision,
            audio,
            structured_output: true,
        }
    }

    fn decision_model(&self) -> Option<String> {
        (self.config.decisions_enabled
            && !self.config.decision_model.trim().is_empty()
            && !self.decisions_unavailable.load(Ordering::Relaxed))
        .then(|| self.config.decision_model.clone())
    }

    fn max_output_tokens(&self) -> u32 {
        self.config.max_output_tokens.max(256)
    }

    fn default_model_for(&self, modality: Modality) -> String {
        match modality {
            Modality::Text => self.config.text_model.clone(),
            Modality::Image | Modality::Video => self.config.vision_model.clone(),
            Modality::Audio => self.config.audio_model.clone(),
        }
    }

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse> {
        let api_key = self.config.resolve_api_key().ok_or_else(|| {
            EngineError::Provider(format!(
                "OpenRouter API key not configured (set {} env var)",
                self.config.api_key_env
            ))
        })?;

        let models = self.candidate_models(&request);
        let max_retries = self.config.max_retries.max(1);
        let base_ms = self.config.base_backoff_ms.max(10);
        let mut errors: Vec<String> = Vec::new();

        for (model_idx, model) in models.iter().enumerate() {
            let mut model_err;
            let mut attempt = 0usize;
            let mut budget_waits = 0u32;
            loop {
                debug!(model = %model, attempt = attempt + 1, "calling OpenRouter");
                match self.call_once(model, &api_key, &request).await {
                    Ok(resp) => return Ok(resp),
                    Err(CallFailure::InFlightBudget(msg)) => {
                        budget_waits += 1;
                        warn!(model = %model, wait = budget_waits, error = %msg, "in-flight budget busy; waiting before retry");
                        if budget_waits >= 8 {
                            return Err(EngineError::Provider(msg));
                        }
                        let wait_ms = (1500u64 * budget_waits as u64).min(10_000);
                        tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                    }
                    Err(CallFailure::Retryable(msg)) => {
                        model_err = msg.clone();
                        attempt += 1;
                        warn!(model = %model, attempt, error = %msg, "retryable OpenRouter error");
                        if attempt >= max_retries {
                            break;
                        }
                        let exp = base_ms.saturating_mul(1u64 << (attempt - 1).min(6));
                        let jitter = rand::thread_rng().gen_range(0..=(base_ms / 2).max(1));
                        tokio::time::sleep(Duration::from_millis(exp + jitter)).await;
                    }
                    Err(CallFailure::Fatal(msg)) | Err(CallFailure::Unavailable(msg)) => {
                        model_err = msg.clone();
                        warn!(model = %model, error = %msg, "fatal OpenRouter error on model");
                        break;
                    }
                }
            }
            if !model_err.is_empty() {
                errors.push(model_err);
            }
            if model_idx + 1 < models.len() {
                warn!(failed_model = %model, next_model = %models[model_idx + 1], "falling back to next OpenRouter model");
            }
        }

        Err(EngineError::Provider(format!(
            "all OpenRouter models failed: {}",
            errors.join(" | ")
        )))
    }

    async fn decide(&self, request: DecisionRequest) -> Result<DecisionResponse> {
        let api_key = self.config.resolve_api_key().ok_or_else(|| {
            EngineError::Provider(format!(
                "OpenRouter API key not configured (set {} env var)",
                self.config.api_key_env
            ))
        })?;

        let max_retries = self.config.max_retries.max(1);
        let base_ms = self.config.base_backoff_ms.max(10);
        let mut last_err;

        let mut attempt = 0usize;
        let mut budget_waits = 0u32;
        loop {
            debug!(model = %request.model, attempt = attempt + 1, "calling OpenRouter decision model");
            match self.decide_once(&request.model, &api_key, &request).await {
                Ok(resp) => return Ok(resp),
                Err(CallFailure::InFlightBudget(msg)) => {
                    budget_waits += 1;
                    warn!(model = %request.model, wait = budget_waits, error = %msg, "in-flight budget busy on decision model; waiting");
                    if budget_waits >= 8 {
                        last_err = msg;
                        break;
                    }
                    let wait_ms = (1500u64 * budget_waits as u64).min(10_000);
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                }
                Err(CallFailure::Retryable(msg)) => {
                    last_err = msg.clone();
                    attempt += 1;
                    warn!(model = %request.model, attempt, error = %msg, "retryable OpenRouter decision error");
                    if attempt >= max_retries {
                        break;
                    }
                    let exp = base_ms.saturating_mul(1u64 << (attempt - 1).min(6));
                    let jitter = rand::thread_rng().gen_range(0..=(base_ms / 2).max(1));
                    tokio::time::sleep(Duration::from_millis(exp + jitter)).await;
                }
                Err(CallFailure::Fatal(msg)) | Err(CallFailure::Unavailable(msg)) => {
                    return Err(EngineError::Provider(msg));
                }
            }
        }

        Err(EngineError::Provider(format!(
            "OpenRouter decision model '{}' failed: {last_err}",
            request.model
        )))
    }

    async fn decide_structured(
        &self,
        request: StructuredDecisionRequest,
    ) -> Result<StructuredDecisionResponse> {
        if !self.config.decisions_enabled || self.decisions_unavailable.load(Ordering::Relaxed) {
            return Err(EngineError::Provider(format!(
                "Decisions API is not available for '{}'; continuing without it",
                request.model
            )));
        }
        let api_key = self.config.resolve_api_key().ok_or_else(|| {
            EngineError::Provider(format!(
                "OpenRouter API key not configured (set {} env var)",
                self.config.api_key_env
            ))
        })?;

        let max_retries = self.config.max_retries.max(1);
        let base_ms = self.config.base_backoff_ms.max(10);
        let mut last_err;

        let mut attempt = 0usize;
        let mut budget_waits = 0u32;
        loop {
            debug!(model = %request.model, questions = request.questions.len(), attempt = attempt + 1, "calling OpenRouter Decisions API");
            match self.decide_structured_once(&api_key, &request).await {
                Ok(resp) => return Ok(resp),
                Err(CallFailure::InFlightBudget(msg)) => {
                    budget_waits += 1;
                    warn!(model = %request.model, wait = budget_waits, error = %msg, "in-flight budget busy on Decisions API; waiting");
                    if budget_waits >= 8 {
                        last_err = msg;
                        break;
                    }
                    let wait_ms = (1500u64 * budget_waits as u64).min(10_000);
                    tokio::time::sleep(Duration::from_millis(wait_ms)).await;
                }
                Err(CallFailure::Retryable(msg)) => {
                    last_err = msg.clone();
                    attempt += 1;
                    warn!(model = %request.model, attempt, error = %msg, "retryable OpenRouter Decisions API error");
                    if attempt >= max_retries {
                        break;
                    }
                    let exp = base_ms.saturating_mul(1u64 << (attempt - 1).min(6));
                    let jitter = rand::thread_rng().gen_range(0..=(base_ms / 2).max(1));
                    tokio::time::sleep(Duration::from_millis(exp + jitter)).await;
                }
                Err(CallFailure::Unavailable(msg)) => {
                    self.decisions_unavailable.store(true, Ordering::Relaxed);
                    warn!(model = %request.model, error = %msg, "Decisions API unavailable; later calls skip it and extraction continues LLM-only");
                    return Err(EngineError::Provider(msg));
                }
                Err(CallFailure::Fatal(msg)) => {
                    return Err(EngineError::Provider(msg));
                }
            }
        }

        Err(EngineError::Provider(format!(
            "OpenRouter structured decision model '{}' failed: {last_err}",
            request.model
        )))
    }
}
