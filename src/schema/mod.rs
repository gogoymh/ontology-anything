use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, HashSet};

use crate::error::{EngineError, Result};

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum SchemaMode {
    Strict,
    #[default]
    Hybrid,
    Auto,
}

impl SchemaMode {
    pub fn as_str(&self) -> &'static str {
        match self {
            SchemaMode::Strict => "strict",
            SchemaMode::Hybrid => "hybrid",
            SchemaMode::Auto => "auto",
        }
    }
}

#[derive(Debug, Clone, Copy, PartialEq, Eq, Hash, Serialize, Deserialize, Default)]
#[serde(rename_all = "snake_case")]
pub enum OutputFormat {
    #[default]
    PropertyGraph,
    JsonLd,
    AutoOntologyMcp,
}

impl OutputFormat {
    pub fn as_str(&self) -> &'static str {
        match self {
            OutputFormat::PropertyGraph => "property_graph",
            OutputFormat::JsonLd => "json_ld",
            OutputFormat::AutoOntologyMcp => "auto_ontology_mcp",
        }
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default)]
pub struct ProviderOptions {
    pub name: Option<String>,
    pub model: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(default)]
pub struct ExtractionOptions {
    pub schema_mode: SchemaMode,
    pub output_format: OutputFormat,
    pub extraction_strategy: String,
    pub provider: Option<ProviderOptions>,
    pub ontology_schema: Option<OntologySchema>,
    pub source_title: Option<String>,
    pub source_author: Option<String>,
}

impl Default for ExtractionOptions {
    fn default() -> Self {
        Self {
            schema_mode: SchemaMode::Auto,
            output_format: OutputFormat::PropertyGraph,
            extraction_strategy: crate::pipeline::DEFAULT_STRATEGY.to_string(),
            provider: None,
            ontology_schema: None,
            source_title: None,
            source_author: None,
        }
    }
}

impl ExtractionOptions {
    pub fn validate(&self) -> Result<()> {
        match self.schema_mode {
            SchemaMode::Strict | SchemaMode::Hybrid => {
                let schema = self.ontology_schema.as_ref().ok_or_else(|| {
                    EngineError::InvalidSchema(format!(
                        "ontology_schema is required when schema_mode is '{}'",
                        self.schema_mode.as_str()
                    ))
                })?;
                schema.validate()?;
            }
            SchemaMode::Auto => {
                if let Some(ref schema) = self.ontology_schema {
                    schema.validate()?;
                }
            }
        }
        Ok(())
    }
}

