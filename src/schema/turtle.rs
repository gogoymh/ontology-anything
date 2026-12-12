//! Reads an OWL or RDFS ontology written in Turtle into an [`OntologySchema`].
//!
//! Understood: `owl:Class` / `rdfs:Class` (with `rdfs:subClassOf`, `rdfs:label`,
//! `rdfs:comment`), `owl:ObjectProperty` and `owl:DatatypeProperty` (or `rdf:Property`,
//! told apart by an XSD range) with `rdfs:domain` and `rdfs:range`, `owl:FunctionalProperty`
//! (each source has one target) and `rdfs:subPropertyOf`. Other OWL rules
//! (`owl:disjointWith`, `owl:equivalentClass`, `owl:inverseOf`, classes defined by an
//! `owl:Restriction`, property characteristics...) cannot be expressed in the schema:
//! [`schema_from_turtle_with_warnings`] names each kind, its count and its targets, and
//! the CLI puts them in `meta.warnings`. Other triples are skipped.
//! The parser covers the Turtle grammar such files use: `@prefix` / `PREFIX`, `@base`,
//! `a`, `;` and `,` lists, `[ ]` blank nodes, `( )` lists, and literals with a language
//! tag or datatype.

use std::collections::{BTreeMap, HashMap};
use tracing::{debug, info};

use super::{EntityTypeDef, OntologySchema, PropertyDef, RelationTypeDef};

const RDF: &str = "http://www.w3.org/1999/02/22-rdf-syntax-ns#";
const RDFS: &str = "http://www.w3.org/2000/01/rdf-schema#";
const OWL: &str = "http://www.w3.org/2002/07/owl#";
const XSD: &str = "http://www.w3.org/2001/XMLSchema#";

#[derive(Debug, Clone, PartialEq)]
enum Term {
    Iri(String),
    Blank(String),
    Literal(String),
}

#[derive(Debug, Clone, PartialEq)]
enum Tok {
    Iri(String),
    Pname(String),
    Blank(String),
    Lit(String),
    Word(String),
    Punct(char),
}

fn tokenize(src: &str) -> Result<Vec<Tok>, String> {
    let c: Vec<char> = src.chars().collect();
    let mut i = 0;
    let mut out = Vec::new();
    let mut line = 1;
    while i < c.len() {
        let ch = c[i];
        if ch == '\n' {
            line += 1;
        }
        if ch.is_whitespace() {
            i += 1;
            continue;
        }
        if ch == '#' {
            while i < c.len() && c[i] != '\n' {
                i += 1;
            }
            continue;
        }
        match ch {
            '<' => {
                let s = i + 1;
                while i < c.len() && c[i] != '>' {
                    i += 1;
                }
                if i >= c.len() {
                    return Err(format!("line {line}: unclosed IRI"));
                }
                out.push(Tok::Iri(c[s..i].iter().collect()));
                i += 1;
            }
            '"' | '\'' => {
                let q = ch;
                let long = i + 2 < c.len() && c[i + 1] == q && c[i + 2] == q;
                i += if long { 3 } else { 1 };
                let mut v = String::new();
                loop {
                    if i >= c.len() {
                        return Err(format!("line {line}: unclosed string"));
                    }
                    if c[i] == '\\' && i + 1 < c.len() {
                        v.push(match c[i + 1] {
                            'n' => '\n',
                            't' => '\t',
                            o => o,
                        });
                        i += 2;
                        continue;
                    }
                    if long {
                        if c[i] == q && i + 2 < c.len() && c[i + 1] == q && c[i + 2] == q {
                            i += 3;
                            break;
                        }
                    } else if c[i] == q {
                        i += 1;
                        break;
                    }
                    if c[i] == '\n' {
                        line += 1;
                    }
                    v.push(c[i]);
                    i += 1;
                }
                // Language tag or datatype: read and drop.
                if i < c.len() && c[i] == '@' {
                    i += 1;
                    while i < c.len() && (c[i].is_alphanumeric() || c[i] == '-') {
                        i += 1;
                    }
                } else if i + 1 < c.len() && c[i] == '^' && c[i + 1] == '^' {
                    i += 2;
                    if i < c.len() && c[i] == '<' {
                        while i < c.len() && c[i] != '>' {
                            i += 1;
                        }
                        i += 1;
                    } else {
                        while i < c.len()
                            && !c[i].is_whitespace()
                            && !matches!(c[i], ';' | ',' | ']' | ')')
                        {
                            if c[i] == '.' && c.get(i + 1).is_none_or(|n| n.is_whitespace()) {
                                break;
                            }
                            i += 1;
                        }
                    }
                }
                out.push(Tok::Lit(v));
            }
            '.' | ';' | ',' | '[' | ']' | '(' | ')' => {
                out.push(Tok::Punct(ch));
                i += 1;
            }
            _ => {
                let s = i;
                while i < c.len()
                    && !c[i].is_whitespace()
                    && !matches!(c[i], ';' | ',' | '[' | ']' | '(' | ')' | '<' | '"')
                {
                    // A final `.` ends the statement, not the name.
                    if c[i] == '.' && c.get(i + 1).is_none_or(|n| n.is_whitespace() || *n == '#') {
                        break;
                    }
                    i += 1;
                }
                let w: String = c[s..i].iter().collect();
                if w.is_empty() {
                    return Err(format!("line {line}: unexpected '{ch}'"));
                }
                if let Some(b) = w.strip_prefix("_:") {
                    out.push(Tok::Blank(b.to_string()));
                } else if w.contains(':') && !w.starts_with('@') {
                    out.push(Tok::Pname(w));
                } else {
                    out.push(Tok::Word(w));
                }
            }
        }
    }
    Ok(out)
}

