use super::AIService::{
    response_stream_from_chunks, AIService, AiServiceError, SendMessageRequest,
};
use super::OpenAIProvider::OpenAIProvider;
use super::ThinkingDialect::ThinkingDialect;
use crate::runtime_support::ProviderRuntimeContext;
use async_trait::async_trait;
use operit_model::ModelConfigData::LocalModelRuntimeSettings;
use operit_model::AiResponseStream::AiResponseStream;

/// Runs an installed LLM through runtime Binding routes, including same-device calls.
pub struct LocalChatAIProvider {
    model: String,
    settings: LocalModelRuntimeSettings,
    runtime: ProviderRuntimeContext,
    serializer: OpenAIProvider,
    inputTokens: i64,
    outputTokens: i64,
    reportedUsage: Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot>,
}
impl LocalChatAIProvider {
    pub fn new(
        model: String,
        settings: LocalModelRuntimeSettings,
        runtime: ProviderRuntimeContext,
    ) -> Self {
        let serializer = OpenAIProvider::new_with_capabilities(
            String::new(),
            String::new().into(),
            model.clone(),
            "LOCAL_MODEL".into(),
            Vec::new(),
            false,
            false,
            false,
            false,
        );
        Self {
            model,
            settings,
            runtime,
            serializer,
            inputTokens: 0,
            outputTokens: 0,
            reportedUsage: None,
        }
    }
}
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for LocalChatAIProvider {
    /// Returns the inference runtime's measured token counts.
    fn reported_token_usage(&self) -> Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot> {
        self.reportedUsage.clone()
    }

    fn input_token_count(&self) -> i64 {
        self.inputTokens
    }
    fn output_token_count(&self) -> i64 {
        self.outputTokens
    }
    fn provider_model(&self) -> String {
        format!("LOCAL_MODEL:{}", self.model)
    }
    fn reset_token_counts(&mut self) {
        self.inputTokens = 0;
        self.outputTokens = 0;
        self.reportedUsage = None;
    }
    /// Local models use the shared text protocol decoder inside AIService.
    fn uses_text_tool_protocol(&self) -> bool { true }

    async fn send_provider_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        let mut body = self
            .serializer
            .create_request_body_without_thinking(&request)?;
        body["stream"] = false.into();
        body.as_object_mut().expect("local request is an object").remove("stream_options");
        ThinkingDialect::LocalRuntime.apply(&mut body, &request.thinking)?;
        if let Some(maximum) = body.get("max_completion_tokens").cloned() {
            body["max_tokens"] = maximum;
        }
        let response = self
            .runtime
            .support()
            .generateLocalLlm(
                self.settings.inferenceBindingKey.clone(),
                self.model.clone(),
                body,
                serde_json::to_value(&self.settings)
                    .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?,
            )
            .await
            .map_err(AiServiceError::RequestFailed)?;
        self.inputTokens += response["metadata"]["inputTokens"].as_i64().unwrap_or(0);
        self.outputTokens += response["metadata"]["outputTokens"].as_i64().unwrap_or(0);
        let input = response["metadata"]["inputTokens"].as_i64().filter(|n| *n >= 0);
        let output = response["metadata"]["outputTokens"].as_i64().filter(|n| *n >= 0);
        self.reportedUsage = (input.is_some() || output.is_some()).then_some(
            operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot {
                uncachedInputTokens: input,
                totalInputTokens: input,
                cachedInputTokens: Some(0),
                outputTokens: output,
                reasoningIncludedInOutput: true,
                ..Default::default()
            },
        );
        let text = response["text"].as_str().ok_or_else(|| {
            AiServiceError::RequestFailed("Local inference returned no text".into())
        })?;
        Ok(response_stream_from_chunks(vec![text.to_string()]))
    }
    async fn calculate_input_tokens(
        &self,
        history: &[operit_model::PromptTurn::PromptTurn],
        tools: &[operit_model::ToolPrompt::ToolPrompt],
    ) -> Result<i64, AiServiceError> {
        self.serializer.calculate_input_tokens(history, tools).await
    }
    async fn test_connection(&self) -> Result<String, AiServiceError> {
        let response = self
            .runtime
            .support()
            .generateLocalLlm(
                self.settings.inferenceBindingKey.clone(),
                self.model.clone(),
                serde_json::json!({"messages":[{"role":"user","content":"Hi"}],"max_tokens":4}),
                serde_json::to_value(&self.settings)
                    .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?,
            )
            .await
            .map_err(AiServiceError::RequestFailed)?;
        Ok(response["text"].as_str().unwrap_or_default().to_string())
    }
}
