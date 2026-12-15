use operit_model::ModelConfigData::AnthropicPromptCachePolicy;
use operit_model::MessagePartData::MessageProviderData;
use operit_model::MessagePart::MessagePartKind;
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::AiResponseStream::{AiResponseStream, AiResponseEvent};
use super::ApiKeyProvider::KeyGetter;
use super::FirstOutputDeadline::FirstOutputDeadline;
use super::ProviderHttp::KeyAuthentication;
use async_trait::async_trait;
use http::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE};
use serde_json::{json, Map, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex};

use super::StreamingResponseLines::SseDecoder;
use super::StructuredToolCallBridge::StructuredToolCallBridge;
use super::ThinkingDialect::ThinkingDialect;
use crate::chat::llmprovider::AIService::{
    response_stream_from_events, retry_error_text, retry_message, AIService, AiServiceError,
    SendMessageRequest, SharedAiResponseStream, TokenCounts,
};
use crate::chat::llmprovider::MediaLinkParser::MediaLinkParser;
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ToolPrompt::ToolPrompt;
use operit_util::stream::RevisableTextStream::{
    TextStreamEvent, TextStreamEventType,
};
use operit_util::TokenCacheManager::TokenCacheManager;

#[derive(Clone)]
pub struct ClaudeProvider {
    pub api_endpoint: String,
    pub key_getter: KeyGetter,

    pub model_name: String,
    pub provider_type: String,
    pub enable_tool_call: bool,
    pub custom_headers: Vec<(String, String)>,
    anthropic_prompt_cache_policy: AnthropicPromptCachePolicy,
    gateway_binding: Option<String>,
    state: Arc<Mutex<ClaudeProviderState>>,
    cancel_signal: tokio::sync::watch::Sender<bool>,
}

#[derive(Debug, Default)]
struct ClaudeProviderState {
    reportedUsage: Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot>,
    inputTokenCount: i64,
    cachedInputTokenCount: i64,
    cacheWriteInputTokenCount: i64,
    outputTokenCount: i64,
    cancelled: bool,
    tokenCacheManager: TokenCacheManager,
}

/// Collects one Anthropic tool's arguments before publishing its tool markup.
struct ClaudeToolBlock {
    id: String,
    partId: String,
    name: String,
    input: Option<Value>,
    arguments: String,
    stopped: bool,
}

impl ClaudeToolBlock {
    /// Publishes complete native arguments with their original call identity.
    fn emit(self, chunks: &mut Vec<AiResponseEvent>) -> Result<(), AiServiceError> {
        let arguments = if self.arguments.is_empty() {
            self.input.unwrap_or_else(|| Value::Object(Default::default()))
        } else {
            serde_json::from_str(&self.arguments).map_err(|error| AiServiceError::RequestFailed(format!("Invalid Anthropic tool arguments: {error}")))?
        };
        let mut event = super::ProviderResponse::native_tool_call(&self.id, &self.name, arguments)?;
        if let AiResponseEvent::Part(part) = &mut event { part.partId = self.partId; }
        chunks.push(event);
        Ok(())
    }
}

/// Tracks concurrent tool blocks and publishes complete calls in content-block order.
#[derive(Default)]
struct ClaudeToolBlocks {
    pending: BTreeMap<Option<u64>, ClaudeToolBlock>,
    seen: BTreeSet<u64>,
    reasoning: Option<Value>,
}

impl ClaudeToolBlocks {
    /// Opens a block once, including after a previously emitted indexed block is replayed.
    fn start(&mut self, index: Option<u64>, id: &str, tool_name: &str, input: Option<&Value>) -> bool {
        if index.is_some_and(|index| !self.seen.insert(index)) || self.pending.contains_key(&index) {
            return false;
        }
        self.pending.insert(
            index,
            ClaudeToolBlock {
                id: id.into(),
                partId: format!("claude-tool-{}", index.unwrap_or(0)),
                name: tool_name.to_owned(),
                input: input.cloned(),
                arguments: String::new(),
                stopped: false,
            },
        );
        true
    }

    /// Resolves an unindexed event only when there is a single open tool block.
    fn open_block(&mut self, index: Option<u64>) -> Option<&mut ClaudeToolBlock> {
        if index.is_some() {
            return self.pending.get_mut(&index).filter(|block| !block.stopped);
        }
        let mut open = self.pending.values_mut().filter(|block| !block.stopped);
        let block = open.next()?;
        open.next().is_none().then_some(block)
    }

    /// Routes an argument fragment to its open tool block.
    fn delta(&mut self, index: Option<u64>, partial_json: &str, chunks: &mut Vec<AiResponseEvent>) -> bool {
        let Some(block) = self.open_block(index) else {
            return false;
        };
        block.arguments.push_str(partial_json);
        if !partial_json.is_empty() {
            chunks.push(AiResponseEvent::TextDelta { partId: block.partId.clone(), kind: operit_model::MessagePart::MessagePartKind::ToolCall, text: partial_json.into() });
        }
        !partial_json.is_empty()
    }

    /// Releases stopped blocks from the front of the queue.
    fn stop(&mut self, index: Option<u64>, chunks: &mut Vec<AiResponseEvent>) -> Result<bool, AiServiceError> {
        let Some(block) = self.open_block(index) else {
            return Ok(index.is_some_and(|index| self.seen.contains(&index)));
        };
        block.stopped = true;
        while let Some(entry) = self.pending.first_entry() {
            if !entry.get().stopped {
                break;
            }
            entry.remove().emit(chunks)?;
        }
        Ok(true)
    }

    /// Releases complete calls from compatible streams that omit individual stop events.
    fn finish(&mut self, chunks: &mut Vec<AiResponseEvent>) -> Result<(), AiServiceError> {
        for (_, block) in std::mem::take(&mut self.pending) {
            block.emit(chunks)?;
        }
        Ok(())
    }
}