struct Parser {
    toks: Vec<Tok>,
    at: usize,
    prefixes: HashMap<String, String>,
    base: String,
    triples: Vec<(Term, String, Term)>,
    blanks: usize,
}

impl Parser {
    fn peek(&self) -> Option<&Tok> {
        self.toks.get(self.at)
    }

    fn next(&mut self) -> Option<Tok> {
        let t = self.toks.get(self.at).cloned();
        self.at += 1;
        t
    }

    fn iri(&self, raw: &str) -> String {
        if raw.contains("://") || raw.starts_with("urn:") || self.base.is_empty() {
            raw.to_string()
        } else {
            format!("{}{raw}", self.base)
        }
    }

    fn expand(&self, pname: &str) -> Result<String, String> {
        let (p, local) = pname.split_once(':').unwrap_or(("", pname));
        self.prefixes
            .get(p)
            .map(|ns| format!("{ns}{local}"))
            .ok_or_else(|| format!("unknown prefix '{p}:' in '{pname}'"))
    }

    fn term(&mut self) -> Result<Term, String> {
        match self.next() {
            Some(Tok::Iri(s)) => Ok(Term::Iri(self.iri(&s))),
            Some(Tok::Pname(p)) => Ok(Term::Iri(self.expand(&p)?)),
            Some(Tok::Blank(b)) => Ok(Term::Blank(b)),
            Some(Tok::Lit(v)) => Ok(Term::Literal(v)),
            Some(Tok::Word(w)) if w == "a" => Ok(Term::Iri(format!("{RDF}type"))),
            Some(Tok::Word(w)) => Ok(Term::Literal(w)),
            Some(Tok::Punct('[')) => {
                self.blanks += 1;
                let b = Term::Blank(format!("b{}", self.blanks));
                if self.peek() != Some(&Tok::Punct(']')) {
                    self.predicate_objects(&b)?;
                }
                match self.next() {
                    Some(Tok::Punct(']')) => Ok(b),
                    other => Err(format!("expected ']' but found {other:?}")),
                }
            }
            Some(Tok::Punct('(')) => {
                while self.peek().is_some_and(|t| *t != Tok::Punct(')')) {
                    self.term()?;
                }
                self.next();
                self.blanks += 1;
                Ok(Term::Blank(format!("list{}", self.blanks)))
            }
            other => Err(format!("expected a term but found {other:?}")),
        }
    }

    fn predicate_objects(&mut self, subject: &Term) -> Result<(), String> {
        loop {
            let pred = match self.term()? {
                Term::Iri(p) => p,
                other => return Err(format!("a predicate must be an IRI, not {other:?}")),
            };
            loop {
                let obj = self.term()?;
                self.triples.push((subject.clone(), pred.clone(), obj));
                if self.peek() == Some(&Tok::Punct(',')) {
                    self.next();
                    continue;
                }
                break;
            }
            if self.peek() == Some(&Tok::Punct(';')) {
                while self.peek() == Some(&Tok::Punct(';')) {
                    self.next();
                }
                if matches!(
                    self.peek(),
                    Some(Tok::Punct('.')) | Some(Tok::Punct(']')) | None
                ) {
                    return Ok(());
                }
                continue;
            }
            return Ok(());
        }
    }

