//! `--check-direction`: a schema whose relation ends are swapped leaves evidence in
//! `held` even when the strategy bends each fact to fit the schema. Offline: the strategy
//! is `tests/fixtures/property_graph/held_plugin.py`, which writes a relation in the
//! schema's direction when it is shown and in the document's direction when it is hidden.

use serde_json::Value;
use std::process::Command;

const DIR: &str = "tests/fixtures/property_graph";

fn run(schema: &str, check: bool) -> Value {
    let mut cmd = Command::new(env!("CARGO_BIN_EXE_ontology-anything"));
    cmd.current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ONTOLOGY_CONFIG")
        .env_remove("ONTOLOGY_DEFAULT_STRATEGY")
        .env_remove("RUST_LOG")
        .args(["extract", &format!("{DIR}/held.txt"), "--schema", schema])
        .args([
            "--strategy",
            &format!("{DIR}/held_plugin.py"),
            "-m",
            "strict",
        ]);
    if check {
        cmd.arg("--check-direction");
    }
    let out = cmd.output().unwrap();
    assert!(
        out.status.success(),
        "{}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).unwrap()
}

fn swapped() -> String {
    format!("{DIR}/held.schema.yaml")
}

/// The same schema with `TAKES` written the way the document states it.
fn correct() -> String {
    let raw = std::fs::read_to_string(format!(
        "{}/{DIR}/held.schema.yaml",
        env!("CARGO_MANIFEST_DIR")
    ))
    .unwrap()
    .replace(
        "source: Medication, target: Patient",
        "source: Patient, target: Medication",
    );
    let dir = std::env::temp_dir().join(format!("oa-direction-{}", std::process::id()));
    std::fs::create_dir_all(&dir).unwrap();
    let path = dir.join("correct.schema.yaml");
    std::fs::write(&path, raw).unwrap();
    path.to_string_lossy().into_owned()
}

fn direction_held(v: &Value) -> Vec<&Value> {
    v["held"]
        .as_array()
        .map(|h| {
            h.iter()
                .filter(|h| h["detail"]["check"] == "direction")
                .collect()
        })
        .unwrap_or_default()
}

fn takes(v: &Value) -> Vec<(String, String)> {
    let name = |id: &Value| {
        v["entities"]
            .as_array()
            .unwrap()
            .iter()
            .find(|e| &e["id"] == id)
            .map(|e| e["properties"]["name"].as_str().unwrap().to_string())
            .unwrap()
    };
    v["relations"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["type"] == "TAKES")
        .map(|r| (name(&r["source_id"]), name(&r["target_id"])))
        .collect()
}

#[test]
fn a_swapped_relation_is_held_only_with_the_check() {
    let off = run(&swapped(), false);
    // The bent fact passes the schema and nothing about TAKES is held: the old blind spot.
    assert_eq!(
        takes(&off),
        vec![("ticagrelor".into(), "Elliot Marsh".into())]
    );
    assert!(direction_held(&off).is_empty());
    assert_eq!(off["meta"]["ai_calls"], 1);

    let on = run(&swapped(), true);
    let held = direction_held(&on);
    assert_eq!(held.len(), 1, "{:#?}", on["held"]);
    let h = held[0];
    assert_eq!(h["reason"], "schema_violation");
    assert_eq!(h["type"], "TAKES");
    assert_eq!(h["source_name"], "Elliot Marsh");
    assert_eq!(h["source_type"], "Patient");
    assert_eq!(h["target_name"], "ticagrelor");
    assert_eq!(h["target_type"], "Medication");
    assert_eq!(h["provenance"]["verified"], true);
    assert_eq!(h["detail"]["schema"]["source"], "Medication");
    // The first read's output is kept as it was; only held and the call count grow.
    assert_eq!(on["relations"], off["relations"]);
    assert_eq!(on["entities"], off["entities"]);
    assert_eq!(on["meta"]["ai_calls"], 2);
}

#[test]
fn a_correct_schema_gets_no_direction_holds() {
    let on = run(&correct(), true);
    assert!(direction_held(&on).is_empty(), "{:#?}", on["held"]);
    assert_eq!(
        takes(&on),
        vec![("Elliot Marsh".into(), "ticagrelor".into())]
    );
}
