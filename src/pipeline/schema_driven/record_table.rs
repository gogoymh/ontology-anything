//! Record tables: a table whose headers are the properties of one entity type becomes one
//! entity of that type per row, with no model call.
//!
//! * The **row type** is the entity type whose properties and keys match the most headers
//!   (at least two). A header matches after case, spacing and punctuation are folded and a
//!   unit in brackets is dropped (`Price (USD)` -> `price`).
//! * Values are coerced to the declared type and enums snapped to the schema's spelling.
//! * A header that names another entity type (`company`), or the object of a relation from
//!   the row type (`supplier` for `WITH_SUPPLIER`), becomes an entity of that type and a
//!   relation from the row entity.
//! * `Total`, `Subtotal`, `Sum` and `합계` rows are not entities.
//! * A pivot table (row labels down, periods across) is unpivoted when one entity type has
//!   a property for the row label, one for the column header and a number for the cell;
//!   otherwise it is left out with a warning.
//!
//! Every value is a verbatim cell, so every fact is grounded at its cell's char range.

use serde_json::{Map, Value};
use std::collections::HashMap;
use tracing::{debug, info, warn};

use super::{fold, normalize_properties, SchemaIndex};
use crate::ir::{Entity, Modality, Provenance, Relation};
use crate::pipeline::grounded_v2::structured::{Cell, Table};
use crate::pipeline::grounded_v3::structured_ext;
use crate::schema::{EntityTypeDef, OntologySchema, SchemaMode};

/// What the record tables of one text yield.
#[derive(Debug, Default)]
pub struct TableFacts {
    pub entities: Vec<Entity>,
    pub relations: Vec<Relation>,
    pub warnings: Vec<String>,
    /// Char ranges of the text that are not a mapped table (prose, unmapped tables), for
    /// the model.
    pub prose: Vec<(usize, usize)>,
    pub tables_mapped: usize,
}

#[derive(Debug, Clone, PartialEq)]
enum Col {
    /// The row entity's name.
    Name,
    /// A declared property of the row entity.
    Prop(String),
    /// An entity of another type, linked to the row entity by `rel` (row entity is the
    /// source when the flag is true).
    Entity {
        ty: String,
        rel: Option<(String, bool)>,
    },
    /// Nothing in the schema; kept as an undeclared property outside strict mode.
    Extra(String),
}

/// Header without a bracketed unit: `Price (USD)` -> `Price`, `Weight [kg]` -> `Weight`.
fn strip_unit(h: &str) -> &str {
    let t = h.trim();
    match t.find(['(', '[']) {
        Some(i) if i > 0 && t.ends_with([')', ']']) => t[..i].trim(),
        _ => t,
    }
}

fn type_names(et: &EntityTypeDef) -> Vec<String> {
    std::iter::once(fold(&et.name))
        .chain(et.synonyms.iter().map(|s| fold(s)))
        .collect()
}

/// The declared property (or key) of `et` that header `h` names.
fn prop_of(et: &EntityTypeDef, h: &str) -> Option<String> {
    let f = fold(strip_unit(h));
    if f.is_empty() {
        return None;
    }
    let tf = fold(&et.name);
    et.properties
        .keys()
        .chain(et.keys.iter())
        .find(|p| {
            let pf = fold(p);
            pf == f || format!("{tf}{pf}") == f
        })
        .cloned()
}

