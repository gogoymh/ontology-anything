use async_trait::async_trait;
use axum::http::StatusCode;
use axum::routing::post;
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use ontology_engine::api::OntologyEngine;
use ontology_engine::config::{EngineConfig, OpenRouterConfig};
use ontology_engine::error::Result;
use ontology_engine::ir::{
    Entity, ExtractionMeta, Modality, OntologyIR, ProposedExtensions, Provenance, SourceMetadata,
};
use ontology_engine::pipeline::{ExtractionStrategy, PipelineContext};
use ontology_engine::preprocess::PreprocessedInput;
use ontology_engine::provider::mock::MockModelProvider;
use ontology_engine::provider::openrouter::OpenRouterProvider;
use ontology_engine::provider::{CompletionRequest, ModelProvider};
use ontology_engine::schema::{
    EntityTypeDef, ExtractionOptions, OntologySchema, OutputFormat, PropertyDef, ProviderOptions,
    RelationTypeDef, SchemaMode,
};

struct CustomSinglePassStrategy;

#[async_trait]
impl ExtractionStrategy for CustomSinglePassStrategy {
    fn name(&self) -> &str {
        "custom_single_pass"
    }

    async fn extract(
        &self,
        input: &PreprocessedInput,
        options: &ExtractionOptions,
        ctx: &PipelineContext,
    ) -> Result<OntologyIR> {
        let mut props = BTreeMap::new();
        props.insert("name".to_string(), json!("CustomEntity"));
        Ok(OntologyIR {
            meta: ExtractionMeta {
                input_modality: input.modality,
                schema_mode: options.schema_mode,
                extraction_strategy: self.name().to_string(),
                cache_hit: false,
                provider: ctx.provider.name().to_string(),
                model_used: ctx.provider.default_model_for(input.modality),
                elapsed_ms: 1,
                cost_usd: None,
                tokens_in: None,
                tokens_out: None,
                ai_calls: None,
                route: None,
            },
            schema: options.ontology_schema.clone().unwrap_or_default(),
            entities: vec![Entity {
                id: "custom_1".to_string(),
                entity_type: "Custom".to_string(),
                properties: props,
                aliases: vec![],
                provenance: vec![Provenance {
                    modality: input.modality,
                    chunk_id: Some(0),
                    char_start: Some(0),
                    char_end: Some(10),
                    frame_index: None,
                    start_ms: None,
                    end_ms: None,
                    evidence: Some("custom strategy".to_string()),
                    bbox: None,
                    verified: None,
                    doc: Default::default(),
                }],
                confidence: None,
            }],
            relations: vec![],
            proposed_extensions: ProposedExtensions::default(),
            source: SourceMetadata::default(),
            passages: vec![],
            glossary: vec![],
            held: Vec::new(),
        })
    }
}

fn strict_schema() -> OntologySchema {
    let mut person_props = BTreeMap::new();
    person_props.insert(
        "name".to_string(),
        PropertyDef {
            prop_type: "string".to_string(),
            required: true,
            description: None,
            enum_values: None,
        },
    );
    person_props.insert(
        "role".to_string(),
        PropertyDef {
            prop_type: "string".to_string(),
            required: true,
            description: None,
            enum_values: None,
        },
    );

    let mut project_props = BTreeMap::new();
    project_props.insert(
        "name".to_string(),
        PropertyDef {
            prop_type: "string".to_string(),
            required: true,
            description: None,
            enum_values: None,
        },
    );

    OntologySchema {
        entity_types: vec![
            EntityTypeDef {
                name: "Person".to_string(),
                description: None,
                properties: person_props,
                keys: vec!["name".to_string()],
                synonyms: vec![],
            },
            EntityTypeDef {
                name: "Project".to_string(),
                description: None,
                properties: project_props,
                keys: vec!["name".to_string()],
                synonyms: vec![],
            },
        ],
        relation_types: vec![RelationTypeDef {
            name: "LEADS".to_string(),
            description: None,
            source: "Person".to_string(),
            target: "Project".to_string(),
            properties: BTreeMap::new(),
            cardinality: None,
        }],
        constraints: vec![],
    }
}