impl ClaudeProvider {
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
            enable_tool_call,
            custom_headers,
            anthropic_prompt_cache_policy: AnthropicPromptCachePolicy::default(),
            gateway_binding: None,
            state: Arc::new(Mutex::new(ClaudeProviderState::default())),
            cancel_signal: tokio::sync::watch::channel(false).0,
        }
    }

    /// Binds Messages HTTP traffic to the device owning a local gateway.
    pub fn with_gateway_binding(mut self, binding: String) -> Self {
        self.gateway_binding = Some(binding);
        self
    }

    /// Sets the automatic breakpoint policy without changing caller-supplied controls.
    pub fn with_anthropic_prompt_cache_policy(
        mut self,
        policy: AnthropicPromptCachePolicy,
    ) -> Self {
        self.anthropic_prompt_cache_policy = policy;
        self
    }

    fn set_cancelled(&self, cancelled: bool) {
        self.state
            .lock()
            .expect("ClaudeProvider state mutex poisoned")
            .cancelled = cancelled;
        self.cancel_signal.send_replace(cancelled);
    }

    fn is_cancelled(&self) -> bool {
        self.state
            .lock()
            .expect("ClaudeProvider state mutex poisoned")
            .cancelled
    }

    fn set_token_counts(&self, token_counts: TokenCounts) {
        let mut state = self
            .state
            .lock()
            .expect("ClaudeProvider state mutex poisoned");
        state
            .tokenCacheManager
            .update_actual_tokens(token_counts.input, token_counts.cached_input);
        state
            .tokenCacheManager
            .set_output_tokens(token_counts.output);
        state.inputTokenCount = state.tokenCacheManager.total_input_token_count();
        state.cachedInputTokenCount = state.tokenCacheManager.cached_input_token_count();
        state.outputTokenCount = state.tokenCacheManager.output_token_count();
    }

    /// Wakes blocked header and body reads immediately when cancellation is requested.
    async fn waitUntilCancelled(self) {
        let mut receiver = self.cancel_signal.subscribe();
        while !*receiver.borrow_and_update() {
            if receiver.changed().await.is_err() {
                break;
            }
        }
    }

    async fn sendHttpRequest(
        &self,
        request: super::ProviderHttp::RequestBuilder,
    ) -> Result<super::ProviderHttp::Response, AiServiceError> {
        let request = request.key_getter(self.key_getter.clone(), KeyAuthentication::Header("x-api-key".into()))
            .gateway_binding(self.gateway_binding.clone());
        if self.is_cancelled() {
            return Err(AiServiceError::RequestCancelled);
        }
        tokio::select! {
            response = request.send() => response,
            _ = self.clone().waitUntilCancelled() => Err(AiServiceError::RequestCancelled),
        }
    }

    async fn readResponseText(
        &self,
        response: super::ProviderHttp::Response,
    ) -> Result<String, AiServiceError> {
        if self.is_cancelled() {
            return Err(AiServiceError::RequestCancelled);
        }
        tokio::select! {
            text = response.text() => text,
            _ = self.clone().waitUntilCancelled() => Err(AiServiceError::RequestCancelled),
        }
    }

    async fn readResponseJson(
        &self,
        response: super::ProviderHttp::Response,
    ) -> Result<Value, AiServiceError> {
        if self.is_cancelled() {
            return Err(AiServiceError::RequestCancelled);
        }
        tokio::select! {
            json = response.json() => json,
            _ = self.clone().waitUntilCancelled() => Err(AiServiceError::RequestCancelled),
        }
    }

    async fn delayRetryOrCancel(&self, retryAttempt: i32) -> Result<(), AiServiceError> {
        if self.is_cancelled() {
            return Err(AiServiceError::RequestCancelled);
        }
        let delayMs = super::LlmRetryPolicy::LlmRetryPolicy::nextDelayMs(retryAttempt);
        tokio::select! {
            _ = defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(delayMs as u64) => Ok(()),
            _ = self.clone().waitUntilCancelled() => Err(AiServiceError::RequestCancelled),
        }
    }

    pub fn create_request_body(
        &self,
        request: &SendMessageRequest,
    ) -> Result<Value, AiServiceError> {
        let (system, messages) = self.build_serialized_history(&request.chat_history)?;
        let mut object = Map::new();
        object.insert("model".to_string(), json!(self.model_name));
        object.insert("messages".to_string(), Value::Array(messages));
        object.insert("stream".to_string(), json!(request.stream));
        if !system.is_null() {
            object.insert("system".to_string(), system);
        }
        if !object.contains_key("max_tokens") {
            object.insert("max_tokens".to_string(), json!(DEFAULT_MAX_TOKENS));
        }
        if self.enable_tool_call && !request.available_tools.is_empty() {
            object.insert(
                "tools".to_string(),
                self.build_tool_definitions_for_claude(&request.available_tools)?,
            );
        }
        let mut request_object = Value::Object(object);
        ThinkingDialect::Anthropic.apply(&mut request_object, &request.thinking)?;
        let object = request_object
            .as_object_mut()
            .expect("thinking request remains an object");
        self.add_parameters(object, &request.model_parameters);
        fit_max_tokens_to_thinking_budget(object, &request.model_parameters)?;
        self.apply_stable_cache_breakpoints(object);
        self.calculate_and_store_input_tokens(object, true);
        Ok(request_object)
    }

    pub fn build_messages_and_count_tokens(
        &self,
        chat_history: &[PromptTurn],
    ) -> Result<(Value, Vec<Value>), AiServiceError> {
        let mut object = self.build_cache_request_parts(chat_history, &[])?;
        self.calculate_and_store_input_tokens(&object, true);
        let system = object.remove("system").unwrap_or(Value::Null);
        let messages = object
            .remove("messages")
            .and_then(|value| match value {
                Value::Array(messages) => Some(messages),
                _ => None,
            })
            .unwrap_or_default();
        Ok((system, messages))
    }

    /// Maps canonical parts to Anthropic blocks without an intermediate text or OpenAI protocol.
    fn build_serialized_history(&self, history: &[PromptTurn]) -> Result<(Value, Vec<Value>), AiServiceError> {
        let mut system = Vec::new();
        let mut messages = Vec::new();
        for turn in StructuredToolCallBridge::compileHistoryForProvider(history, self.enable_tool_call) {
            if turn.kind == PromptTurnKind::SYSTEM {
                let text = format!("{}{}", turn.content, MessagePartCodec::visibleText(&turn.parts));
                if !text.trim().is_empty() { system.push(text); }
                continue;
            }
            let role = if matches!(turn.kind, PromptTurnKind::ASSISTANT | PromptTurnKind::TOOL_CALL) { "assistant" } else { "user" };
            let mut blocks = Vec::new();
            if !turn.content.is_empty() { blocks.extend(self.build_content_array(&turn.content).as_array().expect("content is an array").iter().cloned()); }
            if !self.enable_tool_call {
                let text = MessagePartCodec::assistantMarkup(&turn.parts);
                if !text.is_empty() { blocks.extend(self.build_content_array(&text).as_array().expect("content is an array").iter().cloned()); }
            } else {
                for part in &turn.parts {
                    if let Some(block) = &part.providerData.anthropicThinking {
                        blocks.push(json!({"type":"thinking", "thinking":block.thinking, "signature":block.signature}));
                    }
                    if let Some(block) = &part.providerData.anthropicRedactedThinking {
                        blocks.push(json!({"type":"redacted_thinking", "data":block.data}));
                    }
                    match part.kind {
                        MessagePartKind::Markdown | MessagePartKind::Status if !part.content.is_empty() => {
                            blocks.extend(self.build_content_array(&part.content).as_array().expect("content is an array").iter().cloned());
                        }
                        MessagePartKind::ToolCall if !part.incomplete => {
                            let (name, input) = StructuredToolCallBridge::toolFunction(part);
                            blocks.push(json!({"type": "tool_use", "id": part.toolCallId.as_deref().ok_or_else(|| AiServiceError::RequestFailed("Tool call has no ID".into()))?, "name": name, "input": input}));
                        }
                        MessagePartKind::ToolResult => blocks.push(json!({
                            "type": "tool_result", "tool_use_id": part.toolCallId.as_deref().ok_or_else(|| AiServiceError::RequestFailed("Tool result has no call ID".into()))?,
                            "content": self.build_content_array(&part.content), "is_error": part.attributes.get("status").is_some_and(|status| status != "success"),
                        })),
                        _ => {}
                    }
                }
            }
            if !blocks.is_empty() {
                if let Some(previous) = messages.last_mut().filter(|previous: &&mut Value| previous["role"] == role) {
                    previous["content"].as_array_mut().expect("content is an array").extend(blocks);
                } else { messages.push(json!({"role": role, "content": blocks})); }
            }
        }
        let system = if system.is_empty() { Value::Null } else { json!([{"type": "text", "text": system.join("\n\n")}]) };
        Ok((system, messages))
    }

    fn cache_control_object(&self) -> Value {
        if self.anthropic_prompt_cache_policy == AnthropicPromptCachePolicy::OneHour {
            json!({"type": "ephemeral", "ttl": "1h"})
        } else {
            json!({"type": "ephemeral"})
        }
    }

    /// Adds tools/system and two recent-message anchors within the four-breakpoint budget.
    /// Existing caller policies retain their exact values and consume slots first.
    pub fn apply_stable_cache_breakpoints(&self, request_object: &mut Map<String, Value>) {
        if self.anthropic_prompt_cache_policy == AnthropicPromptCachePolicy::Disabled {
            return;
        }
        fn count(value: &Value) -> usize {
            match value {
                Value::Object(map) => usize::from(map.contains_key("cache_control")) + map.values().map(count).sum::<usize>(),
                Value::Array(values) => values.iter().map(count).sum(),
                _ => 0,
            }
        }
        let mut remaining = 4usize.saturating_sub(request_object.values().map(count).sum::<usize>());
        for field in ["tools", "system"] {
            if let Some(block) = request_object.get_mut(field).and_then(Value::as_array_mut)
                .and_then(|blocks| blocks.last_mut()).and_then(Value::as_object_mut) {
                if !block.contains_key("cache_control") && remaining > 0 {
                    block.insert("cache_control".into(), self.cache_control_object()); remaining -= 1;
                }
            }
        }
        if let Some(messages) = request_object.get_mut("messages").and_then(Value::as_array_mut) {
            let mut selected = 0;
            for message in messages.iter_mut().rev() {
                let Some(content) = message.get_mut("content").and_then(Value::as_array_mut) else {
                    continue;
                };
                if let Some(block) = content
                    .iter_mut()
                    .rev()
                    .filter_map(Value::as_object_mut)
                    .find(|block| {
                        !matches!(
                            block.get("type").and_then(Value::as_str),
                            Some("thinking" | "redacted_thinking")
                        )
                    })
                {
                    if !block.contains_key("cache_control") && remaining > 0 {
                        block.insert("cache_control".into(), self.cache_control_object()); remaining -= 1;
                    }
                    selected += 1;
                    if selected == 2 { break; }
                }
            }
        }
    }

    /// Uses identical serialized content for send-time estimates and read-only preflight.
    fn build_cache_request_parts(
        &self,
        history: &[PromptTurn],
        tools: &[ToolPrompt],
    ) -> Result<Map<String, Value>, AiServiceError> {
        let (system, messages) = self.build_serialized_history(history)?;
        let mut object = Map::new();
        if !system.is_null() {
            object.insert("system".to_string(), system);
        }
        object.insert("messages".to_string(), Value::Array(messages));
        if self.enable_tool_call && !tools.is_empty() {
            object.insert(
                "tools".to_string(),
                self.build_tool_definitions_for_claude(tools)?,
            );
        }
        self.apply_stable_cache_breakpoints(&mut object);
        Ok(object)
    }

    fn calculate_and_store_input_tokens(
        &self,
        object: &Map<String, Value>,
        update_state: bool,
    ) -> i64 {
        let mut history = Vec::new();
        if let Some(system) = object
            .get("system")
            .filter(|value| value.as_array().is_some_and(|array| !array.is_empty()))
        {
            history.push(("system".to_string(), stable_json_value(system)));
        }
        if let Some(messages) = object.get("messages").and_then(Value::as_array) {
            for message in messages {
                let Some(role) = message
                    .get("role")
                    .and_then(Value::as_str)
                    .filter(|role| !role.is_empty())
                else {
                    continue;
                };
                let content = message
                    .get("content")
                    .filter(|value| value.is_array())
                    .cloned()
                    .unwrap_or_else(|| json!([]));
                history.push((role.to_string(), stable_json_value(&content)));
            }
        }
        let tools = object
            .get("tools")
            .filter(|value| value.as_array().is_some_and(|array| !array.is_empty()))
            .map(stable_json_value);
        let mut state = self
            .state
            .lock()
            .expect("ClaudeProvider state mutex poisoned");
        let count = state.tokenCacheManager.calculate_input_tokens(
            &history,
            tools.as_deref(),
            update_state,
        );
        if update_state {
            state.inputTokenCount = state.tokenCacheManager.total_input_token_count();
            state.cachedInputTokenCount = state.tokenCacheManager.cached_input_token_count();
        }
        count
    }

    fn build_tool_definitions_for_claude(
        &self,
        tool_prompts: &[ToolPrompt],
    ) -> Result<Value, AiServiceError> {
        let tools = tool_prompts
            .iter()
            .map(|tool| {
                let schema = serde_json::from_str::<Value>(&tool.parameters)
                    .unwrap_or_else(|_| json!({"type": "object", "properties": {}}));
                json!({
                    "name": tool.name,
                    "description": tool.description,
                    "input_schema": schema,
                })
            })
            .collect();
        Ok(Value::Array(tools))
    }

    /// Builds Claude content blocks from text and registered image links.
    fn build_content_array(&self, text: &str) -> Value {
        let text_after_media_removal = if MediaLinkParser::has_media_links(text) {
            MediaLinkParser::remove_media_links(text).trim().to_string()
        } else {
            text.to_string()
        };

        if !MediaLinkParser::has_image_links(&text_after_media_removal) {
            return json!([{"type": "text", "text": text_after_media_removal}]);
        }

        let image_links = MediaLinkParser::extract_image_links(&text_after_media_removal);
        let text_without_links = MediaLinkParser::remove_image_links(&text_after_media_removal)
            .trim()
            .to_string();
        let mut content_blocks = Vec::new();
        for link in image_links {
            content_blocks.push(json!({
                "type": "image",
                "source": {
                    "type": "base64",
                    "media_type": link.mime_type,
                    "data": link.base64_data,
                },
            }));
        }
        if !text_without_links.is_empty() {
            content_blocks.push(json!({"type": "text", "text": text_without_links}));
        }
        if content_blocks.is_empty() {
            content_blocks.push(json!({"type": "text", "text": "[Empty]"}));
        }
        Value::Array(content_blocks)
    }

    fn add_parameters(
        &self,
        json_object: &mut Map<String, Value>,
        parameters: &[operit_model::ModelParameter::ModelParameter<Value>],
    ) {
        for parameter in parameters {
            if !parameter.isEnabled {
                continue;
            }
            let api_name = if parameter.apiName == "max_tokens" {
                "max_tokens"
            } else {
                parameter.apiName.as_str()
            };
            json_object.insert(api_name.to_string(), parameter.currentValue.clone());
        }
    }

    fn headers(&self) -> Result<HeaderMap, AiServiceError> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        headers.insert("anthropic-version", HeaderValue::from_static("2023-06-01"));
        for (name, value) in &self.custom_headers {
            headers.insert(
                HeaderName::from_bytes(name.as_bytes())
                    .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?,
                HeaderValue::from_str(value)
                    .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?,
            );
        }
        Ok(headers)
    }

    /// Streaming usage is a partial update: omitted fields retain prior values,
    /// while explicitly reported zeroes replace them (KT ProviderUsageNormalizer).
    fn apply_streaming_usage(&mut self, usage: &Value, accumulated: &mut Map<String, Value>) {
        self.apply_streaming_usage_with_format(usage, accumulated, false);
    }

    fn apply_streaming_usage_with_format(
        &mut self,
        usage: &Value,
        accumulated: &mut Map<String, Value>,
        open_ai_compatible: bool,
    ) {
        if let Some(fields) = usage.as_object() {
            accumulated.extend(fields.clone());
            self.apply_usage_with_format(
                Some(&Value::Object(accumulated.clone())),
                open_ai_compatible,
            );
        }
    }

    fn apply_usage(&mut self, usage: Option<&Value>) -> TokenCounts {
        self.apply_usage_with_format(usage, false)
    }

    fn apply_usage_with_format(
        &mut self,
        usage: Option<&Value>,
        open_ai_compatible: bool,
    ) -> TokenCounts {
        let has_usage = usage.is_some_and(|value| {
            [
                "input_tokens",
                "prompt_tokens",
                "cache_read_input_tokens",
                "cached_tokens",
                "cache_creation_input_tokens",
                "cache_creation",
                "output_tokens",
                "completion_tokens",
            ]
            .iter()
            .any(|field| value.get(*field).is_some())
        });
        if !has_usage {
            let state = self
                .state
                .lock()
                .expect("ClaudeProvider state mutex poisoned");
            return TokenCounts {
                input: state
                    .inputTokenCount
                    .saturating_sub(state.cachedInputTokenCount),
                cached_input: state.cachedInputTokenCount,
                output: state.outputTokenCount,
            };
        }
        let cached_input = usage
            .and_then(|value| {
                value
                    .get("cache_read_input_tokens")
                    .or_else(|| value.pointer("/prompt_tokens_details/cached_tokens"))
                    .or_else(|| value.pointer("/input_tokens_details/cached_tokens"))
                    .or_else(|| value.get("cached_tokens"))
            })
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0);
        let cache_creation = usage
            .and_then(|value| {
                value
                    .get("cache_creation_input_tokens")
                    .and_then(Value::as_i64)
                    .or_else(|| {
                        value
                            .get("cache_creation")
                            .and_then(Value::as_object)
                            .map(|fields| {
                                fields
                                    .values()
                                    .filter_map(Value::as_i64)
                                    .fold(0i64, i64::saturating_add)
                            })
                    })
            })
            .unwrap_or(0)
            .max(0);
        // Anthropic input_tokens excludes cache reads/creation; OpenAI's
        // prompt_tokens includes cached tokens. Match KT's two usage parsers.
        let input_base = usage
            .and_then(|value| {
                if open_ai_compatible {
                    return value
                        .get("prompt_tokens")
                        .or_else(|| value.get("input_tokens"))
                        .and_then(Value::as_i64)
                        .map(|total| total.saturating_sub(cached_input));
                }
                value
                    .get("input_tokens")
                    .and_then(Value::as_i64)
                    .or_else(|| {
                        value
                            .get("prompt_tokens")
                            .and_then(Value::as_i64)
                            .map(|total| total.saturating_sub(cached_input))
                    })
            })
            .unwrap_or(0)
            .max(0);
        let output = usage
            .and_then(|value| {
                value
                    .get("output_tokens")
                    .or_else(|| value.get("completion_tokens"))
            })
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0);
        if cache_creation > 0 {
            if let Ok(mut state) = self.state.lock() {
                state.cacheWriteInputTokenCount = cache_creation;
            }
        }
        let token_counts = TokenCounts {
            input: input_base.saturating_add(if open_ai_compatible {
                0
            } else {
                cache_creation
            }),
            cached_input,
            output,
        };
        self.set_token_counts(token_counts.clone());
        if let Some(usage) = usage {
            let reported = if open_ai_compatible || usage.get("prompt_tokens").is_some() {
                super::ProviderUsageNormalizer::openai(usage)
            } else {
                super::ProviderUsageNormalizer::anthropic(usage)
            };
            let mut state = self.state.lock().expect("ClaudeProvider state mutex poisoned");
            state.reportedUsage = reported;
            state.cacheWriteInputTokenCount = cache_creation;
        }
        token_counts
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for ClaudeProvider {
    /// Returns the accumulated server report, with missing fields left unknown.
    fn reported_token_usage(&self) -> Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot> {
        self.state.lock().expect("ClaudeProvider state mutex poisoned").reportedUsage.clone()
    }

    fn input_token_count(&self) -> i64 {
        self.state
            .lock()
            .expect("ClaudeProvider state mutex poisoned")
            .inputTokenCount
    }
    fn cached_input_token_count(&self) -> i64 {
        self.state
            .lock()
            .expect("ClaudeProvider state mutex poisoned")
            .cachedInputTokenCount
    }
    fn output_token_count(&self) -> i64 {
        self.state
            .lock()
            .expect("ClaudeProvider state mutex poisoned")
            .outputTokenCount
    }
    fn cache_write_input_token_count(&self) -> i64 {
        self.state
            .lock()
            .expect("ClaudeProvider state mutex poisoned")
            .cacheWriteInputTokenCount
    }
    fn provider_model(&self) -> String {
        let provider = match self.gateway_binding {
            Some(_) => "LOCAL_GATEWAY",
            None => &self.provider_type,
        };
        format!("{provider}:{}", self.model_name)
    }
    fn reset_token_counts(&mut self) {
        let mut state = self
            .state
            .lock()
            .expect("ClaudeProvider state mutex poisoned");
        state.tokenCacheManager.reset_token_counts();
        state.reportedUsage = None;
            state.inputTokenCount = 0;
        state.cachedInputTokenCount = 0;
        state.cacheWriteInputTokenCount = 0;
        state.outputTokenCount = 0;
    }
    fn cancel_streaming(&mut self) {
        self.set_cancelled(true);
    }

    /// Sends a Claude request while preserving producer failures through the cold wrapper.
    /// Selects text protocol parsing explicitly from the provider configuration.
    fn uses_text_tool_protocol(&self) -> bool { !self.enable_tool_call }

    /// Runs both transport modes through the same semantic event channel.
    async fn send_provider_message(&mut self, request: SendMessageRequest) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        self.set_cancelled(false);
        self.reset_token_counts();
        let output = SharedAiResponseStream::new();
        let producer = output.clone();
        let mut provider = self.clone();
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
            "claude-response",
            Box::new(move || Box::pin(async move {
                let result = if request.stream {
                    provider.send_streaming_message(request, &producer).await
                } else {
                    match provider.send_non_streaming_message(request).await {
                        Ok(mut response) => {
                            response.collect(&mut |event| producer.emit(event)).await;
                            response.terminal_failure().map_or(Ok(()), |error| Err(AiServiceError::RequestFailed(error)))
                        }
                        Err(error) => Err(error),
                    }
                };
                if let Err(error) = result { producer.set_terminal_failure(error.to_string()); }
                producer.close();
            })),
        ).map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
        Ok(Box::new(output))
    }

    async fn calculate_input_tokens(
        &self,
        chat_history: &[PromptTurn],
        available_tools: &[ToolPrompt],
    ) -> Result<i64, AiServiceError> {
        let object = self.build_cache_request_parts(chat_history, available_tools)?;
        Ok(self.calculate_and_store_input_tokens(&object, false))
    }
}

