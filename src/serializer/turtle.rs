//! RDF 1.1 Turtle, the same graph as JSON-LD in the text form triple stores load.
//!
//! * Entities are `ent:<stable id>` ([`crate::ir::stable_id_map`]) with `a <Type>`,
//!   `rdfs:label`, one triple per property value, `oa:alias`, `oa:confidence` and the
//!   first verified quote as `oa:evidence`.
//! * Each relation is a direct triple on its source, plus an `rdf:Statement` with its
//!   evidence, confidence and properties when it has any.
//! * Entities and statements carry their lineage: `oa:source_blake3`, `oa:strategy`,
//!   `oa:model` and `oa:accepted_by`.
//! * The run is an `oa:ExtractionRun` node whose properties are `meta`
//!   (`oa:extraction_strategy "grounded_v17"`).

use serde_json::Value;
use std::collections::HashMap;
use std::fmt::Write;

use super::json_ld::{xsd_range, Ns};
use super::meta_pairs;
use crate::ir::{stable_id_map, stable_relation_id, FactLineage, OntologyIR, Provenance};
use crate::pipeline::resolver::to_snake_case;

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

/// A string literal with Turtle escapes.
pub(crate) fn literal(s: &str) -> String {
    let mut out = String::with_capacity(s.len() + 2);
    out.push('"');
    for c in s.chars() {
        match c {
            '"' => out.push_str("\\\""),
            '\\' => out.push_str("\\\\"),
            '\n' => out.push_str("\\n"),
            '\r' => out.push_str("\\r"),
            '\t' => out.push_str("\\t"),
            c if (c as u32) < 0x20 || c == '\u{7f}' => {
                let _ = write!(out, "\\u{:04X}", c as u32);
            }
            c => out.push(c),
        }
    }
    out.push('"');
    out
}

/// `<iri>` with the characters Turtle forbids in IRIs percent-encoded.
fn iri(full: &str) -> String {
    let mut out = String::with_capacity(full.len() + 2);
    out.push('<');
    for c in full.chars() {
        if (c as u32) <= 0x20 || matches!(c, '<' | '>' | '"' | '{' | '}' | '|' | '^' | '`' | '\\') {
            let mut buf = [0u8; 4];
            for b in c.encode_utf8(&mut buf).bytes() {
                let _ = write!(out, "%{b:02X}");
            }
        } else {
            out.push(c);
        }
    }
    out.push('>');
    out
}

/// Percent-encodes everything but unreserved ASCII, for a name inside a namespace.
fn local(name: &str) -> String {
    let mut out = String::with_capacity(name.len());
    for b in name.bytes() {
        if b.is_ascii_alphanumeric() || matches!(b, b'_' | b'-' | b'.' | b'~') {
            out.push(b as char);
        } else {
            let _ = write!(out, "%{b:02X}");
        }
    }
    out
}

fn safe_pname(name: &str) -> bool {
    let mut cs = name.chars();
    cs.next()
        .is_some_and(|c| c.is_ascii_alphabetic() || c == '_')
        && cs.all(|c| c.is_ascii_alphanumeric() || c == '_' || c == '-')
}

/// `prefix:name` when `name` is a plain identifier, else the full IRI.
fn term(prefix: &str, ns: &str, name: &str) -> String {
    if safe_pname(name) {
        format!("{prefix}:{name}")
    } else {
        iri(&format!("{ns}{}", local(name)))
    }
}

/// Objects for one JSON value: arrays repeat the predicate, objects become `rdf:JSON`.
fn objects(v: &Value, xsd_hint: Option<&str>) -> Vec<String> {
    match v {
        Value::Null => Vec::new(),
        Value::Bool(b) => vec![b.to_string()],
        Value::Number(n) => {
            let dt = if n.is_i64() || n.is_u64() {
                "xsd:integer"
            } else {
                "xsd:double"
            };
            vec![format!("{}^^{dt}", literal(&n.to_string()))]
        }
        Value::String(s) => match xsd_hint {
            Some(dt @ ("xsd:date" | "xsd:dateTime")) => {
                vec![format!("{}^^{dt}", literal(s))]
            }
            _ => vec![literal(s)],
        },
        Value::Array(a) => a.iter().flat_map(|x| objects(x, xsd_hint)).collect(),
        Value::Object(_) => vec![format!("{}^^rdf:JSON", literal(&v.to_string()))],
    }
}