#[tokio::test]
async fn test_strategy_pipeline_and_cache() {
    let mut cfg = EngineConfig::default();
    cfg.preprocessing.text_chunk_chars = 220;
    cfg.preprocessing.text_overlap_ratio = 0.15;

    let engine = Arc::new(OntologyEngine::new(cfg).unwrap());
    engine.register_strategy(Arc::new(CustomSinglePassStrategy));

    // Register a custom provider and verify provider & strategy swappability
    let custom_provider = Arc::new(MockModelProvider::new("alt_provider"));
    engine.register_provider(custom_provider, false);

    let custom_res = engine
        .extract_sync(
            b"Short sample text for custom strategy.",
            "custom.txt".to_string(),
            Some("text/plain".to_string()),
            ExtractionOptions {
                schema_mode: SchemaMode::Auto,
                output_format: OutputFormat::PropertyGraph,
                extraction_strategy: "custom_single_pass".to_string(),
                provider: Some(ProviderOptions {
                    name: Some("alt_provider".to_string()),
                    model: None,
                }),
                ..Default::default()
            },
        )
        .await
        .expect("custom strategy + alt provider");
    assert_eq!(
        custom_res["meta"]["extraction_strategy"],
        "custom_single_pass"
    );
    assert_eq!(custom_res["meta"]["provider"], "alt_provider");
    assert_eq!(custom_res["entities"][0]["id"], "custom_1");

    // Test map_reduce_v1: 2-Pass auto induction + multi-chunk Union-Find merge + BLAKE3 cache hit
    let pass1_calls = Arc::new(AtomicUsize::new(0));
    let pass1_clone = pass1_calls.clone();
    let mr_mock = Arc::new(MockModelProvider::new("mr_mock").with_handler(move |req, _idx| {
        if req.system_prompt.contains("SCHEMA_INDUCTION") {
            pass1_clone.fetch_add(1, Ordering::SeqCst);
            return Ok(serde_json::to_string(&strict_schema()).unwrap());
        }
        // Return overlapping duplicate entities across chunks with slight spelling/alias variation
        if req.user_prompt.contains("chunk #0") {
            Ok(json!({
                "entities": [
                    { "id": "p1", "type": "Person", "properties": { "name": "Alice Kim", "role": "CTO" }, "aliases": ["A. Kim"], "evidence": "chunk 0" },
                    { "id": "pr1", "type": "Project", "properties": { "name": "Ontology Engine" }, "aliases": [], "evidence": "chunk 0" }
                ],
                "relations": [
                    { "id": "r1", "type": "LEADS", "source_id": "p1", "target_id": "pr1", "evidence": "chunk 0" }
                ]
            }).to_string())
        } else {
            Ok(json!({
                "entities": [
                    { "id": "p2", "type": "Person", "properties": { "name": "A. Kim", "role": "CTO" }, "aliases": ["Alice Kim"], "evidence": "chunk 1" },
                    { "id": "pr2", "type": "Project", "properties": { "name": "Ontology Engin" }, "aliases": [], "evidence": "chunk 1" }
                ],
                "relations": [
                    { "id": "r2", "type": "LEADS", "source_id": "p2", "target_id": "pr2", "evidence": "chunk 1" }
                ]
            }).to_string())
        }
    }));
    let mr_counter = mr_mock.call_counter();
    engine.register_provider(mr_mock, true);

    // Construct multi-chunk text (> 220 chars)
    let long_text = format!(
        "{}\n{}",
        "Alice Kim leads the Ontology Engine project in Rust for multimodal data processing. "
            .repeat(4),
        "In the second phase, A. Kim expanded Ontology Engine to support streaming gRPC jobs. "
            .repeat(4)
    );

    let auto_opts = ExtractionOptions {
        schema_mode: SchemaMode::Auto,
        output_format: OutputFormat::PropertyGraph,
        extraction_strategy: "map_reduce_v1".to_string(),
        ..Default::default()
    };

    let res1 = engine
        .extract_sync(
            long_text.as_bytes(),
            "long.txt".to_string(),
            Some("text/plain".to_string()),
            auto_opts.clone(),
        )
        .await
        .expect("map_reduce_v1 multi-chunk auto");

    // Pass 1 schema induction ran exactly once
    assert_eq!(pass1_calls.load(Ordering::SeqCst), 1);
    assert_eq!(res1["meta"]["cache_hit"], false);

    // Union-Find merged duplicates across chunks into 2 canonical entities and 1 canonical relation
    let ents = res1["entities"].as_array().unwrap();
    let rels = res1["relations"].as_array().unwrap();
    assert_eq!(ents.len(), 2, "expected 2 merged entities, got {ents:?}");
    assert_eq!(rels.len(), 1, "expected 1 merged relation, got {rels:?}");
    // Merged entity provenance should contain entries from multiple chunks
    assert!(ents[0]["provenance"].as_array().unwrap().len() >= 2);

    // Second identical request MUST hit BLAKE3 cache with 0 additional AI calls
    let calls_before_cache = mr_counter.load(Ordering::SeqCst);
    let res2 = engine
        .extract_sync(
            long_text.as_bytes(),
            "long.txt".to_string(),
            Some("text/plain".to_string()),
            auto_opts,
        )
        .await
        .expect("cached extraction");
    assert_eq!(res2["meta"]["cache_hit"], true);
    assert_eq!(
        mr_counter.load(Ordering::SeqCst),
        calls_before_cache,
        "cache hit must trigger 0 AI calls"
    );

    // Test localized Self-Repair: first output misses required `role` property, repair fixes it!
    let repair_called = Arc::new(AtomicUsize::new(0));
    let repair_clone = repair_called.clone();
    let repair_mock = Arc::new(MockModelProvider::new("repair_mock").with_handler(move |req, _| {
        if req.system_prompt.contains("SELF_REPAIR") {
            repair_clone.fetch_add(1, Ordering::SeqCst);
            assert!(req.user_prompt.contains("MISSING_REQUIRED_PROPERTY"));
            return Ok(json!({
                "entities": [
                    { "id": "ent_1", "type": "Person", "properties": { "name": "Bob", "role": "Staff Engineer" } }
                ]
            })
            .to_string());
        }
        Ok(json!({
            "entities": [
                { "id": "p1", "type": "Person", "properties": { "name": "Bob" }, "evidence": "Bob builds systems" }
            ],
            "relations": []
        })
        .to_string())
    }));
    engine.register_provider(repair_mock, false);

    let repair_res = engine
        .extract_sync(
            b"Bob builds systems.",
            "repair.txt".to_string(),
            Some("text/plain".to_string()),
            ExtractionOptions {
                schema_mode: SchemaMode::Strict,
                output_format: OutputFormat::PropertyGraph,
                ontology_schema: Some(strict_schema()),
                provider: Some(ProviderOptions {
                    name: Some("repair_mock".to_string()),
                    model: None,
                }),
                // Self-repair belongs to map_reduce_v1's JSON contract.
                extraction_strategy: "map_reduce_v1".into(),
                ..Default::default()
            },
        )
        .await
        .expect("self-repair should succeed");

    assert_eq!(repair_called.load(Ordering::SeqCst), 1);
    assert_eq!(
        repair_res["entities"][0]["properties"]["role"],
        "Staff Engineer"
    );
}

