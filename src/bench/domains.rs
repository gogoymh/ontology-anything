//! Domain benchmark: user schemas from five domains (contracts, orders and products,
//! research papers, medical records, meeting notes), scored on self-authored gold.
//!
//! The public benchmark measures one schema (`Person`/`Organization`/`Location`). Users
//! bring their own, so this suite runs the path a user schema takes (the default
//! strategy, which routes any non-benchmark schema to the schema-driven path) on five
//! domain schemas and scores it against hand-written gold under `datasets/domains/`.
//!
//! Real model responses are recorded once (`ontology_bench --domains --live`) into
//! `datasets/domains/cassettes` and replayed with no network after that. The score the
//! code had before the schema-driven path was tuned is frozen in
//! `datasets/domains/baseline.json`; `tests/domain_bench.rs` replays the current code and
//! checks it against that baseline and against the published `docs/domain-bench.json`.

use futures::stream::{self, StreamExt};
use serde::{Deserialize, Serialize};
use serde_json::Value;
use std::collections::HashMap;
use std::path::{Path, PathBuf};
use std::sync::Arc;
use std::time::Instant;
use tracing::{info, warn};

use crate::api::OntologyEngine;
use crate::bench::accuracy::{score, DocOutput, OutEntity, OutRelation, Prf};
use crate::bench::fixtures::FixtureProvider;
use crate::bench::gold::{LoadedSplit, SplitPurpose};
use crate::config::EngineConfig;
use crate::error::{EngineError, Result};
use crate::provider::cassette::{CassetteMode, CassetteProvider};
use crate::provider::openrouter::OpenRouterProvider;
use crate::provider::ModelProvider;
use crate::schema::{ExtractionOptions, OutputFormat, ProviderOptions, SchemaMode};

pub const DEFAULT_MANIFEST: &str = "datasets/domains/manifest.json";
pub const RESULTS_PATH: &str = "docs/domain-bench.json";

/// Documents extracted at once (the engine admits 8 requests at a time).
const PARALLEL_DOCS: usize = 6;

#[derive(Debug, Clone, Deserialize)]
pub struct SuiteManifest {
    pub name: String,
    pub version: String,
    pub about: String,
    pub model: String,
    /// Strategy the suite runs; empty = the engine default.
    #[serde(default)]
    pub strategy: String,
    pub split: String,
    pub cassettes: String,
    pub baseline: String,
    pub domains: Vec<DomainSpec>,
    /// Hand-written stand-in answers ([`crate::bench::fixtures`]) used on replay while
    /// the suite has no recorded responses.
    #[serde(default)]
    pub fixtures: Option<String>,
}

#[derive(Debug, Clone, Deserialize)]
pub struct DomainSpec {
    pub id: String,
    pub title: String,
    pub manifest: String,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DomainRow {
    pub id: String,
    pub title: String,
    pub docs: usize,
    pub gold_entities: usize,
    pub gold_relations: usize,
    pub entities: Prf,
    pub relations: Prf,
    pub output_facts: usize,
    pub unsupported: usize,
    pub ufr: f64,
    pub ai_calls: u64,
    pub cost_usd: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct DomainReport {
    pub suite: String,
    pub model: String,
    pub strategy: String,
    pub domains: Vec<DomainRow>,
    /// Mean of the five domains' relation F1.
    pub mean_relation_f1: f64,
    /// Mean of the five domains' entity F1.
    pub mean_entity_f1: f64,
    /// Unsupported output facts over all output facts, pooled over every document.
    pub ufr: f64,
    /// Commit the numbers were measured on (baseline only).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub measured_at: Option<String>,
    #[serde(skip)]
    pub cassette_misses: usize,
    #[serde(skip)]
    pub errors: Vec<String>,
    /// True when the run used scripted fixture answers instead of recorded responses:
    /// a plumbing check, not a model measurement.
    #[serde(default, skip_serializing_if = "std::ops::Not::not")]
    pub fixture: bool,
}

fn round6(v: f64) -> f64 {
    (v * 1e6).round() / 1e6
}

fn round_prf(p: Prf) -> Prf {
    Prf {
        precision: round6(p.precision),
        recall: round6(p.recall),
        f1: round6(p.f1),
        ..p
    }
}

pub fn load_manifest(path: &Path) -> Result<SuiteManifest> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| EngineError::Config(format!("read {}: {e}", path.display())))?;
    serde_json::from_str(&raw)
        .map_err(|e| EngineError::Config(format!("parse {}: {e}", path.display())))
}

pub fn load_report(path: &Path) -> Result<DomainReport> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| EngineError::Config(format!("read {}: {e}", path.display())))?;
    serde_json::from_str(&raw)
        .map_err(|e| EngineError::Config(format!("parse {}: {e}", path.display())))
}

