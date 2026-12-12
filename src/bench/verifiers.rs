//! Verifier swap benchmark (`ontology_bench --verifiers`): the same recorded model
//! responses scored under each built-in evidence verifier (`exact`, `fuzzy`, `off`) on
//! the figure set (`datasets/figures`) and the five user-schema domains
//! (`datasets/domains`). Verifiers run after the models, so the comparison costs no model
//! call on replay and isolates what the evidence check alone changes: F1 and the
//! unsupported-fact rate (UFR).

use serde::{Deserialize, Serialize};
use std::path::{Path, PathBuf};
use tracing::info;

use crate::bench::domains::{self, DomainReport};
use crate::error::Result;
use crate::provider::cassette::CassetteMode;

pub const FIGURES_MANIFEST: &str = "datasets/figures/manifest.json";
pub const RESULTS_PATH: &str = "docs/verifier-bench.json";
/// Where `ontology_bench --figures --write-results` stores the figure-set run.
pub const FIGURES_RESULTS_PATH: &str = "docs/figure-bench.json";
/// The built-in verifiers, default first.
pub const VERIFIERS: [&str; 3] = ["exact", "fuzzy", "off"];

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VerifierRow {
    pub suite: String,
    pub verifier: String,
    pub mean_entity_f1: f64,
    pub mean_relation_f1: f64,
    pub ufr: f64,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct VerifierReport {
    pub rows: Vec<VerifierRow>,
    #[serde(skip)]
    pub cassette_misses: usize,
    #[serde(skip)]
    pub errors: Vec<String>,
    /// The `exact` run of each suite, for callers that check more than the table.
    #[serde(skip)]
    pub exact: Vec<DomainReport>,
}

/// The suites the comparison runs, relative to `root` (the checkout).
pub fn default_manifests(root: &Path) -> Vec<PathBuf> {
    vec![
        root.join(FIGURES_MANIFEST),
        root.join(domains::DEFAULT_MANIFEST),
    ]
}

pub async fn run(manifests: &[PathBuf], mode: CassetteMode) -> Result<VerifierReport> {
    let mut report = VerifierReport::default();
    for m in manifests {
        for v in VERIFIERS {
            let r = domains::run_with(m, mode, v).await?;
            info!(
                suite = %r.suite,
                verifier = v,
                entity_f1 = r.mean_entity_f1,
                relation_f1 = r.mean_relation_f1,
                ufr = r.ufr,
                "verifier scored"
            );
            report.cassette_misses += r.cassette_misses;
            report
                .errors
                .extend(r.errors.iter().map(|e| format!("{v}: {e}")));
            report.rows.push(VerifierRow {
                suite: r.suite.clone(),
                verifier: v.to_string(),
                mean_entity_f1: r.mean_entity_f1,
                mean_relation_f1: r.mean_relation_f1,
                ufr: r.ufr,
            });
            if v == "exact" {
                report.exact.push(r);
            }
        }
    }
    Ok(report)
}

pub fn load_report(path: &Path) -> Result<VerifierReport> {
    let raw = std::fs::read_to_string(path)
        .map_err(|e| crate::error::EngineError::Config(format!("read {}: {e}", path.display())))?;
    serde_json::from_str(&raw)
        .map_err(|e| crate::error::EngineError::Config(format!("parse {}: {e}", path.display())))
}

/// One line per suite and verifier.
pub fn render(r: &VerifierReport) -> String {
    let mut s = format!(
        "{:<14} {:<8} {:>8} {:>8} {:>7}\n",
        "suite", "verifier", "ent_f1", "rel_f1", "ufr"
    );
    for row in &r.rows {
        s.push_str(&format!(
            "{:<14} {:<8} {:>8.3} {:>8.3} {:>7.3}\n",
            row.suite, row.verifier, row.mean_entity_f1, row.mean_relation_f1, row.ufr
        ));
    }
    s
}
