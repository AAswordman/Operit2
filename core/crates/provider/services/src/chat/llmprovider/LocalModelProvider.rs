use super::AIService::InputEstimate;
use super::OpenAIProvider::RequestTokenInput;
use arc_swap::ArcSwapOption;
use operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot;
use super::AIService::{
    SharedAiResponseStream, AIService, AiServiceError, SendMessageRequest,
};
use super::OpenAIProvider::OpenAIProvider;
use super::ThinkingDialect::ThinkingDialect;
use crate::chat::EnhancedAIService::MessageCancellationToken;
use crate::runtime_support::ProviderRuntimeContext;
use async_trait::async_trait;
use operit_model::ModelConfigData::LocalModelRuntimeSettings;
use operit_model::AiResponseStream::{
    AiResponseEvent, AiResponseStream, ColdAiResponseStream, TerminalFailureState,
};
use operit_util::stream::Stream::{FnStream, Stream};
use serde_json::Value;
use std::sync::Arc;

#[cfg(test)]
use super::AIService::response_stream_from_events;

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
    reportedUsage: Arc<ArcSwapOption<ProviderUsageSnapshot>>,
    cancellation: MessageCancellationToken,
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
            reportedUsage: Default::default(),
            cancellation: MessageCancellationToken::default(),
        }
    }

    /// Encodes native history and tools before entering the local inference host.
    fn build_request(&self, request: &SendMessageRequest) -> Result<Value, AiServiceError> {
        let mut body = self.serializer.create_request_body_without_thinking(request)?;
        body["native_tools"] = self.enable_tool_call.into();
        body["stream"] = request.stream.into();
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
    fn reported_token_usage(
        &self,
    ) -> Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot> {
        self.reportedUsage.load().as_deref().cloned()
    }

    fn input_token_count(&self) -> i64 {
        self.inputTokens
            + self
                .reportedUsage
                .load()
                .as_deref()
                .and_then(|u| u.totalInputTokens)
                .unwrap_or(0)
    }
    fn output_token_count(&self) -> i64 {
        self.outputTokens
            + self
                .reportedUsage
                .load()
                .as_deref()
                .and_then(|u| u.outputTokens)
                .unwrap_or(0)
    }
    fn provider_model(&self) -> String {
        format!("LOCAL_MODEL:{}", self.model)
    }
    fn reset_token_counts(&mut self) {
        self.inputTokens = 0;
        self.outputTokens = 0;
        self.reportedUsage = Default::default();
    }
    /// Parses XML only when the model profile explicitly disables native tool calling.
    fn uses_text_tool_protocol(&self) -> bool { !self.enable_tool_call }

    /// Cancels this provider's active calls without cancelling the next message.
    fn cancel_streaming(&mut self) {
        std::mem::take(&mut self.cancellation).cancel();
    }

    /// Keeps inference attached to the consumer so dropping a reply also stops native work.
    async fn send_provider_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        let body = self.build_request(&request)?;
        let settings = serde_json::to_value(&self.settings)
            .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
        let output = SharedAiResponseStream::new();
        let producer = output.clone();
        let onToken = request.stream.then(|| {
            let stream = output.clone();
            Box::new(move |thinking: bool, text: &str| {
                stream.emit(if thinking { AiResponseEvent::thinking(text) } else { AiResponseEvent::text(text) });
            }) as Box<dyn Fn(bool, &str) + Send>
        });
        let runtime = self.runtime.clone();
        let binding = self.settings.inferenceBindingKey.clone();
        let model = self.model.clone();
        let native = self.enable_tool_call;
        let usage = Arc::new(ArcSwapOption::empty());
        let reported = usage.clone();
        let cancellation = self.cancellation.clone();
        let failure = TerminalFailureState::new();
        let terminal = failure.clone();
        let mut run = Some(async move {
            let result = cancellation.runUntilCancelled(async {
                runtime.support().generateLocalLlm(binding, model, body, settings, onToken).await
            }).await.ok_or(AiServiceError::RequestCancelled)
                .and_then(|response| response.map_err(AiServiceError::RequestFailed))
                .and_then(|response| finish_local_response(&producer, &response, native, &reported));
            if let Err(error) = result {
                terminal.set(error.to_string());
            }
            producer.close();
        });
        let mut output = Some(output);
        let stream = FnStream::new(move |emit| {
            let run = run.take().expect("local inference may be collected once");
            let mut output = output.take().expect("local response may be collected once");
            Box::pin(async move {
                tokio::join!(run, output.collect(emit));
            })
        });
        self.inputTokens = self.input_token_count();
        self.outputTokens = self.output_token_count();
        self.reportedUsage = usage;
        Ok(Box::new(ColdAiResponseStream::new(stream, failure)))
    }
    /// Estimates exactly the input selected by this request's serializer.
    async fn estimate_input(&self, request: &SendMessageRequest) -> Result<InputEstimate, AiServiceError> {
        let body = self.build_request(request)?;
        Ok(RequestTokenInput::estimate(&body, false))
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
                None,
            )
            .await
            .map_err(AiServiceError::RequestFailed)?;
        Ok(response["text"].as_str().unwrap_or_default().to_string())
    }
}

