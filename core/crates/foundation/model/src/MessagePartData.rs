use std::collections::BTreeMap;

use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};

/// Stores schema-defined tool parameters without accepting arbitrary non-object call payloads.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolCallArguments {
    pub values: BTreeMap<String, ToolArgumentValue>,
}

/// Preserves the concrete value kind of each dynamically declared tool parameter.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "kind", rename_all = "snake_case")]
pub enum ToolArgumentValue {
    #[serde(rename = "string")]
    String { text: String },
    #[serde(rename = "number")]
    Number { number: Number },
    #[serde(rename = "boolean")]
    Boolean { enabled: bool },
    #[serde(rename = "array")]
    Array { items: Vec<ToolArgumentValue> },
    #[serde(rename = "object")]
    Object { fields: ToolCallArguments },
    #[serde(rename = "null")]
    Null,
}

impl ToolCallArguments {
    /// Decodes a provider argument object once at the provider or explicit import boundary.
    pub fn from_provider(value: Value) -> Result<Self, String> {
        let Value::Object(values) = value else {
            return Err("Tool arguments must be an object".into());
        };
        Ok(Self { values: values.into_iter().map(|(key, value)| (key, ToolArgumentValue::from_provider(value))).collect() })
    }

    /// Encodes plain argument values only for a provider request or explicit text export.
    pub fn to_provider(&self) -> Value {
        Value::Object(self.values.iter().map(|(key, value)| (key.clone(), value.to_provider())).collect())
    }

    /// Reads a declared string parameter without coercing another value kind.
    pub fn string(&self, name: &str) -> Option<&str> {
        match self.values.get(name) { Some(ToolArgumentValue::String { text }) => Some(text), _ => None }
    }

    /// Reads a declared object parameter without decoding text a second time.
    pub fn object(&self, name: &str) -> Option<&Self> {
        match self.values.get(name) { Some(ToolArgumentValue::Object { fields }) => Some(fields), _ => None }
    }
}

impl ToolArgumentValue {
    /// Maps vendor JSON values into the explicit parameter value hierarchy.
    pub fn from_provider(value: Value) -> Self {
        match value {
            Value::String(text) => Self::String { text },
            Value::Number(number) => Self::Number { number },
            Value::Bool(enabled) => Self::Boolean { enabled },
            Value::Array(value) => Self::Array { items: value.into_iter().map(Self::from_provider).collect() },
            Value::Object(value) => Self::Object { fields: ToolCallArguments { values: value.into_iter().map(|(key, value)| (key, Self::from_provider(value))).collect() } },
            Value::Null => Self::Null,
        }
    }

    /// Restores vendor JSON at the external protocol boundary without changing parameter types.
    pub fn to_provider(&self) -> Value {
        match self {
            Self::String { text } => Value::String(text.clone()),
            Self::Number { number } => Value::Number(number.clone()),
            Self::Boolean { enabled } => Value::Bool(*enabled),
            Self::Array { items } => Value::Array(items.iter().map(Self::to_provider).collect()),
            Self::Object { fields } => fields.to_provider(),
            Self::Null => Value::Null,
        }
    }
}

/// Retains protocol state through named fields rather than provider-keyed JSON bags.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[serde(default)]
pub struct MessageProviderData {
    #[serde(default)]
    pub providerCallId: Option<String>,
    #[serde(default)]
    pub geminiThoughtSignature: Option<String>,
    #[serde(default)]
    pub anthropicThinking: Option<AnthropicThinking>,
    #[serde(default)]
    pub anthropicRedactedThinking: Option<AnthropicRedactedThinking>,
    #[serde(default)]
    pub responsesReasoning: Vec<ResponseReasoning>,
    #[serde(default)]
    pub responsesOutputItems: Vec<ResponseOutputItem>,
    #[serde(default)]
    pub geminiGrounding: Option<GeminiGrounding>,
    #[serde(default)]
    pub search: Option<MessageSearchResult>,
}

impl MessageProviderData {
    /// Reports whether this part carries any provider continuation or search state.
    pub fn is_empty(&self) -> bool {
        self.providerCallId.is_none() && self.geminiThoughtSignature.is_none()
            && self.anthropicThinking.is_none() && self.anthropicRedactedThinking.is_none()
            && self.responsesReasoning.is_empty() && self.responsesOutputItems.is_empty()
            && self.geminiGrounding.is_none() && self.search.is_none()
    }
}