    fn run(&mut self) -> Result<(), String> {
        while let Some(t) = self.peek().cloned() {
            match t {
                Tok::Word(w)
                    if w.eq_ignore_ascii_case("@prefix") || w.eq_ignore_ascii_case("prefix") =>
                {
                    self.next();
                    let p = match self.next() {
                        Some(Tok::Pname(p)) => p.trim_end_matches(':').to_string(),
                        other => return Err(format!("expected a prefix name, found {other:?}")),
                    };
                    let ns = match self.next() {
                        Some(Tok::Iri(i)) => i,
                        other => return Err(format!("expected a namespace IRI, found {other:?}")),
                    };
                    self.prefixes.insert(p, ns);
                    if w.starts_with('@') {
                        self.next();
                    }
                }
                Tok::Word(w)
                    if w.eq_ignore_ascii_case("@base") || w.eq_ignore_ascii_case("base") =>
                {
                    self.next();
                    if let Some(Tok::Iri(i)) = self.next() {
                        self.base = i;
                    }
                    if w.starts_with('@') {
                        self.next();
                    }
                }
                _ => {
                    let s = self.term()?;
                    if self.peek() != Some(&Tok::Punct('.')) {
                        self.predicate_objects(&s)?;
                    }
                    match self.next() {
                        Some(Tok::Punct('.')) => {}
                        other => {
                            return Err(format!(
                                "expected '.' at the end of a statement, found {other:?}"
                            ))
                        }
                    }
                }
            }
        }
        Ok(())
    }
}

/// True when `text` looks like Turtle rather than JSON or YAML.
pub fn looks_like_turtle(text: &str) -> bool {
    text.lines()
        .map(str::trim)
        .find(|l| !l.is_empty() && !l.starts_with('#'))
        .is_some_and(|l| {
            let low = l.to_ascii_lowercase();
            low.starts_with("@prefix")
                || low.starts_with("prefix ")
                || low.starts_with("@base")
                || low.starts_with("base <")
        })
}

fn local_name(iri: &str) -> String {
    iri.rsplit(['#', '/', ':'])
        .next()
        .unwrap_or(iri)
        .to_string()
}

fn upper_snake(s: &str) -> String {
    let mut out = String::new();
    let mut prev_lower = false;
    for c in s.chars() {
        if c.is_alphanumeric() {
            if c.is_uppercase() && prev_lower {
                out.push('_');
            }
            out.extend(c.to_uppercase());
            prev_lower = c.is_lowercase() || c.is_ascii_digit();
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
            prev_lower = false;
        }
    }
    out.trim_end_matches('_').to_string()
}

fn xsd_type(iri: &str) -> Option<&'static str> {
    let l = iri.strip_prefix(XSD)?;
    Some(match l {
        "integer" | "int" | "long" | "short" | "nonNegativeInteger" | "positiveInteger" => {
            "integer"
        }
        "decimal" | "double" | "float" => "number",
        "boolean" => "boolean",
        "date" | "gYear" | "gYearMonth" => "date",
        "dateTime" => "datetime",
        _ => "string",
    })
}

/// Parses an OWL / RDFS ontology in Turtle into a schema.
/// Every triple of a Turtle document as `(subject, predicate, object)`: IRIs expanded,
/// blank nodes as `_:<label>`, literals as their text (language tag and datatype
/// dropped). Fails on what this reader cannot parse (unknown prefix, missing `.`).
pub fn parse_triples(text: &str) -> Result<Vec<(String, String, String)>, String> {
    let mut p = Parser {
        toks: tokenize(text)?,
        at: 0,
        prefixes: HashMap::new(),
        base: String::new(),
        triples: Vec::new(),
        blanks: 0,
    };
    p.run()?;
    let show = |t: Term| match t {
        Term::Iri(i) => i,
        Term::Blank(b) => format!("_:{b}"),
        Term::Literal(l) => l,
    };
    Ok(p.triples
        .into_iter()
        .map(|(s, pr, o)| (show(s), pr, show(o)))
        .collect())
}

pub fn schema_from_turtle(text: &str) -> Result<OntologySchema, String> {
    schema_from_turtle_with_warnings(text).map(|(s, _)| s)
}

