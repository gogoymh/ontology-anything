//! A LiteLLM proxy (<https://docs.litellm.ai/docs/simple_proxy>): an OpenAI-compatible
//! gateway in front of 100+ providers, run by the user or their company. Each model name in
//! the proxy's config routes to a provider, so one entry reaches hosted APIs and models on
//! the user's own hardware alike.
//!
//! What the proxy adds over a plain OpenAI-compatible server:
//! - it reports each call's cost in the `x-litellm-response-cost` header, which becomes
//!   `reported_cost_usd`, so runs through proxy aliases the price table does not know are
//!   still costed;
//! - `drop_params` lets it drop what the routed provider cannot take (structured output,
//!   `temperature` on some reasoning models, `logprobs`) instead of failing the call.

use async_trait::async_trait;
use reqwest::header::HeaderMap;
use reqwest::Client;
use serde_json::Value;
use std::time::Duration;
use tracing::info;

use crate::config::ProviderEntry;
use crate::error::{EngineError, Result};
use crate::ir::Modality;
use crate::provider::openai_wire::{self as wire, CallFailure, RetryPolicy};
use crate::provider::{
    CompletionRequest, CompletionResponse, DecisionRequest, DecisionResponse, ModelProvider,
    ProviderCapabilities, BUILTIN_CLOUD_MODELS,
};

/// Response header in which the proxy reports the call's cost in US dollars.
pub const COST_HEADER: &str = "x-litellm-response-cost";

pub struct LiteLLMProvider {
    config: ProviderEntry,
    client: Client,
}

/// The cost the proxy reported for a call, when it sent a usable number.
pub fn reported_cost(headers: &HeaderMap) -> Option<f64> {
    headers
        .get(COST_HEADER)?
        .to_str()
        .ok()?
        .trim()
        .parse::<f64>()
        .ok()
        .filter(|c| c.is_finite() && *c >= 0.0)
}

impl LiteLLMProvider {
    pub fn new(config: ProviderEntry) -> Result<Self> {
        config.validate()?;
        let mut config = config;
        config.base_url = config.server_url();
        let client = Client::builder()
            .timeout(Duration::from_secs(config.timeout_secs.max(1)))
            .build()
            .map_err(|e| EngineError::Config(format!("failed to build HTTP client: {e}")))?;
        info!(
            provider = %config.name,
            base_url = %config.base_url,
            text_model = %config.text_model,
            authorized = config.resolve_api_key().is_some(),
            "LiteLLM proxy registered"
        );
        Ok(Self { config, client })
    }

    fn label(&self) -> &str {
        &self.config.name
    }

    fn policy(&self) -> RetryPolicy {
        RetryPolicy::new(self.config.max_retries, self.config.base_backoff_ms)
    }

    fn url(&self) -> String {
        wire::endpoint_url(&self.config.base_url, "chat/completions")
    }

    /// A model this proxy serves: a built-in OpenRouter id becomes the configured model,
    /// since proxy aliases are the proxy's own names.
    fn proxy_model(&self, requested: Option<String>, modality: Modality) -> String {
        match requested {
            Some(m) if BUILTIN_CLOUD_MODELS.contains(&m.as_str()) && !self.serves(&m) => {
                self.default_model_for(modality)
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

    /// The chosen model, then this entry's own fallbacks: never another server's ids.
    fn candidate_models(&self, req: &CompletionRequest) -> Vec<String> {
        let primary = self.proxy_model(req.model_override.clone(), req.modality);
        let mut models = vec![primary];
        for fb in &self.config.fallback_models {
            if !models.contains(fb) {
                models.push(fb.clone());
            }
        }
        models
    }

    fn build_payload(&self, model: &str, req: &CompletionRequest) -> Value {
        let mut body = wire::chat_body(model, req);
        body["drop_params"] = Value::Bool(true);
        if let Some(ref schema) = req.json_schema {
            body["response_format"] = wire::json_schema_format(schema);
        }
        body
    }

    async fn call_once(
        &self,
        model: &str,
        api_key: Option<&str>,
        req: &CompletionRequest,
    ) -> std::result::Result<CompletionResponse, CallFailure> {
        let payload = self.build_payload(model, req);
        let (status, text, headers) =
            wire::post_json_with_headers(&self.client, &self.url(), api_key, &[], &payload).await?;
        wire::check_status(self.label(), status, &text, &format!("model '{model}'"))?;
        let mut response = wire::parse_completion(&text, model, self.label())?;
        response.reported_cost_usd = reported_cost(&headers).or(response.reported_cost_usd);
        Ok(response)
    }

    async fn decide_once(
        &self,
        model: &str,
        api_key: Option<&str>,
        req: &DecisionRequest,
    ) -> std::result::Result<DecisionResponse, CallFailure> {
        let mut payload = wire::decision_body(model, req, req.logprobs);
        // A provider without logprobs answers the decision without them.
        payload["drop_params"] = Value::Bool(true);
        let (status, text, headers) =
            wire::post_json_with_headers(&self.client, &self.url(), api_key, &[], &payload).await?;
        wire::check_status(
            self.label(),
            status,
            &text,
            &format!("decision model '{model}'"),
        )?;
        let mut response = wire::parse_decision(&text, model, self.label())?;
        response.reported_cost_usd = reported_cost(&headers).or(response.reported_cost_usd);
        Ok(response)
    }
}

#[async_trait]
impl ModelProvider for LiteLLMProvider {
    fn name(&self) -> &str {
        &self.config.name
    }

    fn capabilities(&self, _model: Option<&str>) -> ProviderCapabilities {
        // What the routed model can read is the proxy config's call; a model that cannot
        // answers with an error the user sees.
        ProviderCapabilities::default()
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

    fn max_output_tokens(&self) -> u32 {
        self.config.max_output_tokens.max(256)
    }

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse> {
        let api_key = self.config.resolve_api_key();
        let models = self.candidate_models(&request);
        wire::complete_with_fallback(self.label(), &models, self.policy(), |model| {
            let (api_key, request) = (api_key.as_deref(), &request);
            async move { self.call_once(&model, api_key, request).await }
        })
        .await
    }

    async fn decide(&self, request: DecisionRequest) -> Result<DecisionResponse> {
        let api_key = self.config.resolve_api_key();
        let model = self.proxy_model(Some(request.model.clone()), Modality::Text);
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

#[cfg(test)]
mod tests {
    use super::*;
    use reqwest::header::HeaderValue;

    #[test]
    fn reads_the_cost_header_and_ignores_unusable_values() {
        let mut headers = HeaderMap::new();
        assert_eq!(reported_cost(&headers), None);
        headers.insert(COST_HEADER, HeaderValue::from_static("0.000123"));
        assert_eq!(reported_cost(&headers), Some(0.000123));
        headers.insert(COST_HEADER, HeaderValue::from_static(" 2.5 "));
        assert_eq!(reported_cost(&headers), Some(2.5));
        for bad in ["", "abc", "-1", "NaN", "inf"] {
            headers.insert(COST_HEADER, HeaderValue::from_str(bad).unwrap());
            assert_eq!(reported_cost(&headers), None, "{bad:?}");
        }
    }
}
