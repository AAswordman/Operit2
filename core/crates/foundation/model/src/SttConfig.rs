use serde::{Deserialize, Serialize};
use serde_json::Value;

#[derive(Clone, Debug, Default, Deserialize, PartialEq, Eq, Serialize)]
#[allow(non_snake_case)]
pub struct SttHttpHeader {
    pub name: String,
    pub value: String,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[allow(non_snake_case)]
pub struct SttConfig {
    pub id: String,
    pub name: String,
    pub providerType: String,
    pub endpoint: String,
    pub apiKey: String,
    pub model: String,
    pub fileFieldName: String,
    pub modelFieldName: String,
    pub languageFieldName: String,
    #[serde(default)]
    pub requestBody: Option<String>,
    pub responseTextJsonPath: String,
    pub headers: Vec<SttHttpHeader>,
    pub createdAt: i64,
    pub updatedAt: i64,
}

impl SttConfig {
    /// Parses a JSON request template and checks that it includes the recorded audio.
    pub fn jsonAudioTemplate(&self) -> Result<Value, String> {
        let template = self
            .requestBody
            .as_deref()
            .ok_or("STT JSON request body is required")?;
        let body: Value = serde_json::from_str(template)
            .map_err(|error| format!("invalid STT JSON request body: {error}"))?;
        if !body.is_object() || !containsAudioPlaceholder(&body) {
            return Err("STT request body must be a JSON object with an {audioBase64} or {audioDataUrl} value".into());
        }
        Ok(body)
    }
}

/// Looks for an audio placeholder in the template's JSON values.
#[allow(non_snake_case)]
fn containsAudioPlaceholder(value: &Value) -> bool {
    match value {
        Value::String(value) => matches!(value.as_str(), "{audioBase64}" | "{audioDataUrl}"),
        Value::Array(values) => values.iter().any(containsAudioPlaceholder),
        Value::Object(fields) => fields.values().any(containsAudioPlaceholder),
        _ => false,
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[allow(non_snake_case)]
pub struct AvailableSttModel {
    pub model: String,
    pub displayName: String,
    pub description: String,
    pub languages: Vec<String>,
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[allow(non_snake_case)]
pub struct SttProviderCatalogEntry {
    pub providerTypeId: String,
    pub displayName: String,
    pub defaultEndpoint: String,
    pub defaultModel: String,
    pub defaultFileFieldName: String,
    pub defaultModelFieldName: String,
    pub defaultLanguageFieldName: String,
    #[serde(default)]
    pub defaultRequestBody: Option<String>,
    pub defaultResponseTextJsonPath: String,
    pub defaultHeaders: Vec<SttHttpHeader>,
}

pub struct SttProviderType;

impl SttProviderType {
    pub const LOCAL_MODEL: &'static str = "LOCAL_MODEL";
    pub const OPENAI_COMPATIBLE: &'static str = "OPENAI_COMPATIBLE";
    pub const HTTP_STT: &'static str = "HTTP_STT";
    pub const MIMO_STT: &'static str = "MIMO_STT";
    pub const MULTIMODAL_STT: &'static str = "MULTIMODAL_STT";

    /// Identifies providers that submit a JSON audio request.
    pub fn usesJsonAudio(providerType: &str) -> bool {
        matches!(providerType, Self::MIMO_STT | Self::MULTIMODAL_STT)
    }

    /// Normalizes one STT provider type identifier.
    pub fn normalize(providerType: &str) -> String {
        providerType.trim().to_ascii_uppercase()
    }
}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
#[allow(non_snake_case)]
pub struct SttRecognitionResult {
    pub text: String,
}
