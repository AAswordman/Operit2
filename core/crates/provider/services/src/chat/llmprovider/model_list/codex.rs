//! ChatGPT Codex catalog routing and account-specific model metadata.

use http::HeaderMap;
use operit_model::ModelConfigData::{AvailableProviderModel, ModelListedSpec, ProviderOperationSpec, ProviderProfile};
use operit_model::ModelThinking::{ModelThinkingSpec, ThinkingLevel};
use serde_json::{Map, Value};
use std::collections::HashSet;

use super::{request, response};
use crate::chat::llmprovider::CodexOAuth::CODEX_CLIENT_VERSION;
use crate::chat::llmprovider::OpenAIResponsesProvider::apply_codex_headers;

/// Requests the same versioned catalog used by the Codex client.
pub(super) fn request_url(provider: &ProviderProfile, operation: &ProviderOperationSpec) -> Result<String, String> {
    let mut url = url::Url::parse(&request::catalog_url(provider, operation)?)
        .map_err(|error| error.to_string())?;
    url.query_pairs_mut().append_pair("client_version", CODEX_CLIENT_VERSION);
    Ok(url.to_string())
}

/// Uses the inference client's identity and the freshly loaded ChatGPT account.
pub(super) fn request_headers(custom_headers: &Map<String, Value>) -> Result<Vec<(String, String)>, String> {
    let mut headers = request::merge_custom_headers(request::json_headers(), custom_headers)?;
    let mut codex_headers = HeaderMap::new();
    apply_codex_headers(&mut codex_headers, &headers).map_err(|error| error.to_string())?;
    for (name, value) in &codex_headers {
        headers.retain(|(existing, _)| !existing.eq_ignore_ascii_case(name.as_str()));
        headers.push((name.to_string(), value.to_str().map_err(|error| error.to_string())?.to_string()));
    }
    Ok(headers)
}

/// Keeps service-provided IDs, including models absent from the bundled catalog.
pub(super) fn parse_items(items: &[Value], operation: &ProviderOperationSpec) -> Result<Vec<AvailableProviderModel>, String> {
    let mut models = Vec::new();
    let mut seen = HashSet::new();
    for item in items {
        if item.get("visibility").and_then(Value::as_str) == Some("hide") {
            continue;
        }
        let mut model = response::parse_item(item, operation)?;
        model.modelId = model.modelId.trim().to_string();
        if model.modelId.is_empty() {
            return Err("Codex model catalog contains an empty slug".to_string());
        }
        if !seen.insert(model.modelId.to_ascii_lowercase()) {
            continue;
        }
        let thinking = item.get("supported_reasoning_levels").and_then(Value::as_array).map(|options| {
            let mut efforts: Vec<_> = options.iter()
                .filter_map(|option| option.get("effort").and_then(Value::as_str).and_then(ThinkingLevel::fromEffort))
                .collect();
            efforts.sort_by_key(|level| level.rank());
            efforts.dedup();
            ModelThinkingSpec {
                supported: efforts.iter().any(|level| level.isOn()),
                efforts,
                ..ModelThinkingSpec::default()
            }
        });
        model.listed = Some(ModelListedSpec {
            thinking,
            name: item.get("display_name").and_then(Value::as_str)
                .filter(|name| !name.trim().is_empty()).map(str::to_string),
            ..ModelListedSpec::default()
        });
        models.push(model);
    }
    Ok(models)
}
