//! JSON-LD 1.1 output that reads the same as RDF.
//!
//! * `@vocab` maps every key (properties, `provenance`, `confidence`, `aliases`, `meta`,
//!   `held`) to an IRI, so an RDF parser keeps names, values and quotes as literals.
//! * Entity IRIs are `<base>entity/<stable id>` ([`crate::ir::stable_entity_id`]): the
//!   same entity gets the same IRI in every document, different ones never share one.
//! * Each relation is a direct edge on its source node and an `rdf:Statement` node that
//!   carries its evidence, confidence and properties.
//! * The schema is declared too, under this run's own vocabulary (`<base>vocab:`):
//!   `rdfs:Class` per entity type, `owl:ObjectProperty` per relation and
//!   `owl:DatatypeProperty` per property, with `rdfs:subClassOf`, `rdfs:subPropertyOf`,
//!   `rdfs:domain` and `rdfs:range` between those own terms only. A public term (`iri`,
//!   `same_as`) is tied by one `owl:equivalentClass` / `owl:equivalentProperty` line and
//!   never gets a rule of its own: `schema:Person rdfs:subClassOf ...` is never said.
//!   Facts still read the public term (`"@type": "Employee"` is `schema:Person`).
//! * Every node and statement carries its `lineage` (source BLAKE3, strategy, models,
//!   the check that accepted it); `source` holds the caller's source tags.
//! * `schema` also rides along as a JSON literal (`@json`), so a later run can reuse it.

use serde_json::{json, Map, Value};
use std::collections::HashMap;

use crate::ir::{entity_identity, stable_entity_id, Entity, OntologyIR};
use crate::pipeline::resolver::to_snake_case;

/// Base IRI used when the caller sets none. A URN needs no DNS; pass `--base-iri` (or the
/// `base_iri` option) with your own namespace to publish the graph.
pub const DEFAULT_BASE_IRI: &str = "urn:ontology-anything:";

/// The namespaces under one base IRI.
pub(crate) struct Ns {
    pub(crate) entity: String,
    pub(crate) relation: String,
    pub(crate) vocab: String,
}

impl Ns {
    pub(crate) fn new(base: &str) -> Self {
        let base = base.trim();
        let base = if base.is_empty() {
            DEFAULT_BASE_IRI
        } else {
            base
        };
        if base.ends_with(':') {
            Self {
                entity: format!("{base}entity:"),
                relation: format!("{base}relation:"),
                vocab: format!("{base}vocab:"),
            }
        } else {
            let b = if base.ends_with('/') || base.ends_with('#') {
                base.to_string()
            } else {
                format!("{base}/")
            };
            Self {
                entity: format!("{b}entity/"),
                relation: format!("{b}relation/"),
                vocab: format!("{b}vocab#"),
            }
        }
    }
}

/// True for ids already made by [`stable_entity_id`] (`person_0123456789ab`).
fn is_stable_id(id: &str) -> bool {
    id.rsplit_once('_').is_some_and(|(p, h)| {
        !p.is_empty() && h.len() == 12 && h.chars().all(|c| c.is_ascii_hexdigit())
    })
}

pub(crate) fn xsd_range(prop_type: &str) -> &'static str {
    match prop_type.to_lowercase().as_str() {
        "integer" | "int" => "xsd:integer",
        "number" | "float" => "xsd:decimal",
        "boolean" | "bool" => "xsd:boolean",
        "date" => "xsd:date",
        "datetime" => "xsd:dateTime",
        _ => "xsd:string",
    }
}

pub fn serialize(ir: &OntologyIR) -> Value {
    serialize_with_base(ir, DEFAULT_BASE_IRI)
}

