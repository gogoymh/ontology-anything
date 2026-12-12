//! Arguments for auto-ontology-mcp's tools, one object per call: `entities` ->
//! `define_entity`, `records` -> `add_records`, `concepts` -> `save_concept`,
//! `passages` + `source` -> `save_passages`, `glossary` -> `save_glossary`.
//! `tests/aom_contract.rs` validates them against the tool schemas copied from
//! auto-ontology-mcp (`tests/fixtures/aom/`); bump [`CONTRACT_VERSION`] when the
//! shape changes.

use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet, HashMap};
use tracing::debug;
use unicode_normalization::UnicodeNormalization;

use crate::ir::OntologyIR;
use crate::pipeline::resolver::to_snake_case;

/// The consumer this output is written for, stated in `meta.contract`.
pub const CONTRACT: &str = "auto-ontology-mcp";
/// Version of the tool-argument contract, stated in `meta.contract_version`.
pub const CONTRACT_VERSION: &str = "1.1";

/// One line a downstream store can keep with a record: where the fact comes from and
/// what accepted it.
fn lineage_note(l: &crate::ir::FactLineage) -> String {
    format!(
        "lineage: accepted_by={}; strategy={}; models={}; source_blake3={}",
        l.accepted_by,
        l.strategy,
        l.models.join(","),
        l.source_blake3
    )
}

