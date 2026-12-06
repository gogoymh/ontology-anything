pub mod auto_ontology_mcp;
pub mod json_ld;
pub mod property_graph;

use serde_json::Value;

use crate::ir::OntologyIR;
use crate::schema::OutputFormat;

pub fn serialize_ir(ir: &OntologyIR, format: OutputFormat) -> Value {
    match format {
        OutputFormat::PropertyGraph => property_graph::serialize(ir),
        OutputFormat::JsonLd => json_ld::serialize(ir),
        OutputFormat::AutoOntologyMcp => auto_ontology_mcp::serialize(ir),
    }
}

/// Serializes straight to JSON bytes. The property graph is written from the IR without
/// building an intermediate `Value` tree, which would cost several times the output size.
pub fn serialize_ir_bytes(ir: &OntologyIR, format: OutputFormat) -> Vec<u8> {
    match format {
        OutputFormat::PropertyGraph => property_graph::to_vec(ir),
        other => serde_json::to_vec(&serialize_ir(ir, other)).unwrap_or_default(),
    }
}