pub fn serialize_with_base(ir: &OntologyIR, base_iri: &str) -> Value {
    let ns = Ns::new(base_iri);
    let mut context = Map::new();
    context.insert("@vocab".into(), json!(ns.vocab));
    for (p, iri) in [
        ("rdf", "http://www.w3.org/1999/02/22-rdf-syntax-ns#"),
        ("rdfs", "http://www.w3.org/2000/01/rdf-schema#"),
        ("owl", "http://www.w3.org/2002/07/owl#"),
        ("xsd", "http://www.w3.org/2001/XMLSchema#"),
    ] {
        context.insert(p.into(), json!(iri));
    }
    context.insert(
        "schema".into(),
        json!({"@id": format!("{}schema", ns.vocab), "@type": "@json"}),
    );
    let class_iri = |name: &str| -> String {
        ir.schema
            .entity_types
            .iter()
            .find(|e| e.name == name)
            .and_then(|e| e.iri.clone())
            .unwrap_or_else(|| format!("{}{}", ns.vocab, name))
    };
    // Type names are terms, so nodes read `"@type": "Product"`.
    for et in &ir.schema.entity_types {
        context.insert(et.name.clone(), json!(class_iri(&et.name)));
        for (pn, pd) in &et.properties {
            let range = xsd_range(&pd.prop_type);
            if matches!(range, "xsd:date" | "xsd:dateTime") && !context.contains_key(pn) {
                context.insert(
                    pn.clone(),
                    json!({"@id": format!("{}{pn}", ns.vocab), "@type": range}),
                );
            }
        }
    }
    // The run's own terms, where the schema's rules are stated.
    let own_class = |name: &str| format!("{}{name}", ns.vocab);
    let own_verb = |rel: &str| format!("{}{}", ns.vocab, to_snake_case(rel));
    let verb_iri = |rel: &str| -> String {
        ir.schema
            .relation_types
            .iter()
            .find(|r| r.name == rel)
            .and_then(|r| r.iri.clone())
            .unwrap_or_else(|| format!("{}{}", ns.vocab, to_snake_case(rel)))
    };
    for rt in &ir.schema.relation_types {
        context.insert(
            to_snake_case(&rt.name),
            json!({ "@id": verb_iri(&rt.name), "@type": "@id" }),
        );
    }
    for r in &ir.relations {
        let verb = to_snake_case(&r.relation_type);
        context
            .entry(verb)
            .or_insert_with(|| json!({ "@id": verb_iri(&r.relation_type), "@type": "@id" }));
    }
    // Stable IRIs, also for strategies whose ids are run-local (`ent_1`).
    let iri_of: HashMap<&str, String> = ir
        .entities
        .iter()
        .map(|e: &Entity| {
            let id = if is_stable_id(&e.id) {
                e.id.clone()
            } else {
                stable_entity_id(&e.entity_type, &entity_identity(&ir.schema, e))
            };
            (e.id.as_str(), format!("{}{id}", ns.entity))
        })
        .collect();
    let iri = |id: &str| -> String {
        iri_of
            .get(id)
            .cloned()
            .unwrap_or_else(|| format!("{}{id}", ns.entity))
    };

    let mut outgoing: HashMap<&str, Vec<&crate::ir::Relation>> = HashMap::new();
    for rel in &ir.relations {
        outgoing
            .entry(rel.source_id.as_str())
            .or_default()
            .push(rel);
    }

    let mut graph: Vec<Value> = Vec::with_capacity(ir.entities.len() * 2 + 8);
    for ent in &ir.entities {
        let mut node = Map::new();
        node.insert("@id".into(), json!(iri(&ent.id)));
        let known = ir
            .schema
            .entity_types
            .iter()
            .any(|t| t.name == ent.entity_type);
        node.insert(
            "@type".into(),
            json!(if known {
                ent.entity_type.clone()
            } else {
                class_iri(&ent.entity_type)
            }),
        );
        node.insert("entity_id".into(), json!(ent.id));
        for (k, v) in &ent.properties {
            node.insert(k.clone(), v.clone());
        }
        if let Some(n) = ent.display_name() {
            node.insert("rdfs:label".into(), json!(n));
        }
        if !ent.aliases.is_empty() {
            node.insert("aliases".into(), json!(ent.aliases));
        }
        node.insert("provenance".into(), json!(ent.provenance));
        if let Some(c) = ent.confidence {
            node.insert("confidence".into(), json!(c));
        }
        if let Some(l) = &ent.lineage {
            node.insert("lineage".into(), json!(l));
        }
        if let Some(rels) = outgoing.get(ent.id.as_str()) {
            let mut by_verb: HashMap<String, Vec<Value>> = HashMap::new();
            for rel in rels {
                by_verb
                    .entry(to_snake_case(&rel.relation_type))
                    .or_default()
                    .push(json!({ "@id": iri(&rel.target_id) }));
            }
            for (verb, targets) in by_verb {
                node.insert(verb, Value::Array(targets));
            }
        }
        graph.push(Value::Object(node));
    }

    // Each relation as a statement, so its evidence survives in RDF.
    for rel in &ir.relations {
        let mut st = Map::new();
        st.insert("@id".into(), json!(format!("{}{}", ns.relation, rel.id)));
        st.insert("@type".into(), json!("rdf:Statement"));
        st.insert("rdf:subject".into(), json!({"@id": iri(&rel.source_id)}));
        st.insert(
            "rdf:predicate".into(),
            json!({"@id": verb_iri(&rel.relation_type)}),
        );
        st.insert("rdf:object".into(), json!({"@id": iri(&rel.target_id)}));
        st.insert("relation_type".into(), json!(rel.relation_type));
        for (k, v) in &rel.properties {
            st.insert(k.clone(), v.clone());
        }
        if let Some(ev) = rel.provenance.iter().find_map(|p| p.evidence.clone()) {
            st.insert("evidence".into(), json!(ev));
        }
        st.insert("provenance".into(), json!(rel.provenance));
        if let Some(c) = rel.confidence {
            st.insert("confidence".into(), json!(c));
        }
        if let Some(l) = &rel.lineage {
            st.insert("lineage".into(), json!(l));
        }
        graph.push(Value::Object(st));
    }

    // The schema as RDFS / OWL declarations.
    for et in &ir.schema.entity_types {
        let mut c = Map::new();
        c.insert("@id".into(), json!(own_class(&et.name)));
        c.insert("@type".into(), json!(["rdfs:Class", "owl:Class"]));
        c.insert("rdfs:label".into(), json!(et.name));
        if let Some(d) = &et.description {
            c.insert("rdfs:comment".into(), json!(d));
        }
        if let Some(p) = &et.subclass_of {
            c.insert("rdfs:subClassOf".into(), json!({"@id": own_class(p)}));
        }
        let mut eq: Vec<Value> = Vec::new();
        if let Some(i) = et.iri.as_ref().filter(|i| **i != own_class(&et.name)) {
            eq.push(json!({"@id": i}));
        }
        eq.extend(et.same_as.iter().map(|s| json!({"@id": s})));
        if !eq.is_empty() {
            c.insert("owl:equivalentClass".into(), Value::Array(eq));
        }
        graph.push(Value::Object(c));
    }
    // One declaration per property name. Several `rdfs:domain` values would mean their
    // intersection, so a property more than one type has gets a union domain, and a range
    // only when every type declares the same one.
    let mut props: Vec<(&String, Vec<String>, Vec<&'static str>)> = Vec::new();
    for et in &ir.schema.entity_types {
        for (pn, pd) in &et.properties {
            let range = xsd_range(&pd.prop_type);
            match props.iter_mut().find(|(n, ..)| *n == pn) {
                Some((_, doms, ranges)) => {
                    doms.push(own_class(&et.name));
                    if !ranges.contains(&range) {
                        ranges.push(range);
                    }
                }
                None => props.push((pn, vec![own_class(&et.name)], vec![range])),
            }
        }
    }
    for (pn, doms, ranges) in props {
        let mut p = Map::new();
        p.insert("@id".into(), json!(format!("{}{pn}", ns.vocab)));
        p.insert(
            "@type".into(),
            json!(["rdf:Property", "owl:DatatypeProperty"]),
        );
        p.insert("rdfs:label".into(), json!(pn));
        p.insert(
            "rdfs:domain".into(),
            if let [one] = doms.as_slice() {
                json!({"@id": one})
            } else {
                let members: Vec<Value> = doms.iter().map(|d| json!({"@id": d})).collect();
                json!({"@type": "owl:Class", "owl:unionOf": {"@list": members}})
            },
        );
        if let [one] = ranges.as_slice() {
            p.insert("rdfs:range".into(), json!({"@id": one}));
        }
        graph.push(Value::Object(p));
    }
    for rt in &ir.schema.relation_types {
        let mut p = Map::new();
        p.insert("@id".into(), json!(own_verb(&rt.name)));
        p.insert(
            "@type".into(),
            json!(["rdf:Property", "owl:ObjectProperty"]),
        );
        p.insert("rdfs:label".into(), json!(rt.name));
        if let Some(d) = &rt.description {
            p.insert("rdfs:comment".into(), json!(d));
        }
        if rt.source != "*" {
            p.insert("rdfs:domain".into(), json!({"@id": own_class(&rt.source)}));
        }
        if rt.target != "*" {
            p.insert("rdfs:range".into(), json!({"@id": own_class(&rt.target)}));
        }
        if let Some(s) = &rt.subclass_of {
            p.insert("rdfs:subPropertyOf".into(), json!({"@id": own_verb(s)}));
        }
        let mut eq: Vec<Value> = Vec::new();
        if let Some(i) = rt.iri.as_ref().filter(|i| **i != own_verb(&rt.name)) {
            eq.push(json!({"@id": i}));
        }
        eq.extend(rt.same_as.iter().map(|s| json!({"@id": s})));
        if !eq.is_empty() {
            p.insert("owl:equivalentProperty".into(), Value::Array(eq));
        }
        graph.push(Value::Object(p));
    }

    let mut root = json!({
        "@context": Value::Object(context),
        "meta": ir.meta,
        "source": ir.source,
        "schema": ir.schema,
        "@graph": graph
    });
    if !ir.held.is_empty() {
        root["held"] = json!(ir.held);
    }
    root
}