/// OWL terms the reader turns into schema, or that say nothing about the data.
const OWL_READ: &[&str] = &[
    "Class",
    "ObjectProperty",
    "DatatypeProperty",
    "FunctionalProperty",
    "AnnotationProperty",
    "Ontology",
    "Thing",
    "NamedIndividual",
    "versionInfo",
    "versionIRI",
    "priorVersion",
    "backwardCompatibleWith",
    "incompatibleWith",
    "deprecated",
];

/// Parts of an `owl:Restriction`; reported with the restriction, not on their own.
const OWL_RESTRICTION_PARTS: &[&str] = &[
    "onProperty",
    "someValuesFrom",
    "allValuesFrom",
    "hasValue",
    "hasSelf",
    "cardinality",
    "minCardinality",
    "maxCardinality",
    "qualifiedCardinality",
    "minQualifiedCardinality",
    "maxQualifiedCardinality",
    "onClass",
    "onDataRange",
];

/// One warning per kind of OWL rule the schema cannot hold: its kind, how many and on
/// what, such as `owl:disjointWith not read (2): Employee disjointWith Team; ...`.
fn unread_owl_rules(triples: &[(Term, String, Term)]) -> Vec<String> {
    let rdf_type = format!("{RDF}type");
    let owl_local = |iri: &str| iri.strip_prefix(OWL).map(str::to_string);
    // Terms the file describes go by their local name, others by their full IRI.
    let described: std::collections::HashSet<&str> = triples
        .iter()
        .filter_map(|(s, ..)| match s {
            Term::Iri(i) => Some(i.as_str()),
            _ => None,
        })
        .collect();
    let name = |t: &Term| match t {
        Term::Iri(i) if described.contains(i.as_str()) || i.starts_with(OWL) => local_name(i),
        Term::Iri(i) => i.clone(),
        Term::Blank(_) => "an anonymous class".into(),
        Term::Literal(l) => format!("\"{l}\""),
    };
    let restrictions: Vec<&Term> = triples
        .iter()
        .filter(|(_, p, o)| {
            *p == rdf_type && matches!(o, Term::Iri(i) if *i == format!("{OWL}Restriction"))
        })
        .map(|(s, ..)| s)
        .collect();
    let owner = |b: &Term| -> String {
        triples
            .iter()
            .find(|(s, _, o)| o == b && matches!(s, Term::Iri(_)))
            .map(|(s, ..)| name(s))
            .unwrap_or_else(|| "an anonymous class".into())
    };
    // kind -> targets, in file order.
    let mut kinds: Vec<(String, Vec<String>)> = Vec::new();
    let mut add = |kind: String, target: String| match kinds.iter_mut().find(|(k, _)| *k == kind) {
        Some((_, t)) => t.push(target),
        None => kinds.push((kind, vec![target])),
    };
    for r in &restrictions {
        let parts: Vec<String> = triples
            .iter()
            .filter(|(s, p, _)| s == *r && *p != rdf_type)
            .filter_map(|(_, p, o)| owl_local(p).map(|l| (l, o)))
            .filter(|(l, _)| l != "onProperty")
            .map(|(l, o)| format!("{l} {}", name(o)))
            .collect();
        let on = triples
            .iter()
            .find(|(s, p, _)| s == *r && *p == format!("{OWL}onProperty"))
            .map(|(.., o)| name(o))
            .unwrap_or_default();
        add(
            "owl:Restriction (class defined by a condition)".into(),
            format!("{} ({on} {})", owner(r), parts.join(", ")).replace(" )", ")"),
        );
    }
    for (s, p, o) in triples {
        if restrictions.contains(&s) || restrictions.contains(&o) {
            continue;
        }
        if *p == rdf_type {
            if let Some(l) = match o {
                Term::Iri(i) => owl_local(i),
                _ => None,
            } {
                if !OWL_READ.contains(&l.as_str()) && l != "Restriction" {
                    add(format!("owl:{l}"), name(s));
                }
            }
        } else if let Some(l) = owl_local(p) {
            if !OWL_READ.contains(&l.as_str()) && !OWL_RESTRICTION_PARTS.contains(&l.as_str()) {
                add(format!("owl:{l}"), format!("{} {l} {}", name(s), name(o)));
            }
        }
    }
    kinds
        .into_iter()
        .map(|(kind, targets)| {
            format!(
                "OWL schema: {kind} not read ({}): {}",
                targets.len(),
                targets.join("; ")
            )
        })
        .collect()
}