#[tokio::test]
async fn test_openrouter_retry_and_fallback() {
    let primary_attempts = Arc::new(AtomicUsize::new(0));
    let fallback_attempts = Arc::new(AtomicUsize::new(0));
    let p_cnt = primary_attempts.clone();
    let f_cnt = fallback_attempts.clone();

    let app = Router::new().route(
        "/chat/completions",
        post(move |Json(body): Json<Value>| {
            let p_cnt = p_cnt.clone();
            let f_cnt = f_cnt.clone();
            async move {
                let model = body["model"].as_str().unwrap_or_default().to_string();
                if model == "primary/flaky-model" {
                    let n = p_cnt.fetch_add(1, Ordering::SeqCst);
                    if n == 0 {
                        (
                            StatusCode::TOO_MANY_REQUESTS,
                            Json(json!({ "error": "rate limited" })),
                        )
                    } else {
                        (
                            StatusCode::SERVICE_UNAVAILABLE,
                            Json(json!({ "error": "upstream 503" })),
                        )
                    }
                } else {
                    f_cnt.fetch_add(1, Ordering::SeqCst);
                    (
                        StatusCode::OK,
                        Json(json!({
                            "model": model,
                            "choices": [{
                                "message": {
                                    "content": "{\"entities\":[],\"relations\":[]}"
                                }
                            }],
                            "usage": { "prompt_tokens": 50, "completion_tokens": 20 }
                        })),
                    )
                }
            }
        }),
    );

    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    let server = tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });

    let cfg = OpenRouterConfig {
        base_url: format!("http://{addr}"),
        api_key: Some("sk-or-test-key".to_string()),
        api_key_env: "OPENROUTER_API_KEY".to_string(),
        text_model: "primary/flaky-model".to_string(),
        vision_model: "primary/flaky-model".to_string(),
        audio_model: "primary/flaky-model".to_string(),
        fallback_models: vec!["fallback/reliable-model".to_string()],
        timeout_secs: 10,
        max_retries: 2,
        base_backoff_ms: 15,
    };

    let provider = OpenRouterProvider::new(cfg).unwrap();
    let resp = provider
        .complete(CompletionRequest {
            modality: Modality::Text,
            system_prompt: "test".to_string(),
            user_prompt: "hello".to_string(),
            images: vec![],
            audio: None,
            json_schema: None,
            model_override: None,
            temperature: Some(0.0),
        })
        .await
        .expect("should succeed via fallback after primary retries");

    assert_eq!(primary_attempts.load(Ordering::SeqCst), 2);
    assert_eq!(fallback_attempts.load(Ordering::SeqCst), 1);
    assert_eq!(resp.model_used, "fallback/reliable-model");
    assert_eq!(resp.prompt_tokens, 50);

    server.abort();
}
