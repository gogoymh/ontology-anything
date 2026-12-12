//! Scripted stand-in for a model, for suites that have no recorded responses yet
//! (`fixtures` in a suite manifest). Each answer is hand-written and picked by a phrase of
//! the request's text or by the size of the picture sent, so the whole path runs with
//! no network: conversion, picture routing, merging, lineage, verifiers and scoring.
//! Its scores check that plumbing; they are not a model measurement. Record real
//! responses with `ontology_bench --figures --live` to measure a model.

use async_trait::async_trait;
use serde::Deserialize;
use serde_json::{json, Value};
use std::path::Path;
use std::sync::atomic::{AtomicU64, Ordering};

use crate::error::{EngineError, Result};
use crate::ir::Modality;
use crate::provider::{CompletionRequest, CompletionResponse, ModelProvider};

/// Name the fixture provider reports, also in `meta.provider` and `lineage.models`.
pub const FIXTURE_MODEL: &str = "fixture/scripted";

#[derive(Debug, Clone, Deserialize)]
pub struct FixtureAnswer {
    /// Answers a text request whose user prompt contains this phrase.
    #[serde(default)]
    pub text: Option<String>,
    /// Answers a request whose first picture is `[width, height]` pixels.
    #[serde(default)]
    pub image: Option<[u32; 2]>,
    #[serde(default)]
    pub entities: Vec<Value>,
    #[serde(default)]
    pub relations: Vec<Value>,
}

pub struct FixtureProvider {
    answers: Vec<FixtureAnswer>,
    calls: AtomicU64,
}

impl FixtureProvider {
    pub fn load(path: &Path) -> Result<Self> {
        let raw = std::fs::read_to_string(path)
            .map_err(|e| EngineError::Config(format!("read {}: {e}", path.display())))?;
        let answers: Vec<FixtureAnswer> = serde_json::from_str(&raw)
            .map_err(|e| EngineError::Config(format!("parse {}: {e}", path.display())))?;
        tracing::info!(path = %path.display(), answers = answers.len(), "fixture answers loaded");
        Ok(Self {
            answers,
            calls: AtomicU64::new(0),
        })
    }

    pub fn calls(&self) -> u64 {
        self.calls.load(Ordering::Relaxed)
    }

    fn pick(&self, req: &CompletionRequest) -> Option<&FixtureAnswer> {
        match req.images.first() {
            Some(img) => self
                .answers
                .iter()
                .find(|a| a.image == Some([img.width, img.height])),
            None => self.answers.iter().find(|a| {
                a.image.is_none()
                    && a.text
                        .as_deref()
                        .is_some_and(|t| req.user_prompt.contains(t))
            }),
        }
    }
}

#[async_trait]
impl ModelProvider for FixtureProvider {
    fn name(&self) -> &str {
        "fixture"
    }
    fn default_model_for(&self, _modality: Modality) -> String {
        FIXTURE_MODEL.to_string()
    }
    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse> {
        self.calls.fetch_add(1, Ordering::Relaxed);
        let content = match self.pick(&request) {
            Some(a) => json!({"entities": a.entities, "relations": a.relations}),
            None => {
                tracing::debug!(
                    images = request.images.len(),
                    "no fixture answer for request; answering empty"
                );
                json!({"entities": [], "relations": []})
            }
        };
        Ok(CompletionResponse {
            content: content.to_string(),
            model_used: FIXTURE_MODEL.to_string(),
            prompt_tokens: 0,
            completion_tokens: 0,
            cached_tokens: 0,
            reported_cost_usd: None,
            truncated: false,
        })
    }
}
