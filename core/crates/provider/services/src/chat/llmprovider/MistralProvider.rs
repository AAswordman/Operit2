use super::AIService::InputEstimate;
use super::OpenAIProvider::RequestTokenInput;
use super::ApiKeyProvider::KeyGetter;
use async_trait::async_trait;
use serde_json::{json, Value};

use super::OpenAIProvider::OpenAIProvider;
use crate::chat::llmprovider::AIService::{AIService, AiServiceError, SendMessageRequest};
use operit_model::AiResponseStream::AiResponseStream;
use operit_util::ChatMarkupRegex::{attr_value, tag_ranges, ChatMarkupRegex};

pub struct MistralProvider {
    inner: OpenAIProvider,
}

impl MistralProvider {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        api_endpoint: String,
        key_getter: KeyGetter,
        model_name: String,
        provider_type: String,
        custom_headers: Vec<(String, String)>,
        supports_vision: bool,
        supports_audio: bool,
        supports_video: bool,
        enable_tool_call: bool,
    ) -> Self {
        Self {
            inner: OpenAIProvider::new_with_capabilities(
                api_endpoint,
                key_getter,
                model_name,
                provider_type,
                custom_headers,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
            ),
        }
    }

    pub fn create_request_body(
        &self,
        request: &SendMessageRequest,
    ) -> Result<Value, AiServiceError> {
        let mut request_body = self.inner.create_request_body(request)?;
        if let Some(messages) = request_body
            .get_mut("messages")
            .and_then(Value::as_array_mut)
        {
            let mut next_tool_call_ordinal = 0usize;
            let mut call_ids = std::collections::HashMap::new();
            for message in messages {
                if message["role"] == "tool" {
                    let original = message["tool_call_id"].as_str().expect("tool result requires an ID");
                    message["tool_call_id"] = json!(call_ids.get(original).expect("tool result matches an earlier call"));
                    continue;
                }
                if message.get("role").and_then(Value::as_str) != Some("assistant") {
                    continue;
                }
                if let Some(tool_calls) =
                    message.get_mut("tool_calls").and_then(Value::as_array_mut)
                {
                    for tool_call in tool_calls.iter_mut() {
                        let call_id = generate_mistral_tool_call_id(next_tool_call_ordinal);
                        next_tool_call_ordinal += 1;
                        call_ids.insert(tool_call["id"].as_str().expect("tool call requires an ID").to_string(), call_id.clone());
                        if let Some(object) = tool_call.as_object_mut() {
                            object.insert("id".to_string(), json!(call_id));
                        }
                    }
                }
            }
        }
        Ok(request_body)
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for MistralProvider {
    /// Applies the profile settings to the transport used for model requests.
    fn set_http_options(&mut self, options: operit_model::ModelConfigData::ProviderHttpOptions) {
        self.inner.set_http_options(options);
    }

    /// Forwards server usage independently of the live display counters.
    fn reported_token_usage(&self) -> Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot> {
        self.inner.reported_token_usage()
    }

    fn input_token_count(&self) -> i64 {
        self.inner.input_token_count()
    }
    fn cached_input_token_count(&self) -> i64 {
        self.inner.cached_input_token_count()
    }
    fn output_token_count(&self) -> i64 {
        self.inner.output_token_count()
    }
    fn cache_write_input_token_count(&self) -> i64 {
        self.inner.cache_write_input_token_count()
    }
    fn reasoning_token_count(&self) -> i64 {
        self.inner.reasoning_token_count()
    }
    fn provider_model(&self) -> String {
        self.inner.provider_model()
    }
    fn reset_token_counts(&mut self) {
        self.inner.reset_token_counts();
    }
    fn cancel_streaming(&mut self) {
        self.inner.cancel_streaming();
    }
    /// Selects the same protocol as the underlying request serializer.
    fn uses_text_tool_protocol(&self) -> bool { self.inner.uses_text_tool_protocol() }

    async fn send_provider_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        let request_body = self.create_request_body(&request)?;
        self.inner
            .send_prepared_request(request, request_body)
            .await
    }
    /// Estimates exactly the input selected by this request's serializer.
    async fn estimate_input(&self, request: &SendMessageRequest) -> Result<InputEstimate, AiServiceError> {
        let body = self.create_request_body(request)?;
        Ok(RequestTokenInput::estimate(&body, false))
    }
}

fn generate_mistral_tool_call_id(ordinal: usize) -> String {
    let raw = format!("tool_call:{ordinal}");
    let mut hash: i32 = 0;
    for unit in raw.encode_utf16() {
        hash = hash.wrapping_mul(31).wrapping_add(unit as i32);
    }
    let positive = if hash == i32::MIN {
        0
    } else {
        hash.abs() as u32
    };
    let mut base = to_base36(positive)
        .chars()
        .filter(|ch| ch.is_ascii_alphanumeric())
        .collect::<String>()
        .to_ascii_lowercase();
    if base.is_empty() {
        base = "0".to_string();
    }
    let padded = format!("{base:0>9}");
    if padded.len() > 9 {
        padded[padded.len() - 9..].to_string()
    } else {
        padded
    }
}

fn to_base36(mut value: u32) -> String {
    if value == 0 {
        return "0".to_string();
    }
    let mut chars = Vec::new();
    while value > 0 {
        chars.push(std::char::from_digit(value % 36, 36).unwrap_or('0'));
        value /= 36;
    }
    chars.iter().rev().collect()
}