/// auto-ontology-mcp's `to_ident`: camelCase split, anything but ASCII letters and
/// digits to `_`, lowercase, a leading digit prefixed with `t_`, at most `max` chars.
/// Names with no ASCII left (`이름`) get `<fallback>_<hash>`.
fn ident(name: &str, fallback: &str, max: usize) -> String {
    let mut spaced = String::with_capacity(name.len() + 4);
    let mut prev_lower_digit = false;
    for c in name.trim().chars() {
        if c.is_ascii_uppercase() && prev_lower_digit {
            spaced.push(' ');
        }
        prev_lower_digit = c.is_ascii_lowercase() || c.is_ascii_digit();
        spaced.push(c);
    }
    let mut out = String::with_capacity(spaced.len());
    for c in spaced.chars() {
        if c.is_ascii_alphanumeric() {
            out.push(c.to_ascii_lowercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let mut out = out.trim_matches('_').to_string();
    if out.is_empty() {
        let h = blake3::hash(name.as_bytes()).to_hex();
        out = format!("{fallback}_{}", &h[..8]);
    }
    if out.starts_with(|c: char| c.is_ascii_digit()) {
        out = format!("t_{out}");
    }
    out.truncate(max);
    out.trim_end_matches('_').to_string()
}

/// Column name auto-ontology-mcp accepts: snake_case ASCII, never `id` or `_*`.
fn column_name(prop: &str) -> String {
    match ident(prop, "col", 63).as_str() {
        "id" => "external_id".to_string(),
        other => other.to_string(),
    }
}

/// A key value in one form across documents: Unicode NFKC, whitespace collapsed.
fn canonical_key_value(v: &Value) -> Value {
    match v {
        Value::String(s) => Value::String(
            s.nfkc()
                .collect::<String>()
                .split_whitespace()
                .collect::<Vec<_>>()
                .join(" "),
        ),
        other => other.clone(),
    }
}

/// Passage kinds auto-ontology-mcp knows; verbatim kinds (`excerpt`, `source`, `ocr`,
/// `transcript`) are quotes.
fn passage_kind(kind: &str) -> &'static str {
    match kind {
        "summary" => "summary",
        "note" => "note",
        _ => "quote",
    }
}

fn map_column_type(raw: &str) -> String {
    if raw.starts_with("ref:") {
        return raw.to_string();
    }
    match raw.to_lowercase().as_str() {
        "integer" | "int" => "integer".to_string(),
        "number" | "float" => "number".to_string(),
        "date" => "date".to_string(),
        "datetime" => "datetime".to_string(),
        "boolean" | "bool" => "boolean".to_string(),
        _ => "text".to_string(),
    }
}

fn to_display_name(snake: &str) -> String {
    snake
        .split('_')
        .filter(|p| !p.is_empty())
        .map(|part| {
            let mut chars = part.chars();
            match chars.next() {
                None => String::new(),
                Some(first) => first.to_uppercase().collect::<String>() + chars.as_str(),
            }
        })
        .collect::<Vec<_>>()
        .join(" ")
}

fn pluralize_table(name: &str) -> String {
    let base = ident(name, "entity", 60);
    if base.ends_with('s') {
        base
    } else if base.ends_with('y') && !base.ends_with("ay") && !base.ends_with("ey") {
        format!("{}ies", &base[..base.len() - 1])
    } else {
        format!("{base}s")
    }
}

/// Only evidence that was not rejected by the verifier is carried into MCP records.
/// Grounded strategies mark every emitted quote `verified: true`; legacy strategies leave it unset.
fn verified_evidence(p: &crate::ir::Provenance) -> Option<&str> {
    if p.verified == Some(false) {
        return None;
    }
    p.evidence.as_deref()
}

/// Snake-case column type of a property value seen without a schema definition.
fn observed_type(values: &[&Value]) -> &'static str {
    let mut t: Option<&'static str> = None;
    for v in values {
        let x = match v {
            Value::Null => continue,
            Value::Bool(_) => "boolean",
            Value::Number(n) if n.is_i64() || n.is_u64() => "integer",
            Value::Number(_) => "number",
            _ => "text",
        };
        t = Some(match (t, x) {
            (None, x) => x,
            (Some(a), b) if a == b => a,
            (Some("integer"), "number") | (Some("number"), "integer") => "number",
            _ => "text",
        });
    }
    t.unwrap_or("text")
}

pub fn serialize(ir: &OntologyIR) -> Value {
    // Every type that has records needs a `define_entity`, and every record key a
    // column: schema types first (in schema order), then types and properties seen only
    // in the extraction (hybrid and auto modes).
    let mut seen_props: BTreeMap<&str, BTreeMap<&str, Vec<&Value>>> = BTreeMap::new();
    for ent in &ir.entities {
        let slot = seen_props.entry(ent.entity_type.as_str()).or_default();
        for (k, v) in &ent.properties {
            slot.entry(k.as_str()).or_default().push(v);
        }
    }
    let mut type_order: Vec<&str> = ir
        .schema
        .entity_types
        .iter()
        .map(|t| t.name.as_str())
        .collect();
    for t in seen_props.keys() {
        if !type_order.contains(t) {
            type_order.push(t);
        }
    }

    // 1. Entity schema definitions -> `define_entity` arguments
    let mut keys_by_type: HashMap<&str, Vec<String>> = HashMap::new();
    let mut entity_defs: Vec<Value> = Vec::with_capacity(type_order.len());
    for type_name in &type_order {
        let et = ir.schema.entity_types.iter().find(|t| t.name == *type_name);
        let mut columns: Vec<Value> = Vec::new();
        let mut col_names: BTreeSet<String> = BTreeSet::new();
        if let Some(et) = et {
            for (col_name, col_def) in &et.properties {
                let name = column_name(col_name);
                if !col_names.insert(name.clone()) {
                    continue;
                }
                let mut col = json!({
                    "name": name,
                    "type": map_column_type(&col_def.prop_type),
                    "display_name": to_display_name(&to_snake_case(col_name)),
                    "required": col_def.required
                });
                if let Some(ref vals) = col_def.enum_values {
                    col["enum_values"] = json!(vals);
                }
                if let Some(ref d) = col_def.description {
                    col["description"] = json!(d);
                }
                columns.push(col);
            }
        }
        if let Some(props) = seen_props.get(type_name) {
            for (prop, values) in props {
                let name = column_name(prop);
                if !col_names.insert(name.clone()) {
                    continue;
                }
                columns.push(json!({
                    "name": name,
                    "type": observed_type(values),
                    "display_name": to_display_name(&to_snake_case(prop)),
                    "required": false
                }));
            }
        }
        if columns.is_empty() {
            col_names.insert("name".to_string());
            columns.push(
                json!({"name": "name", "type": "text", "display_name": "Name", "required": false}),
            );
        }

        let keys: Vec<String> = match et.filter(|et| !et.keys.is_empty()) {
            Some(et) => et.keys.iter().map(|k| column_name(k)).collect(),
            None => ["name", "title"]
                .into_iter()
                .find(|k| col_names.contains(*k))
                .map(str::to_string)
                .or_else(|| col_names.iter().next().cloned())
                .into_iter()
                .collect(),
        };
        let keys: Vec<String> = keys.into_iter().filter(|k| col_names.contains(k)).collect();
        keys_by_type.insert(type_name, keys.clone());

        entity_defs.push(json!({
            "name": type_name,
            "table": pluralize_table(type_name),
            "description": et
                .and_then(|et| et.description.clone())
                .unwrap_or_else(|| format!("{type_name} entity")),
            "keys": keys,
            "synonyms": et.map(|et| et.synonyms.clone()).unwrap_or_default(),
            "columns": columns
        }));
    }

    // 2. Records grouped by entity type -> `add_records` arguments
    let mut rows_by_entity: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut entity_name_by_id: HashMap<&str, String> = HashMap::new();

    for ent in &ir.entities {
        let display = ent.display_name().unwrap_or_else(|| ent.id.clone());
        entity_name_by_id.insert(ent.id.as_str(), display);

        let keys = keys_by_type.get(ent.entity_type.as_str());
        let mut row = Map::new();
        for (k, v) in &ent.properties {
            let col = column_name(k);
            let v = if keys.is_some_and(|ks| ks.contains(&col)) {
                canonical_key_value(v)
            } else {
                v.clone()
            };
            row.insert(col, v);
        }
        if let Some(first_prov) = ent.provenance.first() {
            row.insert(
                "_locator".to_string(),
                Value::String(first_prov.to_locator()),
            );
            if let Some(ev) = verified_evidence(first_prov) {
                row.insert("_evidence".to_string(), Value::String(ev.to_string()));
            }
        }
        if let Some(l) = &ent.lineage {
            row.insert("_note".to_string(), Value::String(lineage_note(l)));
        }
        rows_by_entity
            .entry(ent.entity_type.clone())
            .or_default()
            .push(Value::Object(row));
    }

    let records: Vec<Value> = rows_by_entity
        .into_iter()
        .map(|(entity_name, rows)| {
            json!({
                "entity": entity_name,
                "on_conflict": "update",
                "create_missing_refs": true,
                "records": rows
            })
        })
        .collect();

    // 3. Concepts with snake_case relation verbs -> `save_concept` arguments
    let mut rels_by_source: HashMap<&str, Vec<Value>> = HashMap::new();
    for rel in &ir.relations {
        let verb = ident(&rel.relation_type, "rel", 41);
        let verb = if verb.len() < 2 {
            format!("{verb}_rel")
        } else {
            verb
        };
        let target_name = entity_name_by_id
            .get(rel.target_id.as_str())
            .cloned()
            .unwrap_or_else(|| rel.target_id.clone());
        let evidence = rel
            .provenance
            .first()
            .and_then(verified_evidence)
            .map(str::to_string)
            .unwrap_or_default();

        rels_by_source
            .entry(rel.source_id.as_str())
            .or_default()
            .push({
                let description = match &rel.lineage {
                    Some(l) => format!("{} -> {} ({})", verb, target_name, lineage_note(l)),
                    None => format!("{} -> {}", verb, target_name),
                };
                let mut r = json!({
                    "relation": verb,
                    "target": target_name,
                    "description": description,
                    "evidence": evidence
                });
                if !rel.properties.is_empty() {
                    r["properties"] = json!(rel.properties);
                }
                r
            });
    }

    let concepts: Vec<Value> = ir
        .entities
        .iter()
        .map(|ent| {
            let name = ent.display_name().unwrap_or_else(|| ent.id.clone());
            let locator = ent
                .provenance
                .first()
                .map(|p| p.to_locator())
                .unwrap_or_else(|| ir.meta.input_modality.as_str().to_string());
            let evidence = ent
                .provenance
                .first()
                .and_then(verified_evidence)
                .map(str::to_string)
                .unwrap_or_default();
            let description = format!("{} ({})", name, ent.entity_type);
            let mut body = format!(
                "## Overview\nType: {}\nProperties: {}",
                ent.entity_type,
                serde_json::to_string(&ent.properties).unwrap_or_default()
            );
            if let Some(l) = &ent.lineage {
                body.push_str(&format!(
                    "\n\n## Lineage\n- Accepted by: {}\n- Strategy: {}\n- Models: {}\n- Source BLAKE3: {}",
                    l.accepted_by,
                    l.strategy,
                    l.models.join(", "),
                    l.source_blake3
                ));
            }
            let relations = rels_by_source.remove(ent.id.as_str()).unwrap_or_default();

            json!({
                "name": name,
                "description": description,
                "body": body,
                "synonyms": ent.aliases,
                "locator": locator,
                "evidence": evidence,
                "relations": relations
            })
        })
        .collect();

    // 4. Passages -> `save_passages` items (kind is quote, summary or note)
    let passages: Vec<Value> = ir
        .passages
        .iter()
        .map(|p| {
            let mut v = json!({
                "text": p.text,
                "kind": passage_kind(&p.kind),
                "locator": p.locator,
                "terms": p.terms
            });
            if let Some(h) = &p.heading {
                v["heading"] = json!(h);
            }
            v
        })
        .collect();

    let mut meta = serde_json::to_value(&ir.meta).unwrap_or_else(|_| json!({}));
    if let Some(m) = meta.as_object_mut() {
        m.insert("contract".into(), json!(CONTRACT));
        m.insert("contract_version".into(), json!(CONTRACT_VERSION));
    }
    debug!(
        entities = entity_defs.len(),
        records = ir.entities.len(),
        concepts = concepts.len(),
        passages = passages.len(),
        contract_version = CONTRACT_VERSION,
        "auto_ontology_mcp serialized"
    );

    json!({
        "meta": meta,
        "source": ir.source,
        "entities": entity_defs,
        "records": records,
        "concepts": concepts,
        "passages": passages,
        "glossary": ir.glossary
    })
}
