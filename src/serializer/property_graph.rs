use serde::Serialize;
use serde_json::{json, Value};

use crate::ir::{Entity, ExtractionMeta, HeldFact, OntologyIR, ProposedExtensions, Relation};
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

/// Same document as [`serialize`], written field by field from borrowed IR parts.
#[derive(Serialize)]
struct Graph<'a> {
    entities: &'a [Entity],
    #[serde(skip_serializing_if = "<[HeldFact]>::is_empty")]
    held: &'a [HeldFact],
    meta: &'a ExtractionMeta,
    #[serde(skip_serializing_if = "Option::is_none")]
    proposed_extensions: Option<&'a ProposedExtensions>,
    relations: &'a [Relation],
    schema: &'a crate::schema::OntologySchema,
}

pub fn to_vec(ir: &OntologyIR) -> Vec<u8> {
    let show_proposed = ir.meta.schema_mode == SchemaMode::Hybrid || !ir.proposed_extensions.is_empty();
    let g = Graph {
        entities: &ir.entities,
        held: &ir.held,
        meta: &ir.meta,
        proposed_extensions: show_proposed.then_some(&ir.proposed_extensions),
        relations: &ir.relations,
        schema: &ir.schema,
    };
    serde_json::to_vec(&g).unwrap_or_default()
}
