//! `kind = "trustedrouter"`, offline: every test talks to a stand-in server on 127.0.0.1,
//! so no network and no real key are needed.

use axum::extract::Request;
use axum::http::{header, HeaderMap, StatusCode};
use axum::response::{IntoResponse, Response};
use axum::{Json, Router};
use serde_json::{json, Value};
use std::collections::BTreeSet;
use std::sync::{Arc, Mutex, OnceLock};

use ontology_engine::api::OntologyEngine;
use ontology_engine::config::{EngineConfig, OpenRouterConfig, ProviderEntry};
use ontology_engine::ir::Modality;
use ontology_engine::provider::openai_compatible::OpenAICompatibleProvider;
use ontology_engine::provider::{CompletionRequest, ModelProvider};
use ontology_engine::schema::{ExtractionOptions, ProviderOptions};

const MODEL: &str = "google/gemini-3-flash-preview";
const KEY_ENV: &str = "ONTOLOGY_TEST_TRUSTEDROUTER_KEY";
const NOTE: &str = "Ada Lovelace worked for the Analytical Society in London.";
/// What a gateway might quote back from the document. No digits: the log holds ports.
const SECRET: &str = "CONFIDENTIAL: Ada's salary is forty-two hundred";

/// One request the stand-in server got.
#[derive(Clone)]
struct Seen {
    path: String,
    headers: HeaderMap,
    body: Value,
}

impl Seen {
    fn header(&self, name: &str) -> Option<&str> {
        self.headers.get(name).and_then(|v| v.to_str().ok())
    }
}

type Log = Arc<Mutex<Vec<Seen>>>;

/// Starts a server that records every request and answers it with `reply`.
async fn serve(reply: impl Fn(&Seen) -> Response + Send + Sync + 'static) -> (String, Log) {
    let log = Log::default();
    let (seen, reply) = (log.clone(), Arc::new(reply));
    let app = Router::new().fallback(move |request: Request| {
        let (seen, reply) = (seen.clone(), reply.clone());
        async move {
            let (parts, body) = request.into_parts();
            let bytes = axum::body::to_bytes(body, usize::MAX).await.unwrap();
            let one = Seen {
                path: parts.uri.to_string(),
                headers: parts.headers,
                body: serde_json::from_slice(&bytes).unwrap_or(Value::Null),
            };
            seen.lock().unwrap().push(one.clone());
            reply(&one)
        }
    });
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let base = format!("http://{}/v1", listener.local_addr().unwrap());
    tokio::spawn(async move { axum::serve(listener, app).await.unwrap() });
    (base, log)
}

fn chat_reply(content: &str) -> Response {
    Json(json!({
        "model": MODEL,
        "choices": [{ "message": { "content": content }, "finish_reason": "stop" }],
        "usage": { "prompt_tokens": 42, "completion_tokens": 7 }
    }))
    .into_response()
}

fn entry(base: &str) -> ProviderEntry {
    static KEY: OnceLock<()> = OnceLock::new();
    KEY.get_or_init(|| std::env::set_var(KEY_ENV, "tr-key"));
    ProviderEntry {
        base_url: base.to_string(),
        api_key_env: Some(KEY_ENV.to_string()),
        timeout_secs: 5,
        max_retries: 2,
        base_backoff_ms: 10,
        ..ProviderEntry::trustedrouter("trustedrouter", MODEL)
    }
}

fn request(json_schema: Option<Value>) -> CompletionRequest {
    CompletionRequest {
        modality: Modality::Text,
        system_prompt: "SYSTEM PROMPT".to_string(),
        user_prompt: "USER PROMPT".to_string(),
        images: vec![],
        audio: None,
        json_schema,
        model_override: None,
        temperature: Some(0.0),
        max_tokens: None,
    }
}