/// Output of one document as benchmark labels (types are the domain schema's own).
fn to_doc_output(id: &str, v: &Value) -> DocOutput {
    let mut by_id: HashMap<&str, OutEntity> = HashMap::new();
    let mut entities = Vec::new();
    for e in v["entities"].as_array().into_iter().flatten() {
        let oe = OutEntity {
            ty: e["type"].as_str().unwrap_or_default().to_string(),
            name: e["properties"]["name"]
                .as_str()
                .map(str::to_string)
                .unwrap_or_else(|| e["id"].as_str().unwrap_or_default().to_string()),
            aliases: e["aliases"]
                .as_array()
                .into_iter()
                .flatten()
                .filter_map(|a| a.as_str().map(str::to_string))
                .collect(),
            confidence: e["confidence"].as_f64().map(|c| c as f32),
        };
        if let Some(i) = e["id"].as_str() {
            by_id.insert(i, oe.clone());
        }
        entities.push(oe);
    }
    let relations = v["relations"]
        .as_array()
        .into_iter()
        .flatten()
        .filter_map(|r| {
            Some(OutRelation {
                ty: r["type"].as_str()?.to_string(),
                source: by_id.get(r["source_id"].as_str()?)?.clone(),
                target: by_id.get(r["target_id"].as_str()?)?.clone(),
                confidence: r["confidence"].as_f64().map(|c| c as f32),
            })
        })
        .collect();
    DocOutput {
        doc_id: id.to_string(),
        entities,
        relations,
    }
}

/// Runs every domain through the engine on recorded (or, with `Record`, live) responses
/// and scores it. `root` is the folder the manifest's paths are relative to.
pub async fn run(manifest_path: &Path, mode: CassetteMode) -> Result<DomainReport> {
    run_with(manifest_path, mode, "").await
}

