use super::ApiKeyProvider::KeyGetter;
use async_trait::async_trait;
use serde_json::Value;

use super::OpenRouterProvider::OpenRouterProvider;
use crate::chat::llmprovider::AIService::{AIService, AiServiceError, SendMessageRequest};
use crate::runtime_support::ProviderRuntimeContext;
use operit_model::AiResponseStream::AiResponseStream;

pub struct NousPortalProvider {
    inner: OpenRouterProvider,
}

impl NousPortalProvider {
    /// Creates a Nous Portal provider bound to one provider runtime context.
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
            inner: OpenRouterProvider::new(
                api_endpoint,
                key_getter,
                model_name,
                provider_type,
                custom_headers,
                supports_vision,
                supports_audio,
                supports_video,
                enable_tool_call,
                runtime_context,
            ),
        }
    }

    pub fn create_request_body(
        &self,
        request: &SendMessageRequest,
    ) -> Result<Value, AiServiceError> {
        self.inner.create_request_body(request)
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for NousPortalProvider {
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
    async fn send_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        self.inner.send_message(request).await
    }
    async fn calculate_input_tokens(
        &self,
        chat_history: &[operit_model::PromptTurn::PromptTurn],
        available_tools: &[operit_model::ToolPrompt::ToolPrompt],
    ) -> Result<i64, AiServiceError> {
        self.inner
            .calculate_input_tokens(chat_history, available_tools)
            .await
    }
}
