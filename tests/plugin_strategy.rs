//! Bring-your-own-algorithm strategies: an external program runs as the extraction
//! strategy through the JSON stdin/stdout protocol. No network, no API key.

use axum::body::Body;
use axum::http::{Request, StatusCode};
use http_body_util::BodyExt;
use serde_json::{json, Value};
use std::path::{Path, PathBuf};
use std::process::{Command, Output};
use std::sync::Arc;
use tower::ServiceExt;

use ontology_engine::api::http;
use ontology_engine::api::OntologyEngine;
use ontology_engine::config::EngineConfig;
use ontology_engine::pipeline::plugin::PluginStrategyConfig;
use ontology_engine::schema::{ExtractionOptions, OntologySchema, SchemaMode};

const TEXT: &str =
    "Alex Chen designs the Ontology Engine. The Core Platform Team owns the Ontology Engine.";

fn py() -> &'static str {
    if cfg!(windows) {
        "python"
    } else {
        "python3"
    }
}

fn example() -> PathBuf {
    Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/plugins/cooccurrence.py")
}

fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ontology-anything"));
    c.current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ONTOLOGY_CONFIG")
        .env_remove("ONTOLOGY_DEFAULT_STRATEGY")
        .env_remove("RUST_LOG");
    c
}

fn json_out(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "stderr: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

fn names(doc: &Value) -> Vec<String> {
    doc["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| e["properties"]["name"].as_str().unwrap().to_string())
        .collect()
}

/// A temp folder holding `notes.txt`, a copy of the example plugin under `plugins/`,
/// and a config that registers it twice (absolute and relative path) as the default.
fn workspace() -> tempfile::TempDir {
    let dir = tempfile::tempdir().unwrap();
    std::fs::write(dir.path().join("notes.txt"), TEXT).unwrap();
    std::fs::create_dir(dir.path().join("plugins")).unwrap();
    std::fs::copy(example(), dir.path().join("plugins/mine.py")).unwrap();
    let abs = example().to_string_lossy().replace('\\', "/");
    std::fs::write(
        dir.path().join("config.toml"),
        format!(
            r#"
[pipeline]
default_strategy = "cooc"

[[strategies]]
name = "cooc"
command = ["{py}", "{abs}"]
description = "example co-occurrence"

[[strategies]]
name = "mine"
command = ["{py}", "plugins/mine.py"]
"#,
            py = py()
        ),
    )
    .unwrap();
    dir
}

#[test]
fn cli_runs_a_user_script_as_the_strategy() {
    let dir = tempfile::tempdir().unwrap();
    let file = dir.path().join("notes.txt");
    std::fs::write(&file, TEXT).unwrap();
    let out = bin()
        .args(["extract", file.to_str().unwrap(), "--strategy"])
        .arg("examples/plugins/cooccurrence.py")
        .output()
        .unwrap();
    let doc = json_out(&out);
    assert_eq!(doc["meta"]["extraction_strategy"], "cooccurrence");
    assert_eq!(doc["meta"]["provider"], "plugin");
    let n = names(&doc);
    for want in ["Alex Chen", "Ontology Engine", "Core Platform Team"] {
        assert!(n.iter().any(|x| x == want), "missing {want} in {n:?}");
    }
    let rels = doc["relations"].as_array().unwrap();
    assert!(rels.iter().any(|r| r["type"] == "MENTIONED_WITH"));
    // The engine checked every quote against the source.
    assert_eq!(doc["entities"][0]["provenance"][0]["verified"], true);
    assert!(doc.get("held").is_none(), "nothing held: {doc}");

    // Other output formats work on plugin results too.
    let out = bin()
        .args([
            "extract",
            file.to_str().unwrap(),
            "-f",
            "json_ld",
            "--strategy",
        ])
        .arg(example())
        .output()
        .unwrap();
    let doc = json_out(&out);
    assert!(
        doc.get("@context").is_some() || doc.get("@graph").is_some(),
        "{doc}"
    );

    // A missing script is a clear error, not "unknown strategy".
    let out = bin()
        .args([
            "extract",
            file.to_str().unwrap(),
            "--strategy",
            "./nope/algo.py",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("strategy script not found"));
}

#[tokio::test]
async fn config_registers_named_plugin_and_swaps_the_default() {
    let ws = workspace();
    let config = ws.path().join("config.toml");

    // CLI from another folder: no --strategy means the configured default.
    let other = tempfile::tempdir().unwrap();
    let out = bin()
        .current_dir(other.path())
        .env("ONTOLOGY_CONFIG", &config)
        .args(["extract", ws.path().join("notes.txt").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(json_out(&out)["meta"]["extraction_strategy"], "cooc");

    // By name, with a command path relative to the config file.
    let out = bin()
        .current_dir(other.path())
        .env("ONTOLOGY_CONFIG", &config)
        .args(["extract", ws.path().join("notes.txt").to_str().unwrap()])
        .args(["--strategy", "mine"])
        .output()
        .unwrap();
    let doc = json_out(&out);
    assert_eq!(doc["meta"]["extraction_strategy"], "mine");
    assert!(names(&doc).contains(&"Alex Chen".to_string()));

    // The environment overrides the config default.
    let out = bin()
        .current_dir(other.path())
        .env("ONTOLOGY_CONFIG", &config)
        .env("ONTOLOGY_DEFAULT_STRATEGY", "mine")
        .args(["extract", ws.path().join("notes.txt").to_str().unwrap()])
        .output()
        .unwrap();
    assert_eq!(json_out(&out)["meta"]["extraction_strategy"], "mine");

    // HTTP: the default, a name, and never a path.
    let engine = Arc::new(OntologyEngine::new(EngineConfig::from_file(&config).unwrap()).unwrap());
    let app = http::router(engine);
    let post = |opts: Option<&str>| {
        let boundary = "XPLUGINX";
        let mut body = format!(
            "--{boundary}\r\nContent-Disposition: form-data; name=\"file\"; filename=\"notes.txt\"\r\nContent-Type: text/plain\r\n\r\n{TEXT}\r\n"
        );
        if let Some(o) = opts {
            body.push_str(&format!(
                "--{boundary}\r\nContent-Disposition: form-data; name=\"options\"\r\nContent-Type: application/json\r\n\r\n{o}\r\n"
            ));
        }
        body.push_str(&format!("--{boundary}--\r\n"));
        Request::builder()
            .method("POST")
            .uri("/v1/ontology/extract")
            .header(
                "content-type",
                format!("multipart/form-data; boundary={boundary}"),
            )
            .body(Body::from(body))
            .unwrap()
    };
    async fn send(app: &axum::Router, req: Request<Body>) -> (StatusCode, Value) {
        let resp = app.clone().oneshot(req).await.unwrap();
        let status = resp.status();
        let bytes = resp.into_body().collect().await.unwrap().to_bytes();
        (
            status,
            serde_json::from_slice(&bytes).unwrap_or(Value::Null),
        )
    }

    let (status, doc) = send(&app, post(None)).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc["meta"]["extraction_strategy"], "cooc");

    let (status, doc) = send(&app, post(Some(r#"{"schema_mode":"auto"}"#))).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc["meta"]["extraction_strategy"], "cooc");

    let (status, doc) = send(&app, post(Some(r#"{"extraction_strategy":"mine"}"#))).await;
    assert_eq!(status, StatusCode::OK, "{doc}");
    assert_eq!(doc["meta"]["extraction_strategy"], "mine");

    let path = example().to_string_lossy().replace('\\', "/");
    let (status, _) = send(
        &app,
        post(Some(&json!({ "extraction_strategy": path }).to_string())),
    )
    .await;
    assert_eq!(
        status,
        StatusCode::BAD_REQUEST,
        "a request must not run a path"
    );

    let resp = app
        .clone()
        .oneshot(
            Request::builder()
                .uri("/v1/strategies")
                .body(Body::empty())
                .unwrap(),
        )
        .await
        .unwrap();
    assert_eq!(resp.status(), StatusCode::OK);
    let list: Value =
        serde_json::from_slice(&resp.into_body().collect().await.unwrap().to_bytes()).unwrap();
    assert_eq!(list["default"], "cooc");
    assert_eq!(list["strategies"][0]["kind"], "custom");

    // An unknown default is a config error at startup.
    let mut bad = EngineConfig::from_file(&config).unwrap();
    bad.pipeline.default_strategy = Some("missing".into());
    let err = OntologyEngine::new(bad)
        .err()
        .expect("unknown default rejected");
    assert!(err.to_string().contains("missing"));
}

/// Registers `body` (Python) as strategy `name` on a fresh engine.
fn engine_with(
    name: &str,
    body: &str,
    timeout_secs: u64,
) -> (Arc<OntologyEngine>, tempfile::TempDir) {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join(format!("{name}.py"));
    std::fs::write(&script, body).unwrap();
    let engine = Arc::new(OntologyEngine::new(EngineConfig::default()).unwrap());
    let mut cfg = PluginStrategyConfig::from_path(&script).unwrap();
    cfg.timeout_secs = timeout_secs;
    engine.register_plugin(cfg).unwrap();
    (engine, dir)
}

fn options(name: &str) -> ExtractionOptions {
    ExtractionOptions {
        extraction_strategy: name.to_string(),
        ..ExtractionOptions::default()
    }
}

#[tokio::test]
async fn engine_checks_plugin_output_against_source_and_schema() {
    let body = r#"
import json, sys
req = json.load(sys.stdin)
assert req["protocol"] == 1 and req["chunks"][0]["text"]
json.dump({
  "entities": [
    {"id": "a", "type": "Person", "properties": {"name": "Alex Chen"}, "evidence": "Alex Chen", "chunk_id": 0},
    {"id": "o", "type": "Project", "properties": {"name": "Ontology Engine"}, "evidence": "Ontology Engine"},
    {"id": "g", "type": "Person", "properties": {"name": "Ghost"}, "evidence": "a ghost wrote this"},
    {"id": "x", "type": "Planet", "properties": {"name": "Mars"}}
  ],
  "relations": [
    {"type": "DESIGNS", "source_id": "a", "target_id": "o", "evidence": "Alex Chen designs the Ontology Engine."},
    {"type": "DESIGNS", "source_id": "a", "target_id": "missing"}
  ]
}, sys.stdout)
"#;
    let (engine, _dir) = engine_with("checked", body, 30);
    let schema: OntologySchema = serde_json::from_value(json!({
        "entity_types": [
            {"name": "Person", "properties": {"name": {"type": "string"}}},
            {"name": "Project", "properties": {"name": {"type": "string"}}}
        ],
        "relation_types": [{"name": "DESIGNS", "source": "Person", "target": "Project"}]
    }))
    .unwrap();
    let opts = ExtractionOptions {
        schema_mode: SchemaMode::Strict,
        ontology_schema: Some(schema),
        ..options("checked")
    };
    let doc = engine
        .extract_sync(
            TEXT.as_bytes(),
            "notes.txt".into(),
            Some("text/plain".into()),
            opts,
        )
        .await
        .unwrap();
    assert_eq!(names(&doc), vec!["Alex Chen", "Ontology Engine"]);
    assert_eq!(doc["relations"].as_array().unwrap().len(), 1);
    assert_eq!(doc["relations"][0]["provenance"][0]["verified"], true);
    let held: Vec<(String, String)> = doc["held"]
        .as_array()
        .unwrap()
        .iter()
        .map(|h| {
            (
                h["name"].as_str().unwrap().into(),
                h["reason"].as_str().unwrap().into(),
            )
        })
        .collect();
    assert!(
        held.contains(&("Ghost".into(), "evidence_not_found".into())),
        "{held:?}"
    );
    assert!(
        held.contains(&("Mars".into(), "schema_violation".into())),
        "{held:?}"
    );
    assert!(
        held.iter()
            .any(|(n, r)| n.starts_with("Alex Chen ->") && r == "schema_violation"),
        "dangling edge held: {held:?}"
    );
}

#[tokio::test]
async fn engine_checks_plugin_output_errors_name_the_cause() {
    let cases = [
        ("garbage", "print('not json')", 30, "invalid JSON"),
        (
            "crash",
            "import sys\nsys.stderr.write('boom: bad input\\n')\nsys.exit(3)",
            30,
            "boom: bad input",
        ),
        (
            "slow",
            "import time\ntime.sleep(30)",
            1,
            "timed out after 1s",
        ),
        (
            "malformed",
            "print('{\"entities\": [{\"id\": \"a\"}]}')",
            30,
            "entity #0 is invalid",
        ),
    ];
    for (name, body, timeout, want) in cases {
        let (engine, _dir) = engine_with(name, body, timeout);
        let started = std::time::Instant::now();
        let err = engine
            .extract_sync(
                format!("{TEXT} {name}").as_bytes(),
                "notes.txt".into(),
                Some("text/plain".into()),
                options(name),
            )
            .await
            .expect_err(name)
            .to_string();
        assert!(err.contains(want), "{name}: {err}");
        assert!(
            err.contains(name),
            "{name}: error names the strategy: {err}"
        );
        assert!(started.elapsed().as_secs() < 10, "{name} took too long");
    }
}

#[test]
fn strategies_command_lists_builtin_and_plugins() {
    let ws = workspace();
    let out = bin()
        .env("ONTOLOGY_CONFIG", ws.path().join("config.toml"))
        .args(["strategies", "--json"])
        .output()
        .unwrap();
    let rows = json_out(&out);
    let rows = rows.as_array().unwrap();
    let row = |n: &str| rows.iter().find(|r| r["name"] == n).cloned().unwrap();
    assert_eq!(row("cooc")["kind"], "custom");
    assert_eq!(row("cooc")["default"], true);
    assert_eq!(row("cooc")["description"], "example co-occurrence");
    assert_eq!(row("mine")["kind"], "custom");
    assert_eq!(row("grounded_v17")["kind"], "builtin");
    assert_eq!(row("grounded_v17")["default"], false);
    assert!(rows.len() >= 19);

    let out = bin().args(["strategies"]).output().unwrap();
    assert!(out.status.success());
    let text = String::from_utf8_lossy(&out.stdout);
    let v17 = text
        .lines()
        .find(|l| l.starts_with("grounded_v17"))
        .unwrap();
    assert!(
        v17.contains("built-in") && v17.contains("(default)"),
        "{text}"
    );
    assert!(text.contains("--strategy ./my_algo.py"), "{text}");
    // grounded_v9 sorts before grounded_v10.
    assert!(text.find("grounded_v9 ").unwrap() < text.find("grounded_v10").unwrap());
}