impl ClaudeProvider {
    /// Publishes each event immediately and rolls back only when another attempt is accepted.
    async fn send_streaming_message(
        &mut self,
        request: SendMessageRequest,
        output: &SharedAiResponseStream,
    ) -> Result<(), AiServiceError> {
        let savepoint = uuid::Uuid::new_v4().to_string();
        output.emit(AiResponseEvent::revision(TextStreamEvent {
            event_type: TextStreamEventType::Savepoint,
            id: savepoint.clone(),
        }));
        let mut retry_count = 0;
        loop {
            self.reset_token_counts();
            let request_body = self.create_request_body(&request)?;
            let first_output = FirstOutputDeadline::default();
            let result = first_output
                .run(async {
                    let response = self
                        .sendHttpRequest(
                            super::ProviderHttp::post(&self.api_endpoint)
                                .headers(self.headers()?)
                                .json(&request_body),
                        )
                        .await?;
                    if !response.status().is_success() {
                        let status = response.status();
                        return Err(AiServiceError::RequestFailed(format!(
                            "{status}: {}",
                            self.readResponseText(response).await?
                        )));
                    }
                    self.process_streaming_response(response, output, &first_output)
                        .await
                })
                .await;
            match result {
                Ok(()) => return Ok(()),
                Err(AiServiceError::RequestCancelled) => {
                    return Err(AiServiceError::RequestCancelled)
                }
                Err(error) => {
                    if !request.enable_retry
                        || retry_count >= super::LlmRetryPolicy::LlmRetryPolicy::MAX_RETRY_ATTEMPTS
                    {
                        return Err(error);
                    }
                    retry_count += 1;
                    output.emit(AiResponseEvent::revision(TextStreamEvent {
                        event_type: TextStreamEventType::Rollback,
                        id: savepoint.clone(),
                    }));
                    self.reset_token_counts();
                    if let Some(callback) = &request.on_non_fatal_error {
                        callback(retry_message(&retry_error_text(&error), retry_count));
                    }
                    self.delayRetryOrCancel(retry_count).await?;
                }
            }
        }
    }