#[derive(Debug, Clone, Serialize, Deserialize, Default, PartialEq)]
pub struct OntologySchema {
    #[serde(default)]
    pub entity_types: Vec<EntityTypeDef>,
    #[serde(default)]
    pub relation_types: Vec<RelationTypeDef>,
    #[serde(default)]
    pub constraints: Vec<SchemaConstraint>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct EntityTypeDef {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub properties: BTreeMap<String, PropertyDef>,
    #[serde(default)]
    pub keys: Vec<String>,
    #[serde(default)]
    pub synonyms: Vec<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct PropertyDef {
    #[serde(rename = "type")]
    pub prop_type: String,
    #[serde(default)]
    pub required: bool,
    #[serde(default)]
    pub description: Option<String>,
    #[serde(default)]
    pub enum_values: Option<Vec<String>>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct RelationTypeDef {
    pub name: String,
    #[serde(default)]
    pub description: Option<String>,
    pub source: String,
    pub target: String,
    #[serde(default)]
    pub properties: BTreeMap<String, PropertyDef>,
    #[serde(default)]
    pub cardinality: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize, PartialEq)]
pub struct SchemaConstraint {
    pub kind: String,
    pub target: String,
    #[serde(default)]
    pub params: Value,
}

impl OntologySchema {
    pub fn validate(&self) -> Result<()> {
        if self.entity_types.is_empty() {
            return Err(EngineError::InvalidSchema(
                "ontology_schema.entity_types must not be empty".to_string(),
            ));
        }

        let mut entity_names = HashSet::new();
        for et in &self.entity_types {
            let trimmed = et.name.trim();
            if trimmed.is_empty() {
                return Err(EngineError::InvalidSchema(
                    "entity type name must not be empty".to_string(),
                ));
            }
            if !entity_names.insert(trimmed.to_string()) {
                return Err(EngineError::InvalidSchema(format!(
                    "duplicate entity type: '{}'",
                    trimmed
                )));
            }
            for (prop_name, prop_def) in &et.properties {
                if prop_name.trim().is_empty() {
                    return Err(EngineError::InvalidSchema(format!(
                        "empty property name in entity type '{}'",
                        et.name
                    )));
                }
                if !is_valid_property_type(&prop_def.prop_type) {
                    return Err(EngineError::InvalidSchema(format!(
                        "unsupported property type '{}' on '{}.{}'",
                        prop_def.prop_type, et.name, prop_name
                    )));
                }
            }
        }

        let mut rel_names = HashSet::new();
        for rt in &self.relation_types {
            let trimmed = rt.name.trim();
            if trimmed.is_empty() {
                return Err(EngineError::InvalidSchema(
                    "relation type name must not be empty".to_string(),
                ));
            }
            if !rel_names.insert(trimmed.to_string()) {
                return Err(EngineError::InvalidSchema(format!(
                    "duplicate relation type: '{}'",
                    trimmed
                )));
            }
            if rt.source != "*" && !entity_names.contains(rt.source.as_str()) {
                return Err(EngineError::InvalidSchema(format!(
                    "relation '{}' references unknown source entity type '{}'",
                    rt.name, rt.source
                )));
            }
            if rt.target != "*" && !entity_names.contains(rt.target.as_str()) {
                return Err(EngineError::InvalidSchema(format!(
                    "relation '{}' references unknown target entity type '{}'",
                    rt.name, rt.target
                )));
            }
        }

        Ok(())
    }

    pub fn canonical_hash(&self) -> String {
        let bytes = serde_json::to_vec(self).unwrap_or_default();
        blake3::hash(&bytes).to_hex().to_string()
    }

    /// Compiles this ontology schema into a JSON Schema suitable for Structured Output requests.
    pub fn compile_json_schema(&self, mode: SchemaMode) -> Value {
        let entity_type_names: Vec<Value> = self
            .entity_types
            .iter()
            .map(|e| Value::String(e.name.clone()))
            .collect();
        let relation_type_names: Vec<Value> = self
            .relation_types
            .iter()
            .map(|r| Value::String(r.name.clone()))
            .collect();

        let entity_type_schema = if mode == SchemaMode::Strict && !entity_type_names.is_empty() {
            json!({ "type": "string", "enum": entity_type_names })
        } else {
            json!({ "type": "string" })
        };

        let relation_type_schema = if mode == SchemaMode::Strict && !relation_type_names.is_empty()
        {
            json!({ "type": "string", "enum": relation_type_names })
        } else {
            json!({ "type": "string" })
        };

        let mut root_props = serde_json::Map::new();
        root_props.insert(
            "entities".to_string(),
            json!({
                "type": "array",
                "items": {
                    "type": "object",
                    "required": ["id", "type", "properties"],
                    "properties": {
                        "id": { "type": "string" },
                        "type": entity_type_schema,
                        "properties": { "type": "object" },
                        "aliases": { "type": "array", "items": { "type": "string" } },
                        "evidence": { "type": "string" }
                    }
                }
            }),
        );
        root_props.insert(
            "relations".to_string(),
            json!({
                "type": "array",
                "items": {
                    "type": "object",
                    "required": ["type", "source_id", "target_id"],
                    "properties": {
                        "id": { "type": "string" },
                        "type": relation_type_schema,
                        "source_id": { "type": "string" },
                        "target_id": { "type": "string" },
                        "properties": { "type": "object" },
                        "evidence": { "type": "string" }
                    }
                }
            }),
        );

        if mode == SchemaMode::Hybrid {
            root_props.insert(
                "proposed_extensions".to_string(),
                json!({
                    "type": "object",
                    "properties": {
                        "entity_types": { "type": "array" },
                        "relation_types": { "type": "array" }
                    }
                }),
            );
        }

        json!({
            "type": "object",
            "required": ["entities", "relations"],
            "properties": Value::Object(root_props)
        })
    }
}

pub fn is_valid_property_type(t: &str) -> bool {
    if let Some(target) = t.strip_prefix("ref:") {
        return !target.trim().is_empty();
    }
    matches!(
        t.to_lowercase().as_str(),
        "string"
            | "text"
            | "integer"
            | "int"
            | "number"
            | "float"
            | "boolean"
            | "bool"
            | "date"
            | "datetime"
            | "array"
            | "object"
    )
}
