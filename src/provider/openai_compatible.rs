//! A model server that speaks the OpenAI chat-completions API: Ollama, vLLM, LM Studio,
//! llama.cpp, a corporate gateway. No key is needed; nothing OpenRouter-specific is sent.
//!
//! `kind = "trustedrouter"` is the hosted TrustedRouter gateway over the same wire format.
//! It needs a key, sends an `X-Title` header, follows no redirect, refuses pinned runs, and
//! names only the HTTP status when a call fails, because an error body can quote the document.

use async_trait::async_trait;
use reqwest::redirect::Policy;
use reqwest::{Client, StatusCode};
use serde_json::Value;
use std::sync::atomic::{AtomicBool, AtomicU8, Ordering};
use std::time::Duration;
use tracing::{info, warn};

use crate::config::{ProviderEntry, TRUSTEDROUTER};
use crate::error::{EngineError, Result};
use crate::ir::Modality;
use crate::provider::openai_wire::{self as wire, CallFailure, RetryPolicy};
use crate::provider::{
    CompletionRequest, CompletionResponse, DecisionRequest, DecisionResponse, ModelProvider,
    ProviderCapabilities, BUILTIN_CLOUD_MODELS,
};

/// How structured output is asked for. A server that rejects one step gets the next.
const FORMAT_JSON_SCHEMA: u8 = 0;
const FORMAT_JSON_OBJECT: u8 = 1;
const FORMAT_NONE: u8 = 2;

/// TrustedRouter's app attribution header; other servers never get it.
const TRUSTEDROUTER_HEADERS: &[(&str, &str)] = &[("X-Title", "ontology-anything")];

fn format_name(step: u8) -> &'static str {
    match step {
        FORMAT_JSON_SCHEMA => "json_schema",
        FORMAT_JSON_OBJECT => "json_object",
        _ => "none",
    }
}

pub struct OpenAICompatibleProvider {
    config: ProviderEntry,
    client: Client,
    /// The `response_format` this server accepts, learned from its first rejection.
    format_step: AtomicU8,
    /// Set after the server rejects `logprobs` on a decision call.
    no_logprobs: AtomicBool,
}

impl OpenAICompatibleProvider {
    pub fn new(config: ProviderEntry) -> Result<Self> {
        config.validate()?;
        let mut config = config;
        config.base_url = config.server_url();
        let mut builder =
            Client::builder().timeout(Duration::from_secs(config.timeout_secs.max(1)));
        if config.kind == TRUSTEDROUTER {
            // Documents stay on the configured address.
            builder = builder.redirect(Policy::none());
        }
        let client = builder
            .build()
            .map_err(|e| EngineError::Config(format!("failed to build HTTP client: {e}")))?;
        info!(
            provider = %config.name,
            base_url = %config.base_url,
            text_model = %config.text_model,
            authorized = config.resolve_api_key().is_some(),
            "OpenAI-compatible provider registered"
        );
        Ok(Self {
            config,
            client,
            format_step: AtomicU8::new(FORMAT_JSON_SCHEMA),
            no_logprobs: AtomicBool::new(false),
        })
    }

    fn label(&self) -> &str {
        &self.config.name
    }

    fn is_trustedrouter(&self) -> bool {
        self.config.kind == TRUSTEDROUTER
    }