/// [`run`] with another evidence verifier (`exact`, `fuzzy`, `off`; empty = default).
/// The verifier runs after the models, so every verifier replays the same responses.
pub async fn run_with(
    manifest_path: &Path,
    mode: CassetteMode,
    verifier: &str,
) -> Result<DomainReport> {
    let m = load_manifest(manifest_path)?;
    let root = manifest_path
        .parent()
        .unwrap_or(Path::new("."))
        .to_path_buf();
    let live = matches!(mode, CassetteMode::Record { .. });

    let mut cfg = EngineConfig::default();
    cfg.cache.max_entries = 0;
    cfg.provider.openrouter.timeout_secs = if live { 90 } else { 180 };
    let inner: Arc<dyn ModelProvider> =
        Arc::new(OpenRouterProvider::new(cfg.provider.openrouter.clone())?);
    let provider = Arc::new(
        CassetteProvider::new(root.join(&m.cassettes), mode, inner).with_simulated_latency(false),
    );
    let engine = Arc::new(OntologyEngine::new(cfg)?);
    // A suite with nothing recorded yet replays its scripted fixture answers instead.
    let recorded = std::fs::read_dir(root.join(&m.cassettes))
        .map(|d| {
            d.filter_map(|e| e.ok())
                .any(|e| e.path().extension().is_some_and(|x| x == "json"))
        })
        .unwrap_or(false);
    let fixture = match (&m.fixtures, live || recorded) {
        (Some(f), false) => Some(Arc::new(FixtureProvider::load(&root.join(f))?)),
        _ => None,
    };
    match &fixture {
        Some(f) => {
            warn!(suite = %m.name, "no recorded responses; scoring scripted fixture answers (not a model measurement)");
            engine.register_provider(f.clone(), true);
        }
        None => engine.register_provider(provider.clone(), true),
    }

    let mut report = DomainReport {
        suite: m.name.clone(),
        model: m.model.clone(),
        fixture: fixture.is_some(),
        strategy: if m.strategy.is_empty() {
            crate::pipeline::DEFAULT_STRATEGY.to_string()
        } else {
            m.strategy.clone()
        },
        ..Default::default()
    };
    let (mut facts, mut unsupported) = (0usize, 0usize);
    for d in &m.domains {
        let started = Instant::now();
        let split = LoadedSplit::load(&root.join(&d.manifest), &m.split, SplitPurpose::Verdict)?;
        let opts = ExtractionOptions {
            schema_mode: SchemaMode::Strict,
            output_format: OutputFormat::PropertyGraph,
            extraction_strategy: m.strategy.clone(),
            provider: Some(ProviderOptions {
                name: None,
                model: Some(m.model.clone()),
            }),
            ontology_schema: Some(split.schema.clone()),
            verifier: verifier.to_string(),
            ..ExtractionOptions::for_request()
        };
        let outs: Vec<(String, std::result::Result<Value, String>)> =
            stream::iter(split.split.docs.iter())
                .map(|doc| {
                    let engine = engine.clone();
                    let opts = opts.clone();
                    let path = split.doc_path(doc);
                    async move {
                        let res = match std::fs::read(&path) {
                            Err(e) => Err(format!("read {}: {e}", path.display())),
                            Ok(bytes) => {
                                let name = Path::new(&doc.file)
                                    .file_name()
                                    .and_then(|s| s.to_str())
                                    .unwrap_or("doc")
                                    .to_string();
                                engine
                                    .extract_sync_json(
                                        &bytes,
                                        name,
                                        Some(doc.content_type.clone()),
                                        opts,
                                    )
                                    .await
                                    .map_err(|e| e.to_string())
                                    .and_then(|b| {
                                        serde_json::from_slice::<Value>(&b)
                                            .map_err(|e| e.to_string())
                                    })
                            }
                        };
                        (doc.id.clone(), res)
                    }
                })
                .buffered(PARALLEL_DOCS)
                .collect()
                .await;
        let mut doc_outs = Vec::new();
        let mut held: Vec<Value> = Vec::new();
        for (id, res) in outs {
            match res {
                Ok(v) => {
                    held.push(serde_json::json!({"doc": id, "held": v["held"]}));
                    doc_outs.push(to_doc_output(&id, &v))
                }
                Err(e) => {
                    warn!(domain = %d.id, doc = %id, error = %e, "domain bench document failed");
                    report.errors.push(format!("{}/{id}: {e}", d.id));
                }
            }
        }
        let refs: Vec<String> = split
            .split
            .docs
            .iter()
            .map(|g| split.reference_text(g))
            .collect::<Result<_>>()?;
        let s = score(&split.split.docs, &refs, &doc_outs);
        // Per-fact diffs for error analysis, written only where the caller asks (a scratch
        // folder), never into the checkout.
        if let Some(dir) = std::env::var_os("ONTOLOGY_DOMAIN_DIFFS") {
            let path = Path::new(&dir).join(format!("{}.json", d.id));
            let body = serde_json::json!({"diffs": s.diffs, "outputs": doc_outs, "held": held});
            match std::fs::write(&path, serde_json::to_vec_pretty(&body).unwrap_or_default()) {
                Ok(()) => info!(path = %path.display(), "domain diffs written"),
                Err(e) => warn!(path = %path.display(), error = %e, "domain diffs not written"),
            }
        }
        let usage = provider.take_usage();
        report.cassette_misses += usage.misses.len();
        facts += s.output_facts;
        unsupported += s.unsupported;
        let row = DomainRow {
            id: d.id.clone(),
            title: d.title.clone(),
            docs: split.split.docs.len(),
            gold_entities: split.split.docs.iter().map(|g| g.entities.len()).sum(),
            gold_relations: split.split.docs.iter().map(|g| g.relations.len()).sum(),
            entities: round_prf(s.entities),
            relations: round_prf(s.relations),
            output_facts: s.output_facts,
            unsupported: s.unsupported,
            ufr: round6(s.ufr),
            ai_calls: usage.calls,
            cost_usd: round6(usage.cost_usd),
        };
        info!(
            domain = %row.id,
            docs = row.docs,
            entity_f1 = row.entities.f1,
            relation_f1 = row.relations.f1,
            ufr = row.ufr,
            calls = row.ai_calls,
            misses = usage.misses.len(),
            elapsed_ms = started.elapsed().as_millis() as u64,
            "domain scored"
        );
        report.domains.push(row);
    }
    let n = report.domains.len().max(1) as f64;
    report.mean_relation_f1 =
        round6(report.domains.iter().map(|r| r.relations.f1).sum::<f64>() / n);
    report.mean_entity_f1 = round6(report.domains.iter().map(|r| r.entities.f1).sum::<f64>() / n);
    report.ufr = round6(if facts == 0 {
        0.0
    } else {
        unsupported as f64 / facts as f64
    });
    info!(
        mean_relation_f1 = report.mean_relation_f1,
        mean_entity_f1 = report.mean_entity_f1,
        ufr = report.ufr,
        misses = report.cassette_misses,
        errors = report.errors.len(),
        "domain bench finished"
    );
    Ok(report)
}

/// Path of the baseline file named by the manifest.
pub fn baseline_path(manifest_path: &Path) -> Result<PathBuf> {
    let m = load_manifest(manifest_path)?;
    Ok(manifest_path
        .parent()
        .unwrap_or(Path::new("."))
        .join(m.baseline))
}

/// One line per domain plus the mean, for terminals and test logs.
pub fn render(r: &DomainReport) -> String {
    let mut s = format!(
        "{:<10} {:>4} {:>6} {:>6} {:>8} {:>8} {:>7}\n",
        "domain", "docs", "gold_e", "gold_r", "ent_f1", "rel_f1", "ufr"
    );
    for d in &r.domains {
        s.push_str(&format!(
            "{:<10} {:>4} {:>6} {:>6} {:>8.3} {:>8.3} {:>7.3}\n",
            d.id, d.docs, d.gold_entities, d.gold_relations, d.entities.f1, d.relations.f1, d.ufr
        ));
    }
    s.push_str(&format!(
        "{:<10} {:>4} {:>6} {:>6} {:>8.3} {:>8.3} {:>7.3}\n",
        "mean", "", "", "", r.mean_entity_f1, r.mean_relation_f1, r.ufr
    ));
    s
}
