//! Reads a schema exported from auto-ontology-mcp into an [`OntologySchema`].
//!
//! Accepted shapes:
//! * an `export_ontology` document (`format: auto-ontology-mcp/v1`): every knowledge
//!   entity Term with a `spec` (built-in tables skipped), and database Terms with
//!   their mapped columns;
//! * the `export_ontology` tool reply that wraps it (`{"format": "json", "document": "..."}`);
//! * a list of `define_entity` arguments (`name`, `table`, `keys`, `columns`), or an
//!   object holding one under `entities` (the `entities` of our `auto_ontology_mcp` output).
//!
//! Columns become properties, `keys` become keys, `enum_values` stay enum values, and
//! each `ref:<Entity>` column (or `type: ref` with `ref: <Entity>`) becomes a many-to-one
//! relation type named after the column (`employer_id` -> `EMPLOYER`).
//!
//! Links between two entity Terms (the export's `term_relations`, or the `relations` of
//! a `save_concept` named after an entity in our own output) are schema too: `is_a`
//! becomes `subclass_of`, `same_as` becomes `same_as` (Meta Ontology Lean writes its
//! checked mappings this way), and any other verb a relation type, named from its
//! `Relation type <NAME> from ...` description when our output wrote it. A `## Ontology`
//! section in an entity Term's body gives back the `iri` and `same_as` the user declared.
//! What the export holds but this reader does not turn into schema is listed in the
//! warnings by kind and count.

use serde_json::Value;
use std::collections::{BTreeMap, HashMap, HashSet};
use tracing::info;

use crate::serializer::auto_ontology_mcp::{ONTOLOGY_HEADING, RELATION_TYPE_PREFIX};

use super::{EntityTypeDef, IriSource, OntologySchema, PropertyDef, RelationTypeDef};

/// The `format` value of an auto-ontology-mcp export.
pub const EXPORT_FORMAT: &str = "auto-ontology-mcp/v1";

/// Unwraps the `export_ontology` tool reply, whose `document` is YAML or JSON text.
fn unwrap_reply(v: &Value) -> Option<Value> {
    let doc = v.get("document")?.as_str()?;
    let inner: Value = serde_json::from_str(doc)
        .ok()
        .or_else(|| serde_yaml::from_str(doc).ok())?;
    (inner.get("format").and_then(Value::as_str) == Some(EXPORT_FORMAT)).then_some(inner)
}

fn is_define_entity(v: &Value) -> bool {
    v.get("name").is_some_and(Value::is_string)
        && v.get("columns").is_some_and(Value::is_array)
        && v.get("properties").is_none()
}

fn define_entity_list(v: &Value) -> Option<&Vec<Value>> {
    let list = match v {
        Value::Array(a) => a,
        Value::Object(m) => m.get("entities")?.as_array()?,
        _ => return None,
    };
    (!list.is_empty() && list.iter().all(is_define_entity)).then_some(list)
}

/// True when `v` is one of the auto-ontology-mcp shapes this module reads.
pub fn looks_like_aom_schema(v: &Value) -> bool {
    v.get("format").and_then(Value::as_str) == Some(EXPORT_FORMAT)
        || unwrap_reply(v).is_some()
        || define_entity_list(v).is_some()
}

fn prop_type(raw: &str) -> &'static str {
    match raw.trim().to_ascii_lowercase().as_str() {
        "integer" | "int" => "integer",
        "number" | "float" | "real" => "number",
        "boolean" | "bool" => "boolean",
        "date" => "date",
        "datetime" => "datetime",
        _ => "string",
    }
}

/// `employer_id` -> `EMPLOYER`, `leadsProject` -> `LEADS_PROJECT`.
fn relation_name(column: &str) -> String {
    let base = column.strip_suffix("_id").unwrap_or(column);
    let mut out = String::new();
    let mut prev_lower = false;
    for c in base.chars() {
        if c.is_uppercase() && prev_lower {
            out.push('_');
        }
        prev_lower = c.is_lowercase() || c.is_ascii_digit();
        if c.is_alphanumeric() {
            out.extend(c.to_uppercase());
        } else if !out.ends_with('_') {
            out.push('_');
        }
    }
    let out = out.trim_matches('_').to_string();
    if out.is_empty() {
        "REFERS_TO".to_string()
    } else {
        out
    }
}

fn str_list(v: Option<&Value>) -> Vec<String> {
    v.and_then(Value::as_array)
        .map(|a| {
            a.iter()
                .filter_map(Value::as_str)
                .map(str::trim)
                .filter(|s| !s.is_empty())
                .map(str::to_string)
                .collect()
        })
        .unwrap_or_default()
}

