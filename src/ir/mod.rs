use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::BTreeMap;

use crate::schema::{OntologySchema, SchemaMode};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize)]
#[serde(rename_all = "snake_case")]
pub enum Modality {
    Text,
    Image,
    Audio,
    Video,
}

impl Modality {
    pub fn as_str(&self) -> &'static str {
        match self {
            Modality::Text => "text",
            Modality::Image => "image",
            Modality::Audio => "audio",
            Modality::Video => "video",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct Provenance {
    pub modality: Modality,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub chunk_id: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub char_start: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub char_end: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frame_index: Option<usize>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub evidence: Option<String>,
}

impl Provenance {
    pub fn to_locator(&self) -> String {
        if let Some(start_ms) = self.start_ms {
            let start_s = format_timestamp(start_ms);
            if let Some(end_ms) = self.end_ms {
                if end_ms > start_ms {
                    return format!("{start_s}-{}", format_timestamp(end_ms));
                }
            }
            return start_s;
        }
        if let Some(frame) = self.frame_index {
            return format!("frame {frame}");
        }
        if let (Some(s), Some(e)) = (self.char_start, self.char_end) {
            return format!("chars {s}-{e}");
        }
        if let Some(cid) = self.chunk_id {
            return format!("chunk {cid}");
        }
        self.modality.as_str().to_string()
    }
}

pub fn format_timestamp(ms: u64) -> String {
    let total_secs = ms / 1000;
    let hours = total_secs / 3600;
    let mins = (total_secs % 3600) / 60;
    let secs = total_secs % 60;
    format!("{hours:02}:{mins:02}:{secs:02}")
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Entity {
    pub id: String,
    #[serde(rename = "type")]
    pub entity_type: String,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub aliases: Vec<String>,
    #[serde(default)]
    pub provenance: Vec<Provenance>,
}

impl Entity {
    pub fn display_name(&self) -> Option<String> {
        for key in ["name", "title", "label", "id"] {
            if let Some(Value::String(s)) = self.properties.get(key) {
                if !s.trim().is_empty() {
                    return Some(s.clone());
                }
            }
        }
        None
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Relation {
    pub id: String,
    #[serde(rename = "type")]
    pub relation_type: String,
    pub source_id: String,
    pub target_id: String,
    #[serde(default)]
    pub properties: BTreeMap<String, Value>,
    #[serde(default)]
    pub provenance: Vec<Provenance>,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProposedExtensions {
    #[serde(default)]
    pub entity_types: Vec<ProposedEntityType>,
    #[serde(default)]
    pub relation_types: Vec<ProposedRelationType>,
}

impl ProposedExtensions {
    pub fn is_empty(&self) -> bool {
        self.entity_types.is_empty() && self.relation_types.is_empty()
    }
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposedEntityType {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub suggested_entities: Vec<Value>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ProposedRelationType {
    pub name: String,
    pub source: String,
    pub target: String,
    #[serde(default)]
    pub description: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct ExtractionMeta {
    pub input_modality: Modality,
    pub schema_mode: SchemaMode,
    pub extraction_strategy: String,
    pub cache_hit: bool,
    pub provider: String,
    pub model_used: String,
    pub elapsed_ms: u64,
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct SourceMetadata {
    pub title: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub author: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub published_on: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub summary: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct Passage {
    pub text: String,
    pub kind: String,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub heading: Option<String>,
    pub locator: String,
    #[serde(default)]
    pub terms: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GlossaryItem {
    pub name: String,
    pub definition: String,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct OntologyIR {
    pub meta: ExtractionMeta,
    pub schema: OntologySchema,
    pub entities: Vec<Entity>,
    pub relations: Vec<Relation>,
    #[serde(default)]
    pub proposed_extensions: ProposedExtensions,
    #[serde(default)]
    pub source: SourceMetadata,
    #[serde(default)]
    pub passages: Vec<Passage>,
    #[serde(default)]
    pub glossary: Vec<GlossaryItem>,
}
