//! Provider protocol routing for model discovery.

mod endpoint;
mod gemini;
mod request;
mod response;

#[cfg(test)]
mod tests;

use operit_model::ModelConfigData::{
    ApiProviderType, AvailableProviderModel, ProviderOperationSpec, ProviderProfile,
};
use serde_json::Value;

#[derive(Clone, Copy, PartialEq, Eq)]
pub(super) enum DiscoveryProtocol {
    Bearer,
    Anthropic,
    Gemini,
    OpenCode,
    Codex,
}

impl DiscoveryProtocol {
    /// Declares where the shared transport must encode the request's credential.
    pub(super) fn authentication(
        self,
    ) -> crate::chat::llmprovider::ProviderHttp::KeyAuthentication {
        use crate::chat::llmprovider::ProviderHttp::KeyAuthentication;
        match self {
            Self::Gemini => KeyAuthentication::Query("key".into()),
            Self::Anthropic => KeyAuthentication::Header("x-api-key".into()),
            Self::Bearer | Self::OpenCode | Self::Codex => KeyAuthentication::Bearer,
        }
    }
    /// Selects the model-discovery protocol once from the configured provider type.
    pub(super) fn for_provider(provider_type: &ApiProviderType) -> Self {
        match provider_type {
            ApiProviderType::GOOGLE | ApiProviderType::GEMINI_GENERIC => Self::Gemini,
            ApiProviderType::ANTHROPIC | ApiProviderType::ANTHROPIC_GENERIC => Self::Anthropic,
            ApiProviderType::OPENCODE => Self::OpenCode,
            ApiProviderType::OPENAI_CODEX => Self::Codex,
            _ => Self::Bearer,
        }
    }

    /// Builds the URL using the selected discovery protocol and catalog operation.
    pub(super) fn request_url(
        self,
        provider: &ProviderProfile,
        operation: &ProviderOperationSpec,
    ) -> Result<String, String> {
        match self {
            Self::Gemini => gemini::request_url(provider, operation),
            Self::Codex => {
                let mut url = url::Url::parse(&request::catalog_url(provider, operation)?).map_err(|e| e.to_string())?;
                url.query_pairs_mut().append_pair("client_version", "0.177.3");
                Ok(url.into())
            }
            Self::OpenCode if operation.operationType == "list_models" => {
                request::opencode_url(provider)
            }
            _ => request::catalog_url(provider, operation),
        }
    }

    /// Builds protocol authentication headers with explicit user header configuration.
    pub(super) fn request_headers(
        self,
        provider: &ProviderProfile,
    ) -> Result<Vec<(String, String)>, String> {
        let custom_headers = request::custom_headers(provider)?;
        match self {
            Self::Gemini => request::merge_custom_headers(request::json_headers(), &custom_headers),
            Self::Anthropic => request::anthropic_headers(&custom_headers),
            _ => request::bearer_headers(self, provider, &custom_headers),
        }
    }

    /// Selects catalog-declared response items and parses them with the discovery protocol.
    pub(super) fn parse_response(
        self,
        response: &Value,
        operation: &ProviderOperationSpec,
    ) -> Result<Vec<AvailableProviderModel>, String> {
        self.parse_items(response::model_items(response, operation)?, operation)
    }

    /// Reads the declared forward cursor for protocols whose model endpoints
    /// are paginated. Compatible single-page responses may omit it entirely.
    pub(super) fn next_page(self, response: &Value) -> Result<Option<(&'static str, String)>, String> {
        match self {
            Self::Gemini => match response.get("nextPageToken") {
                None | Some(Value::Null) => Ok(None),
                Some(Value::String(token)) if token.is_empty() => Ok(None),
                Some(Value::String(token)) if !token.trim().is_empty() => Ok(Some(("pageToken", token.clone()))),
                _ => Err("Google model nextPageToken must be a string".into()),
            },
            Self::Anthropic => match response.get("has_more") {
                None | Some(Value::Bool(false)) => Ok(None),
                Some(Value::Bool(true)) => response.get("last_id").and_then(Value::as_str)
                    .filter(|id| !id.trim().is_empty())
                    .map(|id| Some(("after_id", id.to_owned())))
                    .ok_or_else(|| "Anthropic model pagination requires last_id when has_more is true".into()),
                _ => Err("Anthropic model has_more must be a boolean".into()),
            },
            _ => Ok(None),
        }
    }

    /// Parses models using protocol-specific discovery semantics.
    fn parse_items(
        self,
        items: &[Value],
        operation: &ProviderOperationSpec,
    ) -> Result<Vec<AvailableProviderModel>, String> {
        match self {
            Self::Gemini => gemini::parse_items(items, operation),
            Self::Codex => parse_codex_items(items, operation),
            _ => response::parse_items(items, operation),
        }
    }
}

/// Projects the account catalog and exposes the advertised Fast tier as a local model alias.
fn parse_codex_items(items: &[Value], operation: &ProviderOperationSpec) -> Result<Vec<AvailableProviderModel>, String> {
    use operit_model::ModelConfigData::ModelListedSpec;
    use operit_model::ModelThinking::{ModelThinkingSpec, ThinkingLevel};
    let mut models = Vec::new();
    for item in items.iter().filter(|item| item["visibility"] == "list") {
        let mut model = response::parse_item(item, operation)?;
        if item["slug"].as_str().is_none_or(|id| id.trim().is_empty()) {
            return Err("Codex returned a model without a valid slug".into());
        }
        let thinking = item["supported_reasoning_levels"].as_array().map(|levels| {
            let mut efforts: Vec<_> = levels.iter().filter_map(|level| ThinkingLevel::fromEffort(level["effort"].as_str()?)).collect();
            efforts.sort_by_key(|level| level.rank());
            efforts.dedup();
            ModelThinkingSpec { supported: efforts.iter().any(|level| level.isOn()), efforts, ..Default::default() }
        });
        model.listed = Some(ModelListedSpec { name: item["display_name"].as_str().map(str::to_owned), thinking, ..Default::default() });
        if item["service_tiers"].as_array().is_some_and(|tiers| tiers.iter().any(|tier| tier["id"] == "priority"))
            || item["additional_speed_tiers"].as_array().is_some_and(|tiers| tiers.iter().any(|tier| tier == "fast")) {
            let mut fast = model.clone();
            fast.modelId.push_str("-fast");
            if let Some(name) = fast.listed.as_mut().and_then(|listed| listed.name.as_mut()) { name.push_str(" (Fast)"); }
            models.push(model);
            models.push(fast);
        } else {
            models.push(model);
        }
    }
    Ok(models)
}
