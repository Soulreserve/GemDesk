use serde::{Deserialize, Serialize};
use std::collections::HashMap;
use std::fs;
use std::path::Path;

const DEFAULT_PRICING_JSON: &str = include_str!("../../config/default_pricing.json");

#[derive(Debug, Clone, Deserialize, Serialize)]
pub struct ModelRate {
    pub input_per_1m: f64,
    #[serde(default)]
    pub cached_input_per_1m: f64,
    pub output_per_1m: f64,
}

#[derive(Debug, Clone, Serialize)]
pub struct CostBreakdown {
    pub input_tokens: i64,
    pub cached_tokens: i64,
    pub output_tokens: i64,
    pub estimated_cost_usd: f64,
}

pub struct PricingTable {
    rates: HashMap<String, ModelRate>,
}

impl PricingTable {
    /// Load user-edited pricing JSON if present; otherwise fall back to bundled defaults.
    pub fn load(config_path: Option<&Path>) -> Self {
        let raw = config_path
            .and_then(|p| fs::read_to_string(p).ok())
            .unwrap_or_else(|| DEFAULT_PRICING_JSON.to_string());

        let rates: HashMap<String, ModelRate> = serde_json::from_str(&raw).unwrap_or_else(|_| {
            serde_json::from_str(DEFAULT_PRICING_JSON).expect("bundled pricing JSON must be valid")
        });

        Self { rates }
    }

    /// Look up a model rate by exact ID first, then prefix match (e.g., `models/gemini-4-hydrogen-001`).
    pub fn rate_for(&self, model: &str) -> Option<&ModelRate> {
        let normalized = model.trim().trim_start_matches("models/");
        if let Some(exact) = self.rates.get(normalized) {
            return Some(exact);
        }

        // Longest prefix match avoids `gemini-4` accidentally shadowing more specific entries
        self.rates
            .iter()
            .filter(|(key, _)| normalized.starts_with(key.as_str()))
            .max_by_key(|(key, _)| key.len())
            .map(|(_, rate)| rate)
    }

    /// Calculate USD cost from Gemini API `usageMetadata` counts.
    /// `prompt_tokens` includes cached tokens when caching is used, so non-cached
    /// input is `prompt_tokens - cached_tokens`.
    pub fn calculate(
        &self,
        model: &str,
        prompt_tokens: i64,
        cached_tokens: i64,
        output_tokens: i64,
    ) -> CostBreakdown {
        let safe_prompt = prompt_tokens.max(0);
        let safe_cached = cached_tokens.clamp(0, safe_prompt);
        let safe_output = output_tokens.max(0);
        let billable_input = safe_prompt - safe_cached;

        let estimated_cost_usd = match self.rate_for(model) {
            Some(rate) => {
                let input_cost = (billable_input as f64 / 1_000_000.0) * rate.input_per_1m;
                let cached_cost = (safe_cached as f64 / 1_000_000.0) * rate.cached_input_per_1m;
                let output_cost = (safe_output as f64 / 1_000_000.0) * rate.output_per_1m;
                input_cost + cached_cost + output_cost
            }
            None => 0.0, // Unknown/custom model: still logs token counts accurately
        };

        CostBreakdown {
            input_tokens: safe_prompt,
            cached_tokens: safe_cached,
            output_tokens: safe_output,
            estimated_cost_usd,
        }
    }
}

