//! Gemini model discovery, query-key authentication, and generation-model filtering.

use operit_model::ModelConfigData::{
    AvailableProviderModel, ProviderOperationSpec, ProviderProfile,
};
use serde_json::Value;

use super::response;

/// Builds Gemini's versioned model URL before shared transport authentication.
pub(super) fn request_url(
    provider: &ProviderProfile,
    operation: &ProviderOperationSpec,
) -> Result<String, String> {
    let mut url = url::Url::parse(&provider.endpoint).map_err(|error| error.to_string())?;
    let segments: Vec<_> = url
        .path_segments()
        .ok_or_else(|| "Google model-list endpoint must have URL path segments".to_string())?
        .filter(|segment| !segment.is_empty())
        .collect();
    // Match the version anywhere so gateway prefixes (e.g. /relay/v1beta) are preserved,
    // mirroring the OpenAI-compatible `models_path()` semantics. Rebuild as
    // "<prefix>/<version>/models" instead of discarding the configured prefix.
    // The version may be followed by `models` (and optional trailing resource segments).
    let is_version = |segment: &str| segment == "v1" || segment == "v1beta";
    let path = if segments.is_empty() {
        operation.path.clone()
    } else {
        let version_index = segments.iter().enumerate().find(|(index, segment)| {
            is_version(segment)
                && segments
                    .get(index + 1)
                    .map_or(true, |next| *next == "models")
        });
        match version_index {
            Some((index, _)) => {
                let mut parts = segments[..index + 1].to_vec();
                parts.push("models");
                format!("/{}", parts.join("/"))
            }
            None => {
                return Err(format!(
                    "unsupported Google model-list endpoint path: {}",
                    url.path()
                ));
            }
        }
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
        models.push(model);
    }
    models.sort_by(|left, right| left.modelId.cmp(&right.modelId));
    Ok(models)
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