/// `oa:source_blake3`, `oa:strategy`, `oa:model` and `oa:accepted_by` of one fact.
fn lineage_pos(l: Option<&FactLineage>) -> Vec<(String, Vec<String>)> {
    let Some(l) = l else { return Vec::new() };
    vec![
        ("oa:source_blake3".into(), vec![literal(&l.source_blake3)]),
        ("oa:strategy".into(), vec![literal(&l.strategy)]),
        (
            "oa:model".into(),
            l.models.iter().map(|m| literal(m)).collect(),
        ),
        ("oa:accepted_by".into(), vec![literal(&l.accepted_by)]),
    ]
}

fn evidence(prov: &[Provenance]) -> Option<&str> {
    prov.iter()
        .filter(|p| p.verified != Some(false))
        .find_map(|p| p.evidence.as_deref())
}

/// Writes one subject block: `subject p1 o1 , o2 ;\n    p2 o3 .`
fn block(out: &mut String, subject: &str, pos: &[(String, Vec<String>)]) {
    let pos: Vec<&(String, Vec<String>)> = pos.iter().filter(|(_, o)| !o.is_empty()).collect();
    if pos.is_empty() {
        return;
    }
    out.push_str(subject);
    for (i, (p, objs)) in pos.iter().enumerate() {
        out.push_str(if i == 0 { " " } else { " ;\n    " });
        out.push_str(p);
        out.push(' ');
        out.push_str(&objs.join(" , "));
    }
    out.push_str(" .\n");
}

