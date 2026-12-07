//! Regression tests for counterexamples found after OA-25: YAML inputs and schemas
//! must work regardless of frontmatter or extension case. No network, no API key.

use serde_json::Value;
use std::process::{Command, Output};

fn run(args: &[&str]) -> Output {
    Command::new(env!("CARGO_BIN_EXE_ontology-anything"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ONTOLOGY_CONFIG")
        .env_remove("RUST_LOG")
        .args(args)
        .output()
        .expect("binary runs")
}

fn json(out: &Output) -> Value {
    assert!(
        out.status.success(),
        "command failed (code {:?})\nstdout: {}\nstderr: {}",
        out.status.code(),
        String::from_utf8_lossy(&out.stdout),
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

fn names(doc: &Value) -> Vec<String> {
    doc["entities"]
        .as_array()
        .unwrap()
        .iter()
        .filter_map(|e| e["properties"]["name"].as_str().map(str::to_string))
        .collect()
}

const TEAM_YAML: &str = "\
- person: Alex Chen
  role: CTO
  project: Ontology Engine
  language: Rust
  organization: Core Platform Team
- person: Hana Kim
  role: Product Designer
  project: Review Console
  language: TypeScript
  organization: Developer Experience
";

#[test]
fn uppercase_yaml_schema_extension_loads() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["TEAM.YAML", "Team.Yml"] {
        let schema = dir.path().join(name);
        std::fs::copy("examples/team.schema.yaml", &schema).unwrap();
        let doc = json(&run(&[
            "extract", "examples/team.csv", "--offline", "--schema", schema.to_str().unwrap(), "-m", "strict",
        ]));
        assert_eq!(doc["entities"].as_array().unwrap().len(), 11, "{name}");
    }
}

#[test]
fn offline_yaml_file_extracts_without_frontmatter() {
    let dir = tempfile::tempdir().unwrap();
    for name in ["team.yaml", "TEAM.YML"] {
        let file = dir.path().join(name);
        std::fs::write(&file, TEAM_YAML).unwrap();
        assert!(!TEAM_YAML.starts_with("---"));
        for mode in [None, Some("strict")] {
            let mut args = vec!["extract", file.to_str().unwrap(), "--offline", "--schema", "examples/team.schema.yaml"];
            if let Some(m) = mode {
                args.extend(["-m", m]);
            }
            let doc = json(&run(&args));
            assert_eq!(doc["meta"]["ai_calls"], 0);
            let got = names(&doc);
            for want in ["Alex Chen", "Hana Kim", "Ontology Engine", "Developer Experience"] {
                assert!(got.iter().any(|n| n == want), "{name} {mode:?}: missing {want} in {got:?}");
            }
        }
    }
}
