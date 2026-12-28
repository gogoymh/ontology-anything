//! A LiteLLM proxy as a model provider (`kind = "litellm"`): the key from LITELLM_API_KEY,
//! `drop_params` on every call, and the cost the proxy reports in `x-litellm-response-cost`
//! carried into the run's cost. Everything runs against a stand-in proxy on 127.0.0.1.

use axum::http::{HeaderMap, StatusCode};
use axum::response::IntoResponse;
use axum::routing::{get, post};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::path::Path;
use std::process::Command;
use std::sync::{Arc, Mutex};

use ontology_engine::config::{ProviderEntry, DEFAULT_LITELLM_URL, LITELLM};

const TEXT: &str = "Order ORD-1001 was placed by Dana Whitfield on March 3, 2024. \
Order ORD-1001 contains 2 units of the Aurora Desk.";

/// The cost the stand-in proxy reports per call.
const COST_PER_CALL: f64 = 0.000125;

fn schema() -> Value {
    json!({
        "entity_types": [
            {"name": "Order", "properties": {"order_id": {"type": "string"}}},
            {"name": "Customer", "properties": {"name": {"type": "string"}}},
            {"name": "Product", "properties": {"name": {"type": "string"}}}
        ],
        "relation_types": [
            {"name": "PLACED_BY", "source": "Order", "target": "Customer"},
            {"name": "CONTAINS", "source": "Order", "target": "Product"}
        ]
    })
}

fn reply(system: &str) -> String {
    if system.starts_with("SCHEMA_REPAIR") {
        return json!({"items": []}).to_string();
    }
    if !system.starts_with("SCHEMA_EXTRACTION") {
        return "NONE".to_string();
    }
    json!({
        "entities": [
            {"id": "o", "type": "Order", "name": "ORD-1001",
             "properties": {"order_id": "ORD-1001"}, "evidence": "Order ORD-1001"},
            {"id": "c", "type": "Customer", "name": "Dana Whitfield", "evidence": "Dana Whitfield"},
            {"id": "p", "type": "Product", "name": "Aurora Desk", "evidence": "Aurora Desk"}
        ],
        "relations": [
            {"type": "PLACED_BY", "source_id": "o", "target_id": "c",
             "evidence": "placed by Dana Whitfield"},
            {"type": "CONTAINS", "source_id": "o", "target_id": "p", "evidence": "the Aurora Desk"}
        ]
    })
    .to_string()
}

#[derive(Debug, Clone)]
struct Seen {
    path: String,
    authorization: Option<String>,
    body: Value,
}

#[derive(Clone, Default)]
struct Proxy {
    seen: Arc<Mutex<Vec<Seen>>>,
}

impl Proxy {
    fn chats(&self) -> Vec<Seen> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .filter(|s| s.path == "/v1/chat/completions")
            .cloned()
            .collect()
    }
    fn paths(&self) -> Vec<String> {
        self.seen
            .lock()
            .unwrap()
            .iter()
            .map(|s| s.path.clone())
            .collect()
    }
}