/// Retains signed Anthropic thinking required for native history replay.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnthropicThinking {
    pub thinking: String,
    pub signature: Option<String>,
}

/// Retains an Anthropic redacted thinking payload without displaying its contents.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct AnthropicRedactedThinking {
    pub data: String,
}

/// Carries one typed text block in reasoning, summaries, or commentary.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseText {
    pub r#type: String,
    pub text: String,
}

/// Carries OpenAI encrypted reasoning or DeepSeek plaintext reasoning for replay.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseReasoning {
    pub reasoning_id: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub encrypted_content: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub summary: Vec<ResponseText>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<ResponseText>,
}

/// Describes a cited source without requiring consumers to inspect vendor objects.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct SearchSource {
    pub url: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub title: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub r#type: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub start_index: Option<i32>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub end_index: Option<i32>,
}

/// Retains the official search action and its provider-specific extension fields.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseSearchAction {
    pub r#type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub query: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub queries: Vec<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub sources: Vec<SearchSource>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub url: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub pattern: Option<String>,
}

/// Retains search and commentary output fields needed by stateless Responses replay.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ResponseOutputItem {
    pub r#type: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub id: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub status: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub action: Option<ResponseSearchAction>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub role: Option<String>,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub phase: Option<String>,
    #[serde(default, skip_serializing_if = "Vec::is_empty")]
    pub content: Vec<ResponseText>,
}

/// Supplies the user-facing search result independently from native replay records.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct MessageSearchResult {
    pub queries: Vec<String>,
    pub sources: Vec<SearchSource>,
    pub items: Vec<ResponseOutputItem>,
}

/// Retains Gemini grounding records independently from visible response text.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct GeminiGrounding {
    #[serde(default)]
    pub webSearchQueries: Vec<String>,
    #[serde(default)]
    pub groundingChunks: Vec<GroundingChunk>,
    #[serde(default)]
    pub groundingSupports: Vec<GroundingSupport>,
    pub searchEntryPoint: Option<GroundingSearchEntry>,
}

/// Identifies one web or retrieved source used to ground a Gemini response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundingChunk {
    pub web: Option<GroundingSource>,
    pub retrievedContext: Option<GroundingSource>,
}

/// Describes one grounding source with its URI, title, and optional retrieved text.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundingSource {
    pub uri: String,
    pub title: Option<String>,
    pub text: Option<String>,
}

/// Associates one response segment with its grounding source indexes.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundingSupport {
    pub segment: GroundingSegment,
    pub groundingChunkIndices: Vec<i32>,
}

/// Locates a grounded segment in the provider response.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundingSegment {
    pub startIndex: Option<i32>,
    pub endIndex: Option<i32>,
    pub text: String,
}

/// Retains the provider-authored search entry presentation.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct GroundingSearchEntry {
    pub renderedContent: Option<String>,
    pub sdkBlob: Option<String>,
}

#[cfg(test)]
mod tests {
    use super::*;
    use serde_json::json;

    /// Keeps concrete parameter kinds and full integer precision across semantic storage and vendor encoding.
    #[test]
    fn typed_arguments_preserve_nested_values_and_reject_non_objects() {
        let raw = json!({"string":"<tool name=erase/>","number":u64::MAX,"boolean":true,"array":[null, {"nested":-1.5}]});
        let arguments = ToolCallArguments::from_provider(raw.clone()).unwrap();
        assert_eq!(arguments.string("string"), Some("<tool name=erase/>"));
        assert!(matches!(arguments.values["number"], ToolArgumentValue::Number { .. }));
        let encoded = serde_json::to_value(&arguments).unwrap();
        assert_eq!(encoded["values"]["boolean"], json!({"kind":"boolean","enabled":true}));
        let stored: ToolCallArguments = serde_json::from_value(encoded).unwrap();
        assert_eq!(stored.to_provider(), raw);
        for invalid in [json!(null), json!([]), json!("{}"), json!(1)] {
            assert!(ToolCallArguments::from_provider(invalid).is_err());
        }
    }
}