/// [`schema_from_turtle`] plus one warning per kind of OWL rule it could not read.
pub fn schema_from_turtle_with_warnings(
    text: &str,
) -> Result<(OntologySchema, Vec<String>), String> {
    let mut p = Parser {
        toks: tokenize(text)?,
        at: 0,
        prefixes: HashMap::new(),
        base: String::new(),
        triples: Vec::new(),
        blanks: 0,
    };
    p.run()?;
    let triples = p.triples;
    let warnings = unread_owl_rules(&triples);
    let rdf_type = format!("{RDF}type");
    let iri_of = |t: &Term| match t {
        Term::Iri(i) => Some(i.clone()),
        _ => None,
    };
    let types_of = |s: &str| -> Vec<String> {
        triples
            .iter()
            .filter(|(a, pr, _)| iri_of(a).as_deref() == Some(s) && *pr == rdf_type)
            .filter_map(|(_, _, o)| iri_of(o))
            .collect()
    };
    let objects = |s: &str, pred: &str| -> Vec<Term> {
        triples
            .iter()
            .filter(|(a, pr, _)| iri_of(a).as_deref() == Some(s) && pr == pred)
            .map(|(_, _, o)| o.clone())
            .collect()
    };
    let text_of = |s: &str| -> Option<String> {
        [format!("{RDFS}comment"), format!("{RDFS}label")]
            .iter()
            .find_map(|pred| {
                objects(s, pred).into_iter().find_map(|o| match o {
                    Term::Literal(v) => Some(v),
                    _ => None,
                })
            })
    };

    let mut subjects: Vec<String> = Vec::new();
    for (s, _, _) in &triples {
        if let Some(i) = iri_of(s) {
            if !subjects.contains(&i) {
                subjects.push(i);
            }
        }
    }
    let class_kinds = [format!("{OWL}Class"), format!("{RDFS}Class")];
    let mut classes: Vec<String> = subjects
        .iter()
        .filter(|s| types_of(s).iter().any(|t| class_kinds.contains(t)))
        .cloned()
        .collect();
    // Classes only named as a parent, domain or range still count.
    for (_, pr, o) in &triples {
        if [
            format!("{RDFS}subClassOf"),
            format!("{RDFS}domain"),
            format!("{RDFS}range"),
        ]
        .contains(pr)
        {
            if let Some(i) = iri_of(o) {
                if xsd_type(&i).is_none()
                    && !i.starts_with(RDFS)
                    && !i.starts_with(OWL)
                    && !classes.contains(&i)
                {
                    classes.push(i);
                }
            }
        }
    }
    let class_name = |iri: &str| local_name(iri);

    let mut entity_types: Vec<EntityTypeDef> = classes
        .iter()
        .map(|c| {
            let parent = objects(c, &format!("{RDFS}subClassOf"))
                .into_iter()
                .filter_map(|o| iri_of(&o))
                .find(|o| classes.contains(o));
            let mut properties = BTreeMap::new();
            properties.insert(
                "name".to_string(),
                PropertyDef {
                    prop_type: "string".into(),
                    required: false,
                    description: None,
                    enum_values: None,
                },
            );
            EntityTypeDef {
                name: class_name(c),
                description: text_of(c),
                properties,
                keys: vec!["name".into()],
                synonyms: Vec::new(),
                iri: Some(c.clone()),
                iri_source: None,
                same_as: Vec::new(),
                subclass_of: parent.map(|p| class_name(&p)),
            }
        })
        .collect();

    let mut relation_types: Vec<RelationTypeDef> = Vec::new();
    let prop_kinds = [
        format!("{OWL}ObjectProperty"),
        format!("{OWL}DatatypeProperty"),
        format!("{RDF}Property"),
        format!("{OWL}FunctionalProperty"),
    ];
    let mut skipped = 0usize;
    for s in &subjects {
        let kinds = types_of(s);
        if !kinds.iter().any(|t| prop_kinds.contains(t)) {
            continue;
        }
        let domain = objects(s, &format!("{RDFS}domain"))
            .into_iter()
            .find_map(|o| iri_of(&o));
        let range = objects(s, &format!("{RDFS}range"))
            .into_iter()
            .find_map(|o| iri_of(&o));
        let datatype = kinds.contains(&format!("{OWL}DatatypeProperty"))
            || range
                .as_deref()
                .is_some_and(|r| xsd_type(r).is_some() || r == format!("{RDFS}Literal"));
        let local = local_name(s);
        if datatype {
            let ty = range.as_deref().and_then(xsd_type).unwrap_or("string");
            let Some(d) = domain else {
                debug!(property = %s, "datatype property without rdfs:domain skipped");
                skipped += 1;
                continue;
            };
            if let Some(et) = entity_types
                .iter_mut()
                .find(|e| e.iri.as_deref() == Some(d.as_str()))
            {
                et.properties.insert(
                    to_snake(&local),
                    PropertyDef {
                        prop_type: ty.to_string(),
                        required: false,
                        description: text_of(s),
                        enum_values: None,
                    },
                );
            }
            continue;
        }
        let parent = objects(s, &format!("{RDFS}subPropertyOf"))
            .into_iter()
            .filter_map(|o| iri_of(&o))
            .next();
        relation_types.push(RelationTypeDef {
            name: upper_snake(&local),
            description: text_of(s),
            source: domain.map(|d| class_name(&d)).unwrap_or_else(|| "*".into()),
            target: range.map(|r| class_name(&r)).unwrap_or_else(|| "*".into()),
            properties: BTreeMap::new(),
            cardinality: kinds
                .contains(&format!("{OWL}FunctionalProperty"))
                .then(|| "many_to_one".to_string()),
            iri: Some(s.clone()),
            iri_source: None,
            same_as: Vec::new(),
            subclass_of: parent.map(|p| upper_snake(&local_name(&p))),
        });
    }
    // A sub-property whose parent is not in the file keeps no parent.
    let names: Vec<String> = relation_types.iter().map(|r| r.name.clone()).collect();
    for r in &mut relation_types {
        if r.subclass_of.as_ref().is_some_and(|p| !names.contains(p)) {
            r.subclass_of = None;
        }
    }
    if entity_types.is_empty() {
        return Err("the Turtle file declares no owl:Class or rdfs:Class".into());
    }
    info!(
        classes = entity_types.len(),
        relations = relation_types.len(),
        datatype_properties_skipped = skipped,
        owl_rules_not_read = warnings.len(),
        triples = triples.len(),
        "schema read from Turtle"
    );
    for w in &warnings {
        tracing::warn!("{w}");
    }
    entity_types.sort_by_key(|e| {
        classes
            .iter()
            .position(|c| e.iri.as_deref() == Some(c.as_str()))
    });
    Ok((
        OntologySchema {
            entity_types,
            relation_types,
            constraints: Vec::new(),
        },
        warnings,
    ))
}