    fn headers(&self) -> &'static [(&'static str, &'static str)] {
        if self.is_trustedrouter() {
            TRUSTEDROUTER_HEADERS
        } else {
            &[]
        }
    }

    /// The key to send. TrustedRouter answers no call without one, so a missing key fails
    /// here and the document is not sent.
    fn api_key(&self) -> Result<Option<String>> {
        let key = self.config.resolve_api_key();
        if key.is_none() && self.is_trustedrouter() {
            return Err(EngineError::Provider(format!(
                "TrustedRouter API key not configured (set {} env var)",
                self.config.key_env().unwrap_or_default()
            )));
        }
        Ok(key)
    }

    /// Classifies a reply's status. TrustedRouter's own error text is left out.
    fn check_status(
        &self,
        status: StatusCode,
        text: &str,
        what: &str,
    ) -> std::result::Result<(), CallFailure> {
        let retryable = status == StatusCode::TOO_MANY_REQUESTS || status.is_server_error();
        if !self.is_trustedrouter() || status.is_success() || retryable {
            return wire::check_status(self.label(), status, text, what);
        }
        let hint = match status.as_u16() {
            300..=399 => " (redirects are not followed)".to_string(),
            401 => format!(" (check {})", self.config.key_env().unwrap_or_default()),
            402 => " (out of credits)".to_string(),
            _ => String::new(),
        };
        Err(CallFailure::Fatal(format!(
            "{} HTTP {} for {what}{hint}",
            self.label(),
            status.as_u16()
        )))
    }

    fn policy(&self) -> RetryPolicy {
        RetryPolicy::new(self.config.max_retries, self.config.base_backoff_ms)
    }

    fn url(&self) -> String {
        wire::endpoint_url(&self.config.base_url, "chat/completions")
    }

    /// A model this server serves: a built-in OpenRouter id becomes the configured model.
    fn local_model(&self, requested: Option<String>, modality: Modality) -> String {
        match requested {
            Some(m) if BUILTIN_CLOUD_MODELS.contains(&m.as_str()) && !self.serves(&m) => {
                let local = self.default_model_for(modality);
                tracing::debug!(provider = %self.config.name, requested = %m, model = %local, "built-in cloud model id swapped for the server's model");
                local
            }
            Some(m) => m,
            None => self.default_model_for(modality),
        }
    }

    fn serves(&self, model: &str) -> bool {
        self.config.text_model == model
            || self.config.vision_model.as_deref() == Some(model)
            || self.config.audio_model.as_deref() == Some(model)
            || self.config.fallback_models.iter().any(|m| m == model)
    }

    /// The chosen model, then this provider's own fallbacks: never another server's ids.
    fn candidate_models(&self, req: &CompletionRequest) -> Vec<String> {
        let primary = self.local_model(req.model_override.clone(), req.modality);
        let mut models = vec![primary];
        for fb in &self.config.fallback_models {
            if !models.contains(fb) {
                models.push(fb.clone());
            }
        }
        models
    }

    fn build_payload(&self, model: &str, req: &CompletionRequest, step: u8) -> Value {
        let mut body = wire::chat_body(model, req);
        if let Some(ref schema) = req.json_schema {
            match step {
                FORMAT_JSON_SCHEMA => body["response_format"] = wire::json_schema_format(schema),
                FORMAT_JSON_OBJECT => {
                    body["response_format"] = serde_json::json!({ "type": "json_object" })
                }
                _ => {}
            }
        }
        body
    }

    /// Moves to the next structured-output step after the server rejected `from`.
    fn step_down(&self, from: u8, status: StatusCode, text: &str) {
        let to = from + 1;
        if self
            .format_step
            .compare_exchange(from, to, Ordering::AcqRel, Ordering::Acquire)
            .is_ok()
        {
            let reply = if self.is_trustedrouter() { "" } else { text };
            warn!(
                provider = %self.config.name,
                status = status.as_u16(),
                from = format_name(from),
                to = format_name(to),
                reply = %wire::truncate(reply, 200),
                "server rejected response_format; this and later calls use the next format"
            );
        }
    }

    async fn call_once(
        &self,
        model: &str,
        api_key: Option<&str>,
        req: &CompletionRequest,
    ) -> std::result::Result<CompletionResponse, CallFailure> {
        let url = self.url();
        loop {
            let step = self.format_step.load(Ordering::Acquire);
            let payload = self.build_payload(model, req, step);
            let (status, text) =
                wire::post_json(&self.client, &url, api_key, self.headers(), &payload).await?;
            if req.json_schema.is_some()
                && step < FORMAT_NONE
                && matches!(status.as_u16(), 400 | 422)
            {
                self.step_down(step, status, &text);
                continue;
            }
            self.check_status(status, &text, &format!("model '{model}'"))?;
            return wire::parse_completion(&text, model, self.label());
        }
    }

    async fn decide_once(
        &self,
        model: &str,
        api_key: Option<&str>,
        req: &DecisionRequest,
    ) -> std::result::Result<DecisionResponse, CallFailure> {
        let url = self.url();
        loop {
            let logprobs = req.logprobs && !self.no_logprobs.load(Ordering::Acquire);
            let payload = wire::decision_body(model, req, logprobs);
            let (status, text) =
                wire::post_json(&self.client, &url, api_key, self.headers(), &payload).await?;
            if logprobs && matches!(status.as_u16(), 400 | 422) {
                if !self.no_logprobs.swap(true, Ordering::AcqRel) {
                    warn!(provider = %self.config.name, status = status.as_u16(), "server rejected logprobs; decision calls go on without them");
                }
                continue;
            }
            self.check_status(status, &text, &format!("decision model '{model}'"))?;
            return wire::parse_decision(&text, model, self.label());
        }
    }
}

#[async_trait]
impl ModelProvider for OpenAICompatibleProvider {
    fn name(&self) -> &str {
        &self.config.name
    }

    fn capabilities(&self, _model: Option<&str>) -> ProviderCapabilities {
        // Which local model reads pictures or sound is the user's call; a model that
        // cannot answers with an error the user sees.
        ProviderCapabilities {
            structured_output: self.format_step.load(Ordering::Relaxed) < FORMAT_NONE,
            ..ProviderCapabilities::default()
        }
    }