/// The entity type a header names (`company`, `company_name`, `supplier`), other than
/// `row_ty`, and how it links to the row type.
fn entity_col(schema: &OntologySchema, row_ty: &str, h: &str) -> Option<Col> {
    let f = fold(strip_unit(h));
    let named = schema.entity_types.iter().find(|et| {
        et.name != row_ty
            && type_names(et)
                .iter()
                .any(|n| *n == f || format!("{n}name") == f || format!("{n}id") == f)
    });
    let link = |ty: &str| -> Option<(String, bool)> {
        let cands: Vec<(String, bool)> = schema
            .relation_types
            .iter()
            .filter_map(|r| {
                if (r.source == row_ty || r.source == "*") && r.target == ty {
                    Some((r.name.clone(), true))
                } else if r.source == ty && (r.target == row_ty || r.target == "*") {
                    Some((r.name.clone(), false))
                } else {
                    None
                }
            })
            .collect();
        match cands.len() {
            0 => None,
            1 => cands.into_iter().next(),
            _ => cands.into_iter().find(|(r, _)| fold(r).contains(&f)),
        }
    };
    if let Some(et) = named {
        return Some(Col::Entity {
            ty: et.name.clone(),
            rel: link(&et.name),
        });
    }
    // A relation from the row type named after the column: `supplier` -> WITH_SUPPLIER.
    if f.chars().count() >= 4 {
        let hits: Vec<_> = schema
            .relation_types
            .iter()
            .filter(|r| r.source == row_ty && r.target != "*" && fold(&r.name).contains(&f))
            .collect();
        if hits.len() == 1 {
            return Some(Col::Entity {
                ty: hits[0].target.clone(),
                rel: Some((hits[0].name.clone(), true)),
            });
        }
    }
    None
}

/// The row type of a table and each column's role, when at least two headers are its
/// properties or keys.
fn map_columns(schema: &OntologySchema, headers: &[String]) -> Option<(String, Vec<Col>)> {
    let mut best: Option<(&EntityTypeDef, usize)> = None;
    for et in &schema.entity_types {
        let n = headers.iter().filter(|h| prop_of(et, h).is_some()).count();
        if n >= 2 && best.is_none_or(|(_, b)| n > b) {
            best = Some((et, n));
        }
    }
    let (et, _) = best?;
    let names = type_names(et);
    let cols = headers
        .iter()
        .map(|h| {
            let f = fold(strip_unit(h));
            if names.contains(&f) {
                return Col::Name;
            }
            if let Some(p) = prop_of(et, h) {
                return if p == "name" { Col::Name } else { Col::Prop(p) };
            }
            entity_col(schema, &et.name, h).unwrap_or_else(|| Col::Extra(snake(h)))
        })
        .collect();
    Some((et.name.clone(), cols))
}

fn snake(h: &str) -> String {
    let mut out = String::new();
    for c in strip_unit(h).chars() {
        if c.is_alphanumeric() {
            out.extend(c.to_lowercase());
        } else if !out.ends_with('_') && !out.is_empty() {
            out.push('_');
        }
    }
    out.trim_end_matches('_').to_string()
}

/// `Total`, `Grand total`, `Subtotal`, `Sum`, `합계`, `소계`, `총계`.
pub fn is_total_label(v: &str) -> bool {
    let f = fold(v);
    matches!(
        f.as_str(),
        "total" | "grandtotal" | "subtotal" | "sum" | "totals" | "합계" | "소계" | "총계" | "계"
    ) || (f.starts_with("total") && f.len() <= 12)
        || f.starts_with("subtotal")
}

fn cell_prov(c: &Cell) -> Provenance {
    let mut p = Provenance::empty(Modality::Text);
    p.char_start = Some(c.char_start);
    p.char_end = Some(c.char_end);
    p.evidence = Some(c.value.clone());
    p.verified = Some(true);
    p
}

/// Provenance over a row's span: the verbatim row text as evidence.
fn row_prov(text_chars: &[char], cells: &[&Cell]) -> Provenance {
    let s = cells.iter().map(|c| c.char_start).min().unwrap_or(0);
    let e = cells.iter().map(|c| c.char_end).max().unwrap_or(s);
    let mut p = Provenance::empty(Modality::Text);
    p.char_start = Some(s);
    p.char_end = Some(e);
    p.evidence = Some(
        text_chars[s.min(text_chars.len())..e.min(text_chars.len())]
            .iter()
            .collect(),
    );
    p.verified = Some(true);
    p
}

struct Builder<'a> {
    idx: &'a SchemaIndex<'a>,
    mode: SchemaMode,
    out: TableFacts,
    next: usize,
}

