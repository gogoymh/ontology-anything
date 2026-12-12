//! Every output format carries each fact's lineage (source BLAKE3, strategy, models, the
//! check that accepted it) and the caller's `--source-tag`s unchanged, and common types
//! get schema.org IRIs without overriding one the user gave. Offline, no API key.

use serde_json::Value;
use std::path::Path;
use std::process::Command;

const TAGS: [&str; 4] = ["--source-tag", "kind=report", "--source-tag", "trust=high"];

fn run(args: &[&str]) -> Vec<u8> {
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
    out.stdout
}

fn team(format: &str, schema: &str) -> Vec<u8> {
    let mut args = vec![
        "examples/team.csv",
        "--schema",
        schema,
        "--offline",
        "-f",
        format,
    ];
    args.extend(TAGS);
    run(&args)
}

fn hash() -> String {
    let bytes =
        std::fs::read(Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/team.csv")).unwrap();
    blake3::hash(&bytes).to_hex().to_string()
}

fn check_lineage(l: &Value, ctx: &str) {
    assert_eq!(l["source_blake3"], hash(), "{ctx}: {l}");
    assert_eq!(l["strategy"], "grounded_v17", "{ctx}: {l}");
    assert_eq!(l["models"][0], "deterministic", "{ctx}: {l}");
    assert_eq!(l["accepted_by"], "symbolic_parser", "{ctx}: {l}");
}

fn check_tags(tags: &Value, ctx: &str) {
    assert_eq!(tags["kind"], "report", "{ctx}: {tags}");
    assert_eq!(tags["trust"], "high", "{ctx}: {tags}");
}

#[test]
fn property_graph_traces_every_fact_and_keeps_the_tags() {
    let doc: Value =
        serde_json::from_slice(&team("property_graph", "examples/team.schema.yaml")).unwrap();
    let ents = doc["entities"].as_array().unwrap();
    let rels = doc["relations"].as_array().unwrap();
    assert!(!ents.is_empty() && !rels.is_empty());
    for f in ents.iter().chain(rels) {
        check_lineage(&f["lineage"], "property_graph");
    }
    check_tags(&doc["meta"]["source_tags"], "meta");
    assert_eq!(doc["meta"]["source_blake3"], hash());
    assert_eq!(doc["meta"]["verifier"], "exact");
    let iri = |name: &str| {
        doc["schema"]["entity_types"]
            .as_array()
            .unwrap()
            .iter()
            .find(|t| t["name"] == name)
            .unwrap()["iri"]
            .clone()
    };
    assert_eq!(iri("Person"), "https://schema.org/Person");
    assert_eq!(iri("Organization"), "https://schema.org/Organization");
    assert!(iri("Project").is_null(), "no schema.org term for Project");
}

#[test]
fn json_ld_nodes_and_statements_carry_lineage() {
    let doc: Value = serde_json::from_slice(&team("json_ld", "examples/team.schema.yaml")).unwrap();
    let graph = doc["@graph"].as_array().unwrap();
    let facts: Vec<&Value> = graph
        .iter()
        .filter(|n| n.get("entity_id").is_some() || n["@type"] == "rdf:Statement")
        .collect();
    assert!(facts.len() > 3);
    for n in facts {
        check_lineage(&n["lineage"], "json_ld");
    }
    check_tags(&doc["source"]["tags"], "json_ld source");
    assert_eq!(doc["source"]["blake3"], hash());
    // A Person node's type resolves to schema.org through the context.
    assert_eq!(doc["@context"]["Person"], "https://schema.org/Person");
}

#[test]
fn auto_ontology_mcp_hands_the_store_tags_and_lineage() {
    let doc: Value =
        serde_json::from_slice(&team("auto_ontology_mcp", "examples/team.schema.yaml")).unwrap();
    check_tags(&doc["source"]["tags"], "aom source");
    assert_eq!(doc["source"]["blake3"], hash());
    check_tags(&doc["meta"]["source_tags"], "aom meta");
    let rows: Vec<&Value> = doc["records"]
        .as_array()
        .unwrap()
        .iter()
        .flat_map(|r| r["records"].as_array().unwrap())
        .collect();
    assert!(!rows.is_empty());
    for row in rows {
        let note = row["_note"].as_str().unwrap();
        assert!(note.contains("accepted_by=symbolic_parser"), "{note}");
        assert!(note.contains(&hash()), "{note}");
    }
    // Concepts named after an entity type carry the schema, not a fact; every fact has lineage.
    let types: Vec<&Value> = doc["entities"]
        .as_array()
        .unwrap()
        .iter()
        .map(|e| &e["name"])
        .collect();
    let facts: Vec<&Value> = doc["concepts"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|c| !types.contains(&&c["name"]))
        .collect();
    assert!(!facts.is_empty());
    for c in facts {
        assert!(c["body"].as_str().unwrap().contains("## Lineage"));
    }
}

#[test]
fn text_formats_carry_lineage_and_tags() {
    let h = hash();
    let ttl = String::from_utf8(team("turtle", "examples/team.schema.yaml")).unwrap();
    let triples = ontology_engine::schema::turtle::parse_triples(&ttl).expect("valid Turtle");
    let vocab = "urn:ontology-anything:vocab:";
    for p in ["source_blake3", "strategy", "model", "accepted_by"] {
        assert!(
            triples.iter().any(|(_, x, _)| x == &format!("{vocab}{p}")),
            "turtle: no oa:{p}"
        );
    }
    assert!(triples.iter().any(|(_, _, o)| o == &h));
    assert!(triples
        .iter()
        .any(|(_, p, o)| p == &format!("{vocab}source_tags") && o.contains("\"trust\"")));
    assert!(ttl.contains("<https://schema.org/Person>"));

    let xml = String::from_utf8(team("graphml", "examples/team.schema.yaml")).unwrap();
    assert!(xml.contains("<data key=\"n_accepted_by\">symbolic_parser</data>"));
    assert!(xml.contains("<data key=\"e_accepted_by\">symbolic_parser</data>"));
    assert!(xml.contains(&format!("<data key=\"n_source_blake3\">{h}</data>")));
    assert!(xml.contains("g_source_tags"), "graph-level tags");
    assert!(xml.contains("trust"));

    let mmd = String::from_utf8(team("mermaid", "examples/team.schema.yaml")).unwrap();
    assert!(mmd.contains("%% meta.source_tags:") && mmd.contains("trust"));
    let lines = mmd.lines().filter(|l| l.starts_with("%% lineage.")).count();
    assert!(lines >= 10, "a lineage comment per node and edge: {lines}");
    assert!(mmd.contains("accepted_by=symbolic_parser"));

    let csv: Value =
        serde_json::from_slice(&team("neo4j_csv", "examples/team.schema.yaml")).unwrap();
    let nodes = csv["files"]["nodes.csv"].as_str().unwrap();
    let rels = csv["files"]["relationships.csv"].as_str().unwrap();
    for f in [nodes, rels] {
        let header = f.lines().next().unwrap();
        for col in [
            "source_blake3",
            "strategy",
            "models:string[]",
            "accepted_by",
        ] {
            assert!(header.contains(col), "{header}");
        }
        assert!(
            f.lines().skip(1).all(|l| l.contains(&h)),
            "every row names the hash"
        );
    }
    let meta: Value = serde_json::from_str(csv["files"]["meta.json"].as_str().unwrap()).unwrap();
    check_tags(&meta["source_tags"], "neo4j meta");
}

#[test]
fn a_user_iri_is_never_overridden() {
    let dir = tempfile::tempdir().unwrap();
    let schema = dir.path().join("s.yaml");
    let base = std::fs::read_to_string(
        Path::new(env!("CARGO_MANIFEST_DIR")).join("examples/team.schema.yaml"),
    )
    .unwrap();
    std::fs::write(
        &schema,
        base.replace(
            "  - name: Organization\n",
            "  - name: Organization\n    iri: https://example.org/Firm\n",
        ),
    )
    .unwrap();
    let doc: Value =
        serde_json::from_slice(&team("property_graph", schema.to_str().unwrap())).unwrap();
    let org = doc["schema"]["entity_types"]
        .as_array()
        .unwrap()
        .iter()
        .find(|t| t["name"] == "Organization")
        .unwrap();
    assert_eq!(org["iri"], "https://example.org/Firm");
}

#[test]
fn a_bad_source_tag_is_refused() {
    let out = Command::new(env!("CARGO_BIN_EXE_ontology-anything"))
        .current_dir(env!("CARGO_MANIFEST_DIR"))
        .env_remove("OPENROUTER_API_KEY")
        .args([
            "extract",
            "examples/team.csv",
            "--offline",
            "--schema",
            "examples/team.schema.yaml",
            "--source-tag",
            "novalue",
        ])
        .output()
        .unwrap();
    assert!(!out.status.success());
    assert!(String::from_utf8_lossy(&out.stderr).contains("KEY=VALUE"));
}
