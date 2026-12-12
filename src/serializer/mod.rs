pub mod auto_ontology_mcp;
pub mod json_ld;
pub mod property_graph;

use serde_json::Value;

use crate::ir::OntologyIR;
use crate::schema::OutputFormat;

pub fn serialize_ir(ir: &OntologyIR, format: OutputFormat) -> Value {
    serialize_ir_with(ir, format, None)
}

/// [`serialize_ir`] with the JSON-LD base IRI (`None` = [`json_ld::DEFAULT_BASE_IRI`]).
pub fn serialize_ir_with(ir: &OntologyIR, format: OutputFormat, base_iri: Option<&str>) -> Value {
    match format {
        OutputFormat::PropertyGraph => property_graph::serialize(ir),
        OutputFormat::JsonLd => {
            json_ld::serialize_with_base(ir, base_iri.unwrap_or(json_ld::DEFAULT_BASE_IRI))
        }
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

/// Consuming variant of [`serialize_ir_bytes`] that drops `entities` and `relations`
/// progressively as they are serialized to minimize peak heap usage.
pub fn serialize_ir_bytes_consuming(ir: OntologyIR, format: OutputFormat) -> Vec<u8> {
    serialize_ir_bytes_consuming_with(ir, format, None)
}

/// [`serialize_ir_bytes_consuming`] with the JSON-LD base IRI.
pub fn serialize_ir_bytes_consuming_with(
    ir: OntologyIR,
    format: OutputFormat,
    base_iri: Option<&str>,
) -> Vec<u8> {
    match format {
        OutputFormat::PropertyGraph => property_graph::to_vec_consuming(ir),
        other => serde_json::to_vec(&serialize_ir_with(&ir, other, base_iri)).unwrap_or_default(),
    }
}
