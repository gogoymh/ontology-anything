pub mod cassette;
pub mod mock;
pub mod offline;
pub mod openrouter;

use async_trait::async_trait;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::sync::Arc;

use crate::error::{EngineError, Result};
use crate::ir::Modality;
use crate::preprocess::{AudioPayload, ImagePayload};

#[derive(Debug, Clone, Copy, Serialize, Deserialize)]
pub struct ProviderCapabilities {
    pub vision: bool,
    pub audio: bool,
    pub structured_output: bool,
}

impl Default for ProviderCapabilities {
    fn default() -> Self {
        Self {
            vision: true,
            audio: true,
            structured_output: true,
        }
    }
}

#[derive(Debug, Clone)]
pub struct CompletionRequest {
    pub modality: Modality,
    pub system_prompt: String,
    pub user_prompt: String,
    pub images: Vec<ImagePayload>,
    pub audio: Option<AudioPayload>,
    pub json_schema: Option<Value>,
    pub model_override: Option<String>,
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct CompletionResponse {
    pub content: String,
    pub model_used: String,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    /// Prompt tokens served from the provider's prompt cache (billed at the cached rate).
    pub cached_tokens: u64,
    /// Cost reported by the provider itself, kept for auditing the frozen price table.
    pub reported_cost_usd: Option<f64>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TopTokenLogprob {
    pub token: String,
    pub logprob: f64,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct TokenLogprob {
    pub token: String,
    pub logprob: f64,
    #[serde(default)]
    pub top_logprobs: Vec<TopTokenLogprob>,
}

#[derive(Debug, Clone)]
pub struct DecisionRequest {
    pub system_prompt: String,
    pub user_prompt: String,
    pub model: String,
    pub max_tokens: u32,
    pub logprobs: bool,
    pub top_logprobs: Option<u8>,
    pub temperature: Option<f32>,
}

#[derive(Debug, Clone)]
pub struct DecisionResponse {
    pub content: String,
    pub model_used: String,
    pub token_logprobs: Vec<TokenLogprob>,
    pub prompt_tokens: u64,
    pub completion_tokens: u64,
    pub cached_tokens: u64,
    pub reported_cost_usd: Option<f64>,
}

#[async_trait]
pub trait ModelProvider: Send + Sync {
    fn name(&self) -> &str;

    fn capabilities(&self, _model: Option<&str>) -> ProviderCapabilities {
        ProviderCapabilities::default()
    }

    fn default_model_for(&self, modality: Modality) -> String;

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse>;

    /// Closed-set decision / verification / calibrated logprob scoring call.
    /// Providers that natively support token logprobs (e.g. OpenRouter, Cassette)
    /// override this to populate `token_logprobs`.
    async fn decide(&self, request: DecisionRequest) -> Result<DecisionResponse> {
        let resp = self
            .complete(CompletionRequest {
                modality: Modality::Text,
                system_prompt: request.system_prompt,
                user_prompt: request.user_prompt,
                images: vec![],
                audio: None,
                json_schema: None,
                model_override: Some(request.model),
                temperature: request.temperature,
            })
            .await?;
        Ok(DecisionResponse {
            content: resp.content,
            model_used: resp.model_used,
            token_logprobs: Vec::new(),
            prompt_tokens: resp.prompt_tokens,
            completion_tokens: resp.completion_tokens,
            cached_tokens: resp.cached_tokens,
            reported_cost_usd: resp.reported_cost_usd,
        })
    }
}

#[derive(Default)]
pub struct ProviderRegistry {
    providers: HashMap<String, Arc<dyn ModelProvider>>,
    default_name: String,
}

impl ProviderRegistry {
    pub fn new(default_name: impl Into<String>) -> Self {
        Self {
            providers: HashMap::new(),
            default_name: default_name.into(),
        }
    }

    pub fn register(&mut self, provider: Arc<dyn ModelProvider>) {
        self.providers.insert(provider.name().to_string(), provider);
    }

    pub fn set_default(&mut self, name: impl Into<String>) {
        self.default_name = name.into();
    }

    pub fn get(&self, name: Option<&str>) -> Result<Arc<dyn ModelProvider>> {
        let key = name.unwrap_or(&self.default_name);
        self.providers
            .get(key)
            .cloned()
            .ok_or_else(|| EngineError::BadRequest(format!("unknown model provider: '{key}'")))
    }

    pub fn default_name(&self) -> &str {
        &self.default_name
    }
}
