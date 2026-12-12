//! ZIP archives and structured inputs (source code, notebooks, chat exports, calendars,
//! contacts, GeoJSON, GPX). An archive's files are read one by one through the normal
//! input path; structured inputs become parts that already carry their facts, so no
//! strategy and no model runs for them.

use std::collections::HashSet;

use tracing::{info, warn};

use crate::config::PreprocessingConfig;
use crate::error::{EngineError, Result};
use crate::ir::{stable_entity_id, stable_relation_id, Entity, Modality, Provenance, Relation};
use crate::preprocess::document::{to_doc, TextPart};
use crate::preprocess::{LocatedInput, Prebuilt, PreprocessedInput};

pub const ZIP_MIME: &str = "application/zip";

/// Where the reader is in a tree of nested archives, and what is left of its limits.
pub struct Walk {
    pub limits: oa_convert::archive::ZipLimits,
    pub budget: oa_convert::archive::Budget,
    pub depth: usize,
}

impl Walk {
    pub fn new() -> Self {
        Self::with_limits(oa_convert::archive::ZipLimits::default())
    }

    pub fn with_limits(limits: oa_convert::archive::ZipLimits) -> Self {
        Walk {
            budget: oa_convert::archive::Budget::new(&limits),
            limits,
            depth: 0,
        }
    }
}

impl Default for Walk {
    fn default() -> Self {
        Self::new()
    }
}

/// Reads a ZIP archive under the default limits; see [`preprocess_zip`].
pub fn preprocess_zip_with(
    data: &[u8],
    limits: oa_convert::archive::ZipLimits,
    cfg: &PreprocessingConfig,
) -> Result<Vec<LocatedInput>> {
    let mut walk = Walk::with_limits(limits);
    preprocess_zip(data, None, cfg, &mut walk)
}

/// Each file of the archive, read as if uploaded alone; its parts name the file. Files
/// that cannot be read are skipped with a warning on the first part.
pub fn preprocess_zip(
    data: &[u8],
    file: Option<&str>,
    cfg: &PreprocessingConfig,
    walk: &mut Walk,
) -> Result<Vec<LocatedInput>> {
    if walk.depth >= walk.limits.max_depth {
        warn!(
            depth = walk.depth,
            file = file.unwrap_or(""),
            "zip refused: nested too deep"
        );
        return Err(EngineError::InvalidMedia(format!(
            "archive nested deeper than {} levels",
            walk.limits.max_depth
        )));
    }
    let unpacked = oa_convert::archive::unpack(data, &walk.limits, &mut walk.budget)
        .map_err(|e| EngineError::InvalidMedia(format!("cannot read zip: {e}")))?;
    let mut warnings = unpacked.skipped;
    let mut parts: Vec<LocatedInput> = Vec::new();
    walk.depth += 1;
    for entry in unpacked.entries {
        // Inside a nested archive, paths start with the archive's own path.
        let path = match file.filter(|_| walk.depth > 1) {
            Some(outer) => format!("{outer}/{}", entry.path),
            None => entry.path.clone(),
        };
        let ct = crate::cli::content_type_for(std::path::Path::new(&entry.path));
        match super::parts_at(&entry.data, ct, Some(&path), cfg, walk) {
            Ok(inner) => {
                for mut p in inner {
                    if p.file.is_none() {
                        p.file = Some(path.clone());
                    }
                    warnings.append(&mut p.warnings);
                    parts.push(p);
                }
            }
            Err(e) => {
                warn!(entry = %path, error = %e, "zip entry skipped");
                warnings.push(format!("zip entry {path} skipped: {e}"));
            }
        }
    }
    walk.depth -= 1;
    info!(
        file = file.unwrap_or(""),
        parts = parts.len(),
        warnings = warnings.len(),
        depth = walk.depth,
        "zip archive preprocessed"
    );
    if parts.is_empty() {
        let why = warnings.first().cloned().unwrap_or_default();
        return Err(EngineError::InvalidMedia(format!(
            "zip has no readable files{}",
            if why.is_empty() {
                String::new()
            } else {
                format!(" ({why})")
            }
        )));
    }
    // Archive-wide warnings travel on the first part only.
    parts[0].warnings = warnings;
    // Titles name files; the archive as a whole has none.
    for p in &mut parts {
        p.title = None;
    }
    Ok(parts)
}

