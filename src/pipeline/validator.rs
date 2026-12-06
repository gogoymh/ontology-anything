use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;

use crate::ir::{Entity, Relation};
use crate::schema::{EntityTypeDef, OntologySchema, RelationTypeDef, SchemaMode};

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ValidationViolation {
    pub item_kind: String, // "entity" | "relation"
    pub item_id: String,
    pub code: String,
    pub message: String,
}

/// Deterministic O(V + E) validator checking entity types, required properties,
/// property types/enums, dangling edges, and relation source/target constraints.
pub fn validate_graph(
    schema: &OntologySchema,
    mode: SchemaMode,
    entities: &[Entity],
    relations: &[Relation],
) -> Vec<ValidationViolation> {
    let mut violations = Vec::new();

    let entity_defs: HashMap<&str, &EntityTypeDef> = schema
        .entity_types
        .iter()
        .map(|et| (et.name.as_str(), et))
        .collect();
    let relation_defs: HashMap<&str, &RelationTypeDef> = schema
        .relation_types
        .iter()
        .map(|rt| (rt.name.as_str(), rt))
        .collect();

    let mut entity_type_by_id: HashMap<&str, &str> = HashMap::with_capacity(entities.len());

    // O(V) entity checks
    for ent in entities {
        entity_type_by_id.insert(ent.id.as_str(), ent.entity_type.as_str());

        if let Some(def) = entity_defs.get(ent.entity_type.as_str()) {
            for (prop_name, prop_def) in &def.properties {
                match ent.properties.get(prop_name) {
                    None | Some(Value::Null) if prop_def.required => {
                        violations.push(ValidationViolation {
                            item_kind: "entity".to_string(),
                            item_id: ent.id.clone(),
                            code: "MISSING_REQUIRED_PROPERTY".to_string(),
                            message: format!(
                                "entity '{}' of type '{}' is missing required property '{}'",
                                ent.id, ent.entity_type, prop_name
                            ),
                        });
                    }
                    Some(val) if !val.is_null() => {
                        if !value_matches_type(val, &prop_def.prop_type) {
                            violations.push(ValidationViolation {
                                item_kind: "entity".to_string(),
                                item_id: ent.id.clone(),
                                code: "PROPERTY_TYPE_MISMATCH".to_string(),
                                message: format!(
                                    "entity '{}' property '{}' expected type '{}' but got {}",
                                    ent.id, prop_name, prop_def.prop_type, val
                                ),
                            });
                        }
                        if let Some(ref allowed) = prop_def.enum_values {
                            if let Some(s) = val.as_str() {
                                if !allowed.iter().any(|a| a == s) {
                                    violations.push(ValidationViolation {
                                        item_kind: "entity".to_string(),
                                        item_id: ent.id.clone(),
                                        code: "ENUM_VIOLATION".to_string(),
                                        message: format!(
                                            "entity '{}' property '{}' value '{}' not in allowed enum {:?}",
                                            ent.id, prop_name, s, allowed
                                        ),
                                    });
                                }
                            }
                        }
                    }
                    _ => {}
                }
            }
        } else if mode == SchemaMode::Strict {
            violations.push(ValidationViolation {
                item_kind: "entity".to_string(),
                item_id: ent.id.clone(),
                code: "UNKNOWN_ENTITY_TYPE".to_string(),
                message: format!(
                    "entity '{}' has type '{}' which is not defined in strict schema",
                    ent.id, ent.entity_type
                ),
            });
        }
    }

    // O(E) relation checks
    for rel in relations {
        let src_type = entity_type_by_id.get(rel.source_id.as_str()).copied();
        let dst_type = entity_type_by_id.get(rel.target_id.as_str()).copied();

        if src_type.is_none() || dst_type.is_none() {
            violations.push(ValidationViolation {
                item_kind: "relation".to_string(),
                item_id: rel.id.clone(),
                code: "DANGLING_EDGE".to_string(),
                message: format!(
                    "relation '{}' references missing entity (source='{}', target='{}')",
                    rel.id, rel.source_id, rel.target_id
                ),
            });
            continue;
        }

        if let Some(def) = relation_defs.get(rel.relation_type.as_str()) {
            let st = src_type.unwrap();
            let dt = dst_type.unwrap();
            if def.source != "*" && def.source != st {
                violations.push(ValidationViolation {
                    item_kind: "relation".to_string(),
                    item_id: rel.id.clone(),
                    code: "INVALID_RELATION_SOURCE".to_string(),
                    message: format!(
                        "relation '{}' of type '{}' expects source type '{}' but got '{}'",
                        rel.id, rel.relation_type, def.source, st
                    ),
                });
            }
            if def.target != "*" && def.target != dt {
                violations.push(ValidationViolation {
                    item_kind: "relation".to_string(),
                    item_id: rel.id.clone(),
                    code: "INVALID_RELATION_TARGET".to_string(),
                    message: format!(
                        "relation '{}' of type '{}' expects target type '{}' but got '{}'",
                        rel.id, rel.relation_type, def.target, dt
                    ),
                });
            }
        } else if mode == SchemaMode::Strict {
            violations.push(ValidationViolation {
                item_kind: "relation".to_string(),
                item_id: rel.id.clone(),
                code: "UNKNOWN_RELATION_TYPE".to_string(),
                message: format!(
                    "relation '{}' has type '{}' which is not defined in strict schema",
                    rel.id, rel.relation_type
                ),
            });
        }
    }

    violations
}

fn value_matches_type(val: &Value, prop_type: &str) -> bool {
    if prop_type.starts_with("ref:") {
        return val.is_string();
    }
    match prop_type.to_lowercase().as_str() {
        "string" | "text" | "date" | "datetime" => val.is_string(),
        "integer" | "int" => val.is_i64() || val.is_u64(),
        "number" | "float" => val.is_number(),
        "boolean" | "bool" => val.is_boolean(),
        "array" => val.is_array(),
        "object" => val.is_object(),
        _ => true,
    }
}
