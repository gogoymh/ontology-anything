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
