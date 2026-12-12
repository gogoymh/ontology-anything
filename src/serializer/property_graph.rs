use serde::Serialize;
use serde_json::{json, Value};

use crate::ir::{Entity, ExtractionMeta, HeldFact, OntologyIR, ProposedExtensions, Relation};
use crate::schema::SchemaMode;

/// The format's name, stated in `meta.contract` so a reader (Meta Ontology Lean, a
/// graph loader) can check what it was handed. `tests/fixtures/property_graph/` keeps an
/// example whose shape `tests/property_graph_contract.rs` pins.
pub const CONTRACT: &str = "ontology-anything-property-graph";
/// Version of that shape, stated in `meta.contract_version`. A new optional key keeps
/// the version's major number; renaming or removing a key raises it.
pub const CONTRACT_VERSION: &str = "1.0";

/// `meta` with the contract name and version first.
#[derive(Serialize)]
struct Meta<'a> {
    contract: &'static str,
    contract_version: &'static str,
    #[serde(flatten)]
    run: &'a ExtractionMeta,
}

fn meta(m: &ExtractionMeta) -> Meta<'_> {
    Meta {
        contract: CONTRACT,
        contract_version: CONTRACT_VERSION,
        run: m,
    }
}

pub fn serialize(ir: &OntologyIR) -> Value {
    let mut root = json!({
        "meta": meta(&ir.meta),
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
    meta: Meta<'a>,
    #[serde(skip_serializing_if = "Option::is_none")]
    proposed_extensions: Option<&'a ProposedExtensions>,
    relations: &'a [Relation],
    schema: &'a crate::schema::OntologySchema,
}

pub fn to_vec(ir: &OntologyIR) -> Vec<u8> {
    let show_proposed =
        ir.meta.schema_mode == SchemaMode::Hybrid || !ir.proposed_extensions.is_empty();
    let g = Graph {
        entities: &ir.entities,
        held: &ir.held,
        meta: meta(&ir.meta),
        proposed_extensions: show_proposed.then_some(&ir.proposed_extensions),
        relations: &ir.relations,
        schema: &ir.schema,
    };
    serde_json::to_vec(&g).unwrap_or_default()
}

/// Consumes `ir` and writes JSON progressively while dropping `entities` and `relations`
/// as soon as each section is serialized, avoiding peak heap coexistence of full IR + JSON.
pub fn to_vec_consuming(mut ir: OntologyIR) -> Vec<u8> {
    let est = ir.entities.len() * 180 + ir.relations.len() * 160 + 1024;
    let mut out = Vec::with_capacity(est);
    out.push(b'{');

    out.extend_from_slice(b"\"entities\":");
    let ents = std::mem::take(&mut ir.entities);
    let _ = serde_json::to_writer(&mut out, &ents);
    drop(ents);

    if !ir.held.is_empty() {
        out.extend_from_slice(b",\"held\":");
        let held = std::mem::take(&mut ir.held);
        let _ = serde_json::to_writer(&mut out, &held);
        drop(held);
    }

    out.extend_from_slice(b",\"meta\":");
    let _ = serde_json::to_writer(&mut out, &meta(&ir.meta));

    let show_proposed =
        ir.meta.schema_mode == SchemaMode::Hybrid || !ir.proposed_extensions.is_empty();
    if show_proposed {
        out.extend_from_slice(b",\"proposed_extensions\":");
        let _ = serde_json::to_writer(&mut out, &ir.proposed_extensions);
    }

    out.extend_from_slice(b",\"relations\":");
    let rels = std::mem::take(&mut ir.relations);
    let _ = serde_json::to_writer(&mut out, &rels);
    drop(rels);

    out.extend_from_slice(b",\"schema\":");
    let _ = serde_json::to_writer(&mut out, &ir.schema);

    out.push(b'}');
    out
}
