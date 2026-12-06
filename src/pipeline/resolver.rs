use std::collections::{BTreeMap, HashMap, HashSet};
use unicode_normalization::UnicodeNormalization;

use crate::ir::{Entity, Provenance, Relation};

pub fn normalize_text(s: &str) -> String {
    s.nfc()
        .collect::<String>()
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
}

pub fn normalize_key(s: &str) -> String {
    normalize_text(s).to_lowercase()
}

pub fn to_snake_case(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 4);
    let mut prev_is_lower_or_digit = false;
    let mut prev_is_underscore = true;

    for ch in s.trim().chars() {
        if ch.is_alphanumeric() {
            if ch.is_uppercase() {
                if prev_is_lower_or_digit && !prev_is_underscore {
                    out.push('_');
                }
                for lc in ch.to_lowercase() {
                    out.push(lc);
                }
                prev_is_lower_or_digit = false;
                prev_is_underscore = false;
            } else {
                out.push(ch);
                prev_is_lower_or_digit = true;
                prev_is_underscore = false;
            }
        } else if !prev_is_underscore {
            out.push('_');
            prev_is_underscore = true;
            prev_is_lower_or_digit = false;
        }
    }

    out.trim_matches('_').to_string()
}

fn trigrams(s: &str) -> HashSet<String> {
    let padded = format!("  {s}  ");
    let chars: Vec<char> = padded.chars().collect();
    let mut set = HashSet::new();
    if chars.len() >= 3 {
        for w in chars.windows(3) {
            set.insert(w.iter().collect());
        }
    }
    set
}

pub fn trigram_jaccard(a: &str, b: &str) -> f64 {
    let ta = trigrams(a);
    let tb = trigrams(b);
    if ta.is_empty() && tb.is_empty() {
        return 1.0;
    }
    let inter = ta.intersection(&tb).count() as f64;
    let union = ta.union(&tb).count() as f64;
    if union == 0.0 {
        0.0
    } else {
        inter / union
    }
}

pub struct UnionFind {
    parent: Vec<usize>,
    rank: Vec<u8>,
}

impl UnionFind {
    pub fn new(n: usize) -> Self {
        Self {
            parent: (0..n).collect(),
            rank: vec![0; n],
        }
    }

    pub fn find(&mut self, x: usize) -> usize {
        if self.parent[x] != x {
            let root = self.find(self.parent[x]);
            self.parent[x] = root;
        }
        self.parent[x]
    }

    pub fn union(&mut self, a: usize, b: usize) {
        let ra = self.find(a);
        let rb = self.find(b);
        if ra == rb {
            return;
        }
        if self.rank[ra] < self.rank[rb] {
            self.parent[ra] = rb;
        } else if self.rank[ra] > self.rank[rb] {
            self.parent[rb] = ra;
        } else {
            self.parent[rb] = ra;
            self.rank[ra] += 1;
        }
    }
}

