//! A provider that never calls a model.
//!
//! With it, only the deterministic parts of a pipeline run: `grounded_v2` still parses
//! CSV, TSV, JSON, JSONL, YAML and Markdown tables in Rust. Prose that sits beside a
//! table (a title, a caption) is skipped with a warning so the table facts still come
//! back; any other step that needs a model fails fast with a clear error instead of
//! reaching the network.

use async_trait::async_trait;
use tracing::debug;

use crate::error::{EngineError, Result};
use crate::ir::Modality;
use crate::provider::{CompletionRequest, CompletionResponse, ModelProvider};

pub const OFFLINE_PROVIDER: &str = "offline";

#[derive(Debug, Default, Clone, Copy)]
pub struct OfflineProvider;

#[async_trait]
impl ModelProvider for OfflineProvider {
    fn name(&self) -> &str {
        OFFLINE_PROVIDER
    }

    fn default_model_for(&self, _modality: Modality) -> String {
        "offline/none".to_string()
    }

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse> {
        debug!(modality = ?request.modality, "offline provider refused a model call");
        Err(EngineError::Provider(
            "offline mode: this step needs a model; drop --offline and set OPENROUTER_API_KEY"
                .to_string(),
        ))
    }
}
