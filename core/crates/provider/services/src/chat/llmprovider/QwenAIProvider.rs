use super::AIService::InputEstimate;
use super::OpenAIProvider::RequestTokenInput;
use super::ApiKeyProvider::KeyGetter;
use async_trait::async_trait;
use serde_json::Value;

use super::OpenAIProvider::OpenAIProvider;
use crate::chat::llmprovider::AIService::{AIService, AiServiceError, SendMessageRequest};
use crate::runtime_support::ProviderRuntimeContext;
use operit_model::AiResponseStream::AiResponseStream;

pub struct QwenAIProvider {
    inner: OpenAIProvider,
    runtime_context: ProviderRuntimeContext,
}

impl QwenAIProvider {
    /// Creates a Qwen provider bound to one provider runtime context.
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
        runtime_context: ProviderRuntimeContext,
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
            runtime_context,
        }
    }

    pub fn create_request_body(
        &self,
        request: &SendMessageRequest,
    ) -> Result<Value, AiServiceError> {
        let mut body = self.inner.create_request_body(request)?;
        Ok(body)
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for QwenAIProvider {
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
        self.inner.reset_token_counts();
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