impl Builder<'_> {
    fn entity(&mut self, ty: &str, raw: Map<String, Value>, prov: Provenance) -> String {
        let def = self.idx.entity_type(ty);
        let props = normalize_properties(self.idx, ty, def.map(|d| &d.properties), raw, self.mode);
        let id = format!("t{}", self.next);
        self.next += 1;
        self.out.entities.push(Entity {
            lineage: Default::default(),
            id: id.clone(),
            entity_type: ty.to_string(),
            properties: props,
            aliases: Vec::new(),
            provenance: vec![prov],
            confidence: Some(1.0),
        });
        id
    }

    /// An entity named by one cell: `name` and, when the type is keyed by one property,
    /// that key too.
    fn named(&mut self, ty: &str, c: &Cell) -> String {
        let mut raw = Map::new();
        raw.insert("name".into(), Value::String(c.value.clone()));
        if let Some(def) = self.idx.entity_type(ty) {
            if let [k] = def.keys.as_slice() {
                raw.insert(k.clone(), Value::String(c.value.clone()));
            }
        }
        self.entity(ty, raw, cell_prov(c))
    }

    fn relation(&mut self, rel: &str, src: String, dst: String, prov: Provenance) {
        let id = format!("tr{}", self.out.relations.len());
        self.out.relations.push(Relation {
            lineage: Default::default(),
            id,
            relation_type: rel.to_string(),
            source_id: src,
            target_id: dst,
            properties: Default::default(),
            provenance: vec![prov],
            confidence: Some(1.0),
        });
    }

    fn record_table(&mut self, t: &Table, row_ty: &str, cols: &[Col], chars: &[char]) {
        let def = self.idx.entity_type(row_ty);
        let keys: Vec<String> = def.map(|d| d.keys.clone()).unwrap_or_default();
        let (mut rows, mut totals) = (0usize, 0usize);
        for row in &t.rows {
            let cell = |i: usize| row.get(i).and_then(Option::as_ref);
            let label = row.iter().flatten().next();
            let name_cell = cols.iter().position(|c| *c == Col::Name).and_then(cell);
            let key_cells: Vec<&Cell> = cols
                .iter()
                .enumerate()
                .filter(|(_, c)| matches!(c, Col::Prop(p) if keys.contains(p)))
                .filter_map(|(i, _)| cell(i))
                .collect();
            let is_total = label.is_some_and(|l| is_total_label(&l.value))
                && (name_cell.is_none_or(|c| is_total_label(&c.value))
                    && key_cells.iter().all(|c| is_total_label(&c.value)));
            if is_total {
                totals += 1;
                debug!(row = %label.map(|c| c.value.as_str()).unwrap_or(""), "total row is not an entity");
                continue;
            }
            let mut raw = Map::new();
            let mut used: Vec<&Cell> = Vec::new();
            for (i, col) in cols.iter().enumerate() {
                let Some(c) = cell(i) else { continue };
                match col {
                    Col::Name => {
                        raw.insert("name".into(), Value::String(c.value.clone()));
                    }
                    Col::Prop(p) => {
                        raw.insert(p.clone(), Value::String(c.value.clone()));
                    }
                    Col::Extra(k) if !k.is_empty() => {
                        raw.insert(k.clone(), Value::String(c.value.clone()));
                    }
                    _ => continue,
                }
                used.push(c);
            }
            if used.is_empty() {
                continue;
            }
            // A row without a name column is named by its key (`C-2001`).
            if !raw.contains_key("name") {
                if let Some(k) = key_cells.first().or(used.first()) {
                    raw.insert("name".into(), Value::String(k.value.clone()));
                }
            }
            let anchor = name_cell.or(key_cells.first().copied()).unwrap_or(used[0]);
            let mut prov = cell_prov(anchor);
            prov.evidence = row_prov(chars, &used).evidence;
            let row_id = self.entity(row_ty, raw, prov);
            rows += 1;
            for (i, col) in cols.iter().enumerate() {
                let (Col::Entity { ty, rel }, Some(c)) = (col, cell(i)) else {
                    continue;
                };
                let other = self.named(ty, c);
                if let Some((rel, row_is_source)) = rel {
                    let prov = row_prov(chars, &[anchor, c]);
                    let (s, d) = if *row_is_source {
                        (row_id.clone(), other)
                    } else {
                        (other, row_id.clone())
                    };
                    self.relation(rel, s, d, prov);
                }
            }
        }
        info!(
            row_type = row_ty,
            rows,
            total_rows_skipped = totals,
            columns = ?cols,
            "record table extracted deterministically"
        );
    }

    /// Unpivots `label, period1, period2, ...` into one entity per cell. False when no
    /// entity type fits.
    fn pivot_table(&mut self, schema: &OntologySchema, t: &Table, chars: &[char]) -> bool {
        let label_h = fold(strip_unit(&t.headers[0]));
        for et in &schema.entity_types {
            let label_p = et.properties.keys().find(|p| fold(p) == label_h);
            let value_p = et.properties.iter().find(|(p, d)| {
                Some(*p) != label_p
                    && matches!(
                        d.prop_type.to_lowercase().as_str(),
                        "number" | "float" | "integer" | "int"
                    )
            });
            let col_p = et.properties.iter().find(|(p, d)| {
                Some(*p) != label_p
                    && Some(*p) != value_p.map(|v| v.0)
                    && p.as_str() != "name"
                    && matches!(
                        d.prop_type.to_lowercase().as_str(),
                        "string" | "text" | "date"
                    )
            });
            let (Some(label_p), Some((value_p, _)), Some((col_p, _))) = (label_p, value_p, col_p)
            else {
                continue;
            };
            let label_ty = schema
                .entity_types
                .iter()
                .find(|o| o.name != et.name && type_names(o).contains(&label_h))
                .map(|o| o.name.clone());
            let rel = label_ty.as_ref().and_then(|lt| {
                schema.relation_types.iter().find_map(|r| {
                    if r.source == et.name && &r.target == lt {
                        Some((r.name.clone(), true))
                    } else if &r.source == lt && r.target == et.name {
                        Some((r.name.clone(), false))
                    } else {
                        None
                    }
                })
            });
            let (mut cells, mut totals) = (0usize, 0usize);
            let mut labels: HashMap<String, String> = HashMap::new();
            for row in &t.rows {
                let Some(Some(lc)) = row.first() else {
                    continue;
                };
                if is_total_label(&lc.value) {
                    totals += 1;
                    continue;
                }
                for (j, h) in t.headers.iter().enumerate().skip(1) {
                    let Some(Some(vc)) = row.get(j) else { continue };
                    if is_total_label(h) {
                        continue;
                    }
                    let mut raw = Map::new();
                    raw.insert(label_p.clone(), Value::String(lc.value.clone()));
                    raw.insert(col_p.clone(), Value::String(h.clone()));
                    raw.insert(value_p.clone(), Value::String(vc.value.clone()));
                    raw.insert(
                        "name".into(),
                        Value::String(format!("{} {}", lc.value, h.trim())),
                    );
                    let mut prov = cell_prov(vc);
                    prov.evidence = row_prov(chars, &[lc, vc]).evidence;
                    let fig = self.entity(&et.name, raw, prov);
                    cells += 1;
                    if let Some(lt) = &label_ty {
                        let lid = match labels.get(&lc.value) {
                            Some(id) => id.clone(),
                            None => {
                                let id = self.named(lt, lc);
                                labels.insert(lc.value.clone(), id.clone());
                                id
                            }
                        };
                        if let Some((r, fig_is_source)) = &rel {
                            let p = row_prov(chars, &[lc, vc]);
                            let (s, d) = if *fig_is_source {
                                (fig.clone(), lid)
                            } else {
                                (lid, fig.clone())
                            };
                            self.relation(r, s, d, p);
                        }
                    }
                }
            }
            info!(entity_type = %et.name, cells, total_rows_skipped = totals, "pivot table unpivoted");
            return true;
        }
        false
    }
}

