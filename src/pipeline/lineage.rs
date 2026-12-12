//! Per-fact lineage: which file, algorithm, models and check each fact comes from.
//! Stamped by the engine on each document part right after its strategy ran, so a fact
//! read from a chart image names the vision model and a table row the symbolic parser.

use crate::ir::{FactLineage, Modality, OntologyIR, Provenance};

/// Lineage of a run before the per-fact check is known.
pub fn base(source_blake3: &str, strategy: &str, models: Vec<String>) -> FactLineage {
    FactLineage {
        source_blake3: source_blake3.to_string(),
        strategy: strategy.to_string(),
        models,
        accepted_by: String::new(),
    }
}

fn accepted_by(prov: &[Provenance], deterministic: bool, decision: bool) -> &'static str {
    if deterministic {
        return "symbolic_parser";
    }
    if prov.iter().any(|p| p.verified == Some(true)) {
        return "exact_quote_verifier";
    }
    match prov.first().map(|p| p.modality) {
        Some(Modality::Image) => "vision_model",
        Some(Modality::Audio) | Some(Modality::Video) => "media_model",
        _ if decision => "decision_model",
        _ => "model",
    }
}

/// Sets `lineage` on every fact of one part that has none. `used` holds the models that
/// answered while the part was extracted and whether a decision model was among them;
/// `deterministic` is true for parts read without a model (tables, code, calendars).
pub fn stamp(
    ir: &mut OntologyIR,
    source_blake3: &str,
    strategy: &str,
    used: (Vec<String>, bool),
    deterministic: bool,
) {
    let (mut models, decision) = used;
    if deterministic {
        models = vec![crate::pipeline::deterministic::DETERMINISTIC_MODEL.to_string()];
    } else if models.is_empty() && !ir.meta.model_used.is_empty() {
        models = vec![ir.meta.model_used.clone()];
    }
    let deterministic = deterministic || ir.meta.route.as_deref() == Some("deterministic");
    let b = base(source_blake3, strategy, models);
    for e in &mut ir.entities {
        if e.lineage.is_none() {
            let mut l = b.clone();
            l.accepted_by = accepted_by(&e.provenance, deterministic, decision).into();
            e.lineage = Some(l);
        }
    }
    for r in &mut ir.relations {
        if r.lineage.is_none() {
            let mut l = b.clone();
            l.accepted_by = accepted_by(&r.provenance, deterministic, decision).into();
            r.lineage = Some(l);
        }
    }
}