/// Starts the stand-in proxy and returns its root address (no `/v1`), the way LiteLLM's
/// docs print it.
async fn start() -> (String, Proxy) {
    let proxy = Proxy::default();
    let record = |p: &Proxy, path: &str, headers: &HeaderMap, body: Value| {
        p.seen.lock().unwrap().push(Seen {
            path: path.to_string(),
            authorization: headers
                .get("authorization")
                .and_then(|v| v.to_str().ok())
                .map(str::to_string),
            body,
        });
    };
    let (chat, models) = (proxy.clone(), proxy.clone());
    let app = Router::new()
        .route(
            "/v1/chat/completions",
            post(move |headers: HeaderMap, Json(body): Json<Value>| {
                let p = chat.clone();
                async move {
                    record(&p, "/v1/chat/completions", &headers, body.clone());
                    let model = body["model"].as_str().unwrap_or_default().to_string();
                    let system = body["messages"][0]["content"].as_str().unwrap_or_default();
                    (
                        StatusCode::OK,
                        [("x-litellm-response-cost", COST_PER_CALL.to_string())],
                        Json(json!({
                            "model": model,
                            "choices": [{"message": {"content": reply(system)},
                                         "finish_reason": "stop"}],
                            "usage": {"prompt_tokens": 30, "completion_tokens": 10}
                        })),
                    )
                        .into_response()
                }
            }),
        )
        .route(
            "/v1/models",
            get(move |headers: HeaderMap| {
                let p = models.clone();
                async move {
                    record(&p, "/v1/models", &headers, Value::Null);
                    Json(json!({"object": "list", "data": [
                        {"id": "team-fast", "object": "model"},
                        {"id": "gemini-2.5-flash", "object": "model"}
                    ]}))
                }
            }),
        );
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let addr = listener.local_addr().unwrap();
    tokio::spawn(async move {
        axum::serve(listener, app).await.unwrap();
    });
    (format!("http://{addr}"), proxy)
}

async fn cli(args: Vec<String>, config: &Path, key: Option<&str>) -> std::process::Output {
    let config = config.to_path_buf();
    let key = key.map(str::to_string);
    tokio::task::spawn_blocking(move || {
        let mut c = Command::new(env!("CARGO_BIN_EXE_ontology-anything"));
        c.args(&args)
            .env_remove("OPENROUTER_API_KEY")
            .env_remove("OPENROUTER_BASE_URL")
            .env_remove("LITELLM_API_KEY")
            .env("ONTOLOGY_CONFIG", &config)
            .env("RUST_LOG", "warn");
        if let Some(k) = key {
            c.env("LITELLM_API_KEY", k);
        }
        c.output().unwrap()
    })
    .await
    .unwrap()
}

fn write(dir: &Path, name: &str, body: &str) -> String {
    let p = dir.join(name);
    std::fs::write(&p, body).unwrap();
    p.to_string_lossy().into_owned()
}