pub fn serialize(ir: &OntologyIR, base_iri: &str) -> String {
    let ns = Ns::new(base_iri);
    let mut out = String::with_capacity(ir.entities.len() * 256 + ir.relations.len() * 192 + 1024);
    out.push_str("# ontology-anything Turtle export\n");
    for (p, i) in [
        ("rdf", RDF),
        ("rdfs", RDFS),
        ("owl", OWL),
        ("xsd", XSD),
        ("oa", ns.vocab.as_str()),
        ("ent", ns.entity.as_str()),
        ("rel", ns.relation.as_str()),
    ] {
        let _ = writeln!(out, "@prefix {p}: {} .", iri(i));
    }
    out.push('\n');

    // The run.
    let mut run: Vec<(String, Vec<String>)> = vec![("a".into(), vec!["oa:ExtractionRun".into()])];
    for (k, v) in meta_pairs(ir) {
        run.push((term("oa", &ns.vocab, &k), objects(&v, None)));
    }
    block(&mut out, "[]", &run);
    out.push('\n');

    let class = |name: &str| -> String {
        match ir
            .schema
            .entity_types
            .iter()
            .find(|e| e.name == name)
            .and_then(|e| e.iri.as_deref())
        {
            Some(i) => iri(i),
            None => term("oa", &ns.vocab, name),
        }
    };
    let verb = |rel: &str| -> String {
        match ir
            .schema
            .relation_types
            .iter()
            .find(|r| r.name == rel)
            .and_then(|r| r.iri.as_deref())
        {
            Some(i) => iri(i),
            None => term("oa", &ns.vocab, &to_snake_case(rel)),
        }
    };
    let ranges: HashMap<&str, &'static str> = ir
        .schema
        .entity_types
        .iter()
        .flat_map(|e| e.properties.iter())
        .map(|(k, d)| (k.as_str(), xsd_range(&d.prop_type)))
        .collect();

    let ids = stable_id_map(ir);
    let node = |id: &str| -> String {
        let s = ids.get(id).map(String::as_str).unwrap_or(id);
        term("ent", &ns.entity, s)
    };
    let mut outgoing: HashMap<&str, Vec<&crate::ir::Relation>> = HashMap::new();
    for r in &ir.relations {
        outgoing.entry(r.source_id.as_str()).or_default().push(r);
    }

    for e in &ir.entities {
        let mut pos: Vec<(String, Vec<String>)> = vec![("a".into(), vec![class(&e.entity_type)])];
        if let Some(n) = e.display_name() {
            pos.push(("rdfs:label".into(), vec![literal(&n)]));
        }
        for (k, v) in &e.properties {
            let hint = ranges.get(k.as_str()).copied();
            pos.push((term("oa", &ns.vocab, k), objects(v, hint)));
        }
        pos.push((
            "oa:alias".into(),
            e.aliases.iter().map(|a| literal(a)).collect(),
        ));
        if let Some(c) = e.confidence {
            pos.push((
                "oa:confidence".into(),
                vec![format!("{}^^xsd:decimal", literal(&format!("{c}")))],
            ));
        }
        if let Some(ev) = evidence(&e.provenance) {
            pos.push(("oa:evidence".into(), vec![literal(ev)]));
        }
        if let Some(p) = e.provenance.first() {
            pos.push(("oa:locator".into(), vec![literal(&p.to_locator())]));
        }
        pos.extend(lineage_pos(e.lineage.as_ref()));
        if let Some(rels) = outgoing.get(e.id.as_str()) {
            let mut by_verb: Vec<(String, Vec<String>)> = Vec::new();
            for r in rels {
                let v = verb(&r.relation_type);
                let o = node(&r.target_id);
                match by_verb.iter_mut().find(|(x, _)| *x == v) {
                    Some((_, objs)) => {
                        if !objs.contains(&o) {
                            objs.push(o)
                        }
                    }
                    None => by_verb.push((v, vec![o])),
                }
            }
            pos.extend(by_verb);
        }
        block(&mut out, &node(&e.id), &pos);
    }

    // Statements keep each relation's evidence and properties.
    for r in &ir.relations {
        let ev = evidence(&r.provenance);
        if ev.is_none() && r.confidence.is_none() && r.properties.is_empty() && r.lineage.is_none()
        {
            continue;
        }
        let mut pos: Vec<(String, Vec<String>)> = vec![
            ("a".into(), vec!["rdf:Statement".into()]),
            ("rdf:subject".into(), vec![node(&r.source_id)]),
            ("rdf:predicate".into(), vec![verb(&r.relation_type)]),
            ("rdf:object".into(), vec![node(&r.target_id)]),
        ];
        for (k, v) in &r.properties {
            pos.push((term("oa", &ns.vocab, k), objects(v, None)));
        }
        if let Some(c) = r.confidence {
            pos.push((
                "oa:confidence".into(),
                vec![format!("{}^^xsd:decimal", literal(&format!("{c}")))],
            ));
        }
        if let Some(ev) = ev {
            pos.push(("oa:evidence".into(), vec![literal(ev)]));
        }
        pos.extend(lineage_pos(r.lineage.as_ref()));
        let stable = |id: &str| ids.get(id).cloned().unwrap_or_else(|| id.to_string());
        let rid = stable_relation_id(
            &r.relation_type,
            &stable(&r.source_id),
            &stable(&r.target_id),
        );
        block(&mut out, &term("rel", &ns.relation, &rid), &pos);
    }
    out
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn escapes_literals_and_iris() {
        assert_eq!(literal("a\"b\\c\nd"), "\"a\\\"b\\\\c\\nd\"");
        assert_eq!(iri("urn:x y>"), "<urn:x%20y%3E>");
        assert_eq!(term("oa", "urn:v:", "has name"), "<urn:v:has%20name>");
        assert_eq!(term("oa", "urn:v:", "works_at"), "oa:works_at");
    }
}