    /// Bounds each buffered attempt through complete JSON decoding and preserves cancellation.
    async fn send_non_streaming_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        let maxRetries = super::LlmRetryPolicy::LlmRetryPolicy::MAX_RETRY_ATTEMPTS;
        let mut retryCount = 0;
        loop {
            let request_body = self.create_request_body(&request)?;
            let first_output = FirstOutputDeadline::default();
            let result = first_output
                .run(async {
                    let response = self
                        .sendHttpRequest(
                            super::ProviderHttp::post(&self.api_endpoint)
                                .headers(self.headers()?)
                                .json(&request_body),
                        )
                        .await?;
                    let status = response.status();
                    if !status.is_success() {
                        let text = self.readResponseText(response).await?;
                        return Err(AiServiceError::RequestFailed(format!("{status}: {text}")));
                    }
                    self.readResponseJson(response).await
                })
                .await;
            let json_response = match result {
                Ok(json) => json,
                Err(AiServiceError::RequestCancelled) => {
                    return Err(AiServiceError::RequestCancelled);
                }
                Err(error) => {
                    let errorText = retry_error_text(&error);
                    if !request.enable_retry {
                        return Err(error);
                    }
                    let newRetryCount = retryCount + 1;
                    if newRetryCount > maxRetries {
                        return Err(error);
                    }
                    if let Some(on_non_fatal_error) = request.on_non_fatal_error.as_ref() {
                        on_non_fatal_error(retry_message(&errorText, newRetryCount));
                    }
                    self.delayRetryOrCancel(newRetryCount).await?;
                    retryCount = newRetryCount;
                    continue;
                }
            };
            let token_counts = if json_response.get("choices").is_some() {
                self.apply_usage_with_format(json_response.get("usage"), true)
            } else {
                self.apply_usage(json_response.get("usage"))
            };
            let _ = token_counts;
            return Ok(response_stream_from_events(self.parse_anthropic_non_streaming(&json_response)?));
        }
    }

    /// Emits complete SSE events while preserving an interrupted response as a failure.
    pub(super) async fn process_streaming_response(
        &mut self,
        response: super::ProviderHttp::Response,
        output: &SharedAiResponseStream,
        first_output: &FirstOutputDeadline,
    ) -> Result<(), AiServiceError> {
        if response
            .media_type()
            .eq_ignore_ascii_case("application/json")
        {
            let json: Value = self.readResponseJson(response).await?;
            if let Some(error) = json.get("error") {
                return Err(AiServiceError::RequestFailed(error.to_string()));
            }
            self.apply_usage_with_format(json.get("usage"), json.get("choices").is_some());
            for event in self.parse_anthropic_non_streaming(&json)? { output.emit(event); }
            return Ok(());
        }
        let mut chunks = Vec::new();
        let mut accumulated_usage = Map::new();
        let mut decoder = SseDecoder::default();
        let mut bytes_stream = response.bytes_stream();
        let mut tool_blocks = ClaudeToolBlocks::default();
        let mut is_in_thinking_block = false;
        let mut completed = false;
        let cancelled = self.clone().waitUntilCancelled();
        tokio::pin!(cancelled);
        loop {
            if self.is_cancelled() {
                return Err(AiServiceError::RequestCancelled);
            }
            let item = tokio::select! {
                item = bytes_stream.next_chunk(first_output.has_output()) => item,
                _ = &mut cancelled => return Err(AiServiceError::RequestCancelled),
            };
            let Some(item) = item else {
                break;
            };
            for data in decoder.push(&item?)? {
                let processed = self.process_streaming_event(
                    &data,
                    &mut chunks,
                    &mut accumulated_usage,
                    &mut tool_blocks,
                    &mut is_in_thinking_block,
                    &mut completed,
                );
                for chunk in chunks.drain(..) { output.emit(chunk); }
                if processed? { first_output.mark_output(); }
                if completed {
                    tool_blocks.finish(&mut chunks)?;
                    for chunk in chunks.drain(..) {
                        output.emit(chunk);
                    }
                    return Ok(());
                }
            }
        }
        decoder.finish()?;
        Err(AiServiceError::ConnectionFailed(
            "Claude response stream ended before completion".to_string(),
        ))
    }

    #[allow(clippy::too_many_arguments)]
    /// Interprets one framed event and reports whether it contains actual model output.
    fn process_streaming_event(
        &mut self,
        data: &str,
        chunks: &mut Vec<AiResponseEvent>,
        accumulated_usage: &mut Map<String, Value>,
        tool_blocks: &mut ClaudeToolBlocks,
        is_in_thinking_block: &mut bool,
        completed: &mut bool,
    ) -> Result<bool, AiServiceError> {
        if data.trim() == "[DONE]" {
            *completed = true;
            return Ok(false);
        }
        if data.trim().is_empty() {
            return Ok(false);
        }
        let mut has_output = false;
        let json_response: Value = serde_json::from_str(data)
            .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
        if let Some(error) = json_response.get("error") {
            return Err(AiServiceError::RequestFailed(error.to_string()));
        }
        let event_type = json_response
            .get("type")
            .and_then(Value::as_str)
            .unwrap_or("");
        if event_type.is_empty() {
            if let Some(usage) = json_response.get("usage") {
                self.apply_streaming_usage_with_format(usage, accumulated_usage, true);
            }
            if let Some(content) = json_response
                .pointer("/choices/0/delta/content")
                .and_then(Value::as_str)
            {
                if !content.is_empty() {
                    has_output = true;
                    chunks.push(AiResponseEvent::text(content));
                }
            }
            return Ok(has_output);
        }
        match event_type {
            "message_start" => {
                if let Some(usage) = json_response.pointer("/message/usage") {
                    self.apply_streaming_usage(usage, accumulated_usage);
                }
            }
            "content_block_start" => {
                let content_block = json_response.get("content_block").unwrap_or(&Value::Null);
                let block_index = json_response.get("index").and_then(Value::as_u64);
                match content_block
                    .get("type")
                    .and_then(Value::as_str)
                    .unwrap_or("")
                {
                    "text" => {
                        if let Some(text) = content_block.get("text").and_then(Value::as_str).filter(|text| !text.is_empty()) {
                            has_output = true;
                            chunks.push(AiResponseEvent::text(text));
                        }
                    }
                    "tool_use" if self.enable_tool_call => {
                        let tool_name = content_block
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or("");
                        {
                            has_output =
                                tool_blocks.start(block_index, content_block.get("id").and_then(Value::as_str).unwrap_or(""), tool_name, content_block.get("input"));
                            if has_output {
                                let block = tool_blocks.pending.get(&block_index).expect("started tool block exists");
                                let mut part = operit_model::MessagePart::MessagePart::nativeToolCall(block.partId.clone(), block.id.clone(), block.name.clone(), Default::default());
                                part.arguments = None;
                                part.incomplete = true;
                                chunks.push(AiResponseEvent::Part(part));
                            }
                        }
                    }
                    "thinking" => {
                        tool_blocks.reasoning = Some(content_block.clone());
                        *is_in_thinking_block = true;
                        if let Some(thinking) =
                            content_block.get("thinking").and_then(Value::as_str)
                        {
                            if !thinking.is_empty() {
                                has_output = true;
                                chunks.push(AiResponseEvent::thinking(thinking));
                            }
                        }
                    }
                    "redacted_thinking" => chunks.push(super::ProviderResponse::provider_data(MessageProviderData { anthropicRedactedThinking: Some(super::ProviderResponse::decode_metadata(&content_block.clone())?), ..Default::default() })),
                    _ => {}
                }
            }
            "content_block_delta" => {
                let delta = json_response.get("delta").unwrap_or(&Value::Null);
                let block_index = json_response.get("index").and_then(Value::as_u64);
                let delta_type = delta.get("type").and_then(Value::as_str).unwrap_or("");
                if delta_type == "text_delta" || delta.get("text").is_some() {
                    if let Some(content) = delta.get("text").and_then(Value::as_str) {
                        if !content.is_empty() {
                            has_output = true;
                            chunks.push(AiResponseEvent::text(content));
                        }
                    }
                } else if *is_in_thinking_block
                    && (delta_type == "thinking_delta" || delta.get("thinking").is_some())
                {
                    if let Some(thinking) = delta.get("thinking").and_then(Value::as_str) {
                        if !thinking.is_empty() {
                            has_output = true;
                            chunks.push(AiResponseEvent::thinking(thinking));
                            if let Some(block) = &mut tool_blocks.reasoning {
                                let previous = block["thinking"].as_str().unwrap_or("");
                                block["thinking"] = Value::String(format!("{previous}{thinking}"));
                            }
                        }
                    }
                } else if delta_type == "signature_delta" {
                    let signature = delta.get("signature").and_then(Value::as_str).ok_or_else(|| AiServiceError::RequestFailed("Anthropic signature delta has no signature".into()))?;
                    let block = tool_blocks.reasoning.as_mut().ok_or_else(|| AiServiceError::RequestFailed("Anthropic signature has no thinking block".into()))?;
                    let previous = block.get("signature").and_then(Value::as_str).unwrap_or("");
                    block["signature"] = Value::String(format!("{previous}{signature}"));
                } else if self.enable_tool_call && delta_type == "input_json_delta" {
                    if let Some(partial_json) = delta.get("partial_json").and_then(Value::as_str) {
                        has_output = tool_blocks.delta(block_index, partial_json, chunks);
                    }
                }
            }
            "content_block_stop" => {
                let block_index = json_response.get("index").and_then(Value::as_u64);
                if !tool_blocks.stop(block_index, chunks)? && *is_in_thinking_block {
                    if let Some(block) = tool_blocks.reasoning.take() {
                        chunks.push(super::ProviderResponse::provider_data(MessageProviderData { anthropicThinking: Some(super::ProviderResponse::decode_metadata(&block)?), ..Default::default() }));
                    }
                    *is_in_thinking_block = false;
                }
            }
            "message_delta" => {
                if let Some(usage) = json_response.get("usage") {
                    self.apply_streaming_usage(usage, accumulated_usage);
                }
            }
            "message_stop" => {
                *completed = true;
            }
            _ => {}
        }
        Ok(has_output)
    }

    /// Maps buffered vendor blocks to the same semantic events as SSE output.
    fn parse_anthropic_non_streaming(&self, response: &Value) -> Result<Vec<AiResponseEvent>, AiServiceError> {
        let Some(blocks) = response.get("content").and_then(Value::as_array) else {
            return Ok(response.pointer("/choices/0/message/content").and_then(Value::as_str).map(|text| vec![AiResponseEvent::text(text)]).unwrap_or_default());
        };
        let mut events = Vec::new();
        for block in blocks {
            match block.get("type").and_then(Value::as_str).unwrap_or("") {
                "text" => if let Some(text) = block.get("text").and_then(Value::as_str) { events.push(AiResponseEvent::text(text)); },
                "thinking" => {
                    if let Some(text) = block.get("thinking").and_then(Value::as_str) { events.push(AiResponseEvent::thinking(text)); }
                    events.push(super::ProviderResponse::provider_data(MessageProviderData { anthropicThinking: Some(super::ProviderResponse::decode_metadata(&block.clone())?), ..Default::default() }));
                }
                "redacted_thinking" => events.push(super::ProviderResponse::provider_data(MessageProviderData { anthropicRedactedThinking: Some(super::ProviderResponse::decode_metadata(&block.clone())?), ..Default::default() })),
                "tool_use" if self.enable_tool_call => {
                    events.push(super::ProviderResponse::received_tool_call(
                        block.get("id").and_then(Value::as_str).unwrap_or(""),
                        block.get("name").and_then(Value::as_str).unwrap_or(""),
                        block.get("input"),
                    ));
                }
                _ => {}
            }
        }
        Ok(events)
    }

}

