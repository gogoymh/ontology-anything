//! Frozen model price table (`bench/prices.toml`), compiled into the binary so cost
//! numbers are reproducible regardless of live market prices.

use serde::Deserialize;
use std::collections::BTreeMap;

const FROZEN_PRICES: &str = include_str!("../../bench/prices.toml");

#[derive(Debug, Clone, Copy, Deserialize, PartialEq)]
pub struct ModelPrice {
    /// USD per 1M uncached prompt tokens.
    pub input: f64,
    /// USD per 1M prompt tokens served from the provider prompt cache.
    pub cached_input: f64,
    /// USD per 1M completion tokens (reasoning tokens included).
    pub output: f64,
}

#[derive(Debug, Clone, Deserialize)]
pub struct PriceTable {
    pub snapshot: String,
    #[serde(default)]
    pub source: String,
    pub models: BTreeMap<String, ModelPrice>,
}

impl PriceTable {
    pub fn frozen() -> Self {
        toml::from_str(FROZEN_PRICES).expect("bench/prices.toml must parse")
    }

    /// Looks up a model, tolerating OpenRouter's dated variant suffixes
    /// (`google/gemini-2.5-flash-001` prices as `google/gemini-2.5-flash`).
    pub fn price_for(&self, model: &str) -> Option<ModelPrice> {
        if let Some(p) = self.models.get(model) {
            return Some(*p);
        }
        self.models
            .iter()
            .filter(|(k, _)| {
                model.starts_with(k.as_str())
                    && model[k.len()..]
                        .chars()
                        .next()
                        .map(|c| c == '-' || c == ':' || c == '@')
                        .unwrap_or(false)
                    && !model[k.len()..].starts_with("-lite")
            })
            .max_by_key(|(k, _)| k.len())
            .map(|(_, p)| *p)
    }

    /// Cost of one call. `None` when the model is not in the frozen table.
    pub fn cost(
        &self,
        model: &str,
        prompt_tokens: u64,
        cached_tokens: u64,
        completion_tokens: u64,
    ) -> Option<f64> {
        let p = self.price_for(model)?;
        let cached = cached_tokens.min(prompt_tokens);
        let fresh = prompt_tokens - cached;
        Some(
            (fresh as f64 * p.input
                + cached as f64 * p.cached_input
                + completion_tokens as f64 * p.output)
                / 1_000_000.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn frozen_table_prices_known_models() {
        let t = PriceTable::frozen();
        assert!(t.price_for("google/gemini-2.5-flash").is_some());
        assert_eq!(
            t.price_for("google/gemini-2.5-flash-001"),
            t.price_for("google/gemini-2.5-flash")
        );
        assert_ne!(
            t.price_for("google/gemini-2.5-flash-lite"),
            t.price_for("google/gemini-2.5-flash")
        );
        assert!(t.price_for("unknown/model").is_none());
        let c = t.cost("google/gemini-2.5-flash", 1_000_000, 0, 0).unwrap();
        assert!((c - 0.30).abs() < 1e-9);
        let cached = t
            .cost("google/gemini-2.5-flash", 1_000_000, 1_000_000, 0)
            .unwrap();
        assert!(cached < c);
    }
}
