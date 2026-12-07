//! Gold dataset (`datasets/gold`): dev/test splits with typed, normalized facts and
//! evidence locations. Tuning code must load through `SplitPurpose::Tuning`, which
//! refuses the test split.

use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::path::{Path, PathBuf};

use crate::error::{EngineError, Result};
use crate::schema::OntologySchema;

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct SourceRecord {
    pub id: String,
    pub kind: String,
    pub license: String,
    pub commercial_use: bool,
    #[serde(default)]
    pub tool: Option<String>,
    #[serde(default)]
    pub notes: Option<String>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldManifest {
    pub dataset_name: String,
    pub version: String,
    pub schema: String,
    pub sources: Vec<SourceRecord>,
    /// split name -> gold file, relative to the manifest.
    pub splits: BTreeMap<String, String>,
    /// Minimum documents per category in the test split.
    #[serde(default)]
    pub test_minimums: BTreeMap<String, usize>,
}

#[derive(Debug, Clone, Default, Serialize, Deserialize, PartialEq)]
pub struct EvidenceLoc {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub char_start: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub char_end: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub row: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_ms: Option<u64>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub frame_index: Option<usize>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub bbox: Option<[u32; 4]>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldEntity {
    #[serde(rename = "type")]
    pub ty: String,
    pub name: String,
    /// Normalized natural key (`verify::normalize(name)`).
    pub key: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    pub evidence: EvidenceLoc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldRelation {
    #[serde(rename = "type")]
    pub ty: String,
    pub source: String,
    pub target: String,
    pub evidence: EvidenceLoc,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldDoc {
    pub id: String,
    /// text | structured | image | audio | video
    pub category: String,
    pub file: String,
    pub content_type: String,
    pub source: String,
    /// What the media says or shows, verbatim (spoken script, rendered text). Text
    /// documents leave it empty: their file is the reference.
    #[serde(default)]
    pub reference_text: Option<String>,
    pub entities: Vec<GoldEntity>,
    pub relations: Vec<GoldRelation>,
}

#[derive(Debug, Clone, Serialize, Deserialize)]
pub struct GoldSplit {
    pub split: String,
    pub docs: Vec<GoldDoc>,
}

#[derive(Debug, Clone, Copy, PartialEq, Eq)]
pub enum SplitPurpose {
    /// Threshold / prompt tuning. Only `dev` is allowed.
    Tuning,
    /// Final verdict and baseline freezing.
    Verdict,
}

pub struct LoadedSplit {
    pub manifest: GoldManifest,
    pub split: GoldSplit,
    pub schema: OntologySchema,
    pub base_dir: PathBuf,
}

fn guard(split: &str, path: &Path, purpose: SplitPurpose) -> Result<()> {
    if purpose == SplitPurpose::Tuning {
        let touches_test = split != "dev"
            || path.components().any(|c| c.as_os_str() == "test");
        if touches_test {
            return Err(EngineError::BadRequest(format!(
                "tuning must not read the '{split}' split ({}); use the dev split",
                path.display()
            )));
        }
    }
    Ok(())
}

#[derive(Debug, Clone, Deserialize)]
struct LightGoldDoc {
    pub id: String,
    pub category: String,
    pub file: String,
    pub content_type: String,
    #[serde(default)]
    pub source: String,
}

#[derive(Debug, Clone, Deserialize)]
struct LightGoldSplit {
    pub split: String,
    pub docs: Vec<LightGoldDoc>,
}

impl LoadedSplit {
    /// Loads only document metadata and schema (skipping gold entities/relations)
    /// so extraction workers do not allocate megabytes of unused ground-truth facts.
    pub fn load_inputs(manifest_path: &Path, split: &str, purpose: SplitPurpose) -> Result<Self> {
        guard(split, manifest_path, purpose)?;
        let raw = std::fs::read(manifest_path)
            .map_err(|e| EngineError::Config(format!("read gold manifest {}: {e}", manifest_path.display())))?;
        let manifest: GoldManifest = serde_json::from_slice(&raw)
            .map_err(|e| EngineError::Config(format!("parse gold manifest: {e}")))?;
        let base_dir = manifest_path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let rel = manifest
            .splits
            .get(split)
            .ok_or_else(|| EngineError::BadRequest(format!("gold split '{split}' not in manifest")))?;
        let split_path = base_dir.join(rel);
        guard(split, &split_path, purpose)?;
        let split_raw = std::fs::read(&split_path)
            .map_err(|e| EngineError::Config(format!("read gold split {}: {e}", split_path.display())))?;
        let light: LightGoldSplit = serde_json::from_slice(&split_raw)
            .map_err(|e| EngineError::Config(format!("parse gold split: {e}")))?;
        let schema_raw = std::fs::read(base_dir.join(&manifest.schema))
            .map_err(|e| EngineError::Config(format!("read gold schema: {e}")))?;
        let schema: OntologySchema = serde_json::from_slice(&schema_raw)
            .map_err(|e| EngineError::Config(format!("parse gold schema: {e}")))?;
        schema.validate()?;
        let split_data = GoldSplit {
            split: light.split,
            docs: light
                .docs
                .into_iter()
                .map(|d| GoldDoc {
                    id: d.id,
                    category: d.category,
                    file: d.file,
                    content_type: d.content_type,
                    source: d.source,
                    reference_text: None,
                    entities: Vec::new(),
                    relations: Vec::new(),
                })
                .collect(),
        };
        Ok(Self { manifest, split: split_data, schema, base_dir })
    }

    pub fn load(manifest_path: &Path, split: &str, purpose: SplitPurpose) -> Result<Self> {
        guard(split, manifest_path, purpose)?;
        let raw = std::fs::read(manifest_path)
            .map_err(|e| EngineError::Config(format!("read gold manifest {}: {e}", manifest_path.display())))?;
        let manifest: GoldManifest = serde_json::from_slice(&raw)
            .map_err(|e| EngineError::Config(format!("parse gold manifest: {e}")))?;
        let base_dir = manifest_path.parent().unwrap_or(Path::new(".")).to_path_buf();
        let rel = manifest
            .splits
            .get(split)
            .ok_or_else(|| EngineError::BadRequest(format!("gold split '{split}' not in manifest")))?;
        let split_path = base_dir.join(rel);
        guard(split, &split_path, purpose)?;
        let split_raw = std::fs::read(&split_path)
            .map_err(|e| EngineError::Config(format!("read gold split {}: {e}", split_path.display())))?;
        let split_data: GoldSplit = serde_json::from_slice(&split_raw)
            .map_err(|e| EngineError::Config(format!("parse gold split: {e}")))?;
        let schema_raw = std::fs::read(base_dir.join(&manifest.schema))
            .map_err(|e| EngineError::Config(format!("read gold schema: {e}")))?;
        let schema: OntologySchema = serde_json::from_slice(&schema_raw)
            .map_err(|e| EngineError::Config(format!("parse gold schema: {e}")))?;
        schema.validate()?;
        Ok(Self { manifest, split: split_data, schema, base_dir })
    }

    pub fn split_dir(&self) -> PathBuf {
        let rel = &self.manifest.splits[&self.split.split];
        self.base_dir.join(rel).parent().map(Path::to_path_buf).unwrap_or_else(|| self.base_dir.clone())
    }

    pub fn doc_path(&self, doc: &GoldDoc) -> PathBuf {
        self.split_dir().join(&doc.file)
    }

    pub fn reference_text(&self, doc: &GoldDoc) -> Result<String> {
        if let Some(ref t) = doc.reference_text {
            return Ok(t.clone());
        }
        std::fs::read_to_string(self.doc_path(doc))
            .map_err(|e| EngineError::Config(format!("read gold doc {}: {e}", doc.id)))
    }

    /// Checks per-category minimums and that every source allows commercial use.
    pub fn check_dataset(&self) -> Vec<String> {
        let mut problems = Vec::new();
        if self.split.split == "test" {
            let mut counts: BTreeMap<&str, usize> = BTreeMap::new();
            for d in &self.split.docs {
                *counts.entry(d.category.as_str()).or_default() += 1;
            }
            for (cat, min) in &self.manifest.test_minimums {
                let have = counts.get(cat.as_str()).copied().unwrap_or(0);
                if have < *min {
                    problems.push(format!("test split has {have} {cat} docs, needs {min}"));
                }
            }
        }
        for d in &self.split.docs {
            match self.manifest.sources.iter().find(|s| s.id == d.source) {
                None => problems.push(format!("doc {} cites unknown source '{}'", d.id, d.source)),
                Some(s) if !s.commercial_use => {
                    problems.push(format!("doc {} uses source '{}' without commercial-use rights", d.id, s.id))
                }
                _ => {}
            }
            if !self.doc_path(d).exists() {
                problems.push(format!("doc {} file missing: {}", d.id, d.file));
            }
        }
        problems
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn tuning_refuses_test_split() {
        let err = LoadedSplit::load(Path::new("datasets/gold/manifest.json"), "test", SplitPurpose::Tuning)
            .err()
            .expect("must refuse");
        assert!(err.to_string().contains("tuning must not read"));
        assert!(guard("dev", Path::new("datasets/gold/test/gold.json"), SplitPurpose::Tuning).is_err());
        assert!(guard("dev", Path::new("datasets/gold/dev/gold.json"), SplitPurpose::Tuning).is_ok());
        assert!(guard("test", Path::new("datasets/gold/test/gold.json"), SplitPurpose::Verdict).is_ok());
    }
}
