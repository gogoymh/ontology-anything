//! Integration tests for `grounded_v4`:
//! 1. Resilient compact v4 parser (merged IDs, grounded aliases)
//! 2. Korean Person honorific canonicalization (`박씨` -> `박`, `김모` -> `김`)
//! 3. Bridged-span recovery (`Wilfried Schneider` -> `Wilfried "Willi" Schneider`)
//! 4. Alias- and coreference-aware cross-sentence relation verification + unrelated sentence guard
//! 5. Deterministic transitive & compositional ontology graph closure (`WITHIN` + `LOCATED_IN`)

use async_trait::async_trait;
use std::collections::BTreeMap;
use std::sync::Arc;

use ontology_engine::api::OntologyEngine;
use ontology_engine::config::EngineConfig;
use ontology_engine::error::Result;
use ontology_engine::ir::Modality;
use ontology_engine::pipeline::grounded_v4::{GroundedV4Config, GroundedV4Strategy};
use ontology_engine::provider::{
    CompletionRequest, CompletionResponse, ModelProvider, ProviderCapabilities,
};
use ontology_engine::schema::{
    EntityTypeDef, ExtractionOptions, OntologySchema, OutputFormat, PropertyDef, RelationTypeDef,
    SchemaMode,
};

struct FixedResponseProvider {
    response: String,
}

#[async_trait]
impl ModelProvider for FixedResponseProvider {
    fn name(&self) -> &str {
        "mock_v4"
    }

    fn capabilities(&self, _model: Option<&str>) -> ProviderCapabilities {
        ProviderCapabilities {
            vision: true,
            audio: true,
            structured_output: true,
        }
    }

    fn default_model_for(&self, _modality: Modality) -> String {
        "google/gemini-3-flash-preview".to_string()
    }

    async fn complete(&self, _req: CompletionRequest) -> Result<CompletionResponse> {
        Ok(CompletionResponse {
            content: self.response.clone(),
            model_used: "google/gemini-3-flash-preview".to_string(),
            prompt_tokens: 100,
            cached_tokens: 0,
            completion_tokens: 50,
            reported_cost_usd: None,
        })
    }
}

fn open_schema() -> OntologySchema {
    let mut name_prop = BTreeMap::new();
    name_prop.insert(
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
                name: "Person".into(),
                description: None,
                properties: name_prop.clone(),
                keys: vec!["name".into()],
                synonyms: vec![],
            },
            EntityTypeDef {
                name: "Organization".into(),
                description: None,
                properties: name_prop.clone(),
                keys: vec!["name".into()],
                synonyms: vec![],
            },
            EntityTypeDef {
                name: "Location".into(),
                description: None,
                properties: name_prop,
                keys: vec!["name".into()],
                synonyms: vec![],
            },
        ],
        relation_types: vec![
            RelationTypeDef {
                name: "LOCATED_IN".into(),
                description: None,
                source: "Organization".into(),
                target: "Location".into(),
                properties: BTreeMap::new(),
                cardinality: None,
            },
            RelationTypeDef {
                name: "WITHIN".into(),
                description: None,
                source: "Location".into(),
                target: "Location".into(),
                properties: BTreeMap::new(),
                cardinality: None,
            },
            RelationTypeDef {
                name: "EDUCATED_AT".into(),
                description: None,
                source: "Person".into(),
                target: "Organization".into(),
                properties: BTreeMap::new(),
                cardinality: None,
            },
            RelationTypeDef {
                name: "BORN_IN".into(),
                description: None,
                source: "Person".into(),
                target: "Location".into(),
                properties: BTreeMap::new(),
                cardinality: None,
            },
            RelationTypeDef {
                name: "WORKS_FOR".into(),
                description: None,
                source: "Person".into(),
                target: "Organization".into(),
                properties: BTreeMap::new(),
                cardinality: None,
            },
        ],
        constraints: vec![],
    }
}

