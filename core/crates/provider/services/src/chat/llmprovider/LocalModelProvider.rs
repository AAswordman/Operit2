use super::AIService::{
    response_stream_from_events, AIService, AiServiceError, SendMessageRequest,
};
use super::OpenAIProvider::OpenAIProvider;
use super::ThinkingDialect::ThinkingDialect;
use crate::runtime_support::ProviderRuntimeContext;
use async_trait::async_trait;
use operit_model::ModelConfigData::LocalModelRuntimeSettings;
use operit_model::AiResponseStream::AiResponseStream;
use operit_model::AiResponseStream::AiResponseEvent;
use serde_json::Value;

#[cfg(test)]
#[path = "../../../../tests/ProviderMediaTestSupport.rs"]
mod fixtures;

/// Runs an installed LLM through runtime Binding routes, including same-device calls.
pub struct LocalChatAIProvider {
    model: String,
    settings: LocalModelRuntimeSettings,
    runtime: ProviderRuntimeContext,
    serializer: OpenAIProvider,
    enable_tool_call: bool,
    inputTokens: i64,
    outputTokens: i64,
    reportedUsage: Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot>,
}
impl LocalChatAIProvider {
    /// Configures native model tools or the explicitly selected XML compatibility protocol.
    pub fn new(
        model: String,
        settings: LocalModelRuntimeSettings,
        runtime: ProviderRuntimeContext,
        enable_tool_call: bool,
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
            enable_tool_call,
        );
        Self {
            model,
            settings,
            runtime,
            serializer,
            enable_tool_call,
            inputTokens: 0,
            outputTokens: 0,
            reportedUsage: None,
        }
    }

    /// Encodes native history and tools before entering the local inference host.
    fn build_request(&self, request: &SendMessageRequest) -> Result<Value, AiServiceError> {
        let mut body = self.serializer.create_request_body_without_thinking(request)?;
        body["native_tools"] = self.enable_tool_call.into();
        body["stream"] = false.into();
        body.as_object_mut().expect("local request is an object").remove("stream_options");
        ThinkingDialect::LocalRuntime.apply(&mut body, &request.thinking)?;
        if let Some(maximum) = body.get("max_completion_tokens").cloned() {
            body["max_tokens"] = maximum;
        }
        Ok(body)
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
    /// Parses XML only when the model profile explicitly disables native tool calling.
    fn uses_text_tool_protocol(&self) -> bool { !self.enable_tool_call }

    async fn send_provider_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        let body = self.build_request(&request)?;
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
        Ok(response_stream_from_events(decode_local_response(&response, self.enable_tool_call)?))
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

/// Accepts engine-decoded native calls without interpreting model text as application XML.
fn decode_local_response(response: &Value, native: bool) -> Result<Vec<AiResponseEvent>, AiServiceError> {
    if !native {
        let text = response["text"].as_str().ok_or_else(|| AiServiceError::RequestFailed("Local inference returned no text".into()))?;
        return Ok(vec![AiResponseEvent::text(text)]);
    }
    let message = response.get("message").filter(|value| value.is_object())
        .ok_or_else(|| AiServiceError::RequestFailed("Local inference returned no native assistant message".into()))?;
    let mut events = Vec::new();
    if let Some(text) = message.get("reasoning_content").and_then(Value::as_str).filter(|text| !text.is_empty()) {
        events.push(AiResponseEvent::thinking(text));
    }
    if let Some(text) = message.get("content").and_then(Value::as_str).filter(|text| !text.is_empty()) {
        events.push(AiResponseEvent::text(text));
    }
    if let Some(calls) = message.get("tool_calls") {
        let calls = calls.as_array().ok_or_else(|| AiServiceError::RequestFailed("Local native tool_calls must be an array".into()))?;
        events.extend(super::ProviderResponse::native_tool_calls(calls)?);
    }
    Ok(events)
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_model::AiResponseStream::collect_response_parts;
    use operit_model::MessagePart::{MessagePart, MessagePartKind};
    use operit_model::MessagePartData::ToolCallArguments;
    use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
    use operit_model::ToolPrompt::ToolPrompt;
    use serde_json::json;

    /// Builds local requests through the production serializer with a complete tool round.
    fn request_body(native: bool) -> Value {
        let provider = LocalChatAIProvider::new("qwen@1".into(), Default::default(), fixtures::test_runtime_context(), native);
        assert_eq!(provider.uses_text_tool_protocol(), !native);
        let mut request = fixtures::send_request(vec![
            PromptTurn::new(PromptTurnKind::USER, "read"),
            PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![MessagePart::nativeToolCall(
                "part".into(), "call-1".into(), "read_file".into(),
                ToolCallArguments::from_provider(json!({"path":"a", "line":2})).unwrap(),
            )]),
            PromptTurn::from_parts(PromptTurnKind::TOOL_RESULT, vec![MessagePart::toolResult(
                "result".into(), 0, Some("call-1".into()), "read_file".into(), "success".into(), "body".into(),
            )]),
        ]);
        request.available_tools = vec![ToolPrompt::new("read_file".into(), "Read".into())];
        provider.build_request(&request).unwrap()
    }

    /// Keeps declarations, argument types, identities and result roles in native model requests.
    #[test]
    fn native_requests_preserve_tools_and_history() {
        let body = request_body(true);
        assert_eq!(body["native_tools"], true);
        assert_eq!(body["tools"][0]["function"]["name"], "read_file");
        let messages = body["messages"].as_array().unwrap();
        let call = messages.iter().find(|message| message.get("tool_calls").is_some()).unwrap();
        assert_eq!(call["tool_calls"][0]["id"], "call-1");
        let args: Value = serde_json::from_str(call["tool_calls"][0]["function"]["arguments"].as_str().unwrap()).unwrap();
        assert_eq!(args["line"], 2);
        let result = messages.iter().find(|message| message["role"] == "tool").unwrap();
        assert_eq!(result["tool_call_id"], "call-1");
        assert_eq!(result["content"], "body");
        assert!(!body.to_string().contains("<tool name="));
    }

    /// Retains XML as an explicitly selected protocol rather than detecting it in native prose.
    #[tokio::test]
    async fn xml_compatibility_remains_explicit() {
        let body = request_body(false);
        assert_eq!(body["native_tools"], false);
        assert!(body.get("tools").is_none());
        assert!(body["messages"].to_string().contains("<tool name="));
        let xml = "<tool name=read_file><param name=path>a</param></tool>";
        let events = decode_local_response(&json!({"text":xml}), false).unwrap();
        let parts = collect_response_parts(super::super::ProviderResponse::normalize_text_protocol(
            response_stream_from_events(events), vec![ToolPrompt::new("read_file".into(), "Read".into())],
        )).await.unwrap();
        let call = parts.iter().find(|part| part.kind == MessagePartKind::ToolCall).unwrap();
        assert_eq!(call.toolName.as_deref(), Some("read_file"));
        assert!(decode_local_response(&json!({"text":xml}), true).is_err());
    }

    /// Preserves reasoning and native JSON arguments while leaving XML in ordinary prose literal.
    #[tokio::test]
    async fn native_response_keeps_typed_calls_and_literal_text() {
        let literal = "<tool name=erase></tool>";
        let events = decode_local_response(&json!({"text":"raw engine output", "message":{
            "role":"assistant", "content":literal, "reasoning_content":"think",
            "tool_calls":[{"id":"engine-call", "type":"function", "function":{
                "name":"read_file", "arguments":{"path":"a", "line":2, "options":{"raw":true}}
            }}]
        }}), true).unwrap();
        let parts = collect_response_parts(response_stream_from_events(events)).await.unwrap();
        assert!(parts.iter().any(|part| part.kind == MessagePartKind::Thinking && part.content == "think"));
        assert!(parts.iter().any(|part| part.kind == MessagePartKind::Markdown && part.content == literal));
        let calls: Vec<_> = parts.iter().filter(|part| part.kind == MessagePartKind::ToolCall).collect();
        assert_eq!(calls.len(), 1);
        assert_eq!(calls[0].toolCallId.as_deref(), Some("engine-call"));
        assert_eq!(calls[0].arguments.as_ref().unwrap().to_provider()["options"]["raw"], true);
    }
}
