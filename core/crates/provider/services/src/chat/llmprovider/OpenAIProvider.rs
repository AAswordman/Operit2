use operit_model::AiResponseStream::{AiResponseStream, AiResponseEvent};
use super::ApiKeyProvider::KeyGetter;
use super::FirstOutputDeadline::FirstOutputDeadline;
use super::ProviderHttp::KeyAuthentication;
use async_trait::async_trait;
use http::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex};
use tokio::sync::watch;
use uuid::Uuid;

use super::DeepseekProvider::DeepseekResponsesPayloadAdapter;
use super::OpenAIResponsesProvider::{
    build_responses_web_search_chunks,
    OpenAIResponsesPayloadAdapter,
};
use super::StreamingResponseLines::SseDecoder;
use super::StructuredToolCallBridge::StructuredToolCallBridge;
use super::ThinkingDialect::{apply_thinking, ThinkingDialect};
use crate::chat::llmprovider::AIService::{
    response_stream_from_chunks, retry_error_text, retry_message, AIService, AiServiceError,
    SendMessageRequest, SharedAiResponseStream, ExtendedTokenCounts, TokenCounts,
    parse_extended_usage_counts,
};
use crate::chat::llmprovider::MediaLinkParser::{MediaLink, MediaLinkParser};
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_model::ModelParameter::ModelParameter;
use operit_model::ModelParameter::ParameterValueType;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot;
use operit_model::ToolPrompt::ToolPrompt;
use operit_util::stream::RevisableTextStream::{
     TextStreamEvent, TextStreamEventType,
};
use operit_util::AppLogger::AppLogger;
use operit_util::ChatMarkupRegex::ChatMarkupRegex;
use operit_util::ChatUtils::ChatUtils;
use operit_util::TokenCacheManager::TokenCacheManager;

const PROVIDER_TRANSPORT_LOG_TAG: &str = "ProviderTransport";

/// Projects the final Chat or Responses request into the text consumed by the token estimator.
pub(crate) struct RequestTokenInput {
    history: Vec<(String, String)>,
    tools: Option<String>,
}

impl RequestTokenInput {
    /// Reads text blocks without charging binary media, opaque signatures or protocol envelopes as prose.
    fn append_text(text: &mut String, value: &Value) {
        match value {
            Value::String(content) => text.push_str(content),
            Value::Array(blocks) => {
                for block in blocks {
                    if let Some(content) = block["text"].as_str() { text.push_str(content); }
                }
            }
            _ => {}
        }
    }

    /// Extracts a function's public name and the exact arguments sent to the model.
    fn append_function(text: &mut String, function: &Value) {
        for key in ["name", "arguments"] {
            if let Some(value) = function[key].as_str() { text.push_str(value); }
        }
    }

    /// Preserves per-message boundaries for the existing prefix cache.
    pub(crate) fn from_request(body: &Value, responses: bool) -> Self {
        let mut history = Vec::new();
        if let Some(instructions) = body["instructions"].as_str().filter(|s| !s.is_empty()) {
            history.push(("system".into(), instructions.to_owned()));
        }
        let items = &body[if responses { "input" } else { "messages" }];
        for item in items.as_array().expect("provider input is an array") {
            let role = match item["role"].as_str() {
                Some(role) => role,
                None => item["type"].as_str().expect("Responses records have a type"),
            };
            let mut text = String::new();
            for key in ["reasoning_content", "summary", "content", "output"] {
                Self::append_text(&mut text, &item[key]);
            }
            if item["type"] == "function_call" { Self::append_function(&mut text, item); }
            if let Some(calls) = item["tool_calls"].as_array() {
                for call in calls { Self::append_function(&mut text, &call["function"]); }
            }
            history.push((role.to_owned(), text));
        }
        Self { history, tools: body.get("tools").map(Value::to_string) }
    }

    /// Only requests entering the transport advance the prefix cache.
    pub(crate) fn count(&self, cache: &mut TokenCacheManager, update: bool) -> i64 {
        cache.calculate_input_tokens(&self.history, self.tools.as_deref(), update)
    }
}

#[derive(Clone)]
pub struct OpenAIProvider {
    pub api_endpoint: String,
    pub key_getter: KeyGetter,

    pub model_name: String,
    pub provider_type: String,
    pub supports_vision: bool,
    pub supports_audio: bool,
    pub supports_video: bool,
    pub enable_tool_call: bool,
    pub custom_headers: Vec<(String, String)>,
    pub preserve_reasoning_content: bool,
    gateway_binding: Option<String>,
    responsesProtocol: ResponsesStreamProtocol,
    use_responses_api: bool,
    state: Arc<Mutex<OpenAIProviderState>>,
}

/// Selects provider-specific handling for official Responses stream items.
#[derive(Clone, Copy, Debug, Eq, PartialEq)]
pub(crate) enum ResponsesStreamProtocol {
    OpenAi,
    Deepseek,
}

struct OpenAIProviderState {
    reportedUsage: Option<ProviderUsageSnapshot>,
    previousAttemptUsage: Vec<Option<ProviderUsageSnapshot>>,
    inputTokenCount: i64,
    cachedInputTokenCount: i64,
    cacheWriteInputTokenCount: i64,
    reasoningTokenCount: i64,
    outputTokenCount: i64,
    cancelled: bool,
    cancelGeneration: u64,
    cancelSignal: watch::Sender<u64>,
    tokenCacheManager: TokenCacheManager,
}

impl Default for OpenAIProviderState {
    fn default() -> Self {
        let (cancelSignal, _) = watch::channel(0);
        Self {
            reportedUsage: None,
            previousAttemptUsage: Vec::new(),
            inputTokenCount: 0,
            cachedInputTokenCount: 0,
            cacheWriteInputTokenCount: 0,
            reasoningTokenCount: 0,
            outputTokenCount: 0,
            cancelled: false,
            cancelGeneration: 0,
            cancelSignal,
            tokenCacheManager: TokenCacheManager::default(),
        }
    }
}

pub struct StreamingState {
    pub chunks: Vec<AiResponseEvent>,
    pub extendedUsage: ExtendedTokenCounts,
    pub chunkCount: i32,
    pub isInReasoningMode: bool,
    pub hasEmittedThinkStart: bool,
    pub hasEmittedRegularContent: bool,
    /// Distinguishes decoded model output from protocol and usage metadata.
    pub hasModelOutput: bool,
    pub reasoningObserved: bool,
    pub isFirstResponse: bool,
    pub streamCompletionConfirmed: bool,
    pub streamEndReceived: bool,
    pub regularContentDeltaCount: usize,
    pub regularContentBytes: usize,
    pub nativeToolCallDeltaCount: usize,
    pub accumulatedToolCalls: HashMap<i32, NativeToolCallBuffer>,
    pub decodingError: Option<String>,
    pub lastProcessedToolIndex: Option<i32>,
    pub responsesWebSearchItems: BTreeMap<i32, Value>,
    pub responsesOutputTextBuffers: HashMap<i32, String>,
    pub responsesMessageItems: HashMap<i32, Value>,
    pub responsesLiveEmittedOutputIndexes: std::collections::HashSet<i32>,
    pub emittedResponsesReasoningTextKeys: std::collections::HashSet<String>,
    pub emittedResponsesWebSearchKeys: std::collections::HashSet<String>,
    pub emittedResponsesOutputItemMetadataKeys: std::collections::HashSet<String>,
}

pub struct StreamEmitter {
    pub received_content: String,
    pub output: SharedAiResponseStream,
    pub savepoints: HashMap<String, usize>,
}

impl StreamEmitter {
    pub fn new(output: SharedAiResponseStream) -> Self {
        Self {
            received_content: String::new(),
            output,
            savepoints: HashMap::new(),
        }
    }

    pub fn emit_chunk(&mut self, chunk: &str) {
        if chunk.is_empty() {
            return;
        }
        self.received_content.push_str(chunk);
    }

    /// Emits provider metadata on its own lines so it remains hidden protocol markup.
    pub fn emit_metadata_tag(&mut self, tag: &str) {
        self.emit_chunk("\n");
        self.emit_chunk(tag);
        self.emit_chunk("\n");
    }

    pub fn emit_savepoint(&mut self, id: &str) {
        self.savepoints
            .insert(id.to_string(), self.received_content.len());
        self.output.emit(AiResponseEvent::revision(TextStreamEvent {
            event_type: TextStreamEventType::Savepoint,
            id: id.to_string(),
        }));
    }

    pub fn emit_rollback(&mut self, id: &str) -> bool {
        let Some(savepoint_length) = self.savepoints.get(id).copied() else {
            return false;
        };
        if self.received_content.len() > savepoint_length {
            self.received_content.truncate(savepoint_length);
        }
        self.output.emit(AiResponseEvent::revision(TextStreamEvent {
            event_type: TextStreamEventType::Rollback,
            id: id.to_string(),
        }));
        true
    }
}

#[derive(Default)]
/// Owns one native call's growing argument buffer and publication lifecycle.
pub struct NativeToolCallBuffer {
    id: String,
    name: String,
    arguments: String,
    published: bool,
    closed: bool,
}

impl OpenAIProvider {
    pub fn new(
        api_endpoint: String,
        key_getter: KeyGetter,
        model_name: String,
        provider_type: String,
        custom_headers: Vec<(String, String)>,
        enable_tool_call: bool,
    ) -> Self {
        Self {
            api_endpoint,
            key_getter,
            model_name,
            provider_type,
            supports_vision: false,
            supports_audio: false,
            supports_video: false,
            enable_tool_call,
            custom_headers,
            preserve_reasoning_content: false,
            gateway_binding: None,
            responsesProtocol: ResponsesStreamProtocol::OpenAi,
            use_responses_api: false,
            state: Arc::new(Mutex::new(OpenAIProviderState::default())),
        }
    }

    #[allow(clippy::too_many_arguments)]
    pub fn new_with_capabilities(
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
        Self::new_with_capabilities_and_reasoning(
            api_endpoint,
            key_getter,
            model_name,
            provider_type,
            custom_headers,
            supports_vision,
            supports_audio,
            supports_video,
            enable_tool_call,
            false,
        )
    }