#[tokio::test]
async fn v4_handles_bridged_spans_coref_relations_and_graph_closure() {
    let text = "\
        Wilfried \"Willi\" Schneider was born in Mediaș.\n\
        He later studied at Acme University in Vancouver, British Columbia, Canada.\n\
        Schneider is a well-known coach.";
    let mock_resp = "\
        E|e1|Person|Wilfried Schneider|s1,s2,s3|alias=Schneider;He\n\
        E2|Location|Mediaș|s1\n\
        E|e3|Organization|Acme University|s2\n\
        E|e4|Location|Vancouver|s2\n\
        E|e5|Location|British Columbia|s2\n\
        E|e6|Location|Canada|s2\n\
        R|BORN_IN|e1|E2|s1\n\
        R|EDUCATED_AT|e1|e3|s1,s2\n\
        R|LOCATED_IN|e3|e4|s2\n\
        R|WITHIN|e4|e5|s2\n\
        R|WITHIN|e5|e6|s2\n";

    let mut cfg = EngineConfig::default();
    cfg.cache.max_entries = 0;
    let engine = Arc::new(OntologyEngine::new(cfg).unwrap());
    engine.register_provider(
        Arc::new(FixedResponseProvider {
            response: mock_resp.to_string(),
        }),
        true,
    );
    engine.register_strategy(Arc::new(GroundedV4Strategy::new(GroundedV4Config {
        enable_symbolic_fast_path: false,
        ..GroundedV4Config::default()
    })));

    let opts = ExtractionOptions {
        schema_mode: SchemaMode::Strict,
        output_format: OutputFormat::PropertyGraph,
        extraction_strategy: "grounded_v4".to_string(),
        provider: None,
        ontology_schema: Some(open_schema()),
        source_title: Some("coref_closure_test".into()),
        source_author: None,
    };

    let out = engine
        .extract_sync(
            text.as_bytes(),
            "bio.txt".into(),
            Some("text/plain".into()),
            opts,
        )
        .await
        .unwrap();

    assert_eq!(out["meta"]["extraction_strategy"], "grounded_v4");

    let ents = out["entities"].as_array().unwrap();
    // Bridged span recovers the verbatim source surface `Wilfried "Willi" Schneider`
    let person = ents
        .iter()
        .find(|e| e["type"] == "Person")
        .expect("Person entity should be recovered via bridged span");
    assert_eq!(person["properties"]["name"], "Wilfried \"Willi\" Schneider");
    // Pronoun `He` must be filtered out of aliases while grounded `Schneider` is kept
    let aliases: Vec<&str> = person["aliases"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|v| v.as_str())
        .collect();
    assert!(aliases.contains(&"Schneider"));
    assert!(!aliases.contains(&"He"));

    // Merged-ID `E2|Location|Mediaș|s1` must be parsed and grounded
    assert!(ents
        .iter()
        .any(|e| e["type"] == "Location" && e["properties"]["name"] == "Mediaș"));

    // Build relation triples by (type, src_name, dst_name)
    let id_to_name: BTreeMap<&str, &str> = ents
        .iter()
        .map(|e| {
            (
                e["id"].as_str().unwrap(),
                e["properties"]["name"].as_str().unwrap(),
            )
        })
        .collect();
    let rels: Vec<(&str, &str, &str)> = out["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                r["type"].as_str().unwrap(),
                id_to_name[r["source_id"].as_str().unwrap()],
                id_to_name[r["target_id"].as_str().unwrap()],
            )
        })
        .collect();

    // Direct + pronominal coref relations
    assert!(rels.contains(&("BORN_IN", "Wilfried \"Willi\" Schneider", "Mediaș")));
    assert!(rels.contains(&(
        "EDUCATED_AT",
        "Wilfried \"Willi\" Schneider",
        "Acme University"
    )));
    // Deterministic transitive & compositional closure:
    assert!(rels.contains(&("WITHIN", "Vancouver", "Canada")));
    assert!(rels.contains(&("LOCATED_IN", "Acme University", "British Columbia")));
    assert!(rels.contains(&("LOCATED_IN", "Acme University", "Canada")));
}

#[tokio::test]
async fn v4_canonicalizes_korean_honorifics_and_blocks_unrelated_cross_sentence_links() {
    let text = "\
        도지원 배우가 드라마에 출연했다.\n\
        어제 날씨가 매우 맑았다.\n\
        서울 강남구 역삼동에 위치한 기획사에서 영업이사 김씨와 박모씨가 만났다.";
    let mock_resp = "\
        E|e1|Person|도지원|s1\n\
        E|e2|Organization|기획사|s3\n\
        E|e3|Person|김씨|s3\n\
        E|e4|Person|박모씨|s3\n\
        R|WORKS_FOR|e1|e2|s3\n";

    let mut cfg = EngineConfig::default();
    cfg.cache.max_entries = 0;
    let engine = Arc::new(OntologyEngine::new(cfg).unwrap());
    engine.register_provider(
        Arc::new(FixedResponseProvider {
            response: mock_resp.to_string(),
        }),
        true,
    );
    engine.register_strategy(Arc::new(GroundedV4Strategy::new(GroundedV4Config {
        enable_symbolic_fast_path: false,
        ..GroundedV4Config::default()
    })));

    let opts = ExtractionOptions {
        schema_mode: SchemaMode::Strict,
        output_format: OutputFormat::PropertyGraph,
        extraction_strategy: "grounded_v4".to_string(),
        provider: None,
        ontology_schema: Some(open_schema()),
        source_title: Some("ko_test".into()),
        source_author: None,
    };

    let out = engine
        .extract_sync(
            text.as_bytes(),
            "ko.txt".into(),
            Some("text/plain".into()),
            opts,
        )
        .await
        .unwrap();

    let names: Vec<&str> = out["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["properties"]["name"].as_str())
        .collect();
    assert!(names.contains(&"도지원"));
    assert!(names.contains(&"김"));
    assert!(names.contains(&"박"));
    assert!(!names.contains(&"김씨"));
    assert!(!names.contains(&"박모씨"));

    // Cross-sentence relation `도지원 -> 기획사` with no coreference cue in s3 must be held
    assert!(out["relations"].as_array().unwrap().is_empty());
}