fn opt_str(v: Option<&Value>) -> Option<String> {
    v.and_then(Value::as_str)
        .map(str::trim)
        .filter(|s| !s.is_empty())
        .map(str::to_string)
}

/// One entity from `name`, `description`, `synonyms`, `keys` and typed `columns`
/// (`define_entity` arguments, or an export's `spec`). Ref columns go to `rels`.
fn entity_from_columns(
    name: &str,
    description: Option<String>,
    synonyms: Vec<String>,
    keys: Vec<String>,
    columns: &[Value],
    rels: &mut Vec<RelationTypeDef>,
) -> EntityTypeDef {
    let mut properties = BTreeMap::new();
    for c in columns {
        let Some(col) = opt_str(c.get("name").or_else(|| c.get("column"))) else {
            continue;
        };
        if col == "id" || col.starts_with('_') {
            continue;
        }
        let raw_type = c.get("type").and_then(Value::as_str).unwrap_or("text");
        let target = raw_type
            .strip_prefix("ref:")
            .map(str::trim)
            .map(str::to_string)
            .or_else(|| (raw_type == "ref").then(|| opt_str(c.get("ref"))).flatten());
        let description = opt_str(c.get("description")).or_else(|| opt_str(c.get("display_name")));
        if let Some(target) = target.filter(|t| !t.is_empty()) {
            let rel = relation_name(&col);
            if !rels
                .iter()
                .any(|r| r.name == rel && r.source == name && r.target == target)
            {
                rels.push(RelationTypeDef {
                    name: rel,
                    description,
                    source: name.to_string(),
                    target,
                    properties: BTreeMap::new(),
                    cardinality: Some("many_to_one".to_string()),
                    iri: None,
                    iri_source: None,
                    same_as: Vec::new(),
                    subclass_of: None,
                });
            }
            continue;
        }
        properties.insert(
            col,
            PropertyDef {
                prop_type: prop_type(raw_type).to_string(),
                required: c.get("required").and_then(Value::as_bool).unwrap_or(false),
                description,
                enum_values: c.get("enum_values").and_then(|e| {
                    e.as_array().map(|a| {
                        a.iter()
                            .filter_map(|x| x.as_str().map(str::to_string))
                            .collect()
                    })
                }),
            },
        );
    }
    let keys = keys
        .into_iter()
        .filter(|k| properties.contains_key(k))
        .collect();
    EntityTypeDef {
        name: name.to_string(),
        description,
        properties,
        keys,
        synonyms,
        iri: None,
        iri_source: None,
        same_as: Vec::new(),
        subclass_of: None,
    }
}

/// A typed link from one Term to another, as `term_relations` or `save_concept` hold it.
struct Link {
    source: String,
    relation: String,
    target: String,
    description: Option<String>,
}

fn links_of(source: &str, relations: Option<&Value>, out: &mut Vec<Link>) {
    for r in relations.and_then(Value::as_array).into_iter().flatten() {
        let (Some(relation), Some(target)) = (opt_str(r.get("relation")), opt_str(r.get("target")))
        else {
            continue;
        };
        let source = opt_str(r.get("source")).unwrap_or_else(|| source.to_string());
        out.push(Link {
            source,
            relation,
            target,
            description: opt_str(r.get("description")),
        });
    }
}

fn looks_like_iri(s: &str) -> bool {
    s.contains("://") || s.starts_with("urn:")
}

/// `iri` and `same_as` lines of a body's `## Ontology` section.
fn body_iris(body: &str) -> (Option<String>, Vec<String>) {
    let (mut iri, mut same_as) = (None, Vec::new());
    let mut inside = false;
    for line in body.lines() {
        let t = line.trim();
        if t.starts_with("## ") {
            inside = t == ONTOLOGY_HEADING;
            continue;
        }
        if !inside {
            continue;
        }
        if let Some(v) = t
            .strip_prefix("- IRI:")
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            iri.get_or_insert_with(|| v.to_string());
        } else if let Some(v) = t
            .strip_prefix("- Same as:")
            .map(str::trim)
            .filter(|v| !v.is_empty())
        {
            same_as.push(v.to_string());
        }
    }
    (iri, same_as)
}