    /// Creates an OpenAI-compatible provider with explicit history reasoning behavior.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_capabilities_and_reasoning(
        api_endpoint: String,
        key_getter: KeyGetter,
        model_name: String,
        provider_type: String,
        custom_headers: Vec<(String, String)>,
        supports_vision: bool,
        supports_audio: bool,
        supports_video: bool,
        enable_tool_call: bool,
        preserve_reasoning_content: bool,
    ) -> Self {
        Self {
            api_endpoint,
            key_getter,
            model_name,
            provider_type,
            supports_vision,
            supports_audio,
            supports_video,
            enable_tool_call,
            custom_headers,
            preserve_reasoning_content,
            gateway_binding: None,
            responsesProtocol: ResponsesStreamProtocol::OpenAi,
            use_responses_api: false,
            state: Arc::new(Mutex::new(OpenAIProviderState::default())),
        }
    }

    /// Sends HTTP requests through the gateway device's Binding route.
    pub fn with_gateway_binding(mut self, binding: String) -> Self {
        self.gateway_binding = Some(binding);
        self
    }

    /// Selects rich tool-output support by API protocol, matching Kotlin useResponsesApi.
    pub(crate) fn with_responses_api(mut self, enabled: bool) -> Self {
        self.use_responses_api = enabled;
        self
    }

    /// Selects the exact Responses stream contract used by this prepared provider.
    pub(crate) fn with_responses_stream_protocol(
        mut self,
        protocol: ResponsesStreamProtocol,
    ) -> Self {
        self.responsesProtocol = protocol;
        self
    }

    /// Returns whether a Responses message item is provider commentary.
    fn is_responses_commentary_message(&self, item: &Value) -> bool {
        self.responsesProtocol == ResponsesStreamProtocol::Deepseek
            && DeepseekResponsesPayloadAdapter::is_commentary_message(item)
    }

    /// Creates provider-specific reasoning continuation metadata for one output item.
    fn create_responses_reasoning_metadata_tag(&self, item: &Value) -> Result<Option<AiResponseEvent>, AiServiceError> {
        match self.responsesProtocol {
            ResponsesStreamProtocol::OpenAi => {
                OpenAIResponsesPayloadAdapter::create_reasoning_metadata_tag(item)
            }
            ResponsesStreamProtocol::Deepseek => {
                DeepseekResponsesPayloadAdapter::create_reasoning_metadata_tag(item)
            }
        }
    }

    /// Creates provider-specific message continuation metadata for one output item.
    fn create_responses_message_metadata_tag(
        &self,
        item: &Value,
        buffered_text: &str,
    ) -> Result<Option<AiResponseEvent>, AiServiceError> {
        if self.responsesProtocol != ResponsesStreamProtocol::Deepseek {
            return Ok(None);
        }
        DeepseekResponsesPayloadAdapter::create_streaming_commentary_metadata_tag(
            item,
            buffered_text,
        )
    }

    /// Applies reported usage to the live counters shared with cancellation and provider wrappers.
    pub(super) fn apply_token_counts(&self, token_counts: TokenCounts) {
        if let Ok(mut state) = self.state.lock() {
            state.tokenCacheManager.update_actual_tokens(
                token_counts.input.max(0),
                token_counts.cached_input.max(0),
            );
            state.tokenCacheManager.set_output_tokens(token_counts.output.max(0));
            state.inputTokenCount = state.tokenCacheManager.total_input_token_count();
            state.cachedInputTokenCount = state.tokenCacheManager.cached_input_token_count();
            state.outputTokenCount = state.tokenCacheManager.output_token_count();
        }
    }

    /// Stores a server report separately from live estimates, including explicit zeroes.
    pub(super) fn apply_reported_usage(&self, usage: &Value) {
        let Some(reported) = super::ProviderUsageNormalizer::openai(usage) else { return; };
        let mut state = self.state.lock().expect("OpenAIProvider state mutex poisoned");
        if let Some(total) = reported.totalInputTokens {
            let cached = reported.cachedInputTokens.unwrap_or(0);
            state.tokenCacheManager.update_actual_tokens(total, cached);
            state.inputTokenCount = state.tokenCacheManager.total_input_token_count();
            state.cachedInputTokenCount = state.tokenCacheManager.cached_input_token_count();
        }
        if let Some(output) = reported.outputTokens {
            state.tokenCacheManager.set_output_tokens(output);
            state.outputTokenCount = output;
        }
        if let Some(write) = reported.cacheWriteTokens { state.cacheWriteInputTokenCount = write; }
        if let Some(reasoning) = reported.reasoningTokens { state.reasoningTokenCount = reasoning; }
        state.reportedUsage = Some(reported);
    }

    /// Slow Chat Completions requests can still be computing when the usual deadline expires.
    fn first_output_deadline(&self) -> FirstOutputDeadline {
        match self.provider_type.as_str() {
            "OPENAI" | "OPENAI_GENERIC" => FirstOutputDeadline::unbounded(),
            _ => FirstOutputDeadline::default(),
        }
    }

    /// Preserves the previous attempt's measurements before the provider retry loop continues.
    fn begin_usage_attempt(&self, retry: bool) {
        let mut state = self.state.lock().expect("OpenAIProvider state mutex poisoned");
        if retry {
            let previous = state.reportedUsage.take();
            state.previousAttemptUsage.push(previous);
        }
        state.reportedUsage = None;
        state.cacheWriteInputTokenCount = 0;
        state.reasoningTokenCount = 0;
        state.tokenCacheManager.set_output_tokens(0);
        state.outputTokenCount = 0;
    }

    /// Updates live progress only while the server has not reported an output counter.
    fn set_estimated_output_tokens(&self, text: &str) {
        let estimated = ChatUtils::estimate_token_count(text);
        if estimated <= 0 {
            return;
        }
        if let Ok(mut state) = self.state.lock() {
            if state.reportedUsage.as_ref().is_some_and(|usage| usage.outputTokens.is_some()) {
                return;
            }
            state.tokenCacheManager.set_output_tokens(estimated);
            state.outputTokenCount = state.tokenCacheManager.output_token_count();
        }
    }

    fn is_cancelled(&self) -> bool {
        self.state
            .lock()
            .map(|state| state.cancelled)
            .unwrap_or(false)
    }

    fn begin_request(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.cancelled = false;
        }
    }

    fn mark_cancelled(&self) {
        if let Ok(mut state) = self.state.lock() {
            state.cancelled = true;
            state.cancelGeneration = state.cancelGeneration.wrapping_add(1);
            let _ = state.cancelSignal.send(state.cancelGeneration);
        }
    }

    fn cancel_receiver(&self) -> watch::Receiver<u64> {
        self.state
            .lock()
            .expect("OpenAIProvider state mutex poisoned")
            .cancelSignal
            .subscribe()
    }

    async fn waitForCancellation(mut receiver: watch::Receiver<u64>, observedGeneration: u64) {
        while receiver.changed().await.is_ok() {
            if *receiver.borrow() != observedGeneration {
                break;
            }
        }
    }

    /// Sends one provider request and records the response-header boundary.
    async fn sendHttpRequest(
        &self,
        request: super::ProviderHttp::RequestBuilder,
    ) -> Result<super::ProviderHttp::Response, AiServiceError> {
        let request = request.key_getter(self.key_getter.clone(), self.key_authentication())
            .gateway_binding(self.gateway_binding.clone());
        let provider_model = self.provider_model();
        let endpoint = self.diagnosticEndpoint()?;
        let started_at = currentTimeMillis();
        AppLogger::v_with_level(
            PROVIDER_TRANSPORT_LOG_TAG,
            &format!(
                "provider.http.request.start providerModel={} endpoint={}",
                provider_model, endpoint
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_3,
        );
        let receiver = self.cancel_receiver();
        let observedGeneration = *receiver.borrow();
        if self.is_cancelled() {
            return Err(AiServiceError::RequestCancelled);
        }
        let result = tokio::select! {
            response = request.send() => response,
            _ = Self::waitForCancellation(receiver, observedGeneration) => Err(AiServiceError::RequestCancelled),
        };
        match &result {
            Ok(response) => AppLogger::v_with_level(
                PROVIDER_TRANSPORT_LOG_TAG,
                &format!(
                    "provider.http.response.headers providerModel={} endpoint={} status={} elapsedMs={}",
                    provider_model,
                    endpoint,
                    response.status(),
                    currentTimeMillis().saturating_sub(started_at),
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            ),
            Err(error) => AppLogger::e(
                PROVIDER_TRANSPORT_LOG_TAG,
                &format!(
                    "provider.http.request.failed providerModel={} endpoint={} elapsedMs={} error={}",
                    provider_model,
                    endpoint,
                    currentTimeMillis().saturating_sub(started_at),
                    error,
                ),
            ),
        };
        result
    }

    /// Produces a secret-free endpoint identifier for provider transport diagnostics.
    fn diagnosticEndpoint(&self) -> Result<String, AiServiceError> {
        let url = url::Url::parse(&self.api_endpoint).map_err(|error| {
            AiServiceError::RequestFailed(format!("invalid provider endpoint: {error}"))
        })?;
        let host = url.host_str().ok_or_else(|| {
            AiServiceError::RequestFailed("provider endpoint has no host".to_string())
        })?;
        let authority = match url.port() {
            Some(port) => format!("{host}:{port}"),
            None => host.to_string(),
        };
        Ok(format!("{}://{}{}", url.scheme(), authority, url.path()))
    }

    async fn readResponseText(
        &self,
        response: super::ProviderHttp::Response,
    ) -> Result<String, AiServiceError> {
        let receiver = self.cancel_receiver();
        let observedGeneration = *receiver.borrow();
        if self.is_cancelled() {
            return Err(AiServiceError::RequestCancelled);
        }
        tokio::select! {
            text = response.text() => text,
            _ = Self::waitForCancellation(receiver, observedGeneration) => Err(AiServiceError::RequestCancelled),
        }
    }

    async fn readResponseJson(
        &self,
        response: super::ProviderHttp::Response,
    ) -> Result<Value, AiServiceError> {
        let receiver = self.cancel_receiver();
        let observedGeneration = *receiver.borrow();
        if self.is_cancelled() {
            return Err(AiServiceError::RequestCancelled);
        }
        tokio::select! {
            json = response.json() => json,
            _ = Self::waitForCancellation(receiver, observedGeneration) => Err(AiServiceError::RequestCancelled),
        }
    }

    async fn delayRetryOrCancel(&self, retryAttempt: i32) -> Result<(), AiServiceError> {
        let receiver = self.cancel_receiver();
        let observedGeneration = *receiver.borrow();
        if self.is_cancelled() {
            return Err(AiServiceError::RequestCancelled);
        }
        let delayMs = super::LlmRetryPolicy::LlmRetryPolicy::nextDelayMs(retryAttempt);
        tokio::select! {
            _ = defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(delayMs as u64) => Ok(()),
            _ = Self::waitForCancellation(receiver, observedGeneration) => Err(AiServiceError::RequestCancelled),
        }
    }

    pub fn create_request_body(
        &self,
        request: &SendMessageRequest,
    ) -> Result<Value, AiServiceError> {
        self.create_request_body_internal(request)
    }

    /// Builds the provider request shape before applying provider-specific thinking settings.
    pub(crate) fn create_request_body_without_thinking(
        &self,
        request: &SendMessageRequest,
    ) -> Result<Value, AiServiceError> {
        self.create_request_body_without_thinking_for_history(request, &request.chat_history)
    }

    /// Builds an unconfigured provider request using an explicitly prepared chat history.
    pub(crate) fn create_request_body_without_thinking_for_history(
        &self,
        request: &SendMessageRequest,
        chat_history: &[PromptTurn],
    ) -> Result<Value, AiServiceError> {
        let mut json_object = Map::new();
        json_object.insert("model".to_string(), json!(self.model_name));
        json_object.insert("stream".to_string(), json!(request.stream));
        if request.stream && !self.use_responses_api {
            json_object.insert("stream_options".to_string(), json!({"include_usage": true}));
        }

        self.apply_model_parameters(&mut json_object, &request.model_parameters);
        self.add_model_input(&mut json_object, chat_history, &request.available_tools, request.preserve_think_in_history);
        Ok(Value::Object(json_object))
    }

    /// Uses the same protocol, media conversion and tool visibility for sending and preflight.
    pub(crate) fn add_model_input(
        &self,
        fields: &mut Map<String, Value>,
        history: &[PromptTurn],
        tools: &[ToolPrompt],
        preserve_thinking: bool,
    ) {
        if self.enable_tool_call && !tools.is_empty() {
            fields.insert("tools".into(), StructuredToolCallBridge::buildToolsArray(Some(tools)));
            fields.insert("tool_choice".into(), json!("auto"));
        }
        let compiled = self.prepare_history_for_provider(history, self.enable_tool_call);
        let preserve = preserve_thinking || self.preserve_reasoning_content;
        let mut messages = if self.use_responses_api {
            StructuredToolCallBridge::buildResponsesMessages(compiled, preserve, self.enable_tool_call)
        } else {
            StructuredToolCallBridge::buildMessagesValueFromCompiled(compiled, preserve, self.enable_tool_call)
        };
        self.rewrite_message_media_content(&mut messages);
        fields.insert("messages".into(), messages);
    }

    pub fn create_request_body_internal(
        &self,
        request: &SendMessageRequest,
    ) -> Result<Value, AiServiceError> {
        let mut request_object = self.create_request_body_without_thinking(request)?;
        apply_thinking(
            ThinkingDialect::for_chat_provider(&self.provider_type),
            &mut request_object,
            &request.thinking,
        )?;
        if self.preserve_reasoning_content {
            self.extract_opencode_reasoning_content(&mut request_object);
        }
        Ok(request_object)
    }

    /// Ensures providers requiring a reasoning field receive the already separated value.
    fn extract_opencode_reasoning_content(&self, request: &mut Value) {
        if let Some(messages) = request.get_mut("messages").and_then(Value::as_array_mut) {
            for message in messages {
                if message["role"] == "assistant" && message.get("reasoning_content").is_none() { message["reasoning_content"] = json!(""); }
            }
        }
    }

    /// Compiles semantic turns once before the provider chooses its wire format.
    pub fn prepare_history_for_provider(
        &self,
        chat_history: &[PromptTurn],
        use_tool_call: bool,
    ) -> Vec<PromptTurn> {
        StructuredToolCallBridge::compileHistoryForProvider(chat_history, use_tool_call)
    }

    /// Estimates a completed input without mutating reported usage or cache history.
    pub(crate) fn estimate_request(&self, body: &Value) -> i64 {
        let input = RequestTokenInput::from_request(body, self.use_responses_api);
        let mut state = self.state.lock().expect("OpenAIProvider state mutex poisoned");
        input.count(&mut state.tokenCacheManager, false)
    }

    /// Takes ownership of a message's string content field, restoring any other value untouched.
    fn take_string_content(message: &mut Value) -> Option<String> {
        let object = message.as_object_mut()?;
        match object.remove("content")? {
            Value::String(text) => Some(text),
            other => {
                object.insert("content".to_string(), other);
                None
            }
        }
    }

    /// Rewrites media links and preserves history images through valid user inputs.
    /// Shared by OpenAI and DeepSeek after their structured/reasoning message construction.
    pub(crate) fn rewrite_message_media_content(&self, messages_array: &mut Value) {
        let Some(messages) = messages_array.as_array_mut() else {
            return;
        };
        let mut rewritten = Vec::with_capacity(messages.len());
        let mut tool_image_sources = Vec::new();
        let mut tool_audio_sources = Vec::new();
        for mut message in std::mem::take(messages) {
            let role = message
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default()
                .to_string();
            if role != "tool" && !tool_image_sources.is_empty() {
                self.append_readable_image_message_if_needed(
                    &mut rewritten,
                    &tool_image_sources,
                    "tool result",
                );
                tool_image_sources.clear();
            }
            if role != "tool" && !tool_audio_sources.is_empty() {
                self.append_readable_audio_message_if_needed(
                    &mut rewritten,
                    &tool_audio_sources,
                    "tool result",
                );
                tool_audio_sources.clear();
            }
            let content = Self::take_string_content(&mut message);
            if let (Some(content), Some(object)) = (&content, message.as_object_mut()) {
                let value = self.build_content_field(content, &role);
                object.insert("content".to_string(), value);
            }
            let has_tool_calls = message
                .get("tool_calls")
                .and_then(Value::as_array)
                .is_some_and(|calls| !calls.is_empty());
            rewritten.push(message);
            if let Some(content) = content {
                let has_image_links =
                    self.supports_vision && MediaLinkParser::has_image_links(&content);
                let has_audio_links =
                    self.supports_audio && MediaLinkParser::has_media_links(&content);
                if !has_image_links && !has_audio_links {
                    continue;
                }
                if role == "assistant" && !has_tool_calls {
                    self.append_readable_image_message_if_needed(
                        &mut rewritten,
                        &[content.clone()],
                        "assistant message",
                    );
                    self.append_readable_audio_message_if_needed(
                        &mut rewritten,
                        &[content],
                        "assistant message",
                    );
                } else if role == "tool" && !self.use_responses_api {
                    // Keep the entire assistant/tool-result batch uninterrupted. Kotlin
                    // also deduplicates and emits readable images after all matched results.
                    if has_image_links {
                        tool_image_sources.push(content.clone());
                    }
                    if has_audio_links {
                        tool_audio_sources.push(content);
                    }
                }
            }
        }
        self.append_readable_image_message_if_needed(
            &mut rewritten,
            &tool_image_sources,
            "tool result",
        );
        self.append_readable_audio_message_if_needed(
            &mut rewritten,
            &tool_audio_sources,
            "tool result",
        );
        *messages = rewritten;
    }

    /// Preserves images from roles that cannot directly carry multimodal content.
    fn append_readable_image_message_if_needed(
        &self,
        messages: &mut Vec<Value>,
        source_contents: &[String],
        source_label: &str,
    ) {
        if !self.supports_vision {
            return;
        }
        let mut seen_ids = HashSet::new();
        let mut images = Vec::new();
        for source in source_contents {
            for link in MediaLinkParser::extract_image_links(&self.input_content_text(source)) {
                if seen_ids.insert(link.id.clone()) {
                    images.push(link);
                }
            }
        }
        if images.is_empty() {
            return;
        }
        let description = if images.len() == 1 {
            format!("The previous {source_label} included this image.")
        } else {
            format!("The previous {source_label} included these images.")
        };
        let mut content = vec![json!({"type": "text", "text": description})];
        for image in images {
            content.push(json!({
                "type": "image_url",
                "image_url": {
                    "url": format!("data:{};base64,{}", image.mime_type, image.base64_data),
                },
            }));
        }
        messages.push(json!({"role": "user", "content": content}));
    }

    /// Preserves audio from roles that cannot directly carry multimodal content,
    /// mirroring the readable-image relay for audio-capable chat models.
    fn append_readable_audio_message_if_needed(
        &self,
        messages: &mut Vec<Value>,
        source_contents: &[String],
        source_label: &str,
    ) {
        if !self.supports_audio {
            return;
        }
        let mut seen_ids = HashSet::new();
        let mut audios = Vec::new();
        for source in source_contents {
            for link in MediaLinkParser::extract_media_links(&self.input_content_text(source))
                .into_iter()
                .filter(|link| link.link_type == "audio")
            {
                if seen_ids.insert(link.id.clone()) {
                    audios.push(link);
                }
            }
        }
        if audios.is_empty() {
            return;
        }
        let description = if audios.len() == 1 {
            format!("The previous {source_label} included this audio.")
        } else {
            format!("The previous {source_label} included these audio clips.")
        };
        let mut content = vec![json!({"type": "text", "text": description})];
        for audio in audios {
            content.push(json!({
                "type": "input_audio",
                "input_audio": self.build_input_audio_payload(&audio),
            }));
        }
        messages.push(json!({"role": "user", "content": content}));
    }

    /// Retains Responses replay records only while building a Responses request.
    fn input_content_text(&self, text: &str) -> String {
        if self.use_responses_api {
            text.to_string()
        } else {
            text.to_string()
        }
    }

    /// Builds the OpenAI-compatible content field for one provider message.
    fn build_content_field(&self, text: &str, role: &str) -> Value {
        let text = self.input_content_text(text);
        let has_images = MediaLinkParser::has_image_links(&text);
        let has_media = MediaLinkParser::has_media_links(&text);
        if !has_images && !has_media {
            return Value::String(text);
        }

        let allow_user_rich_content = canCarryUserRichContent(role);
        let allow_responses_tool_images = self.canCarryToolImages(role);

        let media_links = if has_media {
            MediaLinkParser::extract_media_links(&text)
        } else {
            Vec::new()
        };
        let image_links = if has_images {
            MediaLinkParser::extract_image_links(&text)
        } else {
            Vec::new()
        };

        let audio_links: Vec<_> = media_links
            .iter()
            .filter(|link| link.link_type == "audio")
            .cloned()
            .collect();
        let video_links: Vec<_> = media_links
            .iter()
            .filter(|link| link.link_type == "video")
            .cloned()
            .collect();
        let file_links: Vec<_> = media_links
            .iter()
            .filter(|link| link.link_type == "file")
            .cloned()
            .collect();

        let has_supported_media = (self.supports_audio && !audio_links.is_empty())
            || (self.supports_video && !video_links.is_empty());

        let mut text_without_links = text;
        if has_media {
            text_without_links = MediaLinkParser::remove_media_links(&text_without_links);
        }
        if has_images {
            text_without_links = MediaLinkParser::remove_image_links(&text_without_links);
        }
        let text_without_links = text_without_links.trim().to_string();

        let has_any_supported_rich_content = (allow_user_rich_content && has_supported_media)
            || ((allow_user_rich_content || allow_responses_tool_images)
                && self.supports_vision
                && !image_links.is_empty());

        if !has_any_supported_rich_content {
            if !text_without_links.is_empty() {
                return json!(text_without_links);
            }
            if !audio_links.is_empty() || !video_links.is_empty() {
                return json!("[Audio/Video omitted]");
            }
            if !image_links.is_empty() {
                return json!("[Image omitted]");
            }
            if !file_links.is_empty() {
                return json!("[File omitted]");
            }
            return json!("[Empty]");
        }

        let mut content_array = Vec::new();

        if allow_user_rich_content && self.supports_audio {
            for link in audio_links {
                content_array.push(json!({
                    "type": "input_audio",
                    "input_audio": self.build_input_audio_payload(&link),
                }));
            }
        }

        if allow_user_rich_content && self.supports_video {
            for link in video_links {
                content_array.push(json!({
                    "type": "video_url",
                    "video_url": {
                        "url": format!("data:{};base64,{}", link.mime_type, link.base64_data),
                    },
                }));
            }
        }

        if (allow_user_rich_content || allow_responses_tool_images) && self.supports_vision {
            for link in image_links {
                content_array.push(json!({
                    "type": "image_url",
                    "image_url": {
                        "url": format!("data:{};base64,{}", link.mime_type, link.base64_data),
                    },
                }));
            }
        }

        if !text_without_links.is_empty() {
            content_array.push(json!({"type": "text", "text": text_without_links}));
        }

        Value::Array(content_array)
    }

    /// Encodes registered audio using the provider's request payload format.
    pub fn build_input_audio_payload(&self, link: &MediaLink) -> Value {
        let format = audio_format_from_mime(&link.mime_type);
        if self.provider_type == "ALIYUN" || self.provider_type == "QWEN" {
            json!({
                "data": format!("data:{};base64,{}", link.mime_type, link.base64_data),
                "format": format,
            })
        } else {
            json!({
                "data": link.base64_data,
                "format": format,
            })
        }
    }

    /// Reports whether a tool message can carry image content for this provider mode.
    fn canCarryToolImages(&self, role: &str) -> bool {
        self.use_responses_api && role.eq_ignore_ascii_case("tool")
    }

    pub fn build_messages_json(&self, chat_history: &[PromptTurn]) -> Value {
        Value::Array(
            chat_history
                .iter()
                .map(|turn| {
                    let role = match turn.kind {
                        PromptTurnKind::SYSTEM => "system",
                        PromptTurnKind::USER | PromptTurnKind::SUMMARY | PromptTurnKind::SWITCH => "user",
                        PromptTurnKind::ASSISTANT | PromptTurnKind::TOOL_CALL => "assistant",
                        PromptTurnKind::TOOL_RESULT => "tool",
                    };

                    let mut message = Map::new();
                    message.insert("role".to_string(), json!(role));
                    message.insert("content".to_string(), json!(turn.content));
                    Value::Object(message)
                })
                .collect(),
        )
    }

    /// Reads provider stream bytes and records first-byte and completion boundaries.
    /// Frames complete SSE events before parsing provider JSON and emitting deltas.
    pub(super) async fn read_streaming_response(
        &self,
        response: super::ProviderHttp::Response,
        on_tool_invocation: Option<&Arc<dyn Fn(String) + Send + Sync>>,
        output: &SharedAiResponseStream,
        emitter: &mut StreamEmitter,
        first_output: &FirstOutputDeadline,
    ) -> Result<(), AiServiceError> {
        let mut state = StreamingState {
            chunks: Vec::new(),
            extendedUsage: ExtendedTokenCounts::default(),
            chunkCount: 0,
            isInReasoningMode: false,
            hasEmittedThinkStart: false,
            hasEmittedRegularContent: false,
            hasModelOutput: false,
            reasoningObserved: false,
            isFirstResponse: true,
            streamCompletionConfirmed: false,
            streamEndReceived: false,
            regularContentDeltaCount: 0,
            regularContentBytes: 0,
            nativeToolCallDeltaCount: 0,
            accumulatedToolCalls: HashMap::new(),
            decodingError: None,
            lastProcessedToolIndex: None,
            responsesWebSearchItems: BTreeMap::new(),
            responsesOutputTextBuffers: HashMap::new(),
            responsesMessageItems: HashMap::new(),
            responsesLiveEmittedOutputIndexes: std::collections::HashSet::new(),
            emittedResponsesReasoningTextKeys: std::collections::HashSet::new(),
            emittedResponsesWebSearchKeys: std::collections::HashSet::new(),
            emittedResponsesOutputItemMetadataKeys: std::collections::HashSet::new(),
        };
        let provider_model = self.provider_model();
        let stream_started_at = currentTimeMillis();
        let mut received_first_byte = false;
        let mut received_byte_count = 0usize;
        let mut response_stream = response.bytes_stream();
        let mut decoder = SseDecoder::default();
        let receiver = self.cancel_receiver();
        let observed_generation = *receiver.borrow();
        let cancelled = Self::waitForCancellation(receiver, observed_generation);
        tokio::pin!(cancelled);

        let result = async {
            loop {
                let item = tokio::select! {
                    item = response_stream.next_chunk(first_output.has_output()) => item,
                    _ = &mut cancelled => return Err(AiServiceError::RequestCancelled),
                };
                let Some(item) = item else { break; };
                if self.is_cancelled() {
                    return Err(AiServiceError::RequestCancelled);
                }
                let bytes = item?;
                received_byte_count += bytes.len();
                if !received_first_byte {
                    received_first_byte = true;
                    AppLogger::v_with_level(
                        PROVIDER_TRANSPORT_LOG_TAG,
                        &format!(
                            "provider.http.response.firstByte providerModel={} elapsedMs={}",
                            provider_model,
                            currentTimeMillis().saturating_sub(stream_started_at),
                        ),
                        operit_util::AppLogger::VERBOSE_LEVEL_3,
                    );
                }
                for data in decoder.push(&bytes)? {
                    let emitted_before = state.chunks.len();
                    let processed = self.process_streaming_line(&format!("data: {data}"), &mut state, on_tool_invocation);
                    if state.hasModelOutput {
                        first_output.mark_output();
                    }
                    for event in state.chunks[emitted_before..].iter().cloned() {
                        if let AiResponseEvent::Text { text, .. } = &event { emitter.emit_chunk(text); }
                        output.emit(event);
                    }
                    processed?;
                    if let Some(error) = state.decodingError.take() { return Err(AiServiceError::RequestFailed(error)); }
                    // Keep completion accounting available when this stream is interrupted.
                    self.set_estimated_output_tokens(&emitter.received_content);
                    if state.streamEndReceived {
                        break;
                    }
                }
                if state.streamEndReceived {
                    break;
                }
            }

            if !state.streamEndReceived { decoder.finish()?; }

            if self.is_cancelled() {
                return Err(AiServiceError::RequestCancelled);
            }
            if !state.streamCompletionConfirmed {
                return Err(AiServiceError::ConnectionFailed(
                    "response stream ended before completion".to_string(),
                ));
            }

            self.set_estimated_output_tokens(&emitter.received_content);
            AppLogger::v_with_level(
                PROVIDER_TRANSPORT_LOG_TAG,
                &format!(
                    "provider.http.response.stream.done providerModel={} elapsedMs={} bytes={} chunks={} contentDeltas={} contentBytes={} nativeToolCallDeltas={}",
                    provider_model,
                    currentTimeMillis().saturating_sub(stream_started_at),
                    received_byte_count,
                    state.chunkCount,
                    state.regularContentDeltaCount,
                    state.regularContentBytes,
                    state.nativeToolCallDeltaCount,
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            );
            Ok(())
        }
        .await;

        result
    }

    fn process_streaming_line(
        &self,
        line: &str,
        state: &mut StreamingState,
        on_tool_invocation: Option<&Arc<dyn Fn(String) + Send + Sync>>,
    ) -> Result<(), AiServiceError> {
        if !line.starts_with("data:") {
            return Ok(());
        }

        let data = line.trim_start_matches("data:").trim();
        if data.is_empty() {
            return Ok(());
        }
        if data == "[DONE]" {
            self.closeAllOpenToolCalls(state);
            self.closeAssistantReasoning(state);
            state.streamCompletionConfirmed = true;
            state.streamEndReceived = true;
            return Ok(());
        }

        let json_response: Value = match serde_json::from_str(data) {
            Ok(value) => value,
            Err(error) => {
                AppLogger::w(
                    PROVIDER_TRANSPORT_LOG_TAG,
                    &format!(
                        "provider.sse.invalidJson providerModel={} bytes={} error={error}",
                        self.provider_model(),
                        data.len(),
                    ),
                );
                return Ok(());
            }
        };
        state.chunkCount += 1;

        if let Some(error) = json_response.get("error").and_then(Value::as_object) {
            return Err(AiServiceError::RequestFailed(
                Value::Object(error.clone()).to_string(),
            ));
        }

        if json_response.get("type").and_then(Value::as_str).is_some() {
            return self.processResponsesStreamingEvent(&json_response, state, on_tool_invocation);
        }

        self.processResponseChunk(&json_response, state, on_tool_invocation)
    }

    /// Appends native argument deltas in place and publishes only their new bytes.
    fn processToolCallChunk(
        &self, index: i32, deltaCall: &Value, state: &mut StreamingState,
        on_tool_invocation: Option<&Arc<dyn Fn(String) + Send + Sync>>, snapshot: bool,
    ) {
        let call = state.accumulatedToolCalls.entry(index).or_default();
        let mut metadataChanged = false;
        if let Some(id) = deltaCall.get("id").and_then(Value::as_str).filter(|id| !id.is_empty()) { metadataChanged |= id != call.id; id.clone_into(&mut call.id); }
        let function = deltaCall.get("function");
        if let Some(name) = function.and_then(|function| function.get("name")).and_then(Value::as_str).filter(|name| !name.is_empty()) {
            metadataChanged |= !snapshot || name != call.name;
            if snapshot { call.name.clear(); }
            call.name.push_str(name);
            state.hasModelOutput = true;
        }
        let arguments = function.and_then(|function| function.get("arguments")).and_then(Value::as_str);
        let previousLength = call.arguments.len();
        let replaced = snapshot && arguments.is_some_and(|value| value != call.arguments);
        if let Some(arguments) = arguments {
            if replaced { call.arguments.clear(); }
            if !snapshot || replaced { call.arguments.push_str(arguments); }
            state.hasModelOutput |= !arguments.is_empty();
        }
        let partId = format!("native-tool-{index}");
        if !call.published || replaced || metadataChanged {
            if !call.published && !call.name.is_empty() {
                if let Some(callback) = on_tool_invocation { callback(call.name.clone()); }
            }
            let mut part = operit_model::MessagePart::MessagePart::new(partId, 0, operit_model::MessagePart::MessagePartKind::ToolCall, call.arguments.clone());
            part.toolCallId = (!call.id.is_empty()).then(|| call.id.clone());
            part.toolName = (!call.name.is_empty()).then(|| call.name.clone());
            part.incomplete = true;
            state.chunks.push(AiResponseEvent::Part(part));
            call.published = true;
        } else if !snapshot && call.arguments.len() > previousLength {
            state.chunks.push(AiResponseEvent::TextDelta {
                partId, kind: operit_model::MessagePart::MessagePartKind::ToolCall,
                text: call.arguments[previousLength..].to_owned(),
            });
        }
    }

    /// Starts the native function-call channel for the current provider response.
    fn beginNativeToolCall(&self, state: &mut StreamingState) {
        self.closeAssistantReasoning(state);
    }

    /// Processes native tool-call deltas through the structured output channel.
    fn processToolCallsDelta(
        &self,
        toolCallsDeltas: &[Value],
        state: &mut StreamingState,
        on_tool_invocation: Option<&Arc<dyn Fn(String) + Send + Sync>>,
    ) {
        self.beginNativeToolCall(state);

        state.nativeToolCallDeltaCount += toolCallsDeltas.len();
        for deltaCall in toolCallsDeltas {
            let index = deltaCall.get("index").and_then(Value::as_i64).unwrap_or(-1) as i32;
            if index < 0 {
                continue;
            }
            state.lastProcessedToolIndex = Some(index);
            self.processToolCallChunk(index, deltaCall, state, on_tool_invocation, false);
        }
    }

    /// Decodes one completed argument buffer exactly once into semantic parameter types.
    fn closeToolCallIfOpen(&self, index: i32, state: &mut StreamingState) {
        let Some(call) = state.accumulatedToolCalls.get_mut(&index) else { return; };
        if call.closed { return; }
        let event = serde_json::from_str(&call.arguments)
            .map_err(|error| AiServiceError::RequestFailed(format!("Invalid native tool arguments: {error}")))
            .and_then(|arguments| super::ProviderResponse::native_tool_call(&call.id, &call.name, arguments));
        match event {
            Ok(AiResponseEvent::Part(mut part)) => {
                part.partId = format!("native-tool-{index}");
                state.chunks.push(AiResponseEvent::Part(part));
                call.closed = true;
            }
            Ok(_) => unreachable!("native tool calls produce semantic parts"),
            Err(error) => state.decodingError = Some(error.to_string()),
        }
    }

    /// Reports whether an announced native call still needs a completed argument object.
    fn hasOpenToolCalls(&self, state: &StreamingState) -> bool {
        state.accumulatedToolCalls.values().any(|call| call.published && !call.closed)
    }

    fn closeAllOpenToolCalls(&self, state: &mut StreamingState) {
        if !self.hasOpenToolCalls(state) {
            return;
        }
        let mut sortedIndices: Vec<i32> = state.accumulatedToolCalls.keys().copied().collect();
        sortedIndices.sort_unstable();
        for index in sortedIndices {
            self.closeToolCallIfOpen(index, state);
        }
    }

    /// Finalizes native tool markup and closes an unfinished reasoning section.
    fn handleFinishReason(&self, finishReason: &str, state: &mut StreamingState) {
        let normalizedFinishReason = finishReason.trim();
        if normalizedFinishReason.is_empty()
            || normalizedFinishReason.eq_ignore_ascii_case("null")
            || normalizedFinishReason.eq_ignore_ascii_case("none")
        {
            return;
        }
        if state.regularContentDeltaCount == 0 && !self.hasOpenToolCalls(state) {
            AppLogger::v_with_level(
                "ProviderTransport",
                &format!("provider.stream.no_text providerModel={} finishReason={:?} hasModelOutput={}",
                    self.provider_model(), normalizedFinishReason, state.hasModelOutput),
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            );
        }
        state.streamCompletionConfirmed = true;

        if self.hasOpenToolCalls(state) {
            self.closeAllOpenToolCalls(state);
            state.accumulatedToolCalls.clear();
            state.lastProcessedToolIndex = None;
        }
        self.closeAssistantReasoning(state);
    }

    /// Ends the vendor reasoning channel without inserting delimiters into text.
    fn closeAssistantReasoning(&self, state: &mut StreamingState) { state.isInReasoningMode = false; }

    /// Preserves the source type of reasoning and literal assistant content.
    fn processContentDelta(&self, reasoning: &str, content: &str, state: &mut StreamingState) {
        if !reasoning.is_empty() && reasoning != "null" {
            state.hasModelOutput = true;
            state.chunks.push(AiResponseEvent::thinking(reasoning));
        }
        if !content.is_empty() && content != "null" {
            state.hasModelOutput = true;
            state.hasEmittedRegularContent = true;
            state.regularContentDeltaCount += 1;
            state.regularContentBytes += content.len();
            state.chunks.push(AiResponseEvent::text(content));
        }
    }

    fn processResponseChunk(
        &self,
        jsonResponse: &Value,
        state: &mut StreamingState,
        on_tool_invocation: Option<&Arc<dyn Fn(String) + Send + Sync>>,
    ) -> Result<(), AiServiceError> {
        let usage = jsonResponse.get("usage");
        let choices = jsonResponse.get("choices").and_then(Value::as_array);
        if choices.map(|items| items.is_empty()).unwrap_or(true) {
            if let Some(usage) = usage {
                self.apply_reported_usage(usage);
                state.extendedUsage = parse_extended_usage_counts(usage);
            }
            return Ok(());
        }

        let choice = &choices.unwrap()[0];
        if let Some(delta) = choice.get("delta").and_then(Value::as_object) {
            let finishReason = if choice
                .get("finish_reason")
                .map(|value| !value.is_null())
                .unwrap_or(false)
            {
                choice
                    .get("finish_reason")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                    .trim()
                    .to_string()
            } else {
                String::new()
            };
            if let Some(toolCallsDeltas) = delta.get("tool_calls").and_then(Value::as_array) {
                if !toolCallsDeltas.is_empty() && self.enable_tool_call {
                    self.processToolCallsDelta(toolCallsDeltas, state, on_tool_invocation);
                }
            }
            let reasoningContent = delta
                .get("reasoning_content")
                .or_else(|| delta.get("reasoning"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let regularContent = delta.get("content").and_then(Value::as_str).unwrap_or("");
            self.processContentDelta(reasoningContent, regularContent, state);
            if !finishReason.is_empty() {
                self.handleFinishReason(&finishReason, state);
            }
        } else if let Some(message) = choice.get("message").and_then(Value::as_object) {
            let reasoningContent = message
                .get("reasoning_content")
                .or_else(|| message.get("reasoning"))
                .and_then(Value::as_str)
                .unwrap_or("");
            let regularContent = message.get("content").and_then(Value::as_str).unwrap_or("");
            self.processContentDelta(reasoningContent, regularContent, state);
            if let Some(toolCallsDeltas) = message.get("tool_calls").and_then(Value::as_array) {
                if !toolCallsDeltas.is_empty() && self.enable_tool_call {
                    self.processToolCallsDelta(toolCallsDeltas, state, on_tool_invocation);
                }
            }
        }

        if let Some(usage) = usage {
            self.apply_reported_usage(usage);
            state.extendedUsage = parse_extended_usage_counts(usage);
        }
        Ok(())
    }

    fn processResponsesStreamingEvent(
        &self,
        jsonResponse: &Value,
        state: &mut StreamingState,
        on_tool_invocation: Option<&Arc<dyn Fn(String) + Send + Sync>>,
    ) -> Result<(), AiServiceError> {
        let eventType = jsonResponse
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("");

        let normalizedStorage;
        let normalized = if eventType.starts_with("response.image_generation_call.") {
            let mut normalized = jsonResponse.clone();
            if let Some(object) = normalized.as_object_mut() {
                object.insert(
                    "type".to_string(),
                    json!(eventType
                        .trim_start_matches("response.")
                        .replace("image_generation_call.", "image_generation.")),
                );
            }
            normalizedStorage = normalized;
            &normalizedStorage
        } else {
            jsonResponse
        };

        let eventType = normalized.get("type").and_then(Value::as_str).unwrap_or("");
        match eventType {
            "response.output_text.delta" => {
                let delta = normalized
                    .get("delta")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !delta.is_empty() {
                    state.hasModelOutput = true;
                    let outputIndex = normalized
                        .get("output_index")
                        .and_then(Value::as_i64)
                        .unwrap_or(-1) as i32;
                    if self.responsesProtocol == ResponsesStreamProtocol::Deepseek
                        && outputIndex >= 0
                    {
                        state
                            .responsesOutputTextBuffers
                            .entry(outputIndex)
                            .or_default()
                            .push_str(delta);
                        self.emitLiveResponsesOutputText(outputIndex, delta, state);
                    } else {
                        self.processContentDelta("", delta, state);
                    }
                }
            }
            "response.reasoning_text.delta" | "response.reasoning_summary_text.delta" => {
                state.reasoningObserved = true;
                let delta = normalized
                    .get("delta")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !delta.is_empty() {
                    if let Some(key) = responsesReasoningTextKey(normalized) {
                        state.emittedResponsesReasoningTextKeys.insert(key);
                    }
                    self.processContentDelta(delta, "", state);
                }
            }
            "response.reasoning_text.done" | "response.reasoning_summary_text.done" => {
                state.reasoningObserved = true;
                let text = normalized.get("text").and_then(Value::as_str).unwrap_or("");
                let key = responsesReasoningTextKey(normalized);
                if !text.is_empty()
                    && key.is_none_or(|key| state.emittedResponsesReasoningTextKeys.insert(key))
                {
                    self.processContentDelta(text, "", state);
                }
            }
            "response.reasoning_summary_part.done" => {
                state.reasoningObserved = true;
            }
            "response.output_item.added" | "response.output_item.done" => {
                let outputIndex = normalized
                    .get("output_index")
                    .and_then(Value::as_i64)
                    .unwrap_or(-1) as i32;
                let Some(item) = normalized.get("item").and_then(Value::as_object) else {
                    return Ok(());
                };
                let itemType = item.get("type").and_then(Value::as_str).unwrap_or("");
                if itemType == "web_search_call" {
                    state.hasModelOutput = true;
                    if outputIndex >= 0 {
                        state
                            .responsesWebSearchItems
                            .insert(outputIndex, Value::Object(item.clone()));
                    }
                    if eventType == "response.output_item.done" {
                        self.emitResponsesOutputItemMetadata(
                            &Value::Object(item.clone()),
                            outputIndex,
                            state,
                        )?;
                    }
                    return Ok(());
                }
                if itemType == "message" {
                    if eventType == "response.output_item.added" {
                        self.emitResponsesWebSearch(normalized, state)?;
                        if self.responsesProtocol == ResponsesStreamProtocol::Deepseek
                            && outputIndex >= 0
                        {
                            let item = Value::Object(item.clone());
                            state.responsesMessageItems.insert(outputIndex, item);
                            let pendingText = state
                                .responsesOutputTextBuffers
                                .get(&outputIndex)
                                .cloned()
                                .unwrap_or_default();
                            if !pendingText.is_empty()
                                && !state
                                    .responsesLiveEmittedOutputIndexes
                                    .contains(&outputIndex)
                            {
                                self.emitLiveResponsesOutputText(outputIndex, &pendingText, state);
                            }
                        }
                    } else if self.responsesProtocol == ResponsesStreamProtocol::Deepseek {
                        let bufferedText = state
                            .responsesOutputTextBuffers
                            .get(&outputIndex)
                            .cloned()
                            .unwrap_or_default();
                        if state
                            .responsesLiveEmittedOutputIndexes
                            .contains(&outputIndex)
                        {
                            state.responsesOutputTextBuffers.remove(&outputIndex);
                        } else {
                            self.emitBufferedResponsesMessageItemContent(
                                &Value::Object(item.clone()),
                                outputIndex,
                                state,
                            );
                        }
                        if let Some(metadataTag) = self.create_responses_message_metadata_tag(
                            &Value::Object(item.clone()),
                            &bufferedText,
                        )? {
                            emitResponsesMetadataTag(state, &metadataTag);
                        }
                    }
                    return Ok(());
                }
                if itemType == "reasoning" {
                    state.reasoningObserved = true;
                    if eventType == "response.output_item.done" {
                        self.emitResponsesReasoningItemContent(
                            &Value::Object(item.clone()),
                            outputIndex,
                            state,
                        );
                        self.closeAssistantReasoning(state);
                        if let Some(metadataTag) = self
                            .create_responses_reasoning_metadata_tag(&Value::Object(item.clone()))?
                        {
                            emitResponsesMetadataTag(state, &metadataTag);
                        }
                    }
                    return Ok(());
                }
                if !self.enable_tool_call || outputIndex < 0 || itemType != "function_call" {
                    return Ok(());
                }
                let mut functionObj = Map::new();
                let name = item.get("name").and_then(Value::as_str).unwrap_or("");
                if !name.is_empty() {
                    functionObj.insert("name".to_string(), json!(name));
                }
                if let Some(arguments) = item.get("arguments").and_then(Value::as_str) { functionObj.insert("arguments".into(), json!(arguments)); }
                let mut deltaCall = Map::new();
                deltaCall.insert("index".to_string(), json!(outputIndex));
                let callId = item
                    .get("call_id")
                    .or_else(|| item.get("id"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !callId.is_empty() {
                    deltaCall.insert("id".to_string(), json!(callId));
                }
                deltaCall.insert("type".to_string(), json!("function"));
                deltaCall.insert("function".to_string(), Value::Object(functionObj));
                self.beginNativeToolCall(state);
                self.processToolCallChunk(
                    outputIndex,
                    &Value::Object(deltaCall),
                    state,
                    on_tool_invocation, true,
                );
                state.lastProcessedToolIndex = Some(outputIndex);
            }
            "response.function_call_arguments.delta" => {
                if !self.enable_tool_call {
                    return Ok(());
                }
                let outputIndex = normalized
                    .get("output_index")
                    .and_then(Value::as_i64)
                    .unwrap_or(-1) as i32;
                if outputIndex < 0 {
                    return Ok(());
                }
                let mut functionObj = Map::new();
                let name = normalized.get("name").and_then(Value::as_str).unwrap_or("");
                if !name.is_empty() {
                    functionObj.insert("name".to_string(), json!(name));
                }
                let delta = normalized
                    .get("delta")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if !delta.is_empty() {
                    functionObj.insert("arguments".to_string(), json!(delta));
                }
                let deltaCall = json!({
                    "index": outputIndex,
                    "type": "function",
                    "function": Value::Object(functionObj),
                });
                self.beginNativeToolCall(state);
                self.processToolCallChunk(outputIndex, &deltaCall, state, on_tool_invocation, false);
                state.lastProcessedToolIndex = Some(outputIndex);
            }
            "response.function_call_arguments.done" => {
                if !self.enable_tool_call {
                    return Ok(());
                }
                let outputIndex = normalized
                    .get("output_index")
                    .and_then(Value::as_i64)
                    .unwrap_or(-1) as i32;
                if outputIndex >= 0 {
                    self.closeToolCallIfOpen(outputIndex, state);
                    state.lastProcessedToolIndex = Some(outputIndex);
                }
            }
            "response.completed" | "response.incomplete" => {
                let response = normalized.get("response").unwrap_or(normalized);
                if response
                    .pointer("/usage/output_tokens_details/reasoning_tokens")
                    .and_then(Value::as_i64)
                    .is_some_and(|tokens| tokens > 0)
                {
                    state.reasoningObserved = true;
                }
                self.closeAssistantReasoning(state);
                self.emitResponsesOutputItemMetadataFromResponse(response, state)?;
                self.emitResponsesWebSearch(response, state)?;
                self.closeAllOpenToolCalls(state);
                if let Some(usage) = response.get("usage") {
                    self.apply_reported_usage(usage);
                    state.extendedUsage = parse_extended_usage_counts(usage);
                }
                state.streamCompletionConfirmed = true;
            }
            "response.failed" | "response.error" => {
                let errorMessage = normalized
                    .pointer("/error/message")
                    .or_else(|| normalized.pointer("/response/error/message"))
                    .or_else(|| normalized.pointer("/response/status"))
                    .and_then(Value::as_str)
                    .unwrap_or("Responses stream returned error");
                return Err(AiServiceError::RequestFailed(errorMessage.to_string()));
            }
            value if value.starts_with("image_generation.") => {
                self.processImageGenerationEvent(normalized, state);
            }
            _ => {}
        }

        Ok(())
    }

    /// Builds a stable key for one Responses web-search output item.
    fn responsesWebSearchDisplayKey(item: &Value, outputIndex: i32) -> String {
        if let Some(id) = item
            .get("id")
            .and_then(Value::as_str)
            .filter(|id| !id.trim().is_empty())
        {
            return id.to_string();
        }
        format!("output_{outputIndex}")
    }

    /// Collects web-search items from both the completed response and streamed events.
    fn collectResponsesWebSearchItems(
        &self,
        response: &Value,
        state: &StreamingState,
    ) -> Vec<(i32, Value)> {
        let mut items = Vec::new();
        let mut seenKeys = std::collections::HashSet::new();

        if let Some(output) = response.get("output").and_then(Value::as_array) {
            for (outputIndex, item) in output.iter().enumerate() {
                if item.get("type").and_then(Value::as_str) != Some("web_search_call") {
                    continue;
                }
                let outputIndex = outputIndex as i32;
                let key = Self::responsesWebSearchDisplayKey(item, outputIndex);
                if seenKeys.insert(key) {
                    items.push((outputIndex, item.clone()));
                }
            }
        }

        for (outputIndex, item) in &state.responsesWebSearchItems {
            if item.get("type").and_then(Value::as_str) != Some("web_search_call") {
                continue;
            }
            let key = Self::responsesWebSearchDisplayKey(item, *outputIndex);
            if seenKeys.insert(key) {
                items.push((*outputIndex, item.clone()));
            }
        }

        items
    }

    /// Emits metadata for every web-search item present in a completed response.
    fn emitResponsesOutputItemMetadataFromResponse(
        &self,
        response: &Value,
        state: &mut StreamingState,
    ) -> Result<(), AiServiceError> {
        for (outputIndex, item) in self.collectResponsesWebSearchItems(response, state) {
            self.emitResponsesOutputItemMetadata(&item, outputIndex, state)?;
        }
        Ok(())
    }

    /// Emits accumulated server-side web-search records as one typed status part.
    fn emitResponsesWebSearch(&self, response: &Value, state: &mut StreamingState) -> Result<(), AiServiceError> {
        let collectedItems = self.collectResponsesWebSearchItems(response, state);
        let unseenItems = collectedItems
            .iter()
            .filter(|(outputIndex, item)| {
                let key = Self::responsesWebSearchDisplayKey(item, *outputIndex);
                !state.emittedResponsesWebSearchKeys.contains(&key)
            })
            .map(|(_, item)| item.clone())
            .collect::<Vec<_>>();
        if unseenItems.is_empty() {
            return Ok(());
        }
        let chunks = build_responses_web_search_chunks(&unseenItems, response)?;
        if chunks.is_empty() {
            return Ok(());
        }
        for (outputIndex, item) in &collectedItems {
            state
                .emittedResponsesWebSearchKeys
                .insert(Self::responsesWebSearchDisplayKey(item, *outputIndex));
        }
        self.closeAssistantReasoning(state);
        state.chunks.extend(chunks);
        state.responsesWebSearchItems.clear();
        Ok(())
    }

    /// Emits one completed Responses output item as hidden replay metadata.
    fn emitResponsesOutputItemMetadata(
        &self,
        item: &Value,
        outputIndex: i32,
        state: &mut StreamingState,
    ) -> Result<(), AiServiceError> {
        let Some(metadataTag) =
            OpenAIResponsesPayloadAdapter::create_output_item_metadata_tag(item)?
        else {
            return Ok(());
        };
        let key = responsesOutputItemKey(item, outputIndex);
        if state.emittedResponsesOutputItemMetadataKeys.insert(key) {
            self.closeAssistantReasoning(state);
            emitResponsesMetadataTag(state, &metadataTag);
        }
        Ok(())
    }

    /// Emits a Responses output-text delta only after its item identifies visible content.
    fn emitLiveResponsesOutputText(
        &self,
        outputIndex: i32,
        text: &str,
        state: &mut StreamingState,
    ) {
        if text.is_empty() || outputIndex < 0 {
            return;
        }
        let Some(item) = state.responsesMessageItems.get(&outputIndex) else {
            return;
        };
        if self.is_responses_commentary_message(item) {
            return;
        }
        self.processContentDelta("", text, state);
        state.responsesLiveEmittedOutputIndexes.insert(outputIndex);
    }

    /// Emits buffered DeepSeek message text while suppressing commentary from visible output.
    fn emitBufferedResponsesMessageItemContent(
        &self,
        item: &Value,
        outputIndex: i32,
        state: &mut StreamingState,
    ) {
        let bufferedText = state
            .responsesOutputTextBuffers
            .remove(&outputIndex)
            .unwrap_or_default();
        if bufferedText.is_empty() {
            return;
        }
        if self.is_responses_commentary_message(item) {
            state.reasoningObserved = true;
            return;
        }
        self.processContentDelta("", &bufferedText, state);
    }

    /// Replays reasoning item content only once when both delta and done events are present.
    fn emitResponsesReasoningItemContent(
        &self,
        item: &Value,
        outputIndex: i32,
        state: &mut StreamingState,
    ) {
        let itemId = item.get("id").and_then(Value::as_str).unwrap_or("");
        let reasoningParts = match self.responsesProtocol {
            ResponsesStreamProtocol::Deepseek => {
                DeepseekResponsesPayloadAdapter::reasoning_parts(item)
            }
            ResponsesStreamProtocol::OpenAi => item
                .get("content")
                .and_then(Value::as_array)
                .into_iter()
                .flatten()
                .enumerate()
                .filter_map(|(contentIndex, part)| {
                    (part.get("type").and_then(Value::as_str) == Some("reasoning_text"))
                        .then(|| {
                            part.get("text")
                                .and_then(Value::as_str)
                                .filter(|text| !text.is_empty())
                                .map(|text| (contentIndex, text.to_string()))
                        })
                        .flatten()
                })
                .collect(),
        };
        for (contentIndex, text) in reasoningParts {
            let key = if !itemId.is_empty() {
                Some(format!("{itemId}_{contentIndex}"))
            } else if outputIndex >= 0 {
                Some(format!("output_{outputIndex}_{contentIndex}"))
            } else {
                None
            };
            if key.is_none_or(|key| state.emittedResponsesReasoningTextKeys.insert(key)) {
                self.processContentDelta(&text, "", state);
            }
        }
    }

    fn processImageGenerationEvent(&self, jsonResponse: &Value, state: &mut StreamingState) {
        if let Some(delta) = jsonResponse.get("delta").and_then(Value::as_str) {
            if !delta.is_empty() {
                state.hasModelOutput = true;
                let outputIndex = jsonResponse
                    .get("output_index")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                state.chunks.push(AiResponseEvent::text(format!(
                    "\n![openai_image_{outputIndex}](data:image/png;base64,{delta})\n"
                )));
            }
        }
        if let Some(completed) = jsonResponse.get("b64_json").and_then(Value::as_str) {
            if !completed.is_empty() {
                state.hasModelOutput = true;
                let outputIndex = jsonResponse
                    .get("output_index")
                    .and_then(Value::as_i64)
                    .unwrap_or(0);
                state.chunks.push(AiResponseEvent::text(format!(
                    "\n![openai_image_{outputIndex}](data:image/png;base64,{completed})\n"
                )));
            }
        }
    }

    fn apply_model_parameters(
        &self,
        json_object: &mut Map<String, Value>,
        parameters: &[ModelParameter<Value>],
    ) {
        for parameter in parameters {
            if parameter.isEnabled {
                let value = match parameter.valueType {
                    ParameterValueType::INT => {
                        let Some(number) = parameter.currentValue.as_i64() else {
                            continue;
                        };
                        json!(number)
                    }
                    ParameterValueType::FLOAT => {
                        let Some(number) = parameter.currentValue.as_f64() else {
                            continue;
                        };
                        json!(number)
                    }
                    ParameterValueType::STRING => {
                        let Some(text) = parameter.currentValue.as_str() else {
                            continue;
                        };
                        json!(text)
                    }
                    ParameterValueType::BOOLEAN => {
                        let Some(value) = parameter.currentValue.as_bool() else {
                            continue;
                        };
                        json!(value)
                    }
                    ParameterValueType::OBJECT => {
                        if parameter.currentValue.is_object() || parameter.currentValue.is_array() {
                            parameter.currentValue.clone()
                        } else if let Some(raw) = parameter.currentValue.as_str() {
                            let trimmed = raw.trim();
                            if trimmed.starts_with('{') || trimmed.starts_with('[') {
                                serde_json::from_str(trimmed)
                                    .map_err(|error| {
                                        AiServiceError::RequestFailed(error.to_string())
                                    })
                                    .ok()
                                    .unwrap_or_else(|| json!(trimmed))
                            } else {
                                json!(trimmed)
                            }
                        } else {
                            parameter.currentValue.clone()
                        }
                    }
                };
                json_object.insert(parameter.apiName.clone(), value);
            }
        }
    }

    fn build_tools_json(&self, tools: &[ToolPrompt]) -> Result<Value, AiServiceError> {
        Ok(Value::Array(
            tools
                .iter()
                .map(|tool| {
                    Ok(json!({
                        "type": "function",
                        "function": {
                            "name": tool.name,
                            "description": tool.description,
                            "parameters": parse_tool_parameters(&tool.parameters)?
                        }
                    }))
                })
                .collect::<Result<Vec<_>, AiServiceError>>()?,
        ))
    }

    /// Selects the declared authentication format for this OpenAI-compatible protocol.
    fn key_authentication(&self) -> KeyAuthentication {
        match self.provider_type.as_str() {
            "MIMO" => KeyAuthentication::Header("api-key".into()),
            _ => KeyAuthentication::Bearer,
        }
    }

    /// Builds the HTTP headers for this request, including any Responses session ID.
    pub(super) fn headers(&self) -> Result<HeaderMap, AiServiceError> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        for (name, value) in &self.custom_headers {
            let header_name = HeaderName::from_bytes(name.as_bytes())
                .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
            let header_value = HeaderValue::from_str(value)
                .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
            headers.insert(header_name, header_value);
        }
        if self.provider_type == "OPENAI_CODEX" {
            crate::chat::llmprovider::OpenAIResponsesProvider::apply_codex_headers(
                &mut headers,
                &self.custom_headers,
            )?;
        }
        Ok(headers)
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for OpenAIProvider {
    /// Includes reported failed attempts while identifying sends whose usage is unknown.
    fn reported_token_usage(&self) -> Option<ProviderUsageSnapshot> {
        let state = self.state.lock().expect("OpenAIProvider state mutex poisoned");
        if state.previousAttemptUsage.is_empty() {
            return state.reportedUsage.clone();
        }
        let attemptCount = state.previousAttemptUsage.len() as u32 + 1;
        let reports = state.previousAttemptUsage.iter().chain(std::iter::once(&state.reportedUsage))
            .filter_map(Option::as_ref).collect::<Vec<_>>();
        Some(ProviderUsageSnapshot {
            totalInputTokens: sum_attempt_counter(&reports, |usage| usage.totalInputTokens),
            uncachedInputTokens: sum_attempt_counter(&reports, |usage| usage.uncachedInputTokens),
            cachedInputTokens: sum_attempt_counter(&reports, |usage| usage.cachedInputTokens),
            outputTokens: sum_attempt_counter(&reports, |usage| usage.outputTokens),
            cacheWriteTokens: sum_attempt_counter(&reports, |usage| usage.cacheWriteTokens),
            reasoningTokens: sum_attempt_counter(&reports, |usage| usage.reasoningTokens),
            reasoningIncludedInOutput: true,
            cacheWriteSeparateBilling: false,
            attemptCount: Some(attemptCount),
            unreportedAttemptCount: Some(attemptCount - reports.len() as u32),
        })
    }

    fn input_token_count(&self) -> i64 {
        self.state
            .lock()
            .map(|state| state.tokenCacheManager.total_input_token_count())
            .unwrap_or(0)
    }

    fn cached_input_token_count(&self) -> i64 {
        self.state
            .lock()
            .map(|state| state.tokenCacheManager.cached_input_token_count())
            .unwrap_or(0)
    }

    fn output_token_count(&self) -> i64 {
        self.state
            .lock()
            .map(|state| state.tokenCacheManager.output_token_count())
            .unwrap_or(0)
    }

    fn cache_write_input_token_count(&self) -> i64 {
        self.state
            .lock()
            .map(|state| state.cacheWriteInputTokenCount)
            .unwrap_or(0)
    }

    fn reasoning_token_count(&self) -> i64 {
        self.state
            .lock()
            .map(|state| state.reasoningTokenCount)
            .unwrap_or(0)
    }

    fn provider_model(&self) -> String {
        let provider = match self.gateway_binding {
            Some(_) => "LOCAL_GATEWAY",
            None => &self.provider_type,
        };
        format!("{provider}:{}", self.model_name)
    }

    fn reset_token_counts(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            state.reportedUsage = None;
            state.previousAttemptUsage.clear();
            state.inputTokenCount = 0;
            state.cachedInputTokenCount = 0;
            state.cacheWriteInputTokenCount = 0;
            state.reasoningTokenCount = 0;
            state.outputTokenCount = 0;
            state.tokenCacheManager.reset_token_counts();
        }
    }

    fn cancel_streaming(&mut self) {
        self.mark_cancelled();
    }

    /// Selects the model-authored tool text parser only when native tools are disabled.
    fn uses_text_tool_protocol(&self) -> bool { !self.enable_tool_call }

    async fn send_provider_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        self.begin_request();
        self.reset_token_counts();

        let request_body = self.create_request_body(&request)?;
        return self.send_prepared_request(request, request_body).await;
    }

    async fn test_connection(&self) -> Result<String, AiServiceError> {
        let response = super::ProviderHttp::post(&self.api_endpoint)
            .gateway_binding(self.gateway_binding.clone())
            .key_getter(self.key_getter.clone(), self.key_authentication())
            .headers(self.headers()?)
            .json(&json!({
                "model": self.model_name,
                "messages": [{"role": "user", "content": "hi"}],
                "stream": false,
                "max_tokens": 1
            }))
            .send()
            .await?;

        if response.status().is_success() {
            Ok("ok".to_string())
        } else {
            let status = response.status();
            let text = response.text().await?;
            Err(AiServiceError::RequestFailed(format!("{status}: {text}")))
        }
    }

    async fn calculate_input_tokens(
        &self,
        chat_history: &[PromptTurn],
        available_tools: &[ToolPrompt],
    ) -> Result<i64, AiServiceError> {
        let mut fields = Map::new();
        self.add_model_input(&mut fields, chat_history, available_tools, false);
        Ok(self.estimate_request(&Value::Object(fields)))
    }
}

impl OpenAIProvider {
    /// Runs one prepared request and preserves terminal failures on the shared response stream.
    pub async fn send_prepared_request(
        &mut self,
        request: SendMessageRequest,
        request_body: Value,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        {
            let input = RequestTokenInput::from_request(&request_body, self.use_responses_api);
            let mut state = self.state.lock().expect("OpenAIProvider state mutex poisoned");
            state.inputTokenCount = input.count(&mut state.tokenCacheManager, true);
            state.cachedInputTokenCount = state.tokenCacheManager.cached_input_token_count();
            state.reportedUsage = None;
            state.previousAttemptUsage.clear();
            state.cacheWriteInputTokenCount = 0;
            state.reasoningTokenCount = 0;
            state.tokenCacheManager.set_output_tokens(0);
            state.outputTokenCount = 0;
        }
        self.begin_request();
        if request.stream {
            let output = SharedAiResponseStream::new();
            let producer = output.clone();
            let provider = self.clone();
            let api_endpoint = self.api_endpoint.clone();
            let headers = self.headers()?;
            let enable_retry = request.enable_retry;
            let on_non_fatal_error = request.on_non_fatal_error.clone();
            let on_tool_invocation = request.on_tool_invocation.clone();
            let request_body_bytes = serde_json::to_vec(&request_body)
                .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
            defaultHostRuntimeTaskSchedulerHost()
                .scheduleHostRuntimeAsyncTask(
                    "openai-response-stream",
                    Box::new(move || Box::pin(async move {
                        let request_savepoint_id = format!("attempt_{}", Uuid::new_v4().simple());
                        let mut emitter = StreamEmitter::new(producer.clone());
                        emitter.emit_savepoint(&request_savepoint_id);
                        let mut retryCount = 0;
                        let result = loop {
                            provider.begin_usage_attempt(retryCount > 0);
                            let attempt = retryCount + 1;
                            AppLogger::v_with_level(
                                PROVIDER_TRANSPORT_LOG_TAG,
                                &format!(
                                    "provider.stream.attempt.start providerModel={} attempt={}",
                                    provider.provider_model(),
                                    attempt,
                                ),
                                operit_util::AppLogger::VERBOSE_LEVEL_3,
                            );
                            let first_output = provider.first_output_deadline();
                            let result = first_output
                                .run(async {
                                    let response = provider
                                        .sendHttpRequest(
                                            super::ProviderHttp::post(&api_endpoint)
                                                .headers(headers.clone())
                                                .body(request_body_bytes.clone()),
                                        )
                                        .await?;
                                    let status = response.status();
                                    if !status.is_success() {
                                        let body = provider.readResponseText(response).await?;
                                        return Err(completionHttpError(status, body));
                                    }
                                    provider
                                        .read_streaming_response(
                                            response,
                                            on_tool_invocation.as_ref(),
                                            &producer,
                                            &mut emitter,
                                            &first_output,
                                        )
                                        .await
                                })
                                .await;
                            match result {
                                Ok(()) => break Ok(()),
                                Err(AiServiceError::RequestCancelled) => break Err(AiServiceError::RequestCancelled),
                                Err(error) => {
                                    retryCount += 1;
                                    AppLogger::e(
                                        PROVIDER_TRANSPORT_LOG_TAG,
                                        &format!(
                                            "provider.stream.attempt.failed providerModel={} attempt={} error={}",
                                            provider.provider_model(),
                                            attempt,
                                            error,
                                        ),
                                    );
                                    if !enable_retry || matches!(error, AiServiceError::ContextLimit(_))
                                        || retryCount
                                            > super::LlmRetryPolicy::LlmRetryPolicy::MAX_RETRY_ATTEMPTS
                                    {
                                        break Err(error);
                                    }
                                    let _ = emitter.emit_rollback(&request_savepoint_id);
                                    if let Some(callback) = on_non_fatal_error.as_ref() {
                                        callback(retry_message(&retry_error_text(&error), retryCount));
                                    }
                                    if let Err(error) = provider.delayRetryOrCancel(retryCount).await {
                                        break Err(error);
                                    }
                                }
                            }
                        };
                        finish_response_stream(&producer, result);
                    })),
                )
                .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
            return Ok(Box::new(output));
        }

        let output = SharedAiResponseStream::new();
        let producer = output.clone();
        let provider = self.clone();
        let api_endpoint = self.api_endpoint.clone();
        let headers = self.headers()?;
        let enable_retry = request.enable_retry;
        let on_non_fatal_error = request.on_non_fatal_error.clone();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "openai-response",
                Box::new(move || {
                    Box::pin(async move {
                        let result = provider
                            .sendNonStreamingPreparedRequest(
                                api_endpoint,
                                headers,
                                request_body,
                                enable_retry,
                                on_non_fatal_error,
                            )
                            .await
                            .map(|chunks| {
                                for chunk in chunks {
                                    producer.emit(chunk);
                                }
                            });
                        finish_response_stream(&producer, result);
                    })
                }),
            )
            .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
        Ok(Box::new(output))
    }

    /// Retries complete buffered attempts under the same first-output deadline as streaming.
    async fn sendNonStreamingPreparedRequest(
        &self,
        api_endpoint: String,
        headers: HeaderMap,
        request_body: Value,
        enable_retry: bool,
        on_non_fatal_error: Option<Arc<dyn Fn(String) + Send + Sync>>,
    ) -> Result<Vec<AiResponseEvent>, AiServiceError> {
        let request_body_bytes = serde_json::to_vec(&request_body)
            .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
        let json_response = {
            let maxRetries = super::LlmRetryPolicy::LlmRetryPolicy::MAX_RETRY_ATTEMPTS;
            let mut retryCount = 0;
            loop {
                self.begin_usage_attempt(retryCount > 0);
                let first_output = self.first_output_deadline();
                let result = first_output
                    .run(async {
                        let response = self
                            .sendHttpRequest(
                                super::ProviderHttp::post(&api_endpoint)
                                    .headers(headers.clone())
                                    .body(request_body_bytes.clone()),
                            )
                            .await?;
                        let status = response.status();
                        if !status.is_success() {
                            let message = self.readResponseText(response).await?;
                            return Err(completionHttpError(status, message));
                        }
                        let json = self.readResponseJson(response).await?;
                        if let Some(usage) = json.get("usage") {
                            self.apply_reported_usage(usage);
                        }
                        Ok(json)
                    })
                    .await;
                match result {
                    Ok(json) => break json,
                    Err(AiServiceError::RequestCancelled) => {
                        return Err(AiServiceError::RequestCancelled);
                    }
                    Err(error) => {
                        let errorText = retry_error_text(&error);
                        if !enable_retry || matches!(error, AiServiceError::ContextLimit(_)) {
                            return Err(error);
                        }
                        let newRetryCount = retryCount + 1;
                        if newRetryCount > maxRetries {
                            return Err(error);
                        }
                        if let Some(on_non_fatal_error) = on_non_fatal_error.as_ref() {
                            on_non_fatal_error(retry_message(&errorText, newRetryCount));
                        }
                        self.delayRetryOrCancel(newRetryCount).await?;
                        retryCount = newRetryCount;
                        continue;
                    }
                }
            }
        };
        let mut chunks = Vec::new();
        let nativeToolCallChunks = extract_native_tool_calls(&json_response)?;
        if let Some(reasoning) = extract_reasoning_chunk(&json_response) {
            if !reasoning.is_empty() {
                chunks.push(AiResponseEvent::thinking(reasoning));
            }
        }
        if let Some(content) = extract_content_chunk(&json_response) {
            if !content.is_empty() {
                chunks.push(AiResponseEvent::text(content));
            }
        }
        chunks.extend(nativeToolCallChunks);
        self.set_estimated_output_tokens(&chunks.iter().filter_map(|event| match event { AiResponseEvent::Text { text, .. } => Some(text.as_str()), _ => None }).collect::<String>());
        Ok(chunks)
    }
}

/// Sums a counter only when every received report supplies it; absent reports are tracked separately.
fn sum_attempt_counter(
    reports: &[&ProviderUsageSnapshot],
    counter: impl Fn(&ProviderUsageSnapshot) -> Option<i64>,
) -> Option<i64> {
    if reports.is_empty() { return None; }
    reports.iter().try_fold(0i64, |total, usage| Some(total.saturating_add(counter(usage)?)))
}

fn parse_tool_parameters(parameters: &str) -> Result<Value, AiServiceError> {
    serde_json::from_str(parameters)
        .map_err(|error| AiServiceError::RequestFailed(error.to_string()))
}

/// Reports whether a role accepts OpenAI rich user content blocks.
fn canCarryUserRichContent(role: &str) -> bool {
    role.eq_ignore_ascii_case("user") || role.eq_ignore_ascii_case("summary")
}

/// Maps a media MIME type to the audio format used in provider request payloads.
fn audio_format_from_mime(mime_type: &str) -> &str {
    match mime_type.to_ascii_lowercase().as_str() {
        "audio/wav" | "audio/x-wav" => "wav",
        "audio/mpeg" | "audio/mp3" => "mp3",
        "audio/ogg" => "ogg",
        "audio/webm" => "webm",
        _ => mime_type
            .rsplit_once('/')
            .map(|(_, ext)| ext)
            .unwrap_or("wav"),
    }
}

fn escapeXml(text: &str) -> String {
    text.replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

/// Builds a stable deduplication key for a Responses reasoning text event.
fn responsesReasoningTextKey(event: &Value) -> Option<String> {
    let itemId = event
        .get("item_id")
        .and_then(Value::as_str)
        .unwrap_or("")
        .trim();
    let outputIndex = event
        .get("output_index")
        .and_then(Value::as_i64)
        .unwrap_or(-1);
    let contentIndex = event
        .get("content_index")
        .and_then(Value::as_i64)
        .unwrap_or(-1);
    if !itemId.is_empty() {
        return Some(format!("{itemId}_{contentIndex}"));
    }
    if outputIndex >= 0 {
        return Some(format!("output_{outputIndex}_{contentIndex}"));
    }
    None
}

/// Builds a stable key for one Responses output item metadata record.
fn responsesOutputItemKey(item: &Value, outputIndex: i32) -> String {
    if let Some(id) = item
        .get("id")
        .and_then(Value::as_str)
        .filter(|id| !id.trim().is_empty())
    {
        return id.to_string();
    }
    format!("output_{outputIndex}")
}

/// Appends hidden Responses metadata with line boundaries preserved in the stream.
fn emitResponsesMetadataTag(state: &mut StreamingState, event: &AiResponseEvent) {
    state.chunks.push(event.clone());
}

fn extract_content_chunk(value: &Value) -> Option<String> {
    value
        .pointer("/choices/0/delta/content")
        .or_else(|| value.pointer("/choices/0/message/content"))
        .or_else(|| value.pointer("/choices/0/text"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

fn extract_reasoning_chunk(value: &Value) -> Option<String> {
    value
        .pointer("/choices/0/delta/reasoning_content")
        .or_else(|| value.pointer("/choices/0/message/reasoning_content"))
        .and_then(Value::as_str)
        .map(ToOwned::to_owned)
}

/// Decodes buffered native calls using the same argument validation as streaming.
fn extract_native_tool_calls(value: &Value) -> Result<Vec<AiResponseEvent>, AiServiceError> {
    match value.pointer("/choices/0/message/tool_calls").or_else(|| value.pointer("/choices/0/delta/tool_calls")).and_then(Value::as_array) {
        Some(calls) => super::ProviderResponse::native_tool_calls(calls),
        None => Ok(Vec::new()),
    }
}

/// Recognize explicit context errors and the exact OpenAI diagnostic used by generic gateways.
fn completionHttpError(status: http::StatusCode, body: String) -> AiServiceError {
    if matches!(status.as_u16(), 400 | 413 | 422) {
        if let Ok(payload) = serde_json::from_str::<Value>(&body) {
            let error = &payload["error"];
            let limit = error["message"].as_str()
                .and_then(|message| message.strip_prefix("This model's maximum context length is "))
                .and_then(|suffix| suffix.split_once(" tokens."))
                .and_then(|(number, _)| number.parse::<u64>().ok())
                .filter(|number| *number > 0);
            if let Some(limit) = limit {
                return AiServiceError::ContextLimit(limit.to_string());
            }
            if matches!(error["code"].as_str(), Some("context_length_exceeded" | "context_window_exceeded")) {
                return AiServiceError::ContextLimit(String::new());
            }
        }
    }
    AiServiceError::RequestFailed(format!("{status}: {body}"))
}

/// Records a final request failure before closing channels; cancellation remains a separate lifecycle.
fn finish_response_stream(output: &SharedAiResponseStream, result: Result<(), AiServiceError>) {
    if let Err(error) = result { output.set_terminal_failure(error.to_string()); }
    output.close();
}

#[cfg(test)]
#[path = "../../../../tests/OpenAIProviderTests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/OpenAIProviderContentFieldTests.rs"]
mod content_field_tests;