fn to_snake(s: &str) -> String {
    upper_snake(s).to_lowercase()
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn reads_classes_properties_and_subclasses() {
        let ttl = r#"@prefix : <http://example.org/biz#> .
@prefix owl: <http://www.w3.org/2002/07/owl#> .
@prefix rdfs: <http://www.w3.org/2000/01/rdf-schema#> .
@prefix xsd: <http://www.w3.org/2001/XMLSchema#> .
:Person a owl:Class ; rdfs:comment "A human being"@en .
:Company a owl:Class .
:Manager a owl:Class ; rdfs:subClassOf :Person .
:worksFor a owl:ObjectProperty , owl:FunctionalProperty ; rdfs:domain :Person ; rdfs:range :Company .
:founded a owl:DatatypeProperty ; rdfs:domain :Company ; rdfs:range xsd:date .
"#;
        let s = schema_from_turtle(ttl).unwrap();
        let names: Vec<&str> = s.entity_types.iter().map(|e| e.name.as_str()).collect();
        assert_eq!(names, ["Person", "Company", "Manager"]);
        assert_eq!(s.entity_types[2].subclass_of.as_deref(), Some("Person"));
        assert_eq!(
            s.entity_types[0].description.as_deref(),
            Some("A human being")
        );
        let r = &s.relation_types[0];
        assert_eq!(
            (r.name.as_str(), r.source.as_str(), r.target.as_str()),
            ("WORKS_FOR", "Person", "Company")
        );
        assert_eq!(r.cardinality.as_deref(), Some("many_to_one"));
        assert_eq!(s.entity_types[1].properties["founded"].prop_type, "date");
        s.validate().unwrap();
    }
}