/// Counts of what was in the export but not read, by kind.
#[derive(Default)]
struct Unread(Vec<(&'static str, Vec<String>)>);

impl Unread {
    fn add(&mut self, kind: &'static str, item: String) {
        match self.0.iter_mut().find(|(k, _)| *k == kind) {
            Some((_, items)) => items.push(item),
            None => self.0.push((kind, vec![item])),
        }
    }

    fn warnings(self) -> Vec<String> {
        self.0
            .into_iter()
            .map(|(kind, items)| {
                let shown: Vec<&str> = items.iter().take(5).map(String::as_str).collect();
                let more = if items.len() > shown.len() {
                    "; ..."
                } else {
                    ""
                };
                format!(
                    "auto-ontology-mcp export: {kind} not read ({}): {}{more}",
                    items.len(),
                    shown.join("; ")
                )
            })
            .collect()
    }
}

/// Turns links between entity types into `subclass_of`, `same_as` and relation types,
/// and body sections into IRIs; everything else is counted in `unread`.
fn apply_links(
    entity_types: &mut [EntityTypeDef],
    relation_types: &mut Vec<RelationTypeDef>,
    links: Vec<Link>,
    bodies: &HashMap<String, String>,
    unread: &mut Unread,
) {
    let types: HashSet<String> = entity_types.iter().map(|e| e.name.clone()).collect();
    for et in entity_types.iter_mut() {
        if let Some(body) = bodies.get(&et.name) {
            let (iri, same_as) = body_iris(body);
            if et.iri.is_none() && iri.is_some() {
                et.iri = iri;
                et.iri_source = Some(IriSource::User);
            }
            for s in same_as {
                if !et.same_as.contains(&s) {
                    et.same_as.push(s);
                }
            }
        }
    }
    for l in links {
        let text = format!("{} {} {}", l.source, l.relation, l.target);
        let Some(et) = entity_types.iter_mut().find(|e| e.name == l.source) else {
            unread.add("term_relations from a concept", text);
            continue;
        };
        let target_is_type = types.contains(&l.target);
        match l.relation.as_str() {
            "is_a" | "subclass_of" if target_is_type && l.target != et.name => {
                match &et.subclass_of {
                    None => et.subclass_of = Some(l.target),
                    Some(p) if *p == l.target => {}
                    Some(_) => unread.add("second is_a of an entity type", text),
                }
            }
            "same_as" if target_is_type || looks_like_iri(&l.target) => {
                if l.target != et.name && !et.same_as.contains(&l.target) {
                    et.same_as.push(l.target);
                }
            }
            _ if target_is_type => {
                let name = l
                    .description
                    .as_deref()
                    .and_then(|d| d.strip_prefix(RELATION_TYPE_PREFIX))
                    .and_then(|d| d.split(" from ").next())
                    .map(str::trim)
                    .filter(|n| !n.is_empty())
                    .map(str::to_string)
                    .unwrap_or_else(|| relation_name(&l.relation));
                if !relation_types
                    .iter()
                    .any(|r| r.name == name && r.source == l.source && r.target == l.target)
                {
                    relation_types.push(RelationTypeDef {
                        name,
                        description: l.description,
                        source: l.source,
                        target: l.target,
                        properties: BTreeMap::new(),
                        cardinality: None,
                        iri: None,
                        iri_source: None,
                        same_as: Vec::new(),
                        subclass_of: None,
                    });
                }
            }
            _ => unread.add("term_relations to a concept", text),
        }
    }
}

/// Converts an auto-ontology-mcp export (any shape [`looks_like_aom_schema`] accepts).
pub fn schema_from_aom(v: &Value) -> Result<OntologySchema, String> {
    schema_from_aom_with_warnings(v).map(|(s, _)| s)
}

/// [`schema_from_aom`] plus one warning per kind of export content it did not read.
pub fn schema_from_aom_with_warnings(v: &Value) -> Result<(OntologySchema, Vec<String>), String> {
    if let Some(inner) = unwrap_reply(v) {
        return schema_from_aom_with_warnings(&inner);
    }
    let mut entity_types: Vec<EntityTypeDef> = Vec::new();
    let mut relation_types: Vec<RelationTypeDef> = Vec::new();
    let mut links: Vec<Link> = Vec::new();
    let mut bodies: HashMap<String, String> = HashMap::new();
    let mut unread = Unread::default();
    let (mut skipped_builtin, mut skipped_concepts) = (0usize, 0usize);
    if let Some(list) = define_entity_list(v) {
        for d in list {
            let name = opt_str(d.get("name")).ok_or("define_entity item without a name")?;
            let et = entity_from_columns(
                &name,
                opt_str(d.get("description")),
                str_list(d.get("synonyms")),
                str_list(d.get("keys")),
                d["columns"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                &mut relation_types,
            );
            entity_types.push(et);
        }
        // Our own output: the `save_concept` calls named after an entity type.
        for c in v
            .get("concepts")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let Some(name) = opt_str(c.get("name")) else {
                continue;
            };
            if !entity_types.iter().any(|e| e.name == name) {
                continue;
            }
            links_of(&name, c.get("relations"), &mut links);
            if let Some(b) = opt_str(c.get("body")) {
                bodies.insert(name, b);
            }
        }
    } else {
        let terms = v
            .get("terms")
            .and_then(Value::as_array)
            .ok_or("auto-ontology-mcp export without `terms`")?;
        let mut builtin_tables: HashSet<String> = HashSet::new();
        for t in terms {
            let Some(name) = opt_str(t.get("name")) else {
                continue;
            };
            let description = opt_str(t.get("description"));
            let synonyms = str_list(t.get("synonyms"));
            if let Some(spec) = t.get("spec").filter(|s| s.is_object()) {
                if spec.get("builtin").and_then(Value::as_bool) == Some(true) {
                    skipped_builtin += 1;
                    if let Some(tb) = opt_str(spec.get("table")).or_else(|| opt_str(t.get("table")))
                    {
                        builtin_tables.insert(tb);
                    }
                    continue;
                }
                let et = entity_from_columns(
                    &name,
                    description,
                    synonyms,
                    str_list(spec.get("keys")),
                    spec["columns"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                    &mut relation_types,
                );
                if let Some(b) = opt_str(t.get("body")) {
                    bodies.insert(name, b);
                }
                entity_types.push(et);
            } else if t.get("kind").and_then(Value::as_str) == Some("concept")
                || t.get("table").is_none_or(Value::is_null)
            {
                skipped_concepts += 1;
            } else {
                // A database Term: its mapped columns, untyped in the export.
                let et = entity_from_columns(
                    &name,
                    description,
                    synonyms,
                    Vec::new(),
                    t["columns"].as_array().map(Vec::as_slice).unwrap_or(&[]),
                    &mut relation_types,
                );
                if let Some(b) = opt_str(t.get("body")) {
                    bodies.insert(name, b);
                }
                entity_types.push(et);
            }
        }
        links_of("", v.get("term_relations"), &mut links);
        // Joins between the user's own tables (a `set_relationship`), not the store's
        // bookkeeping columns (`_source_id`) or its built-in tables.
        let table_of = |side: &str| side.split('.').next().unwrap_or_default().to_string();
        for r in v
            .get("relationships")
            .and_then(Value::as_array)
            .into_iter()
            .flatten()
        {
            let (Some(src), Some(dst)) = (opt_str(r.get("source")), opt_str(r.get("target")))
            else {
                continue;
            };
            let internal = src.split('.').nth(1).is_some_and(|c| c.starts_with('_'))
                || builtin_tables.contains(&table_of(&src))
                || builtin_tables.contains(&table_of(&dst));
            if !internal {
                unread.add("table relationships", format!("{src} = {dst}"));
            }
        }
        for (key, kind) in [
            ("glossary", "glossary entries"),
            ("example_queries", "example queries"),
        ] {
            for g in v.get(key).and_then(Value::as_array).into_iter().flatten() {
                let label = opt_str(g.get("name"))
                    .or_else(|| opt_str(g.get("term")))
                    .or_else(|| opt_str(g.get("question")))
                    .unwrap_or_else(|| "?".to_string());
                unread.add(kind, label);
            }
        }
    }
    apply_links(
        &mut entity_types,
        &mut relation_types,
        links,
        &bodies,
        &mut unread,
    );
    // A ref to an entity the export does not define has no end to land on.
    let before = relation_types.len();
    relation_types.retain(|r| entity_types.iter().any(|e| e.name == r.target));
    // Two entities may share an English relation name with different ends; keep the
    // first and suffix the rest with the target so names stay unique.
    let mut seen: Vec<String> = Vec::new();
    for r in &mut relation_types {
        if seen.contains(&r.name) {
            r.name = format!("{}_{}", r.name, relation_name(&r.target));
        }
        seen.push(r.name.clone());
    }
    if entity_types.is_empty() {
        return Err("auto-ontology-mcp export has no entity with columns".to_string());
    }
    let warnings = unread.warnings();
    info!(
        entity_types = entity_types.len(),
        relation_types = relation_types.len(),
        subclass_of = entity_types
            .iter()
            .filter(|e| e.subclass_of.is_some())
            .count(),
        same_as = entity_types.iter().map(|e| e.same_as.len()).sum::<usize>(),
        dangling_refs = before - relation_types.len(),
        skipped_builtin,
        skipped_concepts,
        unread_kinds = warnings.len(),
        "auto-ontology-mcp schema converted"
    );
    Ok((
        OntologySchema {
            entity_types,
            relation_types,
            constraints: Vec::new(),
        },
        warnings,
    ))
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    #[test]
    fn define_entity_list_converts_refs_to_relations() {
        let v = json!([
            {"name": "Organization", "table": "organizations", "keys": ["name"],
             "columns": [{"name": "name", "type": "text", "required": true}]},
            {"name": "Person", "keys": ["name"], "columns": [
                {"name": "name", "type": "text"},
                {"name": "age", "type": "integer"},
                {"name": "employer_id", "type": "ref:Organization"}]}
        ]);
        assert!(looks_like_aom_schema(&v));
        let s = schema_from_aom(&v).unwrap();
        assert_eq!(s.entity_types.len(), 2);
        assert_eq!(s.entity_types[1].properties["age"].prop_type, "integer");
        assert_eq!(s.relation_types[0].name, "EMPLOYER");
        assert_eq!(s.relation_types[0].target, "Organization");
        s.validate().unwrap();
    }

    #[test]
    fn entity_terms_give_back_links_iris_and_enums() {
        let v = json!({
            "format": "auto-ontology-mcp/v1",
            "terms": [
                {"name": "Staff", "spec": {"table": "staffs", "keys": ["name"],
                 "columns": [{"name": "name", "type": "text"}]}},
                {"name": "Employee", "body": "## Ontology\n- IRI: https://schema.org/Person\n- Same as: http://xmlns.com/foaf/0.1/Person",
                 "spec": {"table": "employees", "keys": ["name"], "columns": [
                    {"name": "name", "type": "text"},
                    {"name": "level", "type": "text", "enum_values": ["junior", "senior"]}]}},
                {"name": "Team", "spec": {"table": "teams", "keys": ["name"],
                 "columns": [{"name": "name", "type": "text"}]}},
                {"name": "Person", "spec": {"table": "persons", "keys": ["name"],
                 "columns": [{"name": "name", "type": "text"}]}},
                {"name": "Alex Chen", "kind": "concept", "table": null}
            ],
            "term_relations": [
                {"source": "Employee", "relation": "is_a", "target": "Staff"},
                {"source": "Employee", "relation": "member_of", "target": "Team",
                 "description": "Relation type MEMBER_OF from Employee to Team"},
                {"source": "Employee", "relation": "works_in", "target": "Team"},
                {"source": "Person", "relation": "same_as", "target": "Employee"},
                {"source": "Person", "relation": "is_a", "target": "Staff"},
                {"source": "Alex Chen", "relation": "member_of", "target": "Core"},
                {"source": "Team", "relation": "related_to", "target": "Alex Chen"}
            ]
        });
        let (s, w) = schema_from_aom_with_warnings(&v).unwrap();
        let et = |n: &str| s.entity_types.iter().find(|e| e.name == n).unwrap();
        assert_eq!(et("Employee").subclass_of.as_deref(), Some("Staff"));
        assert_eq!(
            et("Employee").iri.as_deref(),
            Some("https://schema.org/Person")
        );
        assert_eq!(et("Employee").iri_source, Some(IriSource::User));
        assert_eq!(et("Employee").same_as, ["http://xmlns.com/foaf/0.1/Person"]);
        assert_eq!(
            et("Employee").properties["level"].enum_values,
            Some(vec!["junior".to_string(), "senior".to_string()])
        );
        assert_eq!(et("Person").same_as, ["Employee"]);
        assert_eq!(et("Person").subclass_of.as_deref(), Some("Staff"));
        let rels: Vec<(&str, &str, &str)> = s
            .relation_types
            .iter()
            .map(|r| (r.name.as_str(), r.source.as_str(), r.target.as_str()))
            .collect();
        assert_eq!(
            rels,
            [
                ("MEMBER_OF", "Employee", "Team"),
                ("WORKS_IN", "Employee", "Team")
            ]
        );
        assert_eq!(w.len(), 2, "{w:#?}");
        assert!(
            w[0].contains("term_relations from a concept not read (1)"),
            "{w:#?}"
        );
        assert!(
            w[1].contains("term_relations to a concept not read (1)"),
            "{w:#?}"
        );
        s.validate().unwrap();
    }

    #[test]
    fn plain_schema_is_not_aom() {
        let v = json!({"entity_types": [{"name": "A", "properties": {}}]});
        assert!(!looks_like_aom_schema(&v));
    }
}
