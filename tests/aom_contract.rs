//! The `auto_ontology_mcp` output is a contract with auto-ontology-mcp: every object
//! is the argument of one of its tools and must pass that tool's real JSON Schema
//! (copied into `tests/fixtures/aom/`, see its README), plus the rules its handlers
//! check beyond the schema (column names, keys, known columns). The same real-world
//! entity keeps its id and key across documents, and a schema exported from
//! auto-ontology-mcp works as `--schema`. Offline, no API key.

use serde_json::{json, Value};
use std::collections::HashSet;
use std::path::Path;
use std::process::Command;

use ontology_engine::schema::OntologySchema;
use ontology_engine::serializer::auto_ontology_mcp::{CONTRACT, CONTRACT_VERSION};

const FIXTURES: &str = concat!(env!("CARGO_MANIFEST_DIR"), "/tests/fixtures/aom");

fn tool_schemas() -> Value {
    let raw = std::fs::read_to_string(format!("{FIXTURES}/tool_schemas.json")).unwrap();
    serde_json::from_str(&raw).unwrap()
}

/// A JSON Schema subset validator: `type`, `required`, `properties`, `items`, `enum`,
/// `additionalProperties`, `anyOf`. Returns every violation with its path.
fn validate(schema: &Value, v: &Value, path: &str, errs: &mut Vec<String>) {
    if let Some(any) = schema.get("anyOf").and_then(Value::as_array) {
        let ok = any.iter().any(|s| {
            let mut e = Vec::new();
            validate(s, v, path, &mut e);
            e.is_empty()
        });
        if !ok {
            errs.push(format!("{path}: matches no anyOf branch: {v}"));
        }
        return;
    }
    if let Some(t) = schema.get("type") {
        let types: Vec<&str> = match t {
            Value::String(s) => vec![s.as_str()],
            Value::Array(a) => a.iter().filter_map(Value::as_str).collect(),
            _ => vec![],
        };
        let fits = |ty: &str| match ty {
            "string" => v.is_string(),
            "integer" => v.is_i64() || v.is_u64(),
            "number" => v.is_number(),
            "boolean" => v.is_boolean(),
            "null" => v.is_null(),
            "array" => v.is_array(),
            "object" => v.is_object(),
            _ => true,
        };
        if !types.iter().any(|t| fits(t)) {
            errs.push(format!("{path}: expected {types:?}, got {v}"));
            return;
        }
    }
    if let Some(e) = schema.get("enum").and_then(Value::as_array) {
        if !e.contains(v) {
            errs.push(format!("{path}: {v} not in {e:?}"));
        }
    }
    if let Value::Object(obj) = v {
        let props = schema.get("properties").and_then(Value::as_object);
        for r in schema
            .get("required")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
            .filter_map(Value::as_str)
        {
            if !obj.contains_key(r) {
                errs.push(format!("{path}: missing required `{r}`"));
            }
        }
        for (k, val) in obj {
            match props.and_then(|p| p.get(k)) {
                Some(s) => validate(s, val, &format!("{path}.{k}"), errs),
                None => match schema.get("additionalProperties") {
                    Some(Value::Bool(false)) => {
                        errs.push(format!("{path}: unexpected property `{k}`"))
                    }
                    Some(s @ Value::Object(_)) => validate(s, val, &format!("{path}.{k}"), errs),
                    _ => {}
                },
            }
        }
    }
    if let (Value::Array(items), Some(s)) = (v, schema.get("items")) {
        for (i, it) in items.iter().enumerate() {
            validate(s, it, &format!("{path}[{i}]"), errs);
        }
    }
}

fn assert_valid(tool: &str, args: &Value, schemas: &Value) {
    let mut errs = Vec::new();
    validate(&schemas[tool], args, tool, &mut errs);
    assert!(
        errs.is_empty(),
        "{tool} arguments break its schema:\n{}",
        errs.join("\n")
    );
}

