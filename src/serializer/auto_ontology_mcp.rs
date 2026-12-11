use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap};

use crate::ir::OntologyIR;
use crate::pipeline::resolver::to_snake_case;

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
    let base = to_snake_case(name);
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

pub fn serialize(ir: &OntologyIR) -> Value {
    // 1. Entity schema definitions -> `define_entity` compatible objects
    let entity_defs: Vec<Value> = ir
        .schema
        .entity_types
        .iter()
        .map(|et| {
            let columns: Vec<Value> = et
                .properties
                .iter()
                .map(|(col_name, col_def)| {
                    let mut col = json!({
                        "name": to_snake_case(col_name),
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
                    col
                })
                .collect();

            let keys: Vec<String> = if et.keys.is_empty() {
                if et.properties.contains_key("name") {
                    vec!["name".to_string()]
                } else if et.properties.contains_key("title") {
                    vec!["title".to_string()]
                } else {
                    et.properties
                        .keys()
                        .take(1)
                        .map(|k| to_snake_case(k))
                        .collect()
                }
            } else {
                et.keys.iter().map(|k| to_snake_case(k)).collect()
            };

            json!({
                "name": et.name,
                "table": pluralize_table(&et.name),
                "description": et.description.clone().unwrap_or_else(|| format!("{} entity", et.name)),
                "keys": keys,
                "synonyms": et.synonyms,
                "columns": columns
            })
        })
        .collect();

    // 2. Records grouped by entity type -> `add_records` compatible objects
    let mut rows_by_entity: BTreeMap<String, Vec<Value>> = BTreeMap::new();
    let mut entity_name_by_id: HashMap<&str, String> = HashMap::new();

    for ent in &ir.entities {
        let display = ent.display_name().unwrap_or_else(|| ent.id.clone());
        entity_name_by_id.insert(ent.id.as_str(), display);

        let mut row = Map::new();
        for (k, v) in &ent.properties {
            row.insert(to_snake_case(k), v.clone());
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
                "rows": rows
            })
        })
        .collect();

    // 3. Concepts with snake_case relation verbs -> `save_concept` compatible objects
    let mut rels_by_source: HashMap<&str, Vec<Value>> = HashMap::new();
    for rel in &ir.relations {
        let verb = to_snake_case(&rel.relation_type);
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
                let mut r = json!({
                    "relation": verb,
                    "target": target_name,
                    "description": format!("{} -> {}", verb, target_name),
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
            let body = format!(
                "## Overview\nType: {}\nProperties: {}",
                ent.entity_type,
                serde_json::to_string(&ent.properties).unwrap_or_default()
            );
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

    json!({
        "meta": ir.meta,
        "source": ir.source,
        "entities": entity_defs,
        "records": records,
        "concepts": concepts,
        "passages": ir.passages,
        "glossary": ir.glossary
    })
}
