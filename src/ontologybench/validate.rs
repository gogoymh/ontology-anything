//! Offline checks for Ossie + EOB documents: the cross-layer rules of OntologyBench's
//! `check_eob.py` ported to Rust, plus the structural rules of the Apache Ossie schemas
//! (`ossie-schema.json`, `ontology.json`, `mapping.json`) that a builder can break.
//! The official Python validators still run in `scripts/ontologybench/run_t1.sh`; these
//! checks keep CI honest without Python or network access.

use serde_json::Value as Json;
use serde_yaml::Value;
use std::collections::{BTreeMap, HashMap, HashSet};

use super::ossie::{dataset_fields, OSSIE_VERSION};

const BUILTIN: &[&str] = &[
    "String", "Integer", "Decimal", "Float", "Boolean", "Date", "DateTime", "Any",
];
const DATATYPES: &[&str] = &[
    "String",
    "Integer",
    "Decimal",
    "Float",
    "Boolean",
    "Date",
    "Time",
    "DateTime",
    "DateTimeTz",
    "Opaque",
];

fn str_of<'a>(v: &'a Value, k: &str) -> Option<&'a str> {
    v.get(k).and_then(Value::as_str)
}

fn seq_of<'a>(v: &'a Value, k: &str) -> &'a [Value] {
    v.get(k)
        .and_then(Value::as_sequence)
        .map_or(&[], Vec::as_slice)
}

fn keys_of(v: &Value) -> Vec<&str> {
    v.as_mapping()
        .map(|m| m.keys().filter_map(Value::as_str).collect())
        .unwrap_or_default()
}

fn allowed(v: &Value, what: &str, keys: &[&str], errs: &mut Vec<String>) {
    for k in keys_of(v) {
        if !keys.contains(&k) {
            errs.push(format!("{what}: property '{k}' is not allowed"));
        }
    }
}

fn eob_blocks(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Mapping(m) => {
            for ce in seq_of(v, "custom_extensions") {
                if str_of(ce, "vendor_name") == Some("EOB") {
                    out.push(str_of(ce, "data").unwrap_or("<not a string>").to_string());
                }
            }
            for (_, x) in m {
                eob_blocks(x, out);
            }
        }
        Value::Sequence(s) => s.iter().for_each(|x| eob_blocks(x, out)),
        _ => {}
    }
}

fn expressions(v: &Value, out: &mut Vec<String>) {
    match v {
        Value::Mapping(m) => {
            if let Some(e) = str_of(v, "expression") {
                out.push(e.to_string());
            }
            for (k, x) in m {
                if k.as_str() != Some("custom_extensions") {
                    expressions(x, out);
                }
            }
        }
        Value::Sequence(s) => s.iter().for_each(|x| expressions(x, out)),
        _ => {}
    }
}

fn dup_names<'a>(items: impl Iterator<Item = &'a str>, what: &str, errs: &mut Vec<String>) {
    let mut seen = HashSet::new();
    for n in items {
        if !seen.insert(n) {
            errs.push(format!("duplicate {what} name: {n}"));
        }
    }
}