#[test]
fn entry_needs_only_a_name_a_kind_and_a_model() {
    let cfg: EngineConfig = toml::from_str(
        "[[providers]]\nname = \"tr\"\nkind = \"trustedrouter\"\ntext_model = \"openai/gpt-4o-mini\"\n",
    )
    .unwrap();
    let e = &cfg.providers[0];
    e.validate().unwrap();
    assert_eq!(e.server_url(), "https://api.trustedrouter.com/v1");
    assert_eq!(e.key_env(), Some("TRUSTEDROUTER_API_KEY"));
    assert_eq!(cfg.provider.default_provider, "openrouter");

    let own_env = ProviderEntry {
        api_key_env: Some("MY_KEY".into()),
        ..e.clone()
    };
    assert_eq!(own_env.key_env(), Some("MY_KEY"));

    // Other kinds get neither default.
    let other = ProviderEntry::openai_compatible("x", "", "m");
    assert_eq!(other.key_env(), None);
    assert!(other.validate().is_err());

    let err = ProviderEntry {
        decision_model: Some("d3".into()),
        ..e.clone()
    }
    .validate()
    .unwrap_err()
    .to_string();
    assert!(err.contains("only applies to kind"), "{err}");
}

#[tokio::test]
async fn sends_the_key_and_title_and_nothing_openrouter_specific() {
    let (base, log) = serve(|_| chat_reply("ok")).await;
    let provider = OpenAICompatibleProvider::new(entry(&format!(" {base}/ "))).unwrap();
    assert_eq!(provider.endpoint().as_deref(), Some(base.as_str()));
    let resp = provider.complete(request(None)).await.unwrap();
    assert_eq!((resp.content.as_str(), resp.prompt_tokens), ("ok", 42));

    let log = log.lock().unwrap();
    assert_eq!(log.len(), 1);
    assert_eq!(log[0].path, "/v1/chat/completions");
    assert_eq!(log[0].header("authorization"), Some("Bearer tr-key"));
    assert_eq!(log[0].header("x-title"), Some("ontology-anything"));
    assert_eq!(log[0].header("referer"), None);
    assert_eq!(log[0].header("http-referer"), None);
    assert_eq!(log[0].body["model"], MODEL);
    assert_eq!(log[0].body.get("usage"), None);
}

#[tokio::test]
async fn an_openai_compatible_server_gets_no_title() {
    let (base, log) = serve(|_| chat_reply("ok")).await;
    let local = ProviderEntry::openai_compatible("local", &base, "llama3.1");
    let provider = OpenAICompatibleProvider::new(local).unwrap();
    provider.complete(request(None)).await.unwrap();
    assert_eq!(log.lock().unwrap()[0].header("x-title"), None);
}

