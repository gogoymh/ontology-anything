//! End-to-end tests of the `ontology-anything` binary. No network, no API key.

use serde_json::Value;
use std::io::Write;
use std::process::{Command, Output, Stdio};

fn bin() -> Command {
    let mut c = Command::new(env!("CARGO_BIN_EXE_ontology-anything"));
    c.current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ONTOLOGY_CONFIG")
        .env_remove("RUST_LOG");
    c
}

fn run(args: &[&str]) -> Output {
    bin().args(args).output().expect("binary runs")
}

fn json(out: &Output) -> Value {
    assert!(out.status.success(), "stderr: {}", String::from_utf8_lossy(&out.stderr));
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

fn name_of<'a>(doc: &'a Value, id: &str) -> &'a str {
    doc["entities"]
        .as_array()
        .unwrap()
        .iter()
        .find(|e| e["id"] == id)
        .and_then(|e| e["properties"]["name"].as_str())
        .unwrap()
}

#[test]
fn help_lists_every_subcommand() {
    let out = run(&["--help"]);
    assert!(out.status.success());
    let help = String::from_utf8_lossy(&out.stdout);
    for cmd in ["extract", "serve", "doctor", "skill"] {
        assert!(help.contains(cmd), "missing {cmd} in help:\n{help}");
    }
}

#[test]
fn offline_extract_parses_a_table_with_zero_model_calls() {
    let doc = json(&run(&[
        "extract",
        "examples/team.csv",
        "--offline",
        "--schema",
        "examples/team.schema.yaml",
        "-m",
        "strict",
    ]));
    assert_eq!(doc["meta"]["ai_calls"], 0);
    assert_eq!(doc["meta"]["provider"], "offline");
    assert_eq!(doc["entities"].as_array().unwrap().len(), 11);

    let rels: Vec<(String, String, String)> = doc["relations"]
        .as_array()
        .unwrap()
        .iter()
        .map(|r| {
            (
                name_of(&doc, r["source_id"].as_str().unwrap()).to_string(),
                r["type"].as_str().unwrap().to_string(),
                name_of(&doc, r["target_id"].as_str().unwrap()).to_string(),
            )
        })
        .collect();
    assert!(rels.contains(&("Alex Chen".into(), "LEADS".into(), "Ontology Engine".into())));
    assert!(rels.contains(&("Hana Kim".into(), "WORKS_AT".into(), "Developer Experience".into())));

    // Every fact points back at the exact cell it came from.
    let text = std::fs::read_to_string("examples/team.csv").unwrap();
    for e in doc["entities"].as_array().unwrap() {
        let p = &e["provenance"][0];
        let (s, t) = (p["char_start"].as_u64().unwrap() as usize, p["char_end"].as_u64().unwrap() as usize);
        let cell: String = text.chars().skip(s).take(t - s).collect();
        assert_eq!(cell, e["properties"]["name"].as_str().unwrap());
    }
}

#[test]
fn reads_stdin_and_writes_other_formats() {
    let mut child = bin()
        .args([
            "extract", "-", "--content-type", "text/csv", "--offline",
            "--schema", "examples/team.schema.yaml", "-f", "auto_ontology_mcp", "--title", "Team",
        ])
        .stdin(Stdio::piped())
        .stdout(Stdio::piped())
        .stderr(Stdio::piped())
        .spawn()
        .unwrap();
    child
        .stdin
        .take()
        .unwrap()
        .write_all(&std::fs::read("examples/team.csv").unwrap())
        .unwrap();
    let doc = json(&child.wait_with_output().unwrap());
    assert_eq!(doc["source"]["title"], "Team");
    assert!(!doc["records"].as_array().unwrap().is_empty());
}

#[test]
fn writes_to_a_file_with_output_flag() {
    let dir = tempfile::tempdir().unwrap();
    let path = dir.path().join("out.json");
    let out = run(&[
        "extract", "examples/team.csv", "--offline", "--schema", "examples/team.schema.yaml",
        "-f", "json_ld", "-o", path.to_str().unwrap(),
    ]);
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stderr));
    assert!(out.stdout.is_empty());
    let doc: Value = serde_json::from_slice(&std::fs::read(&path).unwrap()).unwrap();
    assert!(doc["@graph"].as_array().unwrap().len() >= 11);
}

#[test]
fn offline_prose_fails_with_a_clear_message() {
    let out = run(&["extract", "datasets/sample/files/architecture_meeting.txt", "--offline"]);
    assert!(!out.status.success());
    assert!(out.stdout.is_empty());
    assert!(String::from_utf8_lossy(&out.stderr).contains("offline mode"));
}

#[test]
fn missing_file_and_bad_schema_fail() {
    let out = run(&["extract", "no/such/file.txt"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("cannot read no/such/file.txt"));

    let out = run(&["extract", "examples/team.csv", "--schema", "examples/team.csv"]);
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("invalid schema"));
}

#[test]
fn skill_install_writes_skill_md() {
    let dir = tempfile::tempdir().unwrap();
    let out = run(&["skill", "install", "--dir", dir.path().to_str().unwrap()]);
    assert!(out.status.success());
    let skill = std::fs::read_to_string(dir.path().join("ontology-anything/SKILL.md")).unwrap();
    assert_eq!(skill, std::fs::read_to_string("skills/ontology-anything/SKILL.md").unwrap());
    assert!(skill.contains("name: ontology-anything"));
}

#[test]
fn doctor_reports_checks_as_json() {
    let home = tempfile::tempdir().unwrap();
    let out = bin().args(["doctor", "--json"]).env("HOME", home.path()).output().unwrap();
    // No API key is a warning, not a failure.
    assert!(out.status.success(), "{}", String::from_utf8_lossy(&out.stdout));
    let checks: Value = serde_json::from_slice(&out.stdout).unwrap();
    let names: Vec<&str> = checks.as_array().unwrap().iter().map(|c| c["name"].as_str().unwrap()).collect();
    assert_eq!(names, ["config", "api_key", "ffmpeg", "agent_skill"]);
    assert_eq!(checks[1]["ok"], false);
}

#[test]
fn plugin_manifests_are_valid() {
    for f in [".claude-plugin/plugin.json", ".claude-plugin/marketplace.json"] {
        let v: Value = serde_json::from_slice(&std::fs::read(f).unwrap()).unwrap();
        assert_eq!(v["name"], "ontology-anything", "{f}");
    }
}