/// `max_tokens` a request gets when the user sets none; a thinking budget comes on top.
const DEFAULT_MAX_TOKENS: i64 = 4096;

/// Makes room for a thinking budget, which Anthropic counts inside `max_tokens` and which must
/// stay below it. The default grows to hold the budget; a `max_tokens` the user set does not.
fn fit_max_tokens_to_thinking_budget(
    object: &mut Map<String, Value>,
    parameters: &[operit_model::ModelParameter::ModelParameter<Value>],
) -> Result<(), AiServiceError> {
    let Some(budget) = object
        .get("thinking")
        .and_then(|thinking| thinking.get("budget_tokens"))
        .and_then(Value::as_i64)
    else {
        return Ok(());
    };
    let Some(max_tokens) = object.get("max_tokens").and_then(Value::as_i64) else {
        return Ok(());
    };
    if max_tokens > budget {
        return Ok(());
    }
    let user_set = parameters
        .iter()
        .any(|parameter| parameter.isEnabled && parameter.apiName == "max_tokens");
    if user_set {
        return Err(AiServiceError::RequestFailed(format!(
            "max_tokens ({max_tokens}) must be larger than the thinking budget ({budget}); \
             lower the thinking level or raise max_tokens"
        )));
    }
    object.insert("max_tokens".to_string(), json!(budget + DEFAULT_MAX_TOKENS));
    Ok(())
}

#[cfg(test)]
#[path = "../../../../tests/ClaudeProviderTests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/ClaudeProviderToolStreamTests.rs"]
mod tool_stream_tests;

/// Canonicalizes object keys while preserving array/content block order.
fn stable_json_value(value: &Value) -> String {
    match value {
        Value::Object(object) => {
            let mut keys: Vec<_> = object.keys().collect();
            keys.sort();
            let fields: Vec<_> = keys
                .into_iter()
                .map(|key| {
                    format!(
                        "{}:{}",
                        serde_json::to_string(key).expect("JSON key"),
                        stable_json_value(&object[key])
                    )
                })
                .collect();
            format!("{{{}}}", fields.join(","))
        }
        Value::Array(values) => format!(
            "[{}]",
            values
                .iter()
                .map(stable_json_value)
                .collect::<Vec<_>>()
                .join(",")
        ),
        _ => value.to_string(),
    }
}

#[cfg(test)]
#[path = "../../../../tests/ClaudeProviderCacheTests.rs"]
mod cache_tests;