#[tokio::test]
async fn without_a_key_the_document_is_not_sent() {
    let (base, log) = serve(|_| chat_reply("ok")).await;
    let provider = OpenAICompatibleProvider::new(ProviderEntry {
        api_key_env: Some("ONTOLOGY_TEST_TRUSTEDROUTER_UNSET".into()),
        ..entry(&base)
    })
    .unwrap();
    let err = provider
        .complete(request(None))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("ONTOLOGY_TEST_TRUSTEDROUTER_UNSET"), "{err}");
    assert!(log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn a_rejected_response_format_steps_down_and_is_remembered() {
    let (base, log) = serve(|seen| match seen.body["response_format"]["type"].as_str() {
        Some("json_schema") => {
            (StatusCode::BAD_REQUEST, Json(json!({ "error": "no" }))).into_response()
        }
        _ => chat_reply("{}"),
    })
    .await;
    let provider = OpenAICompatibleProvider::new(entry(&base)).unwrap();
    for _ in 0..2 {
        provider
            .complete(request(Some(json!({ "type": "object" }))))
            .await
            .unwrap();
    }
    let formats: Vec<String> = log
        .lock()
        .unwrap()
        .iter()
        .map(|s| s.body["response_format"]["type"].as_str().unwrap().into())
        .collect();
    assert_eq!(formats, ["json_schema", "json_object", "json_object"]);
}

/// Every log line of this test binary.
#[derive(Clone, Default)]
struct Logs(Arc<Mutex<Vec<u8>>>);

impl std::io::Write for Logs {
    fn write(&mut self, buf: &[u8]) -> std::io::Result<usize> {
        self.0.lock().unwrap().extend_from_slice(buf);
        Ok(buf.len())
    }
    fn flush(&mut self) -> std::io::Result<()> {
        Ok(())
    }
}

#[tokio::test]
async fn upstream_error_text_reaches_neither_the_caller_nor_the_log() {
    let logs = Logs::default();
    let sink = logs.clone();
    let subscriber = tracing_subscriber::fmt()
        .with_max_level(tracing::Level::DEBUG)
        .with_ansi(false)
        .with_writer(move || sink.clone())
        .finish();
    tracing::subscriber::set_global_default(subscriber).expect("the only global subscriber");

    for (status, schema, expected) in [
        (400, None, "HTTP 400"),
        (400, Some(json!({ "type": "object" })), "HTTP 400"),
        (401, None, "check ONTOLOGY_TEST_TRUSTEDROUTER_KEY"),
        (402, None, "out of credits"),
        (404, None, "HTTP 404"),
        (429, None, "HTTP 429"),
        (500, None, "HTTP 500"),
        (200, None, "missing choices[0].message"),
    ] {
        let status = StatusCode::from_u16(status).unwrap();
        let (base, _) =
            serve(move |_| (status, Json(json!({ "error": SECRET }))).into_response()).await;
        let provider = OpenAICompatibleProvider::new(entry(&base)).unwrap();
        let err = provider
            .complete(request(schema))
            .await
            .unwrap_err()
            .to_string();
        assert!(err.contains(expected), "{status}: {err}");
        assert!(!err.contains("CONFIDENTIAL"), "{status}: {err}");
    }
    let log = String::from_utf8_lossy(&logs.0.lock().unwrap()).into_owned();
    assert!(log.contains("model failed"), "nothing was logged: {log}");
    assert!(log.contains("server rejected response_format"), "{log}");
    assert!(!log.contains("CONFIDENTIAL"), "{log}");
}

#[tokio::test]
async fn redirects_are_not_followed() {
    let (elsewhere, elsewhere_log) = serve(|_| chat_reply("ok")).await;
    let target = format!("{elsewhere}/chat/completions");
    let (base, _) = serve(move |_| {
        (
            StatusCode::TEMPORARY_REDIRECT,
            [(header::LOCATION, target.clone())],
        )
            .into_response()
    })
    .await;
    let provider = OpenAICompatibleProvider::new(entry(&base)).unwrap();
    let err = provider
        .complete(request(None))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("redirects are not followed"), "{err}");
    let err = ontology_engine::provider::openai_compatible::list_trustedrouter_models(
        &base,
        std::time::Duration::from_secs(5),
    )
    .await
    .unwrap_err()
    .to_string();
    assert!(err.contains("HTTP 307"), "{err}");
    assert!(elsewhere_log.lock().unwrap().is_empty());
}

/// An engine with TrustedRouter at `base` and OpenRouter at `cloud`.
fn engine(base: &str, cloud: &str, model: &str) -> Arc<OntologyEngine> {
    let mut cfg = EngineConfig::default();
    cfg.provider.openrouter = OpenRouterConfig {
        base_url: cloud.to_string(),
        api_key: Some("sk-or-test".to_string()),
        max_retries: 1,
        base_backoff_ms: 10,
        ..OpenRouterConfig::default()
    };
    cfg.providers = vec![ProviderEntry {
        text_model: model.to_string(),
        ..entry(base)
    }];
    Arc::new(OntologyEngine::new(cfg).unwrap())
}

fn pick(pin_models: bool, strategy: Option<String>) -> ExtractionOptions {
    let defaults = ExtractionOptions::default();
    ExtractionOptions {
        extraction_strategy: strategy.unwrap_or(defaults.extraction_strategy.clone()),
        pin_models,
        provider: Some(ProviderOptions {
            name: Some("trustedrouter".to_string()),
            model: None,
        }),
        ..defaults
    }
}

