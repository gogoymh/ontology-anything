use async_trait::async_trait;
use serde_json::json;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use crate::error::Result;
use crate::ir::Modality;
use crate::provider::{CompletionRequest, CompletionResponse, ModelProvider, ProviderCapabilities};

type ResponseFn = Arc<dyn Fn(&CompletionRequest, usize) -> Result<String> + Send + Sync>;

pub struct MockModelProvider {
    name: String,
    model: String,
    capabilities: ProviderCapabilities,
    call_count: Arc<AtomicUsize>,
    handler: Option<ResponseFn>,
    /// Replies longer than this many characters are cut and flagged `truncated`, like a
    /// model that hits its output token limit.
    output_limit: Option<usize>,
}

impl MockModelProvider {
    pub fn new(name: impl Into<String>) -> Self {
        Self {
            name: name.into(),
            model: "mock/ontology-v1".to_string(),
            capabilities: ProviderCapabilities::default(),
            call_count: Arc::new(AtomicUsize::new(0)),
            handler: None,
            output_limit: None,
        }
    }

    pub fn with_capabilities(mut self, capabilities: ProviderCapabilities) -> Self {
        self.capabilities = capabilities;
        self
    }

    pub fn with_handler<F>(mut self, f: F) -> Self
    where
        F: Fn(&CompletionRequest, usize) -> Result<String> + Send + Sync + 'static,
    {
        self.handler = Some(Arc::new(f));
        self
    }

    /// Cuts replies longer than `chars` characters and flags them `truncated`.
    pub fn with_output_limit(mut self, chars: usize) -> Self {
        self.output_limit = Some(chars);
        self
    }

    pub fn call_count(&self) -> usize {
        self.call_count.load(Ordering::SeqCst)
    }

    pub fn call_counter(&self) -> Arc<AtomicUsize> {
        self.call_count.clone()
    }
}

#[async_trait]
impl ModelProvider for MockModelProvider {
    fn name(&self) -> &str {
        &self.name
    }

    fn capabilities(&self, _model: Option<&str>) -> ProviderCapabilities {
        self.capabilities
    }

    fn default_model_for(&self, _modality: Modality) -> String {
        self.model.clone()
    }

    async fn complete(&self, request: CompletionRequest) -> Result<CompletionResponse> {
        let idx = self.call_count.fetch_add(1, Ordering::SeqCst);
        let model_used = request
            .model_override
            .clone()
            .unwrap_or_else(|| self.model.clone());

        let content = if let Some(ref handler) = self.handler {
            handler(&request, idx)?
        } else if request.modality == Modality::Text
            && request.system_prompt.contains("E|<id>|<Type>|")
        {
            // grounded_v2 compact format: cite every `[sN]` unit that names the person.
            let mut out = String::new();
            for line in request.user_prompt.lines() {
                let Some(rest) = line.strip_prefix("[s") else {
                    continue;
                };
                let Some((n, text)) = rest.split_once("] ") else {
                    continue;
                };
                if text.contains("김철수") {
                    let role = if text.contains("CTO") {
                        "|role=CTO"
                    } else {
                        ""
                    };
                    out.push_str(&format!("E|e{n}|Person|김철수|s{n}{role}\n"));
                }
            }
            out
        } else if request.system_prompt.contains("SCHEMA_INDUCTION") {
            json!({
                "entity_types": [
                    {
                        "name": "Person",
                        "description": "An individual mentioned in the content",
                        "properties": {
                            "name": { "type": "string", "required": true },
                            "role": { "type": "string", "required": false }
                        },
                        "keys": ["name"]
                    },
                    {
                        "name": "Project",
                        "description": "A software project or initiative",
                        "properties": {
                            "name": { "type": "string", "required": true },
                            "language": { "type": "string", "required": false }
                        },
                        "keys": ["name"]
                    }
                ],
                "relation_types": [
                    {
                        "name": "DESIGNS",
                        "source": "Person",
                        "target": "Project",
                        "description": "Person designs Project"
                    }
                ]
            })
            .to_string()
        } else {
            let evidence = match request.modality {
                Modality::Text => "김철수 CTO가 Rust 기반 Ontology Engine을 설계합니다.",
                Modality::Image => {
                    "Architecture diagram showing Person 김철수 and Project Ontology Engine."
                }
                Modality::Audio => "Audio transcript: 김철수 is designing the Ontology Engine.",
                Modality::Video => "Video frame & audio: 김철수 presents the Ontology Engine.",
            };
            json!({
                "entities": [
                    {
                        "id": "e1",
                        "type": "Person",
                        "properties": { "name": "김철수", "role": "CTO" },
                        "aliases": ["Chulsoo Kim"],
                        "evidence": evidence
                    },
                    {
                        "id": "e2",
                        "type": "Project",
                        "properties": { "name": "Ontology Engine", "language": "Rust" },
                        "aliases": ["온톨로지 엔진"],
                        "evidence": evidence
                    }
                ],
                "relations": [
                    {
                        "id": "r1",
                        "type": "DESIGNS",
                        "source_id": "e1",
                        "target_id": "e2",
                        "properties": {},
                        "evidence": evidence
                    }
                ],
                "proposed_extensions": {
                    "entity_types": [
                        {
                            "name": "ExternalService",
                            "description": "External AI router service",
                            "suggested_entities": [{ "name": "OpenRouter" }]
                        }
                    ],
                    "relation_types": [
                        {
                            "name": "USES_SERVICE",
                            "source": "Project",
                            "target": "ExternalService"
                        }
                    ]
                }
            })
            .to_string()
        };

        let (content, truncated) = match self.output_limit {
            Some(n) if content.chars().count() > n => (content.chars().take(n).collect(), true),
            _ => (content, false),
        };
        Ok(CompletionResponse {
            truncated,
            content,
            model_used,
            prompt_tokens: 120,
            completion_tokens: 80,
            cached_tokens: 0,
            reported_cost_usd: None,
        })
    }
}
