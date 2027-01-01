//! Gemini model discovery, query-key authentication, and generation-model filtering.

use operit_model::ModelConfigData::{
    AvailableProviderModel, ModelContextSpec, ModelListedSpec, ProviderOperationSpec, ProviderProfile,
};
use serde_json::Value;

use super::response;

/// Builds Gemini's versioned model URL before shared transport authentication.
pub(super) fn request_url(
    provider: &ProviderProfile,
    operation: &ProviderOperationSpec,
) -> Result<String, String> {
    let mut url = url::Url::parse(&provider.endpoint).map_err(|error| error.to_string())?;
    let path = url.path().trim_end_matches('/');
    let segments: Vec<_> = path.split('/').collect();
    let path = if path.is_empty() {
        operation.path.clone()
    } else {
        let index = segments.iter().enumerate().rfind(|(index, segment)| {
            matches!(**segment, "v1" | "v1beta")
                && (index + 1 == segments.len() || segments[index + 1] == "models")
        }).map(|(index, _)| index).ok_or_else(|| format!(
            "unsupported Google model-list endpoint path: {}", url.path()
        ))?;
        format!("{}/models", segments[..=index].join("/"))
    };
    url.set_path(&path);
    url.set_query(None);
    url.set_fragment(None);
    Ok(url.to_string())
}

/// Parses declared generation models using their callable resource names and ordering.
pub(super) fn parse_items(
    items: &[Value],
    operation: &ProviderOperationSpec,
) -> Result<Vec<AvailableProviderModel>, String> {
    let mut models = Vec::new();
    for item in items {
        if !supports_generation(item)? {
            continue;
        }
        let model_id = item
            .get("name")
            .and_then(Value::as_str)
            .and_then(|name| name.strip_prefix("models/"))
            .filter(|id| !id.is_empty() && !id.chars().any(|ch| ch.is_whitespace() || ch == '/'))
            .ok_or_else(|| {
                "Google generation model name must have format models/{model}".to_string()
            })?;
        let mut model = response::parse_item(item, operation)?;
        model.modelId = model_id.to_string();
        // Gemini exposes its input and output budgets independently. Preserve
        // the actual input limit so uncatalogued models do not fall back to the
        // generic context budget. Keep the output limit as listed metadata;
        // it is not an input/context limit or a requested generation setting.
        if model.context.is_none() {
            model.context = token_limit(item, "inputTokenLimit")
                .map(|max_context_tokens| ModelContextSpec {
                    maxContextTokens: max_context_tokens,
                });
        }
        let max_output_tokens = token_limit(item, "outputTokenLimit");
        if model.context.is_some() || max_output_tokens.is_some() {
            model.listed = Some(ModelListedSpec {
                context: model.context.clone(),
                maxOutputTokens: max_output_tokens,
                ..Default::default()
            });
        }
        models.push(model);
    }
    models.sort_by(|left, right| left.modelId.cmp(&right.modelId));
    Ok(models)
}

/// Missing or invalid optional limits say nothing about the model. Do not
/// round numbers, invent a budget, or discard an otherwise callable model.
fn token_limit(item: &Value, field: &str) -> Option<i32> {
    item.get(field)
        .and_then(Value::as_u64)
        .and_then(|tokens| i32::try_from(tokens).ok())
        .filter(|tokens| *tokens > 0)
}

/// Checks declared generation methods without assuming support for missing metadata.
fn supports_generation(item: &Value) -> Result<bool, String> {
    let methods = item
        .get("supportedGenerationMethods")
        .and_then(Value::as_array)
        .ok_or_else(|| "Google model supportedGenerationMethods must be an array".to_string())?;
    let mut supports_generation = false;
    for method in methods {
        let method = method.as_str().ok_or_else(|| {
            "Google model supportedGenerationMethods entries must be strings".to_string()
        })?;
        supports_generation |= method == "generateContent";
    }
    Ok(supports_generation)
}
