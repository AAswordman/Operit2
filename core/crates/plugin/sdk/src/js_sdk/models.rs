//! Configured model summaries exposed to plugins.
use super::{JsFuture, JsNullable};
use super::results::ModelsListSummariesResultData;
use serde::{Deserialize, Serialize};

/// Describes the actual configured model capability flags.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelsCapabilities {
    pub directImage: bool,
    pub directAudio: bool,
    pub directVideo: bool,
    pub toolCall: bool,
}
/// Selects the configured billing unit without changing its wire spelling.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ModelsBillingMode {
    TOKEN,
    COUNT,
}
/// Selects the configured pricing currency.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ModelsPricingCurrency {
    CNY,
    USD,
}
/// Preserves all configured model pricing fields, including explicit nullable prices.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelsPricing {
    pub billingMode: ModelsBillingMode,
    pub inputPricePerMillion: f64,
    pub cachedInputPricePerMillion: JsNullable<f64>,
    pub cacheWritePricePerMillion: JsNullable<f64>,
    pub outputPricePerMillion: f64,
    pub pricePerRequest: f64,
    pub currency: ModelsPricingCurrency,
}
/// Preserves a complete real provider/model summary returned by the host configuration manager.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelsSummary {
    pub providerId: String,
    pub providerName: String,
    pub providerTypeId: String,
    pub endpoint: String,
    pub modelId: String,
    /// Effective function bindings, including functions following the chat model.
    /// An omitted field carries no binding information.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub functions: Option<Vec<String>>,
    pub capabilities: ModelsCapabilities,
    pub pricing: JsNullable<ModelsPricing>,
}
/// Reads configured model summaries from the canonical host manager.
pub trait ModelsHost: Send + Sync {
    /// Returns complete provider/model summaries, capabilities and pricing.
    fn listSummaries(&self) -> JsFuture<ModelsListSummariesResultData>;
}

#[cfg(test)]
mod tests {
    use super::ModelsSummary;
    use serde_json::json;

    /// Accepts and preserves legacy summaries that omit function bindings.
    #[test]
    fn model_summary_function_bindings_are_optional() {
        let mut wire = json!({
            "providerId": "provider",
            "providerName": "Provider",
            "providerTypeId": "test",
            "endpoint": "https://example.invalid",
            "modelId": "model",
            "capabilities": {
                "directImage": false,
                "directAudio": false,
                "directVideo": false,
                "toolCall": false
            },
            "pricing": null
        });
        let legacy: ModelsSummary = serde_json::from_value(wire.clone()).unwrap();
        assert!(legacy.functions.is_none());
        assert_eq!(serde_json::to_value(legacy).unwrap(), wire);

        for functions in [vec![], vec!["CHAT".to_owned()]] {
            wire["functions"] = json!(functions);
            let current: ModelsSummary = serde_json::from_value(wire.clone()).unwrap();
            assert_eq!(current.functions.as_ref(), Some(&functions));
            assert_eq!(serde_json::to_value(current).unwrap(), wire);
        }
    }
}