async fn extract(
    engine: &Arc<OntologyEngine>,
    options: ExtractionOptions,
) -> ontology_engine::error::Result<()> {
    let text = Some("text/plain".to_string());
    engine
        .extract_sync(NOTE.as_bytes(), "note.txt".to_string(), text, options)
        .await
        .map(|_| ())
}

#[tokio::test]
async fn every_strategy_asks_only_for_the_configured_model() {
    let (cloud, cloud_log) = serve(|_| chat_reply("{}")).await;
    let (base, log) = serve(|_| chat_reply(r#"{"entities":[],"relations":[]}"#)).await;
    let engine = engine(&base, &cloud, "anthropic/claude-sonnet-5.5");
    let strategies = engine.strategies.read().unwrap().names();
    assert!(strategies.len() >= 10, "{strategies:?}");
    for strategy in strategies {
        // Empty replies may make a strategy fail; what is checked is the models it asks for.
        let _ = extract(&engine, pick(false, Some(strategy))).await;
    }
    let log = log.lock().unwrap();
    assert!(log.iter().all(|s| s.path == "/v1/chat/completions"));
    let models: BTreeSet<&str> = log
        .iter()
        .filter_map(|s| s.body["model"].as_str())
        .collect();
    assert_eq!(models, BTreeSet::from(["anthropic/claude-sonnet-5.5"]));
    assert!(cloud_log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn pin_models_is_rejected() {
    let (cloud, cloud_log) = serve(|_| chat_reply("{}")).await;
    let (base, log) = serve(|_| chat_reply("{}")).await;
    let err = extract(&engine(&base, &cloud, MODEL), pick(true, None))
        .await
        .unwrap_err()
        .to_string();
    assert!(err.contains("pin_models"), "{err}");
    assert!(log.lock().unwrap().is_empty());
    assert!(cloud_log.lock().unwrap().is_empty());
}

#[tokio::test]
async fn doctor_reads_the_list_without_the_key_and_checks_the_key() {
    let (base, log) = serve(|seen| match seen.path.split('?').next() {
        // Entries of an unknown shape are skipped.
        Some("/v1/models") => {
            Json(json!({ "data": [7, { "id": null }, { "id": MODEL }] })).into_response()
        }
        Some("/v1/key") if seen.header("authorization") == Some("Bearer tr-key") => {
            Json(json!({ "data": {} })).into_response()
        }
        _ => StatusCode::UNAUTHORIZED.into_response(),
    })
    .await;
    let bad_env = "ONTOLOGY_TEST_TRUSTEDROUTER_BAD_KEY";
    std::env::set_var(bad_env, "wrong");
    for (env, model, ok, detail) in [
        (KEY_ENV, MODEL, true, "reachable, serves"),
        (KEY_ENV, "no/such-model", false, "is not among its 1 model"),
        (bad_env, MODEL, false, "HTTP 401"),
        (
            "ONTOLOGY_TEST_TRUSTEDROUTER_UNSET",
            MODEL,
            false,
            "is not set",
        ),
    ] {
        let cfg = EngineConfig {
            providers: vec![ProviderEntry {
                api_key_env: Some(env.to_string()),
                text_model: model.to_string(),
                ..entry(&base)
            }],
            ..EngineConfig::default()
        };
        let checks = ontology_engine::cli::provider_checks(&cfg).await;
        assert_eq!(checks[0].ok, ok, "{}", checks[0].detail);
        assert!(checks[0].detail.contains(detail), "{}", checks[0].detail);
        assert!(!checks[0].detail.contains("wrong"), "{}", checks[0].detail);
    }
    for seen in log.lock().unwrap().iter() {
        if seen.path.starts_with("/v1/models") {
            assert_eq!(seen.header("authorization"), None);
        }
    }
}