/// Structural rules of the semantic-model schema.
fn check_semantic_model(sm: &Value, errs: &mut Vec<String>) {
    if str_of(sm, "version") != Some(OSSIE_VERSION) {
        errs.push(format!("semantic model: version must be {OSSIE_VERSION}"));
    }
    if str_of(sm, "name").is_none_or(str::is_empty) {
        errs.push("semantic model: name is required".into());
    }
    allowed(
        sm,
        "semantic model",
        &[
            "version",
            "name",
            "description",
            "ai_context",
            "datasets",
            "relationships",
            "metrics",
            "custom_extensions",
        ],
        errs,
    );
    let datasets = seq_of(sm, "datasets");
    if datasets.is_empty() {
        errs.push("semantic model: datasets must not be empty".into());
    }
    dup_names(
        datasets.iter().filter_map(|d| str_of(d, "name")),
        "dataset",
        errs,
    );
    for d in datasets {
        let dn = str_of(d, "name").unwrap_or("?");
        allowed(
            d,
            &format!("dataset {dn}"),
            &[
                "name",
                "source",
                "primary_key",
                "unique_keys",
                "description",
                "ai_context",
                "fields",
                "custom_extensions",
            ],
            errs,
        );
        if str_of(d, "source").is_none_or(str::is_empty) {
            errs.push(format!("dataset {dn}: source is required"));
        }
        if d.get("primary_key").is_some() && seq_of(d, "primary_key").is_empty() {
            errs.push(format!(
                "dataset {dn}: primary_key needs at least one column"
            ));
        }
        let fields = seq_of(d, "fields");
        dup_names(
            fields.iter().filter_map(|f| str_of(f, "name")),
            &format!("field of {dn}"),
            errs,
        );
        let names: HashSet<&str> = fields.iter().filter_map(|f| str_of(f, "name")).collect();
        for k in seq_of(d, "primary_key").iter().filter_map(Value::as_str) {
            if !names.contains(k) {
                errs.push(format!(
                    "dataset {dn}: primary key column {k} is not a field"
                ));
            }
        }
        for f in fields {
            let fname = str_of(f, "name").unwrap_or("?");
            allowed(
                f,
                &format!("field {dn}.{fname}"),
                &[
                    "name",
                    "expression",
                    "dimension",
                    "label",
                    "description",
                    "datatype",
                    "ai_context",
                    "custom_extensions",
                ],
                errs,
            );
            let has_expr = seq_of(f.get("expression").unwrap_or(&Value::Null), "dialects")
                .iter()
                .any(|x| str_of(x, "expression").is_some_and(|e| !e.is_empty()));
            if !has_expr {
                errs.push(format!(
                    "field {dn}.{fname}: expression with at least one dialect is required"
                ));
            }
            if let Some(dt) = str_of(f, "datatype") {
                if !DATATYPES.contains(&dt) {
                    errs.push(format!(
                        "field {dn}.{fname}: datatype {dt} is not an Ossie datatype"
                    ));
                }
            }
        }
    }
    let rels = seq_of(sm, "relationships");
    dup_names(
        rels.iter().filter_map(|r| str_of(r, "name")),
        "relationship",
        errs,
    );
    for r in rels {
        for k in ["name", "from", "to"] {
            if str_of(r, k).is_none() {
                errs.push(format!("relationship: {k} is required"));
            }
        }
    }
}

/// Structural rules of the ontology schema.
fn check_ontology(on: &Value, errs: &mut Vec<String>) {
    if str_of(on, "version") != Some(OSSIE_VERSION) {
        errs.push(format!("ontology: version must be {OSSIE_VERSION}"));
    }
    allowed(
        on,
        "ontology",
        &[
            "version",
            "name",
            "description",
            "ai_context",
            "requires",
            "ontology",
            "ontology_mappings",
            "prefixes",
        ],
        errs,
    );
    let concepts = seq_of(on, "ontology");
    if concepts.is_empty() {
        errs.push("ontology: at least one concept is required".into());
    }
    dup_names(
        concepts.iter().filter_map(|c| str_of(c, "concept")),
        "concept",
        errs,
    );
    let declared: HashSet<&str> = concepts
        .iter()
        .filter_map(|c| str_of(c, "concept"))
        .collect();
    for c in concepts {
        let cn = str_of(c, "concept").unwrap_or("?");
        allowed(
            c,
            &format!("concept {cn}"),
            &[
                "concept",
                "type",
                "description",
                "extends",
                "derived_by",
                "identify_by",
                "requires",
                "relationships",
                "iri",
            ],
            errs,
        );
        let ty = str_of(c, "type");
        if !matches!(ty, Some("EntityType" | "ValueType")) {
            errs.push(format!(
                "concept {cn}: type must be EntityType or ValueType"
            ));
        }
        for p in seq_of(c, "extends").iter().filter_map(Value::as_str) {
            if !declared.contains(p) && !BUILTIN.contains(&p) {
                errs.push(format!("concept {cn}: extends unknown concept {p}"));
            }
        }
        let rels = seq_of(c, "relationships");
        dup_names(
            rels.iter().filter_map(|r| str_of(r, "name")),
            &format!("relationship of {cn}"),
            errs,
        );
        let rel_names: HashSet<&str> = rels.iter().filter_map(|r| str_of(r, "name")).collect();
        for i in seq_of(c, "identify_by").iter().filter_map(Value::as_str) {
            if !rel_names.contains(i) {
                errs.push(format!(
                    "concept {cn}: identify_by {i} is not one of its relationships"
                ));
            }
        }
        for r in rels {
            let rn = str_of(r, "name").unwrap_or("?");
            allowed(
                r,
                &format!("relationship {cn}.{rn}"),
                &[
                    "name",
                    "description",
                    "roles",
                    "multiplicity",
                    "derived_by",
                    "requires",
                    "verbalizes",
                    "iri",
                ],
                errs,
            );
            if let Some(m) = str_of(r, "multiplicity") {
                if !matches!(m, "ManyToOne" | "OneToOne") {
                    errs.push(format!(
                        "relationship {cn}.{rn}: multiplicity {m} is not ManyToOne or OneToOne"
                    ));
                }
            }
            for role in seq_of(r, "roles") {
                match str_of(role, "concept") {
                    Some(x) if declared.contains(x) || BUILTIN.contains(&x) => {}
                    other => errs.push(format!(
                        "relationship {cn}.{rn}: role concept {other:?} is not declared"
                    )),
                }
            }
        }
    }
}