#[test]
fn the_validator_catches_violations() {
    let s = tool_schemas();
    let mut errs = Vec::new();
    validate(
        &s["add_records"],
        &json!({"entity": "X", "rows": []}),
        "add_records",
        &mut errs,
    );
    assert!(errs
        .iter()
        .any(|e| e.contains("missing required `records`")));
    assert!(errs
        .iter()
        .any(|e| e.contains("unexpected property `rows`")));
    errs.clear();
    validate(
        &s["save_passages"],
        &json!({"passages": [{"text": "a", "kind": "excerpt"}]}),
        "save_passages",
        &mut errs,
    );
    assert!(!errs.is_empty(), "kind must be quote, summary or note");
}

fn cli(args: &[&str]) -> Vec<u8> {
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

fn json_of(args: &[&str]) -> Value {
    serde_json::from_slice(&cli(args)).expect("stdout is JSON")
}

fn is_ident(s: &str, max: usize) -> bool {
    let mut cs = s.chars();
    cs.next().is_some_and(|c| c.is_ascii_lowercase())
        && s.len() <= max
        && cs.all(|c| c.is_ascii_lowercase() || c.is_ascii_digit() || c == '_')
}

/// Every object against its tool's schema, and the rules auto-ontology-mcp's handlers
/// enforce on top (knowledge.py: `_column_spec`, `define_entity`, `add_records`).
fn check_contract(out: &Value, ctx: &str) {
    let schemas = tool_schemas();
    assert_eq!(out["meta"]["contract"], CONTRACT, "{ctx}");
    assert_eq!(out["meta"]["contract_version"], CONTRACT_VERSION, "{ctx}");

    let mut columns_of: std::collections::HashMap<String, HashSet<String>> = Default::default();
    for e in out["entities"].as_array().unwrap() {
        assert_valid("define_entity", e, &schemas);
        let name = e["name"].as_str().unwrap().to_string();
        let table = e["table"].as_str().unwrap();
        assert!(is_ident(table, 63), "{ctx}: table {table}");
        let cols: HashSet<String> = e["columns"]
            .as_array()
            .unwrap()
            .iter()
            .map(|c| c["name"].as_str().unwrap().to_string())
            .collect();
        assert!(!cols.is_empty(), "{ctx}: {name} has no column");
        for c in &cols {
            assert!(
                is_ident(c, 63) && c != "id",
                "{ctx}: column {c} is reserved or not snake_case ASCII"
            );
        }
        for k in e["keys"].as_array().unwrap() {
            assert!(
                cols.contains(k.as_str().unwrap()),
                "{ctx}: key {k} is not a column of {name}"
            );
        }
        columns_of.insert(name, cols);
    }
    let meta_keys = ["_locator", "_evidence", "_note", "_source"];
    for r in out["records"].as_array().unwrap() {
        assert_valid("add_records", r, &schemas);
        // The batch source is the output's `source`.
        let mut with_source = r.clone();
        with_source["source"] = out["source"].clone();
        assert_valid("add_records", &with_source, &schemas);
        let entity = r["entity"].as_str().unwrap();
        let cols = columns_of.get(entity).unwrap_or_else(|| {
            panic!("{ctx}: records for {entity}, which no define_entity creates")
        });
        for row in r["records"].as_array().unwrap() {
            for k in row.as_object().unwrap().keys() {
                assert!(
                    cols.contains(k) || meta_keys.contains(&k.as_str()),
                    "{ctx}: {entity} record has unknown column {k}"
                );
            }
        }
    }
    for c in out["concepts"].as_array().unwrap() {
        assert_valid("save_concept", c, &schemas);
        for r in c["relations"].as_array().unwrap() {
            let verb = r["relation"].as_str().unwrap();
            assert!(
                is_ident(verb, 41) && verb.len() >= 2,
                "{ctx}: relation verb {verb}"
            );
        }
    }
    assert_valid(
        "save_passages",
        &json!({"passages": out["passages"], "source": out["source"]}),
        &schemas,
    );
    assert_valid(
        "save_glossary",
        &json!({"entries": out["glossary"]}),
        &schemas,
    );
}

#[test]
fn auto_ontology_mcp_output_matches_the_tool_schemas() {
    let dir = tempfile::tempdir().unwrap();
    // A table with a schema (strict types), the same table in auto mode (observed
    // properties only), and free text through a plugin strategy.
    let team = json_of(&[
        "examples/team.csv",
        "--schema",
        "examples/team.schema.yaml",
        "--offline",
        "-f",
        "auto_ontology_mcp",
    ]);
    assert!(!team["records"].as_array().unwrap().is_empty());
    check_contract(&team, "team.csv");

    // A schema missing a property the table has: the column must still be defined.
    let partial = dir.path().join("partial.yaml");
    std::fs::write(
        &partial,
        "entity_types:\n  - {name: Person, properties: {name: {type: string}}, keys: [name]}\n  - {name: Project, properties: {name: {type: string}}}\n  - {name: Organization, properties: {name: {type: string}}}\nrelation_types:\n  - {name: LEADS, source: Person, target: Project}\n",
    )
    .unwrap();
    let hybrid = json_of(&[
        "examples/team.csv",
        "--schema",
        partial.to_str().unwrap(),
        "--offline",
        "-f",
        "auto_ontology_mcp",
    ]);
    check_contract(&hybrid, "team.csv, partial schema");

    let notes = dir.path().join("notes.txt");
    std::fs::write(
        &notes,
        "Alex Chen designs the Ontology Engine. The Core Platform Team owns the Ontology Engine.",
    )
    .unwrap();
    let plugin = json_of(&[
        notes.to_str().unwrap(),
        "--strategy",
        "examples/plugins/cooccurrence.py",
        "-f",
        "auto_ontology_mcp",
    ]);
    check_contract(&plugin, "cooccurrence plugin");
}

fn norm(s: &str) -> String {
    s.to_lowercase()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

/// Organization records and ids from one CSV document.
fn org_key_and_id(csv: &Path, org: &str) -> (String, String) {
    let base = [
        csv.to_str().unwrap(),
        "--schema",
        "examples/team.schema.yaml",
        "--offline",
    ];
    let mut args = base.to_vec();
    args.extend(["-f", "auto_ontology_mcp"]);
    let aom = json_of(&args);
    let rows: Vec<&Value> = aom["records"]
        .as_array()
        .unwrap()
        .iter()
        .filter(|r| r["entity"] == "Organization")
        .flat_map(|r| r["records"].as_array().unwrap())
        .collect();
    let key = rows
        .iter()
        .filter_map(|r| r["name"].as_str())
        .find(|n| norm(n) == org)
        .unwrap_or_else(|| panic!("no {org} record in {rows:?}"))
        .to_string();

    // Graph formats carry the entity id.
    let mut args = base.to_vec();
    args.extend(["-f", "neo4j_csv"]);
    let neo = json_of(&args);
    let nodes = neo["files"]["nodes.csv"].as_str().unwrap();
    let header: Vec<&str> = nodes.lines().next().unwrap().split(',').collect();
    let name_col = header.iter().position(|h| *h == "name").unwrap();
    let id = nodes
        .lines()
        .skip(1)
        .map(|l| l.split(',').collect::<Vec<_>>())
        .find(|f| f[1] == "Organization" && norm(f[name_col]) == norm(&key))
        .map(|f| f[0].to_string())
        .unwrap();
    (key, id)
}

#[test]
fn the_same_entity_keeps_its_key_and_id_across_documents() {
    let dir = tempfile::tempdir().unwrap();
    let header = "person,role,project,language,organization\n";
    let docs = [
        // Acme first, then another organization.
        "Alex Chen,CTO,Ontology Engine,Rust,Acme Corp\nPriya Natarajan,Staff Engineer,Evidence Verifier,Rust,Core Platform Team\n",
        // Acme last, with extra spaces.
        "Mateo Alvarez,ML Infra Lead,OpenRouter Adapter,Rust,Core Platform Team\nHana Kim,Designer,Review Console,TypeScript,Acme   Corp\n",
        // Acme in capitals, in a longer document.
        "Ana Lima,Engineer,Search,Go,Data Team\nBo Park,Engineer,Index,Go,Data Team\nCy Ng,Lead,Graph,Rust,ACME Corp\n",
    ];
    let paths: Vec<_> = docs
        .iter()
        .enumerate()
        .map(|(i, d)| {
            let p = dir.path().join(format!("doc{i}.csv"));
            std::fs::write(&p, format!("{header}{d}")).unwrap();
            p
        })
        .collect();
    let got: Vec<(String, String)> = paths
        .iter()
        .map(|p| org_key_and_id(p, "acme corp"))
        .collect();
    // Whitespace never changes the key; the id ignores case as well.
    assert_eq!(got[0], got[1], "same key and id with other spacing");
    assert_eq!(got[0].1, got[2].1, "same id in capitals");
    // auto-ontology-mcp matches keys with lower(trim(..)), so the capitalized key
    // upserts the same row (--known-entities makes it identical, see known_entities.rs).
    assert_eq!(got[0].0.to_lowercase(), got[2].0.to_lowercase());
    // An entity in two documents at different positions.
    let core: Vec<_> = paths[..2]
        .iter()
        .map(|p| org_key_and_id(p, "core platform team"))
        .collect();
    assert_eq!(core[0], core[1]);
}

#[test]
fn a_schema_exported_from_auto_ontology_mcp_is_a_schema() {
    let export = Path::new(FIXTURES).join("export_ontology.json");
    let schema = ontology_engine::cli::load_schema(&export).unwrap();
    let names: Vec<&str> = schema
        .entity_types
        .iter()
        .map(|e| e.name.as_str())
        .collect();
    assert_eq!(
        names,
        ["Organization", "Person", "Project"],
        "built-in tables and concepts are skipped"
    );
    let person = &schema.entity_types[1];
    assert_eq!(person.keys, ["name"]);
    assert_eq!(person.properties["started_on"].prop_type, "date");
    assert_eq!(person.properties["headcount"].prop_type, "integer");
    assert!(person.properties["name"].required);
    assert!(
        !person.properties.contains_key("employer_id"),
        "ref columns are relations"
    );
    let rels: Vec<(&str, &str, &str)> = schema
        .relation_types
        .iter()
        .map(|r| (r.name.as_str(), r.source.as_str(), r.target.as_str()))
        .collect();
    assert_eq!(
        rels,
        [
            ("EMPLOYER", "Person", "Organization"),
            ("LEADS", "Person", "Project"),
            ("OWNER", "Project", "Organization"),
        ]
    );

    // The same document through the API options, and wrapped in the tool reply.
    let doc: Value = serde_json::from_str(&std::fs::read_to_string(&export).unwrap()).unwrap();
    let opts = ontology_engine::schema::ExtractionOptions::parse(
        &json!({"schema_mode": "hybrid", "ontology_schema": doc}).to_string(),
    )
    .unwrap();
    assert_eq!(opts.ontology_schema.as_ref(), Some(&schema));
    let reply = json!({"format": "json", "document": doc.to_string(), "terms": 14});
    let opts = ontology_engine::schema::ExtractionOptions::parse(
        &json!({"schema_mode": "hybrid", "ontology_schema": reply}).to_string(),
    )
    .unwrap();
    assert_eq!(opts.ontology_schema.as_ref(), Some(&schema));

    // An extraction under it.
    let out = json_of(&[
        "examples/team.csv",
        "--schema",
        export.to_str().unwrap(),
        "--offline",
    ]);
    assert!(!out["entities"].as_array().unwrap().is_empty());
    assert!(out["relations"]
        .as_array()
        .unwrap()
        .iter()
        .any(|r| r["type"] == "LEADS"));
}

#[test]
fn define_entity_arguments_round_trip_as_a_schema() {
    let out = json_of(&[
        "examples/team.csv",
        "--schema",
        "examples/team.schema.yaml",
        "--offline",
        "-f",
        "auto_ontology_mcp",
    ]);
    let dir = tempfile::tempdir().unwrap();
    let p = dir.path().join("entities.json");
    std::fs::write(&p, out["entities"].to_string()).unwrap();
    let schema: OntologySchema = ontology_engine::cli::load_schema(&p).unwrap();
    let original =
        ontology_engine::cli::load_schema(Path::new("examples/team.schema.yaml")).unwrap();
    for et in &original.entity_types {
        let got = schema
            .entity_types
            .iter()
            .find(|e| e.name == et.name)
            .unwrap();
        assert_eq!(got.keys, et.keys);
        assert_eq!(
            got.properties.keys().collect::<Vec<_>>(),
            et.properties.keys().collect::<Vec<_>>()
        );
    }
}