pub fn resolve_entities_and_relations(
    mut entities: Vec<Entity>,
    relations: Vec<Relation>,
) -> (Vec<Entity>, Vec<Relation>) {
    // 1. Normalize entity properties & aliases
    for ent in &mut entities {
        ent.entity_type = normalize_text(&ent.entity_type);
        for val in ent.properties.values_mut() {
            if let serde_json::Value::String(s) = val {
                *s = normalize_text(s);
            }
        }
        ent.aliases = ent
            .aliases
            .iter()
            .map(|a| normalize_text(a))
            .filter(|a| !a.is_empty())
            .collect();
    }

    let n = entities.len();
    let mut uf = UnionFind::new(n);

    // Precompute normalized name + alias sets per entity
    let mut names: Vec<Option<String>> = Vec::with_capacity(n);
    let mut alias_sets: Vec<HashSet<String>> = Vec::with_capacity(n);
    for ent in &entities {
        let norm_name = ent.display_name().map(|s| normalize_key(&s));
        let mut set = HashSet::new();
        if let Some(ref nn) = norm_name {
            set.insert(nn.clone());
        }
        for a in &ent.aliases {
            set.insert(normalize_key(a));
        }
        names.push(norm_name);
        alias_sets.push(set);
    }

    // 2. Exact match by (entity_type, normalized_name)
    let mut exact_map: HashMap<(String, String), usize> = HashMap::new();
    for i in 0..n {
        if let Some(ref nn) = names[i] {
            let key = (entities[i].entity_type.to_lowercase(), nn.clone());
            if let Some(&prev) = exact_map.get(&key) {
                uf.union(prev, i);
            } else {
                exact_map.insert(key, i);
            }
        }
    }

    // 3. Alias intersection & fuzzy similarity (Trigram + Jaro-Winkler) within same entity_type
    for i in 0..n {
        for j in (i + 1)..n {
            if !entities[i]
                .entity_type
                .eq_ignore_ascii_case(&entities[j].entity_type)
            {
                continue;
            }
            if uf.find(i) == uf.find(j) {
                continue;
            }

            let alias_overlap = alias_sets[i].iter().any(|a| alias_sets[j].contains(a));
            if alias_overlap {
                uf.union(i, j);
                continue;
            }

            if let (Some(ref ni), Some(ref nj)) = (&names[i], &names[j]) {
                if ni.chars().count() >= 4 && nj.chars().count() >= 4 {
                    let jw = strsim::jaro_winkler(ni, nj);
                    let tri = trigram_jaccard(ni, nj);
                    if jw >= 0.90 || (jw >= 0.85 && tri >= 0.60) {
                        uf.union(i, j);
                    }
                }
            }
        }
    }

    // 4. Group components and build canonical entities
    let mut groups: BTreeMap<usize, Vec<usize>> = BTreeMap::new();
    for i in 0..n {
        let root = uf.find(i);
        groups.entry(root).or_default().push(i);
    }

    let mut canonical_entities = Vec::with_capacity(groups.len());
    let mut id_remap: HashMap<String, String> = HashMap::new();

    for (idx, (_root, members)) in groups.into_iter().enumerate() {
        let canonical_id = format!("ent_{}", idx + 1);
        let first = &entities[members[0]];
        let entity_type = first.entity_type.clone();
        let mut merged_props = BTreeMap::new();
        let mut merged_aliases: Vec<String> = Vec::new();
        let mut alias_seen: HashSet<String> = HashSet::new();
        let mut merged_prov: Vec<Provenance> = Vec::new();

        for &m in &members {
            let e = &entities[m];
            id_remap.insert(e.id.clone(), canonical_id.clone());

            for (k, v) in &e.properties {
                if !v.is_null() {
                    merged_props.entry(k.clone()).or_insert_with(|| v.clone());
                }
            }
            for a in &e.aliases {
                let key = normalize_key(a);
                if alias_seen.insert(key) {
                    merged_aliases.push(a.clone());
                }
            }
            if let Some(dn) = e.display_name() {
                let primary = merged_props
                    .get("name")
                    .or_else(|| merged_props.get("title"))
                    .and_then(|v| v.as_str())
                    .map(normalize_key);
                let dn_key = normalize_key(&dn);
                if primary.as_deref() != Some(dn_key.as_str()) && alias_seen.insert(dn_key) {
                    merged_aliases.push(dn);
                }
            }
            for p in &e.provenance {
                if !merged_prov.contains(p) {
                    merged_prov.push(p.clone());
                }
            }
        }

        canonical_entities.push(Entity {
            id: canonical_id,
            entity_type,
            properties: merged_props,
            aliases: merged_aliases,
            provenance: merged_prov,
            confidence: None,
        });
    }

    // 5. Remap and deduplicate relations
    let mut rel_index: HashMap<(String, String, String), usize> = HashMap::new();
    let mut canonical_relations: Vec<Relation> = Vec::new();

    for rel in relations {
        let src = id_remap
            .get(&rel.source_id)
            .cloned()
            .unwrap_or(rel.source_id);
        let dst = id_remap
            .get(&rel.target_id)
            .cloned()
            .unwrap_or(rel.target_id);
        let rel_type = normalize_text(&rel.relation_type);
        let key = (rel_type.to_lowercase(), src.clone(), dst.clone());

        if let Some(&existing_idx) = rel_index.get(&key) {
            let existing = &mut canonical_relations[existing_idx];
            for (k, v) in rel.properties {
                if !v.is_null() {
                    existing.properties.entry(k).or_insert(v);
                }
            }
            for p in rel.provenance {
                if !existing.provenance.contains(&p) {
                    existing.provenance.push(p);
                }
            }
        } else {
            let new_idx = canonical_relations.len();
            rel_index.insert(key, new_idx);
            canonical_relations.push(Relation {
                id: format!("rel_{}", new_idx + 1),
                relation_type: rel_type,
                source_id: src,
                target_id: dst,
                properties: rel.properties,
                provenance: rel.provenance,
                confidence: None,
            });
        }
    }

    (canonical_entities, canonical_relations)
}
