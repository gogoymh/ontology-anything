//! Reads a schema exported from auto-ontology-mcp into an [`OntologySchema`].
//!
//! Accepted shapes:
//! * an `export_ontology` document (`format: auto-ontology-mcp/v1`): every knowledge
//!   entity Term with a `spec` (built-in tables skipped), and database Terms with
//!   their mapped columns;
//! * the `export_ontology` tool reply that wraps it (`{"format": "json", "document": "..."}`);
//! * a list of `define_entity` arguments (`name`, `table`, `keys`, `columns`), or an
//!   object holding one under `entities` (the `entities` of our `auto_ontology_mcp` output).
//!
//! Columns become properties, `keys` become keys, and each `ref:<Entity>` column (or
//! `type: ref` with `ref: <Entity>`) becomes a many-to-one relation type named after the
//! column (`employer_id` -> `EMPLOYER`).

use serde_json::Value;
use std::collections::BTreeMap;
use tracing::info;

use super::{EntityTypeDef, OntologySchema, PropertyDef, RelationTypeDef};

/// The `format` value of an auto-ontology-mcp export.
pub const EXPORT_FORMAT: &str = "auto-ontology-mcp/v1";

/// Unwraps the `export_ontology` tool reply, whose `document` is YAML or JSON text.
fn unwrap_reply(v: &Value) -> Option<Value> {
    let doc = v.get("document")?.as_str()?;
    let inner: Value = serde_json::from_str(doc)
        .ok()
        .or_else(|| serde_yaml::from_str(doc).ok())?;
    (inner.get("format").and_then(Value::as_str) == Some(EXPORT_FORMAT)).then_some(inner)
}

fn is_define_entity(v: &Value) -> bool {
    v.get("name").is_some_and(Value::is_string)
        && v.get("columns").is_some_and(Value::is_array)
        && v.get("properties").is_none()
}

fn define_entity_list(v: &Value) -> Option<&Vec<Value>> {
    let list = match v {
        Value::Array(a) => a,
        Value::Object(m) => m.get("entities")?.as_array()?,
        _ => return None,
    };
    (!list.is_empty() && list.iter().all(is_define_entity)).then_some(list)
}

/// True when `v` is one of the auto-ontology-mcp shapes this module reads.
pub fn looks_like_aom_schema(v: &Value) -> bool {
    v.get("format").and_then(Value::as_str) == Some(EXPORT_FORMAT)
        || unwrap_reply(v).is_some()
        || define_entity_list(v).is_some()
}

fn prop_type(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "integer" | "int" => "integer",
        "number" | "float" | "real" => "number",
        "boolean" | "bool" => "boolean",
        "date" => "date",
        "datetime" => "datetime",
        _ => "string",
    }
}