/// Commits usage, parser tails and complete tool calls without replaying streamed text.
fn finish_local_response(
    stream: &SharedAiResponseStream,
    response: &Value,
    native: bool,
    usage: &ArcSwapOption<ProviderUsageSnapshot>,
) -> Result<(), AiServiceError> {
    let input = response["metadata"]["inputTokens"].as_i64().filter(|n| *n >= 0);
    let cached = response["metadata"]["cachedInputTokens"]
        .as_i64()
        .filter(|&n| input.is_some_and(|total| (0..=total).contains(&n)));
    let output = response["metadata"]["outputTokens"].as_i64().filter(|n| *n >= 0);
    if input.is_some() || output.is_some() {
        usage.compare_and_swap(
            &None::<Arc<ProviderUsageSnapshot>>,
            Some(Arc::new(ProviderUsageSnapshot {
                uncachedInputTokens: input.zip(cached).map(|(total, hits)| total - hits),
                totalInputTokens: input,
                cachedInputTokens: cached,
                outputTokens: output,
                reasoningIncludedInOutput: true,
                ..Default::default()
            })),
        );
    }
    let parts = stream.current_parts();
    for mut event in decode_local_response(response, native)? {
        if let AiResponseEvent::Text { kind, text } = &mut event {
            let sent: String = parts.iter().filter(|part| part.kind == *kind)
                .map(|part| part.content.as_str()).collect();
            if !text.starts_with(&sent) {
                return Err(AiServiceError::RequestFailed("Local stream differs from final response".into()));
            }
            text.drain(..sent.len());
            if text.is_empty() { continue; }
        }
        stream.emit(event);
    }
    Ok(())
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

    /// A stop before collection must not dispatch work or poison a subsequent send.
    #[tokio::test]
    async fn local_stop_cancels_the_pending_request_only() {
        let mut provider = LocalChatAIProvider::new(
            "qwen@1".into(), Default::default(), fixtures::test_runtime_context(), false,
        );
        let request = fixtures::send_request(vec![PromptTurn::new(PromptTurnKind::USER, "Hello")]);
        let stream = provider.send_provider_message(request).await.unwrap();
        provider.cancel_streaming();
        assert_eq!(collect_response_parts(stream).await.unwrap_err(), AiServiceError::RequestCancelled.to_string());
        assert!(!provider.cancellation.isCancelled());
    }

    /// Checks that streamed prefixes are visible before completion and committed only once.
    #[test]
    fn local_stream_preserves_deltas_and_usage() {
        let stream = SharedAiResponseStream::new();
        let usage = ArcSwapOption::empty();
        stream.emit(AiResponseEvent::thinking("why"));
        stream.emit(AiResponseEvent::text("你"));
        assert_eq!(stream.current_parts().last().unwrap().content, "你");
        finish_local_response(&stream, &json!({
            "message":{"reasoning_content":"why", "content":"你好"},
            "metadata":{"inputTokens":4,"cachedInputTokens":3,"outputTokens":3}
        }), true, &usage).unwrap();
        let parts = stream.current_parts();
        assert_eq!(
            parts
                .iter()
                .map(|part| part.content.as_str())
                .collect::<String>(),
            "why你好"
        );
        let counts = usage.load_full().unwrap();
        assert_eq!(counts.totalInputTokens, Some(4));
        assert_eq!(counts.cachedInputTokens, Some(3));
        assert_eq!(counts.uncachedInputTokens, Some(1));
        assert_eq!(counts.outputTokens, Some(3));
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