/// Every check; an empty list means the three documents are consistent.
pub fn check(sm: &Value, on: &Value, mp: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    check_semantic_model(sm, &mut errs);
    check_ontology(on, &mut errs);
    for k in [
        "version",
        "name",
        "ontology_ref",
        "semantic_model_ref",
        "concept_mappings",
    ] {
        if mp.get(k).is_none() {
            errs.push(format!("mapping: {k} is required"));
        }
    }
    allowed(
        mp,
        "mapping",
        &[
            "version",
            "name",
            "description",
            "ontology_ref",
            "semantic_model_ref",
            "concept_mappings",
            "custom_extensions",
        ],
        &mut errs,
    );
    if str_of(mp.get("ontology_ref").unwrap_or(&Value::Null), "name") != str_of(on, "name") {
        errs.push("mapping: ontology_ref.name must equal the ontology name".into());
    }
    if str_of(mp.get("semantic_model_ref").unwrap_or(&Value::Null), "name") != str_of(sm, "name") {
        errs.push("mapping: semantic_model_ref.name must equal the semantic model name".into());
    }
    errs.extend(check_eob(sm, on, mp));
    errs
}

/// The six rules of `check_eob.py`, message for message.
pub fn check_eob(sm: &Value, on: &Value, mp: &Value) -> Vec<String> {
    let mut errs = Vec::new();
    let datasets: BTreeMap<String, Vec<String>> = dataset_fields(sm);
    let cols: HashSet<String> = datasets
        .iter()
        .flat_map(|(n, fs)| fs.iter().map(move |f| format!("{n}.{f}")))
        .collect();
    let concepts: HashMap<&str, &Value> = seq_of(on, "ontology")
        .iter()
        .filter_map(|c| str_of(c, "concept").map(|n| (n, c)))
        .collect();
    let mut rels: HashMap<String, Vec<String>> = HashMap::new();
    for c in seq_of(on, "ontology") {
        let cn = str_of(c, "concept").unwrap_or_default();
        for r in seq_of(c, "relationships") {
            let mut roles = vec![cn.to_string()];
            for x in seq_of(r, "roles") {
                roles.push(
                    str_of(x, "name")
                        .or_else(|| str_of(x, "concept"))
                        .unwrap_or_default()
                        .to_string(),
                );
            }
            rels.insert(
                format!("{cn}.{}", str_of(r, "name").unwrap_or_default()),
                roles,
            );
        }
    }

    // 1. EOB JSON
    let mut exts: Vec<Json> = Vec::new();
    for doc in [sm, mp] {
        let mut raw = Vec::new();
        eob_blocks(doc, &mut raw);
        for s in raw {
            match serde_json::from_str::<Json>(&s) {
                Ok(v) => exts.push(v),
                Err(e) => errs.push(format!(
                    "EOB data is not valid JSON: {e}: {}",
                    s.chars().take(80).collect::<String>()
                )),
            }
        }
    }
    // 2. mapping expressions
    let mut ex = Vec::new();
    expressions(mp.get("concept_mappings").unwrap_or(&Value::Null), &mut ex);
    for e in ex {
        if !cols.contains(&e) {
            errs.push(format!("mapping expression not a dataset.field: {e}"));
        }
    }
    // 3. mapping concepts / relationships
    fn check_rm(
        rm: &Value,
        concept: &str,
        concepts: &HashMap<&str, &Value>,
        rels: &HashMap<String, Vec<String>>,
        errs: &mut Vec<String>,
    ) {
        let key = format!(
            "{concept}.{}",
            str_of(rm, "relationship").unwrap_or_default()
        );
        let Some(roles) = rels.get(&key) else {
            errs.push(format!("unknown relationship in mapping: {key}"));
            return;
        };
        let target = roles.last().cloned().unwrap_or_default();
        let player = concepts
            .get(concept)
            .map(|c| seq_of(c, "relationships"))
            .unwrap_or_default()
            .iter()
            .filter(|r| str_of(r, "name") == str_of(rm, "relationship"))
            .find_map(|r| seq_of(r, "roles").last().and_then(|x| str_of(x, "concept")))
            .map(str::to_string)
            .unwrap_or(target);
        for sub in seq_of(rm, "referent_mappings") {
            check_rm(sub, &player, concepts, rels, errs);
        }
    }
    let check_om = |om: &Value, concept: Option<&str>, errs: &mut Vec<String>| {
        let c = str_of(om, "concept").or(concept).unwrap_or_default();
        if !concepts.contains_key(c) && !BUILTIN.contains(&c) {
            errs.push(format!("unknown concept in mapping: {c}"));
        }
        for rm in seq_of(om, "referent_mappings") {
            check_rm(rm, c, &concepts, &rels, errs);
        }
    };
    for cm in seq_of(mp, "concept_mappings") {
        let c = str_of(cm, "concept").unwrap_or_default();
        if cm.get("object_mappings").is_none() && cm.get("link_mappings").is_none() {
            errs.push(format!(
                "concept mapping {c}: object_mappings or link_mappings is required"
            ));
        }
        for om in seq_of(cm, "object_mappings") {
            check_om(om, Some(c), &mut errs);
        }
        for lm in seq_of(cm, "link_mappings") {
            check_om(
                lm.get("object_mapping").unwrap_or(&Value::Null),
                Some(c),
                &mut errs,
            );
            for ch in seq_of(lm, "children") {
                let key = format!("{c}.{}", str_of(ch, "relationship").unwrap_or_default());
                if !rels.contains_key(&key) {
                    errs.push(format!("unknown relationship in mapping: {key}"));
                }
                check_om(
                    ch.get("object_mapping").unwrap_or(&Value::Null),
                    None,
                    &mut errs,
                );
            }
        }
    }
    // 4/5. conditional_mappings, annotations
    for x in &exts {
        for cm in x
            .get("conditional_mappings")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
        {
            let t = cm.get("target").and_then(Json::as_str).unwrap_or_default();
            let roles: Vec<&str> = cm
                .get("roles")
                .and_then(Json::as_object)
                .map(|m| m.keys().map(String::as_str).collect())
                .unwrap_or_default();
            if let Some(want) = rels.get(t) {
                let got: HashSet<&str> = roles.iter().copied().collect();
                let want_set: HashSet<&str> = want.iter().map(String::as_str).collect();
                if got != want_set {
                    errs.push(format!(
                        "conditional_mapping {t}: roles {roles:?} != {want:?}"
                    ));
                }
            } else if !concepts.contains_key(t) {
                errs.push(format!("conditional_mapping target not found: {t}"));
            }
            for col in cm
                .get("roles")
                .and_then(Json::as_object)
                .into_iter()
                .flat_map(|m| m.values())
            {
                if let Some(col) = col.as_str() {
                    if !cols.contains(col) {
                        errs.push(format!("conditional_mapping {t}: unknown column {col}"));
                    }
                }
            }
        }
        for a in x
            .get("annotations")
            .and_then(Json::as_array)
            .into_iter()
            .flatten()
        {
            let t = a.get("target").and_then(Json::as_str).unwrap_or_default();
            if !concepts.contains_key(t) && !rels.contains_key(t) {
                errs.push(format!("annotation target not found: {t}"));
            }
        }
    }
    // 6. core relationships
    for r in seq_of(sm, "relationships") {
        let rn = str_of(r, "name").unwrap_or_default();
        for (side, colkey) in [("from", "from_columns"), ("to", "to_columns")] {
            let ds = str_of(r, side).unwrap_or_default();
            let Some(fields) = datasets.get(ds) else {
                errs.push(format!("relationship {rn}: unknown dataset {ds}"));
                continue;
            };
            for c in seq_of(r, colkey).iter().filter_map(Value::as_str) {
                if !fields.iter().any(|f| f == c) {
                    errs.push(format!("relationship {rn}: {ds}.{c} not a field"));
                }
            }
        }
        if seq_of(r, "from_columns").len() != seq_of(r, "to_columns").len() {
            errs.push(format!("relationship {rn}: column count mismatch"));
        }
    }
    errs
}
