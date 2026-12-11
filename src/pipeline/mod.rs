pub mod backbone;
pub mod grounded_v10;
pub mod grounded_v11;
pub mod grounded_v12;
pub mod grounded_v13;
pub mod grounded_v14;
pub mod grounded_v15;
pub mod grounded_v16;
pub mod grounded_v17;
pub mod grounded_v2;
pub mod grounded_v3;
pub mod grounded_v4;
pub mod grounded_v5;
pub mod grounded_v6;
pub mod grounded_v7;
pub mod grounded_v8;
pub mod grounded_v9;
pub mod map_reduce_v1;
pub mod resolver;
pub mod schema_driven;
pub mod validator;

use async_trait::async_trait;
use std::collections::HashMap;
use std::sync::Arc;
use tokio::sync::Semaphore;

use crate::error::{EngineError, Result};
use crate::ir::{Entity, OntologyIR, Relation};
use crate::metrics::EngineMetrics;
use crate::pipeline::validator::ValidationViolation;
use crate::preprocess::{MultimodalChunk, PreprocessedInput};
use crate::provider::ModelProvider;
use crate::schema::{ExtractionOptions, OntologySchema, SchemaMode};

#[derive(Clone)]
pub struct PipelineContext {
    pub provider: Arc<dyn ModelProvider>,
    pub ai_semaphore: Arc<Semaphore>,
    pub metrics: Arc<EngineMetrics>,
    pub filename: String,
}

#[async_trait]
pub trait ExtractionStrategy: Send + Sync {
    fn name(&self) -> &str;

    async fn extract(
        &self,
        input: &PreprocessedInput,
        options: &ExtractionOptions,
        ctx: &PipelineContext,
    ) -> Result<OntologyIR>;

    /// Optional fast path that serializes directly to JSON bytes without materializing
    /// an intermediate `OntologyIR` (`BTreeMap`s + `Vec<Entity>` + `Vec<Relation>`).
    /// Returns `Ok(None)` to fall back to [`extract`] + serializer.
    async fn extract_json_direct(
        &self,
        _input: &PreprocessedInput,
        _options: &ExtractionOptions,
        _ctx: &PipelineContext,
    ) -> Result<Option<Vec<u8>>> {
        Ok(None)
    }
}

impl PipelineContext {
    /// `--offline` parses tables only. When a document mixes tables with prose (a title,
    /// a caption, a paragraph), the prose would need a model: skip it with a warning and
    /// keep the table facts instead of failing the whole file. `prose_chars` is the
    /// residual prose length; a document with no tables still fails on the model call.
    pub fn skip_prose_offline(&self, strategy: &str, prose_chars: usize) -> bool {
        let offline = self.provider.name() == crate::provider::offline::OFFLINE_PROVIDER;
        if offline && prose_chars > 0 {
            tracing::warn!(
                strategy,
                file = %self.filename,
                prose_chars,
                "offline: skipped prose next to tables; returning table facts only"
            );
        }
        offline
    }
}

// Modular stage traits for independent stage replacement and benchmarking
#[async_trait]
pub trait SchemaInducer: Send + Sync {
    async fn induce_schema(
        &self,
        sample_chunks: &[MultimodalChunk],
        ctx: &PipelineContext,
        model_override: Option<&str>,
    ) -> Result<OntologySchema>;
}

pub trait EntityResolver: Send + Sync {
    fn resolve(
        &self,
        entities: Vec<Entity>,
        relations: Vec<Relation>,
    ) -> (Vec<Entity>, Vec<Relation>);
}

pub trait SchemaValidator: Send + Sync {
    fn validate(
        &self,
        schema: &OntologySchema,
        mode: SchemaMode,
        entities: &[Entity],
        relations: &[Relation],
    ) -> Vec<ValidationViolation>;
}

pub struct DefaultEntityResolver;

impl EntityResolver for DefaultEntityResolver {
    fn resolve(
        &self,
        entities: Vec<Entity>,
        relations: Vec<Relation>,
    ) -> (Vec<Entity>, Vec<Relation>) {
        resolver::resolve_entities_and_relations(entities, relations)
    }
}

pub struct DefaultSchemaValidator;

impl SchemaValidator for DefaultSchemaValidator {
    fn validate(
        &self,
        schema: &OntologySchema,
        mode: SchemaMode,
        entities: &[Entity],
        relations: &[Relation],
    ) -> Vec<ValidationViolation> {
        validator::validate_graph(schema, mode, entities, relations)
    }
}

/// The strategy a request gets when it names none. `scripts/next_version.sh promote`
/// moves it to a new version only after that version beats it on both benchmarks.
pub const DEFAULT_STRATEGY: &str = "grounded_v17";

pub struct StrategyRegistry {
    strategies: HashMap<String, Arc<dyn ExtractionStrategy>>,
    default_name: String,
}

impl Default for StrategyRegistry {
    fn default() -> Self {
        let mut reg = Self {
            strategies: HashMap::new(),
            default_name: DEFAULT_STRATEGY.to_string(),
        };
        reg.register(Arc::new(map_reduce_v1::MapReduceV1Strategy::default()));
        reg.register(Arc::new(grounded_v2::GroundedV2Strategy::default()));
        reg.register(Arc::new(grounded_v3::GroundedV3Strategy::default()));
        reg.register(Arc::new(grounded_v4::GroundedV4Strategy::default()));
        reg.register(Arc::new(grounded_v5::GroundedV5Strategy::default()));
        reg.register(Arc::new(grounded_v6::GroundedV6Strategy::default()));
        reg.register(Arc::new(grounded_v7::GroundedV7Strategy::default()));
        reg.register(Arc::new(grounded_v8::GroundedV8Strategy::default()));
        reg.register(Arc::new(grounded_v9::GroundedV9Strategy::default()));
        reg.register(Arc::new(grounded_v10::GroundedV10Strategy::default()));
        reg.register(Arc::new(grounded_v11::GroundedV11Strategy::default()));
        reg.register(Arc::new(grounded_v12::GroundedV12Strategy::default()));
        reg.register(Arc::new(grounded_v13::GroundedV13Strategy::default()));
        reg.register(Arc::new(grounded_v14::GroundedV14Strategy::default()));
        reg.register(Arc::new(grounded_v15::GroundedV15Strategy::default()));
        reg.register(Arc::new(grounded_v16::GroundedV16Strategy::default()));
        reg.register(Arc::new(grounded_v17::GroundedV17Strategy::default()));
        reg
    }
}

impl StrategyRegistry {
    pub fn register(&mut self, strategy: Arc<dyn ExtractionStrategy>) {
        self.strategies
            .insert(strategy.name().to_string(), strategy);
    }

    pub fn get(&self, name: &str) -> Result<Arc<dyn ExtractionStrategy>> {
        let key = if name.trim().is_empty() {
            &self.default_name
        } else {
            name
        };
        self.strategies
            .get(key)
            .cloned()
            .ok_or_else(|| EngineError::BadRequest(format!("unknown extraction_strategy: '{key}'")))
    }
}
