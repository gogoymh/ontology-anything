//! The evidence verifier swaps like the model, schema, algorithm and output format:
//! `--verifier exact|fuzzy|off|<script>` on the CLI and `verifier` in API options. `exact`
//! (the default) leaves results unchanged; a rejected fact lands in `held` with the
//! verifier's name and reason. Offline, no API key, no network.

use serde_json::Value;
use std::process::Command;

fn extract(extra: &[&str]) -> std::process::Output {
    Command::new(env!("CARGO_BIN_EXE_ontology-anything"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ONTOLOGY_CONFIG")
        .env_remove("ONTOLOGY_DEFAULT_STRATEGY")
        .env_remove("RUST_LOG")
        .args([
            "extract",
            "examples/team.csv",
            "--schema",
            "examples/team.schema.yaml",
            "--offline",
        ])
        .args(extra)
        .output()
        .unwrap()
}

fn json(extra: &[&str]) -> Value {
    let out = extract(extra);
    assert!(
        out.status.success(),
        "{extra:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

/// The result without the run's timing.
fn facts(v: &Value) -> (Value, Value, Value) {
    (
        v["entities"].clone(),
        v["relations"].clone(),
        v.get("held").cloned().unwrap_or(Value::Null),
    )
}

fn accepted_by(v: &Value) -> Vec<String> {
    v["entities"]
        .as_array()
        .unwrap()
        .iter()
        .chain(v["relations"].as_array().unwrap())
        .map(|f| f["lineage"]["accepted_by"].as_str().unwrap().to_string())
        .collect()
}

#[test]
fn exact_is_the_default_and_changes_nothing() {
    let plain = json(&[]);
    let exact = json(&["--verifier", "exact"]);
    assert_eq!(facts(&plain), facts(&exact));
    assert_eq!(plain["meta"]["verifier"], "exact");
}

#[test]
fn fuzzy_and_off_name_themselves_in_every_fact() {
    let fuzzy = json(&["--verifier", "fuzzy"]);
    assert_eq!(fuzzy["meta"]["verifier"], "fuzzy");
    assert!(accepted_by(&fuzzy)
        .iter()
        .all(|a| a == "fuzzy_quote_verifier"));
    let off = json(&["--verifier", "off"]);
    assert_eq!(off["meta"]["verifier"], "off");
    assert!(accepted_by(&off).iter().all(|a| a == "unchecked"));
    let n = |v: &Value| v["entities"].as_array().unwrap().len();
    assert_eq!(
        n(&off),
        n(&json(&[])),
        "nothing is dropped when the check is off"
    );
}

#[test]
fn a_plugin_verifier_rejects_into_held_with_its_reason() {
    let dir = tempfile::tempdir().unwrap();
    let script = dir.path().join("no_alex.py");
    std::fs::write(
        &script,
        r#"import json, os, sys
assert os.environ["OA_VERIFIER_PROTOCOL"] == "1"
req = json.load(sys.stdin)
assert req["source"]["chunks"], "the source text is sent"
out = []
for c in req["claims"]:
    bad = "Alex" in c["name"]
    out.append({"id": c["id"], "accept": not bad, "reason": "Alex is not trusted" if bad else None})
print(json.dumps({"verdicts": out}))
"#,
    )
    .unwrap();
    let v = json(&["--verifier", script.to_str().unwrap()]);
    assert_eq!(v["meta"]["verifier"], "no_alex");
    let names: Vec<&str> = v["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["properties"]["name"].as_str())
        .collect();
    assert!(!names.iter().any(|n| n.contains("Alex")), "{names:?}");
    assert!(accepted_by(&v).iter().all(|a| a == "plugin:no_alex"));
    let held = v["held"].as_array().expect("held facts");
    let alex = held
        .iter()
        .find(|h| h["name"].as_str().unwrap().contains("Alex"))
        .expect("Alex is held");
    assert_eq!(alex["reason"], "evidence_not_found");
    assert_eq!(alex["detail"]["verifier"], "no_alex");
    assert_eq!(alex["detail"]["reason"], "Alex is not trusted");
    // Relations that touch a rejected entity are held too.
    assert!(held
        .iter()
        .any(|h| h["kind"] == "relation" && h["name"].as_str().unwrap().starts_with("Alex")));
}

#[test]
fn an_unknown_verifier_is_refused_by_name() {
    let out = extract(&["--verifier", "strictest"]);
    assert!(!out.status.success());
    let err = String::from_utf8_lossy(&out.stderr);
    assert!(
        err.contains("unknown verifier") && err.contains("fuzzy"),
        "{err}"
    );
}

#[test]
fn api_options_take_a_verifier_and_source_tags() {
    let o = ontology_engine::schema::ExtractionOptions::parse(
        r#"{"verifier": "fuzzy", "source_tags": {"kind": "web", "trust": "low"}}"#,
    )
    .unwrap();
    assert_eq!(o.verifier, "fuzzy");
    assert_eq!(o.source_tags["trust"], "low");
    let y = ontology_engine::schema::ExtractionOptions::parse("verifier: off\n").unwrap();
    assert_eq!(y.verifier, "off");
}

#[test]
fn a_configured_verifier_is_picked_by_name() {
    let dir = tempfile::tempdir().unwrap();
    let cfg = dir.path().join("c.toml");
    let script = std::path::Path::new(env!("CARGO_MANIFEST_DIR"))
        .join("examples/plugins/quote_in_source.py");
    std::fs::write(
        &cfg,
        format!(
            "[[verifiers]]\nname = \"quote_in_source\"\ncommand = [\"python3\", {:?}]\n",
            script.to_str().unwrap()
        ),
    )
    .unwrap();
    let out = Command::new(env!("CARGO_BIN_EXE_ontology-anything"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("RUST_LOG")
        .env("ONTOLOGY_CONFIG", &cfg)
        .args([
            "extract",
            "examples/team.csv",
            "--schema",
            "examples/team.schema.yaml",
            "--offline",
            "--verifier",
            "quote_in_source",
        ])
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    let v: Value = serde_json::from_slice(&out.stdout).unwrap();
    assert_eq!(v["meta"]["verifier"], "quote_in_source");
    assert!(accepted_by(&v)
        .iter()
        .all(|a| a == "plugin:quote_in_source"));
}