fn litellm_config(dir: &Path, base: &str, model: &str) -> std::path::PathBuf {
    let config = dir.join("engine.toml");
    std::fs::write(
        &config,
        format!(
            "[provider]\ndefault_provider = \"gateway\"\n\n\
             [[providers]]\nname = \"gateway\"\nkind = \"litellm\"\nbase_url = \"{base}\"\ntext_model = \"{model}\"\n"
        ),
    )
    .unwrap();
    config
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn extracts_through_the_proxy_with_its_key_drop_params_and_reported_cost() {
    let (base, proxy) = start().await;
    let dir = tempfile::tempdir().unwrap();
    let doc = write(dir.path(), "notes.md", TEXT);
    let schema = write(dir.path(), "shop.schema.json", &schema().to_string());
    let config = litellm_config(dir.path(), &base, "team-fast");

    let out = cli(
        vec!["extract".into(), doc, "--schema".into(), schema],
        &config,
        Some("sk-litellm-test"),
    )
    .await;
    let stderr = String::from_utf8_lossy(&out.stderr);
    assert!(out.status.success(), "exit {:?}: {stderr}", out.status);
    let doc: Value = serde_json::from_slice(&out.stdout).unwrap();

    assert_eq!(doc["meta"]["provider"], "gateway", "{:#}", doc["meta"]);
    assert_eq!(doc["meta"]["model_used"], "team-fast");
    let names: Vec<&str> = doc["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["properties"]["name"].as_str())
        .collect();
    assert!(names.contains(&"Dana Whitfield"), "{doc:#}");

    let chats = proxy.chats();
    assert!(!chats.is_empty(), "the proxy got no chat request");
    for s in &chats {
        assert_eq!(s.authorization.as_deref(), Some("Bearer sk-litellm-test"));
        assert_eq!(s.body["drop_params"], true, "{:#}", s.body);
        assert_eq!(s.body["model"], "team-fast");
        assert!(s.body.get("usage").is_none(), "OpenRouter usage field sent");
    }
    assert!(chats
        .iter()
        .any(|s| s.body["response_format"]["type"] == "json_schema"));

    // `team-fast` is the proxy's own alias, which no price table knows: the cost comes
    // from the header the proxy sent with every call.
    let cost = doc["meta"]["cost_usd"]
        .as_f64()
        .unwrap_or_else(|| panic!("no cost: {:#}", doc["meta"]));
    let expected = COST_PER_CALL * chats.len() as f64;
    assert!(
        (cost - expected).abs() < 1e-9,
        "cost {cost}, expected {expected}"
    );
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn a_proxy_without_a_master_key_gets_no_authorization_header() {
    let (base, proxy) = start().await;
    let dir = tempfile::tempdir().unwrap();
    let doc = write(dir.path(), "notes.md", TEXT);
    let schema = write(dir.path(), "shop.schema.json", &schema().to_string());
    let config = litellm_config(dir.path(), &format!("{base}/v1/"), "gemini-2.5-flash");

    let out = cli(
        vec!["extract".into(), doc, "--schema".into(), schema],
        &config,
        None,
    )
    .await;
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let chats = proxy.chats();
    assert!(!chats.is_empty());
    assert!(chats.iter().all(|s| s.authorization.is_none()), "{chats:?}");
    // A base_url that already ends in /v1 is not given a second one.
    assert!(proxy
        .paths()
        .iter()
        .all(|p| p.starts_with("/v1/") && !p.starts_with("/v1/v1")));
}

#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn doctor_checks_that_the_proxy_serves_the_configured_alias() {
    let (base, proxy) = start().await;
    let dir = tempfile::tempdir().unwrap();
    let config = dir.path().join("engine.toml");
    std::fs::write(
        &config,
        format!(
            "[[providers]]\nname = \"gateway\"\nkind = \"litellm\"\nbase_url = \"{base}\"\ntext_model = \"team-fast\"\n\n\
             [[providers]]\nname = \"typo\"\nkind = \"litellm\"\nbase_url = \"{base}\"\ntext_model = \"team-fsat\"\n"
        ),
    )
    .unwrap();
    let out = cli(
        vec!["doctor".into(), "--json".into()],
        &config,
        Some("sk-litellm-test"),
    )
    .await;
    let checks: Value = serde_json::from_slice(&out.stdout).unwrap();
    let providers: Vec<&Value> = checks
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| c["name"] == "provider")
        .collect();
    assert_eq!(providers.len(), 2, "{checks:#}");
    assert_eq!(providers[0]["ok"], true, "{:#}", providers[0]);
    assert!(providers[0]["detail"].as_str().unwrap().contains("/v1"));
    assert_eq!(providers[1]["ok"], false);
    let detail = providers[1]["detail"].as_str().unwrap();
    assert!(
        detail.contains("team-fsat") && detail.contains("team-fast"),
        "{detail}"
    );
    assert!(proxy.paths().iter().any(|p| p == "/v1/models"));
}

#[test]
fn a_litellm_entry_defaults_to_the_local_proxy_and_its_key_variable() {
    let entry = ProviderEntry {
        name: "gateway".into(),
        kind: LITELLM.into(),
        text_model: "team-fast".into(),
        ..ProviderEntry::default()
    };
    entry.validate().unwrap();
    assert_eq!(entry.server_url(), DEFAULT_LITELLM_URL);

    let root = ProviderEntry {
        base_url: "https://gw.example.com/litellm/".into(),
        fallback_models: vec!["team-slow".into()],
        ..entry.clone()
    };
    root.validate().unwrap();
    assert_eq!(root.server_url(), "https://gw.example.com/litellm/v1");

    let ollama_only = ProviderEntry {
        num_ctx: Some(8192),
        ..entry
    };
    assert!(ollama_only.validate().is_err());
}