/// `employer_id` -> `EMPLOYER`, `leadsProject` -> `LEADS_PROJECT`.
fn relation_name(column: &str) -> String {
    let base = column.strip_suffix("_id").unwrap_or(column);
    let mut out = String::new();
    let mut prev_lower = false;
    for c in base.chars() {
        if c.is_uppercase() && prev_lower {
            out.push('_');
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        if c.is_alphanumeric() {
            out.extend(c.to_uppercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "REFERS_TO".to_string()
    } else {
        out
    }
}

fn str_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn opt_str(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// One entity from `name`, `description`, `synonyms`, `keys` and typed `columns`
/// (`define_entity` arguments, or an export's `spec`). Ref columns go to `rels`.
fn entity_from_columns(
    name: &str,
    description: Option<String>,
    synonyms: Vec<String>,
    keys: Vec<String>,
    columns: &[Value],
    rels: &mut Vec<RelationTypeDef>,
) -> EntityTypeDef {
    let mut properties = BTreeMap::new();
    for c in columns {
        let Some(col) = opt_str(c.get("name").or_else(|| c.get("column"))) else {
            continue;
        };
        if col == "id" || col.starts_with('_') {
            continue;
        }
        let raw_type = c.get("type").and_then(Value::as_str).unwrap_or("text");
        let target = raw_type
            .strip_prefix("ref:")
            .map(str::trim)
            .map(str::to_string)
            .or_else(|| (raw_type == "ref").then(|| opt_str(c.get("ref"))).flatten());
        let description = opt_str(c.get("description")).or_else(|| opt_str(c.get("display_name")));
        if let Some(target) = target.filter(|t| !t.is_empty()) {
            let rel = relation_name(&col);
            if !rels
                .iter()
                .any(|r| r.name == rel && r.source == name && r.target == target)
            {
                rels.push(RelationTypeDef {
                    name: rel,
                    description,
                    source: name.to_string(),
                    target,
                    properties: BTreeMap::new(),
                    cardinality: Some("many_to_one".to_string()),
                    iri: None,
                    iri_source: None,
                    same_as: Vec::new(),
                    subclass_of: None,
                });
            }
            continue;
        }
        properties.insert(
            col,
            PropertyDef {
                prop_type: prop_type(raw_type).to_string(),
                required: c.get("required").and_then(Value::as_bool).unwrap_or(false),
                description,
                enum_values: c.get("enum_values").and_then(|e| {
                    e.as_array().map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                }),
            },
        );
    }
    let keys = keys
        .into_iter()
        .filter(|k| properties.contains_key(k))
        .collect();
    EntityTypeDef {
        name: name.to_string(),
        description,
        properties,
        keys,
        synonyms,
        iri: None,
        iri_source: None,
        same_as: Vec::new(),
        subclass_of: None,
    }
}

/// Converts an auto-ontology-mcp export (any shape [`looks_like_aom_schema`] accepts).
pub fn schema_from_aom(v: &Value) -> Result<OntologySchema, String> {
    if let Some(inner) = unwrap_reply(v) {
        return schema_from_aom(&inner);
    }
    let mut entity_types: Vec<EntityTypeDef> = Vec::new();
    let mut relation_types: Vec<RelationTypeDef> = Vec::new();
    let (mut skipped_builtin, mut skipped_concepts) = (0usize, 0usize);
    if let Some(list) = define_entity_list(v) {
        for d in list {
            let name = opt_str(d.get("name")).ok_or("define_entity item without a name")?;
            let et = entity_from_columns(
                &name,
                opt_str(d.get("description")),
                str_list(d.get("synonyms")),
                str_list(d.get("keys")),
                d["columns"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                &mut relation_types,
            );
            entity_types.push(et);
        }
    } else {
        let terms = v
            .get("terms")
            .and_then(Value::as_array)
            .ok_or("auto-ontology-mcp export without `terms`")?;
        for t in terms {
            let Some(name) = opt_str(t.get("name")) else {
                continue;
            };
            let description = opt_str(t.get("description"));
            let synonyms = str_list(t.get("synonyms"));
            if let Some(spec) = t.get("spec").filter(|s| s.is_object()) {
                if spec.get("builtin").and_then(Value::as_bool) == Some(true) {
                    skipped_builtin += 1;
                    continue;
                }
                let et = entity_from_columns(
                    &name,
                    description,
                    synonyms,
                    str_list(spec.get("keys")),
                    spec["columns"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                    &mut relation_types,
                );
                entity_types.push(et);
            } else if t.get("kind").and_then(Value::as_str) == Some("concept")
                || t.get("table").is_none_or(Value::is_null)
            {
                skipped_concepts += 1;
            } else {
                // A database Term: its mapped columns, untyped in the export.
                let et = entity_from_columns(
                    &name,
                    description,
                    synonyms,
                    Vec::new(),
                    t["columns"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                    &mut relation_types,
                );
                entity_types.push(et);
            }
        }
    }
    // A ref to an entity the export does not define has no end to land on.
    let before = relation_types.len();
    relation_types.retain(|r| entity_types.iter().any(|e| e.name == r.target));
    // Two entities may share an English relation name with different ends; keep the
    // first and suffix the rest with the target so names stay unique.
    let mut seen: Vec<String> = Vec::new();
    for r in &mut relation_types {
        if seen.contains(&r.name) {
            r.name = format!("{}_{}", r.name, relation_name(&r.target));
        }
        seen.push(r.name.clone());
    }
    if entity_types.is_empty() {
        return Err("auto-ontology-mcp export has no entity with columns".to_string());
    }
    info!(
        entity_types = entity_types.len(),
        relation_types = relation_types.len(),
        dangling_refs = before - relation_types.len(),
        skipped_builtin,
        skipped_concepts,
        "auto-ontology-mcp schema converted"
    );
    Ok(OntologySchema {
        entity_types,
        relation_types,
        constraints: Vec::new(),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn define_entity_list_converts_refs_to_relations() {
        let v = json!([
            {"name": "Organization", "table": "organizations", "keys": ["name"],
             "columns": [{"name": "name", "type": "text", "required": true}]},
            {"name": "Person", "keys": ["name"], "columns": [
                {"name": "name", "type": "text"},
                {"name": "age", "type": "integer"},
                {"name": "employer_id", "type": "ref:Organization"}]}
        ]);
        assert!(looks_like_aom_schema(&v));
        let s = schema_from_aom(&v).unwrap();
        assert_eq!(s.entity_types.len(), 2);
        assert_eq!(s.entity_types[1].properties["age"].prop_type, "integer");
        assert_eq!(s.relation_types[0].name, "EMPLOYER");
        assert_eq!(s.relation_types[0].target, "Organization");
        s.validate().unwrap();
    }

    #[test]
    fn plain_schema_is_not_aom() {
        let v = json!({"entity_types": [{"name": "A", "properties": {}}]});
        assert!(!looks_like_aom_schema(&v));
    }
}