/// A structured input: one part holding its facts, plus a text part for its prose
/// (notebook Markdown cells), which a strategy reads as usual.
pub fn preprocess_structured(
    text: &str,
    kind: oa_convert::Kind,
    file: Option<&str>,
    cfg: &PreprocessingConfig,
) -> Result<Vec<LocatedInput>> {
    let file = file.filter(|f| !f.is_empty());
    let out = oa_convert::structured::extract(text, kind, file)
        .map_err(|e| EngineError::InvalidMedia(format!("cannot read {}: {e}", kind.name())))?;
    let mut parts = Vec::new();
    if !out.graph.is_empty() {
        let prebuilt = prebuilt_from(&out.graph);
        info!(
            kind = kind.name(),
            file = file.unwrap_or(""),
            entities = prebuilt.entities.len(),
            relations = prebuilt.relations.len(),
            "structured facts read without a model"
        );
        let mut part = LocatedInput::new(
            PreprocessedInput {
                modality: Modality::Text,
                detected_mime: kind.mime().to_string(),
                duration_ms: None,
                chunks: Vec::new(),
            },
            None,
        );
        part.prebuilt = Some(prebuilt);
        part.warnings = out.graph.warnings.clone();
        parts.push(part);
    }
    if !out.prose.is_empty() {
        let mut tp = TextPart::new("text/markdown", "\n\n");
        for seg in &out.prose {
            if let Some(t) = seg.as_text() {
                tp.push(t, to_doc(&seg.locator));
            }
        }
        if !tp.is_empty() {
            parts.push(tp.finish(cfg)?);
        }
    }
    if let Some(first) = parts.first_mut() {
        first.title = out.title;
    }
    Ok(parts)
}

/// Graph nodes and edges as entities and relations with stable ids.
pub fn prebuilt_from(g: &oa_convert::Graph) -> Prebuilt {
    let prov = |cites: &[oa_convert::Cite]| -> Vec<Provenance> {
        cites
            .iter()
            .map(|c| {
                let mut p = Provenance::empty(Modality::Text);
                p.evidence = (!c.quote.is_empty()).then(|| c.quote.clone());
                p.verified = Some(true);
                p.doc = to_doc(&c.at);
                p
            })
            .collect()
    };
    let mut ids: std::collections::HashMap<&str, String> = std::collections::HashMap::new();
    let mut used: HashSet<String> = HashSet::new();
    let mut entities = Vec::with_capacity(g.nodes.len());
    for n in &g.nodes {
        let mut id = stable_entity_id(&n.kind, &n.name);
        if !used.insert(id.clone()) {
            // Two different things with one name (two features called `Park`).
            id = stable_entity_id(&n.kind, &format!("{}\u{0}{}", n.name, n.key));
            used.insert(id.clone());
        }
        ids.insert(n.key.as_str(), id.clone());
        let mut properties = std::collections::BTreeMap::new();
        properties.insert("name".to_string(), serde_json::Value::from(n.name.clone()));
        for (k, v) in &n.props {
            properties.entry(k.clone()).or_insert_with(|| v.clone());
        }
        entities.push(Entity {
            lineage: Default::default(),
            id,
            entity_type: n.kind.clone(),
            properties,
            aliases: Vec::new(),
            provenance: prov(&n.cites),
            confidence: Some(1.0),
        });
    }
    let relations = g
        .edges
        .iter()
        .filter_map(|e| {
            let (s, t) = (ids.get(e.from.as_str())?, ids.get(e.to.as_str())?);
            Some(Relation {
                lineage: Default::default(),
                id: stable_relation_id(&e.kind, s, t),
                relation_type: e.kind.clone(),
                source_id: s.clone(),
                target_id: t.clone(),
                properties: e.props.clone(),
                provenance: prov(&e.cites),
                confidence: Some(1.0),
            })
        })
        .collect();
    Prebuilt {
        entities,
        relations,
    }
}
