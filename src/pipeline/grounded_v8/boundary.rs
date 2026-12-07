//! More Korean mention-boundary aliases for `grounded_v8` (zero model calls).
//!
//! v7 copies titles and stacked place names from the text. v8 adds two cases where the
//! model keeps words around a Korean name that are not part of it:
//!
//! * a possessive phrase (`박씨의 딸`, `김 선수의 아내`) is about someone the text does not
//!   name, but it does name the possessor: the possessor's name becomes an alias (`박`,
//!   plus `박씨` as written);
//! * `전` (former) and `현` (current) sit between a name and its title (`전 전 청장`,
//!   `김 현 대표`): once the title is gone the modifier goes too (`전`, `김`).
//!
//! Every alias is a span the source text contains, so no unsupported name is added.

use crate::ir::OntologyIR;
use crate::pipeline::grounded_v7::boundary::strip_title;
use crate::pipeline::grounded_v7::glean::entity_name;

/// Words for "former" / "current" written before a Korean title.
const MODIFIERS: &[&str] = &["전", "현", "前", "現"];

#[derive(Debug, Default, Clone, Copy)]
pub struct BoundaryReport {
    pub possessive: usize,
    pub modifier: usize,
}

fn has_hangul(s: &str) -> bool {
    s.chars().any(|c| ('\u{AC00}'..='\u{D7A3}').contains(&c))
}

/// The possessor named by `박씨의 딸`: `["박씨", "박"]`. Empty when `name` is not a
/// possessive phrase.
pub fn possessor(name: &str) -> Vec<String> {
    let Some((head, tail)) = name.split_once("의 ") else {
        return Vec::new();
    };
    let head = head.trim();
    if head.is_empty() || tail.trim().is_empty() || head.contains('의') {
        return Vec::new();
    }
    let mut out = vec![head.to_string()];
    if let Some(base) = strip_title(head) {
        out.push(base);
    }
    out
}

/// `전 전 청장` -> `전`: the name left after the title and a former/current modifier.
pub fn strip_modifier(name: &str) -> Option<String> {
    let base = strip_title(name)?;
    let (rest, last) = base.trim_end().rsplit_once(' ')?;
    let rest = rest.trim_end();
    (MODIFIERS.contains(&last) && !rest.is_empty()).then(|| rest.to_string())
}

fn push_alias(aliases: &mut Vec<String>, name: &str, alias: String) -> bool {
    if alias == name || aliases.iter().any(|a| a == &alias) {
        return false;
    }
    aliases.push(alias);
    true
}

pub fn apply(ir: &mut OntologyIR, text: &str) -> BoundaryReport {
    let mut report = BoundaryReport::default();
    if !has_hangul(text) {
        return report;
    }
    for e in ir.entities.iter_mut() {
        if e.entity_type != "Person" {
            continue;
        }
        let name = entity_name(e);
        if !has_hangul(&name) {
            continue;
        }
        for alias in possessor(&name) {
            if text.contains(alias.as_str()) && push_alias(&mut e.aliases, &name, alias) {
                report.possessive += 1;
            }
        }
        if let Some(alias) = strip_modifier(&name) {
            if text.contains(alias.as_str()) && push_alias(&mut e.aliases, &name, alias) {
                report.modifier += 1;
            }
        }
    }
    report
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn finds_the_possessor() {
        assert_eq!(possessor("박씨의 딸"), vec!["박씨", "박"]);
        assert_eq!(possessor("김 선수의 아내"), vec!["김 선수", "김"]);
        assert!(possessor("김연아").is_empty());
        assert!(possessor("의 딸").is_empty());
    }

    #[test]
    fn drops_former_and_current_before_a_title() {
        assert_eq!(strip_modifier("전 전 청장").as_deref(), Some("전"));
        assert_eq!(strip_modifier("김 현 대표").as_deref(), Some("김"));
        assert_eq!(strip_modifier("유시진 대위"), None);
        assert_eq!(strip_modifier("전 청장"), None);
    }

    #[test]
    fn adds_only_aliases_the_text_contains() {
        let mut ir: OntologyIR = serde_json::from_value(serde_json::json!({
            "meta": {"input_modality": "text", "schema_mode": "strict",
                     "extraction_strategy": "grounded_v8", "cache_hit": false,
                     "provider": "", "model_used": "", "elapsed_ms": 0},
            "schema": {}, "entities": [
                {"id": "a", "type": "Person", "properties": {"name": "박씨의 딸"}},
                {"id": "b", "type": "Person", "properties": {"name": "전 전 청장"}},
                {"id": "c", "type": "Person", "properties": {"name": "최씨의 아들"}}
            ], "relations": []
        }))
        .unwrap();
        let r = apply(&mut ir, "박씨의 딸이 왔다. 전 전 청장은 말했다. 그의 아들.");
        assert_eq!(ir.entities[0].aliases, vec!["박씨", "박"]);
        assert_eq!(ir.entities[1].aliases, vec!["전"]);
        assert!(ir.entities[2].aliases.is_empty());
        assert_eq!((r.possessive, r.modifier), (2, 1));
    }
}