/// A table with row labels down the first column and periods or other values across:
/// most headers after the first carry a digit and most cells are numbers.
fn is_pivot(t: &Table) -> bool {
    if t.headers.len() < 3 {
        return false;
    }
    let across = &t.headers[1..];
    let digit_heads = across
        .iter()
        .filter(|h| h.chars().any(|c| c.is_ascii_digit()))
        .count();
    let (mut num, mut all) = (0usize, 0usize);
    for row in &t.rows {
        for c in row.iter().skip(1).flatten() {
            all += 1;
            let v: String = c
                .value
                .chars()
                .filter(|c| !matches!(c, ',' | '$' | '%' | ' '))
                .collect();
            if v.parse::<f64>().is_ok() {
                num += 1;
            }
        }
    }
    digit_heads * 2 > across.len() && all > 0 && num * 10 >= all * 8
}

/// The record tables of `text`, or `None` when it has no table the schema maps (the
/// caller then takes its usual route).
pub(super) fn extract(
    text: &str,
    mime: &str,
    schema: &OntologySchema,
    idx: &SchemaIndex,
    mode: SchemaMode,
) -> Option<TableFacts> {
    let parsed = structured_ext::detect_and_parse_extended(text, mime)?;
    let plans: Vec<Option<(String, Vec<Col>)>> = parsed
        .tables
        .iter()
        .map(|t| map_columns(schema, &t.headers))
        .collect();
    let pivots: Vec<bool> = parsed
        .tables
        .iter()
        .zip(&plans)
        .map(|(t, p)| p.is_none() && is_pivot(t))
        .collect();
    if plans.iter().all(Option::is_none) && !pivots.iter().any(|p| *p) {
        debug!(
            tables = parsed.tables.len(),
            "no table maps to one entity type; usual table route"
        );
        return None;
    }
    let chars: Vec<char> = text.chars().collect();
    let mut b = Builder {
        idx,
        mode,
        out: TableFacts::default(),
        next: 0,
    };
    let mut prose = parsed.prose.clone();
    for ((t, plan), pivot) in parsed.tables.iter().zip(&plans).zip(&pivots) {
        let span = table_span(t);
        match plan {
            Some((ty, cols)) => {
                b.record_table(t, ty, cols, &chars);
                b.out.tables_mapped += 1;
            }
            None if *pivot => {
                if b.pivot_table(schema, t, &chars) {
                    b.out.tables_mapped += 1;
                } else {
                    let msg = format!(
                        "pivot table with columns [{}] at chars {}-{} was not unpivoted: no entity type has a property for its row label, its column header and a number; its values are not in the result",
                        t.headers.join(", "),
                        span.0,
                        span.1
                    );
                    warn!("{msg}");
                    b.out.warnings.push(msg);
                }
            }
            None => {
                debug!(headers = ?t.headers, "table maps to no entity type; read as prose");
                prose.push(span);
            }
        }
    }
    prose.sort();
    b.out.prose = prose;
    Some(b.out)
}

/// Char range a table's cells cover.
fn table_span(t: &Table) -> (usize, usize) {
    let cells = t.rows.iter().flatten().flatten();
    let s = cells.clone().map(|c| c.char_start).min().unwrap_or(0);
    let e = cells.map(|c| c.char_end).max().unwrap_or(s);
    (s, e)
}

/// True when `text` holds a table this module reads (a record table or a pivot table).
pub fn applies(text: &str, mime: &str, schema: &OntologySchema) -> bool {
    let Some(parsed) = structured_ext::detect_and_parse_extended(text, mime) else {
        return false;
    };
    parsed
        .tables
        .iter()
        .any(|t| map_columns(schema, &t.headers).is_some() || is_pivot(t))
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn units_and_totals() {
        assert_eq!(strip_unit("Price (USD)"), "Price");
        assert_eq!(strip_unit("(note)"), "(note)");
        assert!(is_total_label("Total"));
        assert!(is_total_label("Grand Total"));
        assert!(is_total_label("합계"));
        assert!(!is_total_label("Totalenergies Holdings Group"));
        assert_eq!(snake("Stock status"), "stock_status");
    }
}