    fn default_model_for(&self, modality: Modality) -> String {
        let pick = match modality {
            Modality::Text => None,
            Modality::Image | Modality::Video => self.config.vision_model.as_ref(),
            Modality::Audio => self.config.audio_model.as_ref(),
        };
        pick.unwrap_or(&self.config.text_model).clone()
    }

    fn endpoint(&self) -> Option<String> {
        Some(self.config.base_url.trim_end_matches('/').to_string())
    }

    /// TrustedRouter does not serve the pinned decision model.
    fn serves_pinned_models(&self) -> bool {
        !self.is_trustedrouter()
    }

    fn max_output_tokens(&self) -> u32 {
        self.config.max_output_tokens.max(256)
    }

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse> {
        let api_key = self.api_key()?;
        let models = self.candidate_models(&request);
        wire::complete_with_fallback(self.label(), &models, self.policy(), |model| {
            let (api_key, request) = (api_key.as_deref(), &request);
            async move { self.call_once(&model, api_key, request).await }
        })
        .await
    }

    async fn decide(&self, request: DecisionRequest) -> Result<DecisionResponse> {
        let api_key = self.api_key()?;
        let model = self.local_model(Some(request.model.clone()), Modality::Text);
        wire::retry_call(self.label(), &model, self.policy(), || {
            self.decide_once(&model, api_key.as_deref(), &request)
        })
        .await
        .map_err(|f| {
            EngineError::Provider(format!(
                "{} decision model '{model}' failed: {}",
                self.config.name,
                f.message()
            ))
        })
    }
}

/// Text model ids in TrustedRouter's public list, read without a key.
pub async fn list_trustedrouter_models(base_url: &str, timeout: Duration) -> Result<Vec<String>> {
    let url = wire::endpoint_url(base_url, "models?output_modalities=text&view=compact");
    model_ids(&url, None, timeout, Policy::none()).await
}

/// Whether TrustedRouter accepts `api_key` (`GET {base_url}/key`, which answers 401 for a
/// bad one).
pub async fn check_trustedrouter_key(
    base_url: &str,
    api_key: &str,
    timeout: Duration,
) -> Result<()> {
    let url = wire::endpoint_url(base_url, "key");
    let status = Client::builder()
        .timeout(timeout)
        .redirect(Policy::none())
        .build()
        .map_err(|e| EngineError::Config(format!("failed to build HTTP client: {e}")))?
        .get(&url)
        .bearer_auth(api_key)
        .send()
        .await
        .map_err(|e| EngineError::Provider(format!("cannot reach {url}: {e}")))?
        .status();
    if status.is_success() {
        return Ok(());
    }
    Err(EngineError::Provider(format!(
        "{url} answered HTTP {}",
        status.as_u16()
    )))
}

/// Model ids an OpenAI-compatible server lists at `GET {base_url}/models`.
pub async fn list_models(
    base_url: &str,
    api_key: Option<&str>,
    timeout: Duration,
) -> Result<Vec<String>> {
    let url = wire::endpoint_url(base_url, "models");
    model_ids(&url, api_key, timeout, Policy::default()).await
}

async fn model_ids(
    url: &str,
    api_key: Option<&str>,
    timeout: Duration,
    redirects: Policy,
) -> Result<Vec<String>> {
    let client = Client::builder()
        .timeout(timeout)
        .redirect(redirects)
        .build()
        .map_err(|e| EngineError::Config(format!("failed to build HTTP client: {e}")))?;
    let mut rb = client.get(url);
    if let Some(key) = api_key {
        rb = rb.bearer_auth(key);
    }
    let resp = rb
        .send()
        .await
        .map_err(|e| EngineError::Provider(format!("cannot reach {url}: {e}")))?;
    let status = resp.status();
    let text = resp
        .text()
        .await
        .map_err(|e| EngineError::Provider(format!("failed reading {url}: {e}")))?;
    if !status.is_success() {
        return Err(EngineError::Provider(format!(
            "{url} answered HTTP {}: {}",
            status.as_u16(),
            wire::truncate(&text, 200)
        )));
    }
    let parsed: Value = serde_json::from_str(&text)
        .map_err(|e| EngineError::Provider(format!("{url} did not answer JSON: {e}")))?;
    let models: Vec<String> = parsed["data"]
        .as_array()
        .or_else(|| parsed["models"].as_array())
        .map(|arr| {
            arr.iter()
                .filter_map(|m| m["id"].as_str().or_else(|| m["name"].as_str()))
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default();
    tracing::debug!(url = %url, models = models.len(), "server models listed");
    Ok(models)
}
