//! The algorithm and the output format swap independently: every strategy, built-in or
//! bring-your-own, runs into every output format from the same CLI call with one flag
//! changed. Offline, no API key.

use serde_json::Value;
use std::process::Command;

const TEXT: &str =
    "Alex Chen designs the Ontology Engine. The Core Platform Team owns the Ontology Engine.";

/// (format flag, top-level keys the format must have)
const FORMATS: [(&str, &[&str]); 3] = [
    ("property_graph", &["meta", "entities", "relations"]),
    ("json_ld", &["@context", "meta", "@graph"]),
    (
        "auto_ontology_mcp",
        &["meta", "source", "entities", "records", "concepts"],
    ),
];

fn extract(args: &[&str]) -> Value {
    let out = Command::new(env!("CARGO_BIN_EXE_ontology-anything"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("OPENROUTER_API_KEY")
        .env_remove("ONTOLOGY_CONFIG")
        .env_remove("ONTOLOGY_DEFAULT_STRATEGY")
        .env_remove("RUST_LOG")
        .arg("extract")
        .args(args)
        .output()
        .unwrap();
    assert!(
        out.status.success(),
        "{args:?}: {}",
        String::from_utf8_lossy(&out.stderr)
    );
    serde_json::from_slice(&out.stdout).expect("stdout is JSON")
}

fn has_facts(format: &str, doc: &Value) -> bool {
    let key = match format {
        "json_ld" => "@graph",
        "auto_ontology_mcp" => "records",
        _ => "entities",
    };
    doc[key].as_array().is_some_and(|a| !a.is_empty())
}

#[test]
fn every_strategy_runs_into_every_output_format() {
    let dir = tempfile::tempdir().unwrap();
    let notes = dir.path().join("notes.txt");
    std::fs::write(&notes, TEXT).unwrap();
    let notes = notes.to_str().unwrap();

    // (strategy flag, input args, name the run reports)
    let builtin = [
        "examples/team.csv",
        "--schema",
        "examples/team.schema.yaml",
        "--offline",
    ];
    let runs: [(&str, &[&str], &str); 3] = [
        ("grounded_v17", &builtin, "grounded_v17"),
        ("grounded_v3", &builtin, "grounded_v3"),
        ("examples/plugins/cooccurrence.py", &[notes], "cooccurrence"),
    ];

    for (strategy, input, reported) in runs {
        for (format, keys) in FORMATS {
            let mut args = input.to_vec();
            args.extend(["--strategy", strategy, "-f", format]);
            let doc = extract(&args);
            for key in keys {
                assert!(
                    doc.get(key).is_some(),
                    "{strategy} → {format}: no `{key}` in {doc}"
                );
            }
            assert_eq!(
                doc["meta"]["extraction_strategy"], reported,
                "{strategy} → {format}"
            );
            assert!(
                has_facts(format, &doc),
                "{strategy} → {format}: empty {doc}"
            );
        }
    }
}
