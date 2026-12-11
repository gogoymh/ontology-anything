use serde_json::{json, Map, Value};
use std::collections::HashMap;

use crate::ir::OntologyIR;
use crate::pipeline::resolver::to_snake_case;

pub fn serialize(ir: &OntologyIR) -> Value {
    let mut context = Map::new();
    context.insert(
        "ontology".to_string(),
        Value::String("https://ontology-anything.org/vocab/".to_string()),
    );
    context.insert(
        "provenance".to_string(),
        Value::String("https://ontology-anything.org/vocab/provenance".to_string()),
    );
    for et in &ir.schema.entity_types {
        context.insert(
            et.name.clone(),
            Value::String(format!("ontology:{}", et.name)),
        );
    }
    for rt in &ir.schema.relation_types {
        let verb = to_snake_case(&rt.name);
        context.insert(
            verb.clone(),
            json!({
                "@id": format!("ontology:{verb}"),
                "@type": "@id"
            }),
        );
    }

    // Group outgoing relations by source_id
    // Relation properties ride along as a JSON-LD-star `@annotation` on the edge.
    let mut outgoing: HashMap<&str, Vec<&crate::ir::Relation>> = HashMap::new();
    for rel in &ir.relations {
        outgoing
            .entry(rel.source_id.as_str())
            .or_default()
            .push(rel);
    }

    let mut graph: Vec<Value> = Vec::with_capacity(ir.entities.len());
    for ent in &ir.entities {
        let mut node = Map::new();
        node.insert(
            "@id".to_string(),
            Value::String(format!("urn:entity:{}", ent.id)),
        );
        node.insert("@type".to_string(), Value::String(ent.entity_type.clone()));

        for (k, v) in &ent.properties {
            node.insert(k.clone(), v.clone());
        }
        if !ent.aliases.is_empty() {
            node.insert("aliases".to_string(), json!(ent.aliases));
        }
        node.insert("provenance".to_string(), json!(ent.provenance));
        if let Some(c) = ent.confidence {
            node.insert("confidence".to_string(), json!(c));
        }

        if let Some(rels) = outgoing.get(ent.id.as_str()) {
            let mut by_verb: HashMap<String, Vec<Value>> = HashMap::new();
            for rel in rels {
                let verb = to_snake_case(&rel.relation_type);
                let mut edge = json!({ "@id": format!("urn:entity:{}", rel.target_id) });
                if !rel.properties.is_empty() {
                    edge["@annotation"] = json!(rel.properties);
                }
                by_verb.entry(verb).or_default().push(edge);
            }
            for (verb, targets) in by_verb {
                if targets.len() == 1 {
                    node.insert(verb, targets.into_iter().next().unwrap());
                } else {
                    node.insert(verb, Value::Array(targets));
                }
            }
        }

        graph.push(Value::Object(node));
    }

    let mut root = json!({
        "@context": Value::Object(context),
        "meta": ir.meta,
        "@graph": graph
    });
    if !ir.held.is_empty() {
        root["held"] = json!(ir.held);
    }
    root
}
