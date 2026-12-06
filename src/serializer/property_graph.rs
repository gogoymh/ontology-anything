use serde_json::{json, Value};

use crate::ir::OntologyIR;
use crate::schema::SchemaMode;

pub fn serialize(ir: &OntologyIR) -> Value {
    let mut root = json!({
        "meta": ir.meta,
        "schema": ir.schema,
        "entities": ir.entities,
        "relations": ir.relations
    });

    if ir.meta.schema_mode == SchemaMode::Hybrid || !ir.proposed_extensions.is_empty() {
        root["proposed_extensions"] = serde_json::to_value(&ir.proposed_extensions)
            .unwrap_or_else(|_| json!({ "entity_types": [], "relation_types": [] }));
    }

    if !ir.held.is_empty() {
        root["held"] = serde_json::to_value(&ir.held).unwrap_or_else(|_| json!([]));
    }

    root
}
