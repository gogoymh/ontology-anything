//! Accuracy scorer: precision / recall / F1 for entities and relations, the unsupported
//! fact rate (UFR), per-category breakdown and per-fact diffs.
//!
//! * Entity match: same type and a normalized name/alias in common with a gold entity.
//! * Relation match: same type and both endpoints matching the gold endpoints.
//! * Unsupported: an output fact that matches no gold fact and is not backed by the
//!   source either (entity name absent from the reference text; relation endpoints not
//!   mentioned within three consecutive sentences of each other).

use serde::Serialize;
use std::collections::{BTreeMap, HashSet};

use crate::bench::gold::GoldDoc;
use crate::pipeline::grounded_v2::verify::{find_exact, normalize, split_sentences};

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct OutEntity {
    #[serde(rename = "type")]
    pub ty: String,
    pub name: String,
    #[serde(default)]
    pub aliases: Vec<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct OutRelation {
    #[serde(rename = "type")]
    pub ty: String,
    pub source: OutEntity,
    pub target: OutEntity,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub confidence: Option<f32>,
}

#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
pub struct DocOutput {
    pub doc_id: String,
    pub entities: Vec<OutEntity>,
    pub relations: Vec<OutRelation>,
}

#[derive(Debug, Clone, Copy, Default, Serialize, serde::Deserialize, PartialEq)]
pub struct Prf {
    pub tp: usize,
    pub fp: usize,
    #[serde(rename = "fn")]
    pub fn_: usize,
    pub precision: f64,
    pub recall: f64,
    pub f1: f64,
}

impl Prf {
    fn finish(tp: usize, fp: usize, fn_: usize) -> Self {
        let precision = if tp + fp == 0 {
            0.0
        } else {
            tp as f64 / (tp + fp) as f64
        };
        let recall = if tp + fn_ == 0 {
            0.0
        } else {
            tp as f64 / (tp + fn_) as f64
        };
        let f1 = if precision + recall == 0.0 {
            0.0
        } else {
            2.0 * precision * recall / (precision + recall)
        };
        Self {
            tp,
            fp,
            fn_,
            precision,
            recall,
            f1,
        }
    }
}

#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
pub struct CategoryScore {
    pub docs: usize,
    pub entities: Prf,
    pub relations: Prf,
    pub output_facts: usize,
    pub unsupported: usize,
    pub ufr: f64,
}

#[derive(Debug, Clone, Serialize, serde::Deserialize)]
pub struct FactDiff {
    pub doc: String,
    pub kind: String,
    /// tp | fp | fn | duplicate
    pub status: String,
    pub unsupported: bool,
    #[serde(rename = "type")]
    pub fact_type: String,
    pub name: String,
}

#[derive(Debug, Clone, Default, Serialize, serde::Deserialize)]
pub struct AccuracyReport {
    pub entities: Prf,
    pub relations: Prf,
    pub output_facts: usize,
    pub unsupported: usize,
    pub ufr: f64,
    pub by_category: BTreeMap<String, CategoryScore>,
    #[serde(skip_serializing_if = "Vec::is_empty", default)]
    pub diffs: Vec<FactDiff>,
}

fn names_of(name: &str, aliases: &[String], fold_spaces: bool) -> HashSet<String> {
    std::iter::once(name)
        .chain(aliases.iter().map(String::as_str))
        .map(normalize)
        .map(|s| if fold_spaces { s.replace(' ', "") } else { s })
        .filter(|s| !s.is_empty())
        .collect()
}

struct Reference {
    sentences: Vec<Vec<char>>,
    fold_spaces: bool,
}

impl Reference {
    fn new(text: &str, fold_spaces: bool) -> Self {
        let chars: Vec<char> = text.chars().collect();
        let sentences = split_sentences(text)
            .into_iter()
            .map(|(a, b)| {
                let n = normalize(&chars[a..b].iter().collect::<String>());
                let n = if fold_spaces { n.replace(' ', "") } else { n };
                n.chars().collect()
            })
            .collect();
        Self {
            sentences,
            fold_spaces,
        }
    }

    fn mentions(&self, names: &HashSet<String>) -> Vec<usize> {
        let mut v = Vec::new();
        for (i, s) in self.sentences.iter().enumerate() {
            if names.iter().any(|n| {
                let needle: Vec<char> = n.chars().collect();
                if self.fold_spaces {
                    !needle.is_empty() && s.windows(needle.len()).any(|w| w == needle.as_slice())
                } else {
                    find_exact(s, &needle).is_some()
                }
            }) {
                v.push(i);
            }
        }
        v
    }
}

/// Scores outputs against gold. `references[i]` is the source text of `gold[i]`.
pub fn score(gold: &[GoldDoc], references: &[String], outputs: &[DocOutput]) -> AccuracyReport {
    let mut report = AccuracyReport::default();
    let (mut etp, mut efp, mut efn, mut rtp, mut rfp, mut rfn) = (0, 0, 0, 0, 0, 0);

    for (gi, g) in gold.iter().enumerate() {
        let empty = DocOutput {
            doc_id: g.id.clone(),
            ..Default::default()
        };
        let out = outputs.iter().find(|o| o.doc_id == g.id).unwrap_or(&empty);
        // Spoken audio has no acoustic difference between CamelCase and spaced compounds
        // (e.g. "CropWatch" vs "Crop Watch"), so fold spaces on audio comparisons.
        let fold_spaces = g.category == "audio";
        let reference = Reference::new(&references[gi], fold_spaces);
        let cat = report.by_category.entry(g.category.clone()).or_default();
        cat.docs += 1;
        let gold_names: Vec<HashSet<String>> = g
            .entities
            .iter()
            .map(|e| names_of(&e.name, &e.aliases, fold_spaces))
            .collect();
        let mut matched = vec![false; g.entities.len()];
        let (mut ctp, mut cfp) = (0, 0);

        let find_gold = |ty: Option<&str>, names: &HashSet<String>| -> Vec<usize> {
            g.entities
                .iter()
                .enumerate()
                .filter(|(i, e)| {
                    ty.map(|t| t == e.ty).unwrap_or(true) && !gold_names[*i].is_disjoint(names)
                })
                .map(|(i, _)| i)
                .collect()
        };

        for e in &out.entities {
            let names = names_of(&e.name, &e.aliases, fold_spaces);
            let cands = find_gold(Some(&e.ty), &names);
            let fresh = cands.iter().copied().find(|&i| !matched[i]);
            let (status, unsupported) = if let Some(i) = fresh {
                matched[i] = true;
                ctp += 1;
                ("tp", false)
            } else if !cands.is_empty() {
                cfp += 1;
                ("duplicate", false)
            } else {
                cfp += 1;
                ("fp", reference.mentions(&names).is_empty())
            };
            cat.output_facts += 1;
            if unsupported {
                cat.unsupported += 1;
            }
            report.diffs.push(FactDiff {
                doc: g.id.clone(),
                kind: "entity".into(),
                status: status.into(),
                unsupported,
                fact_type: e.ty.clone(),
                name: e.name.clone(),
            });
        }
        let cfn = matched.iter().filter(|m| !**m).count();
        for (i, m) in matched.iter().enumerate() {
            if !m {
                report.diffs.push(FactDiff {
                    doc: g.id.clone(),
                    kind: "entity".into(),
                    status: "fn".into(),
                    unsupported: false,
                    fact_type: g.entities[i].ty.clone(),
                    name: g.entities[i].name.clone(),
                });
            }
        }

        // Relations: endpoints resolved to gold entities by name.
        let gold_rel_keys: Vec<(String, Vec<usize>, Vec<usize>)> = g
            .relations
            .iter()
            .map(|r| {
                let s = find_gold(None, &names_of(&r.source, &[], fold_spaces));
                let t = find_gold(None, &names_of(&r.target, &[], fold_spaces));
                (r.ty.clone(), s, t)
            })
            .collect();
        let mut rmatched = vec![false; g.relations.len()];
        let (mut crtp, mut crfp) = (0, 0);
        for r in &out.relations {
            let sn = names_of(&r.source.name, &r.source.aliases, fold_spaces);
            let tn = names_of(&r.target.name, &r.target.aliases, fold_spaces);
            let s = find_gold(Some(&r.source.ty), &sn);
            let t = find_gold(Some(&r.target.ty), &tn);
            let hits: Vec<usize> = gold_rel_keys
                .iter()
                .enumerate()
                .filter(|(_, (ty, gs, gt))| {
                    *ty == r.ty
                        && gs.iter().any(|x| s.contains(x))
                        && gt.iter().any(|x| t.contains(x))
                })
                .map(|(i, _)| i)
                .collect();
            let fresh = hits.iter().copied().find(|&i| !rmatched[i]);
            let label = format!("{} -> {}", r.source.name, r.target.name);
            let (status, unsupported) = if let Some(i) = fresh {
                rmatched[i] = true;
                crtp += 1;
                ("tp", false)
            } else if !hits.is_empty() {
                crfp += 1;
                ("duplicate", false)
            } else {
                crfp += 1;
                let ms = reference.mentions(&sn);
                let mt = reference.mentions(&tn);
                let near = ms.iter().any(|a| mt.iter().any(|b| a.abs_diff(*b) <= 2));
                ("fp", !near)
            };
            cat.output_facts += 1;
            if unsupported {
                cat.unsupported += 1;
            }
            report.diffs.push(FactDiff {
                doc: g.id.clone(),
                kind: "relation".into(),
                status: status.into(),
                unsupported,
                fact_type: r.ty.clone(),
                name: label,
            });
        }
        let crfn = rmatched.iter().filter(|m| !**m).count();
        for (i, m) in rmatched.iter().enumerate() {
            if !m {
                let gr = &g.relations[i];
                report.diffs.push(FactDiff {
                    doc: g.id.clone(),
                    kind: "relation".into(),
                    status: "fn".into(),
                    unsupported: false,
                    fact_type: gr.ty.clone(),
                    name: format!("{} -> {}", gr.source, gr.target),
                });
            }
        }

        let e = cat.entities;
        cat.entities = Prf::finish(e.tp + ctp, e.fp + cfp, e.fn_ + cfn);
        let r = cat.relations;
        cat.relations = Prf::finish(r.tp + crtp, r.fp + crfp, r.fn_ + crfn);
        etp += ctp;
        efp += cfp;
        efn += cfn;
        rtp += crtp;
        rfp += crfp;
        rfn += crfn;
    }
    for c in report.by_category.values_mut() {
        c.ufr = if c.output_facts == 0 {
            0.0
        } else {
            c.unsupported as f64 / c.output_facts as f64
        };
    }
    report.entities = Prf::finish(etp, efp, efn);
    report.relations = Prf::finish(rtp, rfp, rfn);
    report.output_facts = report.by_category.values().map(|c| c.output_facts).sum();
    report.unsupported = report.by_category.values().map(|c| c.unsupported).sum();
    report.ufr = if report.output_facts == 0 {
        0.0
    } else {
        report.unsupported as f64 / report.output_facts as f64
    };
    report
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::bench::gold::{EvidenceLoc, GoldEntity, GoldRelation};

    fn ent(ty: &str, name: &str) -> GoldEntity {
        GoldEntity {
            ty: ty.into(),
            name: name.into(),
            key: normalize(name),
            aliases: vec![],
            evidence: EvidenceLoc::default(),
        }
    }

    fn out(ty: &str, name: &str) -> OutEntity {
        OutEntity {
            ty: ty.into(),
            name: name.into(),
            aliases: vec![],
            confidence: None,
        }
    }

    #[test]
    fn scores_matches_duplicates_and_unsupported() {
        let gold = vec![GoldDoc {
            id: "d1".into(),
            category: "text".into(),
            file: "x".into(),
            content_type: "text/plain".into(),
            source: "s".into(),
            reference_text: None,
            entities: vec![
                ent("Person", "Mina Park"),
                ent("Organization", "Lumen Labs"),
            ],
            relations: vec![GoldRelation {
                ty: "WORKS_FOR".into(),
                source: "Mina Park".into(),
                target: "Lumen Labs".into(),
                evidence: EvidenceLoc::default(),
            }],
        }];
        let reference = vec!["Mina Park works at Lumen Labs. Seoul is big.".to_string()];
        let outputs = vec![DocOutput {
            doc_id: "d1".into(),
            entities: vec![
                out("Person", "mina  park"),
                out("Location", "Seoul"),
                out("Person", "Ghost Person"),
            ],
            relations: vec![
                OutRelation {
                    ty: "WORKS_FOR".into(),
                    source: out("Person", "Mina Park"),
                    target: out("Organization", "Lumen Labs"),
                    confidence: None,
                },
                OutRelation {
                    ty: "WORKS_FOR".into(),
                    source: out("Person", "Ghost Person"),
                    target: out("Organization", "Lumen Labs"),
                    confidence: None,
                },
            ],
        }];
        let r = score(&gold, &reference, &outputs);
        assert_eq!((r.entities.tp, r.entities.fp, r.entities.fn_), (1, 2, 1));
        assert_eq!((r.relations.tp, r.relations.fp, r.relations.fn_), (1, 1, 0));
        // Seoul is in the source (supported FP); Ghost Person and its relation are not.
        assert_eq!(r.unsupported, 2);
        assert_eq!(r.output_facts, 5);
        assert!((r.ufr - 0.4).abs() < 1e-9);
    }
}
