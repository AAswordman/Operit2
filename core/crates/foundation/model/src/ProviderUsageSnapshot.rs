use serde::{Deserialize, Serialize};

/// Provider-reported counters, including known retry usage; missing fields stay unknown.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
#[allow(non_snake_case)]
pub struct ProviderUsageSnapshot {
    pub uncachedInputTokens: Option<i64>,
    pub cachedInputTokens: Option<i64>,
    pub cacheWriteTokens: Option<i64>,
    pub totalInputTokens: Option<i64>,
    pub outputTokens: Option<i64>,
    pub reasoningTokens: Option<i64>,
    pub reasoningIncludedInOutput: bool,
    pub cacheWriteSeparateBilling: bool,
    /// Provider retry-loop attempts; absent for records without retry tracking.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub attemptCount: Option<u32>,
    /// Attempts with no server usage; their charges are not included in these counters.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub unreportedAttemptCount: Option<u32>,
}

impl ProviderUsageSnapshot {
    /// Distinguishes an explicit zero report from an absent usage payload.
    pub fn has_known_fields(&self) -> bool {
        self.uncachedInputTokens.is_some()
            || self.cachedInputTokens.is_some()
            || self.cacheWriteTokens.is_some()
            || self.totalInputTokens.is_some()
            || self.outputTokens.is_some()
            || self.reasoningTokens.is_some()
    }

    /// Includes separately reported reasoning exactly once, matching the OP1 ledger.
    pub fn billed_output_tokens(&self) -> Option<i64> {
        if self.reasoningIncludedInOutput {
            self.outputTokens
        } else {
            Some(self.outputTokens?.saturating_add(self.reasoningTokens?))
        }
    }

    /// Returns the cache-write ledger component according to the provider's billing model.
    pub fn billed_cache_write_tokens(&self) -> Option<i64> {
        if self.cacheWriteSeparateBilling {
            self.cacheWriteTokens
        } else {
            Some(0)
        }
    }

    /// Prices only reported components; unknown cache splits require identical input prices.
    pub fn estimated_cost(&self, pricing: &crate::ModelConfigData::ModelPricing) -> Option<f64> {
        if pricing.billingMode == crate::BillingMode::BillingMode::COUNT {
            let reportedAttempts = match (self.attemptCount, self.unreportedAttemptCount) {
                (Some(attempts), Some(unreported)) => attempts.saturating_sub(unreported),
                _ => 1,
            };
            if reportedAttempts == 0 { return None; }
            return Some(pricing.pricePerRequest.max(0.0) * f64::from(reportedAttempts));
        }
        let input_cost = if self.cacheWriteSeparateBilling {
            self.uncachedInputTokens? as f64 * pricing.inputPricePerMillion.max(0.0)
                + self.cachedInputTokens? as f64
                    * pricing
                        .cachedInputPricePerMillion
                        .unwrap_or(pricing.inputPricePerMillion)
                        .max(0.0)
                + self.cacheWriteTokens? as f64
                    * pricing.cacheWritePricePerMillion.unwrap_or(0.0).max(0.0)
        } else {
            match (self.uncachedInputTokens, self.cachedInputTokens) {
                (Some(input), Some(cached)) => {
                    input as f64 * pricing.inputPricePerMillion.max(0.0)
                        + cached as f64
                            * pricing
                                .cachedInputPricePerMillion
                                .unwrap_or(pricing.inputPricePerMillion)
                                .max(0.0)
                }
                _ if pricing
                    .cachedInputPricePerMillion
                    .unwrap_or(pricing.inputPricePerMillion)
                    == pricing.inputPricePerMillion =>
                {
                    self.totalInputTokens? as f64 * pricing.inputPricePerMillion.max(0.0)
                }
                _ => return None,
            }
        };
        Some(
            (input_cost
                + self.billed_output_tokens()? as f64 * pricing.outputPricePerMillion.max(0.0))
                / 1_000_000.0,
        )
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use crate::ModelConfigData::{ModelPricing, PricingCurrency};

    /// Count billing covers known reports only and preserves unknown retry charges.
    #[test]
    fn count_pricing_includes_reported_retry_attempts() {
        let mut pricing = ModelPricing::token(0.0, None, 0.0, PricingCurrency::USD);
        pricing.billingMode = crate::BillingMode::BillingMode::COUNT;
        pricing.pricePerRequest = 0.5;
        let mut usage = ProviderUsageSnapshot {
            attemptCount: Some(3), unreportedAttemptCount: Some(1), ..Default::default()
        };
        assert_eq!(usage.estimated_cost(&pricing), Some(1.0));
        usage.unreportedAttemptCount = Some(3);
        assert_eq!(usage.estimated_cost(&pricing), None);
        let legacy: ProviderUsageSnapshot = serde_json::from_str("{}").unwrap();
        assert_eq!(legacy.attemptCount, None);
        assert_eq!(legacy.estimated_cost(&pricing), Some(0.5));
    }

    /// Unknown cache splits cannot establish a price when cache and uncached rates differ.
    #[test]
    fn prices_require_the_reported_components_needed_by_the_configured_rates() {
        let usage = ProviderUsageSnapshot {
            totalInputTokens: Some(1000),
            outputTokens: Some(100),
            reasoningIncludedInOutput: true,
            ..Default::default()
        };
        let different_rates = ModelPricing::token(2.0, Some(1.0), 4.0, PricingCurrency::USD);
        assert_eq!(usage.estimated_cost(&different_rates), None);
        let equal_rates = ModelPricing::token(2.0, Some(2.0), 4.0, PricingCurrency::USD);
        assert!((usage.estimated_cost(&equal_rates).unwrap() - 0.0024).abs() < 1e-12);
    }

    /// A cache-write input component is priced once instead of also being priced as uncached.
    #[test]
    fn anthropic_cache_creation_and_gemini_reasoning_are_not_double_charged() {
        let usage = ProviderUsageSnapshot {
            totalInputTokens: Some(150),
            uncachedInputTokens: Some(20),
            cachedInputTokens: Some(100),
            cacheWriteTokens: Some(30),
            outputTokens: Some(7),
            reasoningIncludedInOutput: true,
            cacheWriteSeparateBilling: true,
            ..Default::default()
        };
        let mut pricing = ModelPricing::token(2.0, Some(1.0), 4.0, PricingCurrency::USD);
        pricing.cacheWritePricePerMillion = Some(3.0);
        assert!((usage.estimated_cost(&pricing).unwrap() - 0.000258).abs() < 1e-12);
        let gemini = ProviderUsageSnapshot {
            outputTokens: Some(5),
            reasoningTokens: Some(8),
            ..Default::default()
        };
        assert_eq!(gemini.billed_output_tokens(), Some(13));
        assert_eq!(
            ProviderUsageSnapshot {
                reasoningTokens: None,
                ..gemini
            }
            .billed_output_tokens(),
            None
        );
    }
}
