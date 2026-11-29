use super::ApiKeyProvider::KeyGetter;
use super::FirstOutputDeadline::FirstOutputDeadline;
use super::ProviderHttp::KeyAuthentication;
use async_trait::async_trait;
use base64::{engine::general_purpose, Engine as _};
use futures_util::StreamExt;
use http::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE};
use serde_json::{json, Map, Value};
use std::sync::{Arc, Mutex};

use super::OpenAIProvider::{StreamingJsonXmlConverter, StreamingJsonXmlEvent};
use super::OpenAIResponsesProvider::strip_responses_protocol_markup;
use super::StreamingResponseLines::SseDecoder;
use super::StructuredToolCallBridge::{OpenToolCall, StructuredToolCallBridge};
use super::ThinkingDialect::ThinkingDialect;
use crate::chat::llmprovider::AIService::{
    response_stream_from_chunks, retry_error_text, retry_message, AIService, AiServiceError,
    SendMessageRequest, SharedAiResponseStream, TokenCounts,
};
use crate::chat::llmprovider::MediaLinkParser::MediaLinkParser;
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_model::ModelConfigData::{
    BuiltinToolExclusivity, BuiltinToolRequestFormat, ModelBuiltinTool,
};
use operit_model::ModelParameter::{ModelParameter, ParameterCategory};
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ToolPrompt::ToolPrompt;
use operit_util::stream::RevisableTextStream::{
    empty_revisable_event_channel, with_event_channel_and_failure, RevisableTextStream,
    RevisableTextStreamLike, TerminalFailureState, TextStreamEvent, TextStreamEventType,
};
use operit_util::stream::Stream::FnStream;
use operit_util::ChatMarkupRegex::{attr_value, tag_ranges, ChatMarkupRegex};

#[derive(Clone)]
pub struct GeminiProvider {
    pub api_endpoint: String,
    pub key_getter: KeyGetter,

    pub model_name: String,
    pub provider_type: String,
    pub custom_headers: Vec<(String, String)>,
    pub builtin_tools: Vec<ModelBuiltinTool>,
    pub enable_tool_call: bool,
    pub api_key_header_name: Option<String>,
    state: Arc<Mutex<GeminiProviderState>>,
    cancel_signal: tokio::sync::watch::Sender<bool>,
    isInThinkingMode: bool,
}

#[derive(Debug, Default)]
struct GeminiProviderState {
    reportedUsage: Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot>,
    reportedUsageFields: Map<String, Value>,
    inputTokenCount: i64,
    cachedInputTokenCount: i64,
    reasoningTokenCount: i64,
    outputTokenCount: i64,
    cancelled: bool,
}

struct GeminiFunctionCallPayload {
    text_content: String,
    function_calls: Vec<Value>,
    thought_signature: Option<String>,
}

impl GeminiProvider {
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        api_endpoint: String,
        key_getter: KeyGetter,
        model_name: String,
        provider_type: String,
        custom_headers: Vec<(String, String)>,
        builtin_tools: Vec<ModelBuiltinTool>,
        enable_tool_call: bool,
    ) -> Self {
        Self::new_with_request_options(
            api_endpoint,
            key_getter,
            model_name,
            provider_type,
            custom_headers,
            builtin_tools,
            enable_tool_call,
            None,
        )
    }

    /// Creates a Gemini provider with an optional API-key header transport mode.
    #[allow(clippy::too_many_arguments)]
    pub fn new_with_request_options(
        api_endpoint: String,
        key_getter: KeyGetter,
        model_name: String,
        provider_type: String,
        custom_headers: Vec<(String, String)>,
        builtin_tools: Vec<ModelBuiltinTool>,
        enable_tool_call: bool,
        api_key_header_name: Option<String>,
    ) -> Self {
        Self {
            api_endpoint,
            key_getter,
            model_name,
            provider_type,
            custom_headers,
            builtin_tools,
            enable_tool_call,
            api_key_header_name,
            state: Arc::new(Mutex::new(GeminiProviderState::default())),
            cancel_signal: tokio::sync::watch::channel(false).0,
            isInThinkingMode: false,
        }
    }

    fn set_cancelled(&self, cancelled: bool) {
        self.state
            .lock()
            .expect("GeminiProvider state mutex poisoned")
            .cancelled = cancelled;
        self.cancel_signal.send_replace(cancelled);
    }

    fn is_cancelled(&self) -> bool {
        self.state
            .lock()
            .expect("GeminiProvider state mutex poisoned")
            .cancelled
    }

    fn set_token_counts(&self, token_counts: TokenCounts) {
        let mut state = self
            .state
            .lock()
            .expect("GeminiProvider state mutex poisoned");
        state.inputTokenCount = token_counts.input;
        state.cachedInputTokenCount = token_counts.cached_input;
        state.outputTokenCount = token_counts.output;
    }

    fn set_input_token_counts(&self, input: i64, cached_input: i64) {
        let mut state = self
            .state
            .lock()
            .expect("GeminiProvider state mutex poisoned");
        state.inputTokenCount = input;
        state.cachedInputTokenCount = cached_input;
    }

    fn add_output_tokens(&self, output: i64) {
        self.state
            .lock()
            .expect("GeminiProvider state mutex poisoned")
            .outputTokenCount += output;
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
        let request = request.key_getter(self.key_getter.clone(), self.key_authentication());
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

    fn gemini_google_search_enabled(&self) -> bool {
        self.builtin_tools.iter().any(|tool| {
            tool.enabled && tool.requestFormat == BuiltinToolRequestFormat::GeminiGoogleSearch
        })
    }

    fn external_tools_enabled(&self) -> bool {
        self.enable_tool_call
            && !self.builtin_tools.iter().any(|tool| {
                tool.enabled
                    && tool.exclusivity == BuiltinToolExclusivity::ExclusiveWithExternalTools
            })
    }

    pub fn create_request_body(
        &mut self,
        request: &SendMessageRequest,
    ) -> Result<Value, AiServiceError> {
        let mut root = Map::new();
        let mut tools = Vec::new();
        if self.external_tools_enabled() && !request.available_tools.is_empty() {
            let declarations = self.build_tool_definitions_for_gemini(&request.available_tools);
            if !declarations.is_empty() {
                tools.push(json!({"function_declarations": declarations}));
            }
        }
        if self.gemini_google_search_enabled() {
            tools.push(json!({"googleSearch": {}}));
        }
        let tools_json = if tools.is_empty() {
            None
        } else {
            root.insert("tools".to_string(), Value::Array(tools.clone()));
            Some(Value::Array(tools).to_string())
        };

        let (contents, system_instruction, token_count) = self.build_contents_and_count_tokens(
            &request.chat_history,
            tools_json.as_deref(),
            request.preserve_think_in_history,
        )?;
        self.set_input_token_counts(token_count, 0);
        if let Some(system_instruction) = system_instruction {
            root.insert("systemInstruction".to_string(), system_instruction);
        }
        root.insert("contents".to_string(), Value::Array(contents));

        root.insert("generationConfig".to_string(), Value::Object(Map::new()));
        let mut request_object = Value::Object(root);
        ThinkingDialect::Gemini.apply(&mut request_object, &request.thinking)?;
        let root = request_object
            .as_object_mut()
            .expect("thinking request remains an object");
        let mut generation_config = root
            .remove("generationConfig")
            .expect("thinking request defines generationConfig")
            .as_object()
            .expect("generationConfig must be an object")
            .clone();
        self.apply_model_parameters(root, &mut generation_config, &request.model_parameters)?;
        root.insert(
            "generationConfig".to_string(),
            Value::Object(generation_config),
        );
        Ok(request_object)
    }

    fn build_contents_and_count_tokens(
        &self,
        chat_history: &[PromptTurn],
        tools_json: Option<&str>,
        preserve_think_in_history: bool,
    ) -> Result<(Vec<Value>, Option<Value>, i64), AiServiceError> {
        let provider_ready_history = StructuredToolCallBridge::compileHistoryForProvider(
            chat_history,
            self.enable_tool_call,
        );
        let history_chars: usize = provider_ready_history
            .iter()
            .map(|turn| turn.content.chars().count())
            .sum();
        let tools_chars = tools_json.map(str::len).unwrap_or(0);
        let token_count = ((history_chars + tools_chars + 3) / 4) as i64;

        let mut contents_array = Vec::new();
        let system_messages = provider_ready_history
            .iter()
            .filter(|turn| turn.kind == PromptTurnKind::SYSTEM)
            .map(|turn| turn.content.clone())
            .collect::<Vec<_>>();
        let system_instruction = if system_messages.is_empty() {
            None
        } else {
            Some(json!({"parts": [{"text": system_messages.join("\n\n")}]}))
        };

        let history_without_system = provider_ready_history
            .iter()
            .filter(|turn| turn.kind != PromptTurnKind::SYSTEM)
            .cloned()
            .collect::<Vec<_>>();

        let mut queued_assistant_tool_text: Option<String> = None;
        let mut queued_assistant_thought_signature: Option<String> = None;
        let mut queued_function_calls: Vec<Value> = Vec::new();
        let mut open_function_calls: Vec<OpenToolCall> = Vec::new();

        for turn in history_without_system {
            let raw_content =
                if !preserve_think_in_history && turn.kind == PromptTurnKind::ASSISTANT {
                    remove_thinking_content(&turn.content)
                } else {
                    turn.content.clone()
                };
            let content = strip_responses_protocol_markup(&raw_content);
            let content_without_gemini_meta =
                ChatMarkupRegex::remove_gemini_thought_signature_meta(&content);

            if self.enable_tool_call {
                match turn.kind {
                    PromptTurnKind::ASSISTANT => {
                        let payload = self.parse_xml_tool_calls(&content);
                        if !payload.function_calls.is_empty() {
                            if !open_function_calls.is_empty() {
                                flush_open_function_calls_as_unmatched(
                                    &mut contents_array,
                                    &mut queued_assistant_tool_text,
                                    &mut queued_assistant_thought_signature,
                                    &mut queued_function_calls,
                                    &mut open_function_calls,
                                    "assistant_function_call_before_result",
                                );
                            }
                            queue_function_calls(
                                &mut queued_assistant_tool_text,
                                &mut queued_assistant_thought_signature,
                                &mut queued_function_calls,
                                &payload.text_content,
                                payload.function_calls,
                                payload.thought_signature,
                            );
                        } else {
                            flush_open_function_calls_as_unmatched(
                                &mut contents_array,
                                &mut queued_assistant_tool_text,
                                &mut queued_assistant_thought_signature,
                                &mut queued_function_calls,
                                &mut open_function_calls,
                                "assistant_boundary",
                            );
                            contents_array.push(json!({"role": "model", "parts": self.build_parts_array(&content_without_gemini_meta)}));
                        }
                    }
                    PromptTurnKind::TOOL_CALL => {
                        let payload = self.parse_xml_tool_calls(&content);
                        if !payload.function_calls.is_empty() {
                            if !open_function_calls.is_empty() {
                                flush_open_function_calls_as_unmatched(
                                    &mut contents_array,
                                    &mut queued_assistant_tool_text,
                                    &mut queued_assistant_thought_signature,
                                    &mut queued_function_calls,
                                    &mut open_function_calls,
                                    "typed_function_call_before_result",
                                );
                            }
                            queue_function_calls(
                                &mut queued_assistant_tool_text,
                                &mut queued_assistant_thought_signature,
                                &mut queued_function_calls,
                                &payload.text_content,
                                payload.function_calls,
                                payload.thought_signature,
                            );
                        } else {
                            flush_open_function_calls_as_unmatched(
                                &mut contents_array,
                                &mut queued_assistant_tool_text,
                                &mut queued_assistant_thought_signature,
                                &mut queued_function_calls,
                                &mut open_function_calls,
                                "typed_tool_call_without_payload",
                            );
                            contents_array.push(json!({"role": "model", "parts": self.build_parts_array(&content_without_gemini_meta)}));
                        }
                    }
                    PromptTurnKind::USER | PromptTurnKind::SUMMARY => {
                        let mut parts = Vec::new();
                        append_unmatched_open_function_responses(
                            &mut contents_array,
                            &mut parts,
                            &mut queued_assistant_tool_text,
                            &mut queued_assistant_thought_signature,
                            &mut queued_function_calls,
                            &mut open_function_calls,
                            "user_boundary",
                        );
                        parts.extend(self.build_parts_array(&content_without_gemini_meta));
                        contents_array.push(json!({"role": "user", "parts": parts}));
                    }
                    PromptTurnKind::TOOL_RESULT => {
                        emit_queued_function_calls_if_needed(
                            &mut contents_array,
                            &mut queued_assistant_tool_text,
                            &mut queued_assistant_thought_signature,
                            &mut queued_function_calls,
                            &mut open_function_calls,
                        );
                        let (text_content, responses_list) =
                            self.parse_xml_tool_results(&content_without_gemini_meta);
                        if !responses_list.is_empty() && !open_function_calls.is_empty() {
                            let result_names = responses_list
                                .iter()
                                .map(|response| {
                                    response
                                        .get("name")
                                        .and_then(Value::as_str)
                                        .map(|name| name.to_string())
                                })
                                .collect::<Vec<_>>();
                            let matched_calls = StructuredToolCallBridge::consumeMatchingToolCalls(
                                &mut open_function_calls,
                                &result_names,
                            );
                            let mut parts = Vec::new();
                            for matched_call in matched_calls {
                                let mut response =
                                    responses_list[matched_call.result_index].clone();
                                if let Some(object) = response.as_object_mut() {
                                    let pending_name = &matched_call.call.function_name;
                                    if !pending_name.trim().is_empty() {
                                        object.insert("name".to_string(), json!(pending_name));
                                    }
                                }
                                let result =
                                    response["response"]["result"].as_str().unwrap_or_default();
                                let media_parts = self.build_parts_array(result);
                                response["response"]["result"] =
                                    json!(MediaLinkParser::remove_media_links(
                                        &MediaLinkParser::remove_image_links(result),
                                    ));
                                parts.push(json!({"functionResponse": response}));
                                parts.extend(
                                    media_parts
                                        .into_iter()
                                        .filter(|part| part.get("text").is_none()),
                                );
                            }
                            append_unmatched_open_function_responses(
                                &mut contents_array,
                                &mut parts,
                                &mut queued_assistant_tool_text,
                                &mut queued_assistant_thought_signature,
                                &mut queued_function_calls,
                                &mut open_function_calls,
                                "tool_result_partial_batch",
                            );
                            if !text_content.is_empty() {
                                parts.extend(self.build_parts_array(&text_content));
                            }
                            contents_array.push(json!({"role": "user", "parts": parts}));
                        } else {
                            let mut parts = Vec::new();
                            append_unmatched_open_function_responses(
                                &mut contents_array,
                                &mut parts,
                                &mut queued_assistant_tool_text,
                                &mut queued_assistant_thought_signature,
                                &mut queued_function_calls,
                                &mut open_function_calls,
                                "tool_result_without_structured_match",
                            );
                            if !text_content.is_empty() {
                                parts.extend(self.build_parts_array(&text_content));
                            }
                            if !parts.is_empty() {
                                contents_array.push(json!({"role": "user", "parts": parts}));
                            }
                        }
                    }
                    PromptTurnKind::SYSTEM => {}
                }
            } else {
                let role = match turn.kind {
                    PromptTurnKind::ASSISTANT | PromptTurnKind::TOOL_CALL => "model",
                    _ => "user",
                };
                contents_array.push(json!({"role": role, "parts": self.build_parts_array(&content_without_gemini_meta)}));
            }
        }

        flush_open_function_calls_as_unmatched(
            &mut contents_array,
            &mut queued_assistant_tool_text,
            &mut queued_assistant_thought_signature,
            &mut queued_function_calls,
            &mut open_function_calls,
            "history_end",
        );

        Ok((contents_array, system_instruction, token_count))
    }

    /// Builds Gemini content parts from text and registered image and media links.
    fn build_parts_array(&self, text: &str) -> Vec<Value> {
        let has_images = MediaLinkParser::has_image_links(text);
        let has_media = MediaLinkParser::has_media_links(text);
        if !has_images && !has_media {
            return vec![json!({"text": text})];
        }

        let media_links = if has_media {
            MediaLinkParser::extract_media_links(text)
        } else {
            Vec::new()
        };
        let image_links = if has_images {
            MediaLinkParser::extract_image_links(text)
        } else {
            Vec::new()
        };

        let mut text_without_links = text.to_string();
        if has_images {
            text_without_links = MediaLinkParser::remove_image_links(&text_without_links);
        }
        if has_media {
            text_without_links = MediaLinkParser::remove_media_links(&text_without_links);
        }
        let text_without_links = text_without_links.trim().to_string();

        let mut parts = Vec::new();
        for link in media_links {
            parts.push(json!({
                "inline_data": {
                    "mime_type": link.mime_type,
                    "data": link.base64_data,
                },
            }));
        }
        for link in image_links {
            parts.push(json!({
                "inline_data": {
                    "mime_type": link.mime_type,
                    "data": link.base64_data,
                },
            }));
        }
        if !text_without_links.is_empty() {
            parts.push(json!({"text": text_without_links}));
        }
        parts
    }

    fn parse_xml_tool_calls(&self, content: &str) -> GeminiFunctionCallPayload {
        if !self.enable_tool_call {
            return GeminiFunctionCallPayload {
                text_content: content.to_string(),
                function_calls: Vec::new(),
                thought_signature: None,
            };
        }
        let thought_signature = ChatMarkupRegex::extract_gemini_thought_signature(content)
            .and_then(|value| general_purpose::STANDARD.decode(value).ok())
            .and_then(|bytes| String::from_utf8(bytes).ok())
            .filter(|value| !value.is_empty());
        let sanitized_content = ChatMarkupRegex::remove_gemini_thought_signature_meta(content);
        let matches = ChatMarkupRegex::tool_call_matches(&sanitized_content);
        if matches.is_empty() {
            return GeminiFunctionCallPayload {
                text_content: sanitized_content,
                function_calls: Vec::new(),
                thought_signature: None,
            };
        }
        let mut text_content = sanitized_content.clone();
        let mut function_calls = Vec::new();
        for tool_match in matches {
            let mut args = Map::new();
            for (start, end) in tag_ranges(&tool_match.body, "param") {
                let raw = &tool_match.body[start..end];
                let param_name = attr_value(raw, "name").unwrap_or_default();
                let param_value = raw
                    .split_once('>')
                    .and_then(|(_, tail)| {
                        tail.rsplit_once("</").map(|(body, _)| xml_unescape(body))
                    })
                    .unwrap_or_default()
                    .trim()
                    .to_string();
                args.insert(param_name, json!(param_value));
            }
            function_calls.push(json!({"name": tool_match.name, "args": Value::Object(args)}));
            text_content = text_content.replace(
                &format!(
                    "<{} name=\"{}\">{}</{}>",
                    tool_match.tag_name, tool_match.name, tool_match.body, tool_match.tag_name
                ),
                "",
            );
        }
        GeminiFunctionCallPayload {
            text_content: text_content.trim().to_string(),
            function_calls,
            thought_signature,
        }
    }

    fn parse_xml_tool_results(&self, content: &str) -> (String, Vec<Value>) {
        if !self.enable_tool_call {
            return (content.to_string(), Vec::new());
        }
        let blocks = ChatMarkupRegex::tool_result_blocks(content);
        if blocks.is_empty() {
            return (content.to_string(), Vec::new());
        }
        let mut text_content = content.to_string();
        let mut responses = Vec::new();
        for block in blocks {
            let tool_name = attr_value(&block.raw, "name").unwrap_or_default();
            let result_content = tag_ranges(&block.body, "content")
                .into_iter()
                .next()
                .and_then(|(start, end)| {
                    let raw = &block.body[start..end];
                    raw.split_once('>').and_then(|(_, tail)| {
                        tail.rsplit_once("</")
                            .map(|(body, _)| body.trim().to_string())
                    })
                })
                .unwrap_or_else(|| block.body.trim().to_string());
            responses.push(json!({
                "name": tool_name,
                "response": {"result": result_content},
            }));
            text_content = text_content.replace(&block.raw, "").trim().to_string();
        }
        (text_content.trim().to_string(), responses)
    }

    fn build_tool_definitions_for_gemini(&self, tool_prompts: &[ToolPrompt]) -> Vec<Value> {
        tool_prompts
            .iter()
            .map(|tool| {
                let full_description = if !tool.details.is_empty() {
                    format!("{}\n{}", tool.description, tool.details)
                } else {
                    tool.description.clone()
                };
                json!({
                    "name": tool.name,
                    "description": full_description,
                    "parameters": build_schema_from_structured(tool.parametersStructured.as_deref().unwrap_or(&[])),
                })
            })
            .collect()
    }

    fn apply_model_parameters(
        &self,
        root: &mut Map<String, Value>,
        generation_config: &mut Map<String, Value>,
        parameters: &[ModelParameter<Value>],
    ) -> Result<(), AiServiceError> {
        for parameter in parameters {
            if !parameter.isEnabled {
                continue;
            }
            match parameter.apiName.as_str() {
                "temperature" => {
                    generation_config
                        .insert("temperature".to_string(), parameter.currentValue.clone());
                }
                "top_p" => {
                    generation_config.insert("topP".to_string(), parameter.currentValue.clone());
                }
                "top_k" => {
                    generation_config.insert("topK".to_string(), parameter.currentValue.clone());
                }
                "max_tokens" => {
                    generation_config.insert(
                        "maxOutputTokens".to_string(),
                        parameter.currentValue.clone(),
                    );
                }
                api_name => {
                    if parameter.category == ParameterCategory::OTHER {
                        root.insert(api_name.to_string(), parameter.currentValue.clone());
                    } else {
                        generation_config
                            .insert(api_name.to_string(), parameter.currentValue.clone());
                    }
                }
            }
        }
        Ok(())
    }

    /// Selects Gemini authentication from its declared request options.
    fn key_authentication(&self) -> KeyAuthentication {
        match &self.api_key_header_name {
            Some(name) => KeyAuthentication::Header(name.clone()),
            None => KeyAuthentication::Query("key".into()),
        }
    }

    /// Builds the authenticated Gemini URL with explicit SSE response negotiation.
    fn request_url(&self, stream: bool) -> Result<String, AiServiceError> {
        if let Some(api_key_header_name) = self.api_key_header_name.as_deref() {
            let base_url = self
                .api_endpoint
                .split("/models/")
                .next()
                .expect("endpoint split always has one segment")
                .trim_end_matches('/');
            let method = if stream {
                "streamGenerateContent"
            } else {
                "generateContent"
            };
            let suffix = if stream { "?alt=sse" } else { "" };
            return Ok(format!(
                "{base_url}/models/{}:{method}{suffix}",
                self.model_name
            ));
        }
        let base_url = determine_base_url(&self.api_endpoint);
        let method = if stream {
            "streamGenerateContent"
        } else {
            "generateContent"
        };
        let url = format!("{base_url}/v1beta/models/{}:{method}", self.model_name);
        let mut url = url::Url::parse(&url)
            .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
        if stream {
            url.query_pairs_mut().append_pair("alt", "sse");
        }
        Ok(url.to_string())
    }

    fn headers(&self) -> Result<HeaderMap, AiServiceError> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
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

    /// Bounds each buffered attempt through complete JSON decoding and preserves cancellation.
    async fn send_non_streaming_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn RevisableTextStreamLike>, AiServiceError> {
        let maxRetries = super::LlmRetryPolicy::LlmRetryPolicy::MAX_RETRY_ATTEMPTS;
        let mut retryCount = 0;
        loop {
            let request_body = self.create_request_body(&request)?;
            let first_output = FirstOutputDeadline::default();
            let result = first_output
                .run(async {
                    let response = self
                        .sendHttpRequest(
                            super::ProviderHttp::post(self.request_url(false)?)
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
            let json = match result {
                Ok(json) => json,
                Err(AiServiceError::RequestCancelled) => return Err(AiServiceError::RequestCancelled),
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
            let (content, _) = self.extract_content_from_json(&json)?;
            return Ok(response_stream_from_chunks(vec![content]));
        }
    }

    /// Streams every complete Gemini event and retracts failed attempts before retrying.
    async fn send_streaming_message(
        &mut self,
        request: SendMessageRequest,
        output: &SharedAiResponseStream,
    ) -> Result<(), AiServiceError> {
        let savepoint = uuid::Uuid::new_v4().to_string();
        output.emit_revision(TextStreamEvent {
            event_type: TextStreamEventType::Savepoint,
            id: savepoint.clone(),
        });
        let mut retry_count = 0;
        loop {
            self.reset_token_counts();
            let request_body = self.create_request_body(&request)?;
            let first_output = FirstOutputDeadline::default();
            let result = first_output
                .run(async {
                    let response = self
                        .sendHttpRequest(
                            super::ProviderHttp::post(self.request_url(true)?)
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
                    output.emit_revision(TextStreamEvent {
                        event_type: TextStreamEventType::Rollback,
                        id: savepoint.clone(),
                    });
                    self.reset_token_counts();
                    if let Some(callback) = &request.on_non_fatal_error {
                        callback(retry_message(&retry_error_text(&error), retry_count));
                    }
                    self.delayRetryOrCancel(retry_count).await?;
                }
            }
        }
    }

    /// Emits each SSE event and accepts only an explicit provider termination reason.
    pub(super) async fn process_streaming_response(
        &mut self,
        response: super::ProviderHttp::Response,
        output: &SharedAiResponseStream,
        first_output: &FirstOutputDeadline,
    ) -> Result<(), AiServiceError> {
        let mut decoder = SseDecoder::default();
        let mut bytes_stream = response.bytes_stream();
        let cancelled = self.clone().waitUntilCancelled();
        tokio::pin!(cancelled);
        loop {
            if self.is_cancelled() {
                return Err(AiServiceError::RequestCancelled);
            }
            let item = tokio::select! {
                item = bytes_stream.next() => item,
                _ = &mut cancelled => return Err(AiServiceError::RequestCancelled),
            };
            let Some(item) = item else {
                break;
            };
            for data in decoder.push(&item?)? {
                let json: Value = serde_json::from_str(&data)
                    .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
                let (content, has_output) = self.extract_content_from_json(&json)?;
                if has_output {
                    first_output.mark_output();
                }
                if !content.is_empty() {
                    output.emit_chunk(content);
                }
                if gemini_stream_completed(&json) {
                    if self.isInThinkingMode {
                        output.emit_chunk("</think>".to_string());
                        self.isInThinkingMode = false;
                    }
                    return Ok(());
                }
            }
        }
        decoder.finish()?;
        Err(AiServiceError::ConnectionFailed(
            "Gemini response stream ended before completion".to_string(),
        ))
    }

    /// Decodes content and distinguishes model output from usage and signature metadata.
    fn extract_content_from_json(
        &mut self,
        json_response: &Value,
    ) -> Result<(String, bool), AiServiceError> {
        if let Some(error) = json_response.get("error") {
            return Err(AiServiceError::RequestFailed(error.to_string()));
        }
        let mut content_builder = String::new();
        let mut has_output = false;
        let mut search_sources_builder = String::new();
        if self.gemini_google_search_enabled() {
            if let Some(metadata) = json_response.pointer("/candidates/0/groundingMetadata") {
                if let Some(queries) = metadata.get("webSearchQueries").and_then(Value::as_array) {
                    if !queries.is_empty() {
                        search_sources_builder.push_str("\n<search>\n\nSearch sources:\n");
                        for query in queries {
                            if let Some(query) = query.as_str() {
                                search_sources_builder.push_str(&format!("Query: {query}\n"));
                            }
                        }
                        if let Some(chunks) =
                            metadata.get("groundingChunks").and_then(Value::as_array)
                        {
                            for (index, chunk) in chunks.iter().enumerate() {
                                let uri = chunk
                                    .pointer("/web/uri")
                                    .and_then(Value::as_str)
                                    .unwrap_or("");
                                let title = chunk
                                    .pointer("/web/title")
                                    .and_then(Value::as_str)
                                    .unwrap_or("");
                                if !uri.is_empty() {
                                    if title.is_empty() {
                                        search_sources_builder.push_str(&format!(
                                            "{}. <{}>\n",
                                            index + 1,
                                            uri
                                        ));
                                    } else {
                                        search_sources_builder.push_str(&format!(
                                            "{}. [{}]({})\n",
                                            index + 1,
                                            title,
                                            uri
                                        ));
                                    }
                                }
                            }
                        }
                        search_sources_builder.push_str("\n</search>\n\n");
                    }
                }
            }
        }
        let Some(parts) = json_response
            .pointer("/candidates/0/content/parts")
            .and_then(Value::as_array)
        else {
            self.apply_usage(json_response.get("usageMetadata"));
            return Ok((String::new(), false));
        };
        let mut pending_thought_signatures = Vec::new();
        for (index, part) in parts.iter().enumerate() {
            let is_thought = part
                .get("thought")
                .and_then(Value::as_bool)
                .unwrap_or(false);
            if let Some(function_call) = part.get("functionCall") {
                if self.enable_tool_call {
                    if self.isInThinkingMode {
                        content_builder.push_str("</think>");
                        self.isInThinkingMode = false;
                    }
                    let tool_name = function_call
                        .get("name")
                        .and_then(Value::as_str)
                        .unwrap_or("");
                    if !tool_name.is_empty() {
                        has_output = true;
                        let tag = ChatMarkupRegex::generate_random_tool_tag_name();
                        content_builder.push_str(&format!("\n<{tag} name=\"{tool_name}\">"));
                        if let Some(args) = function_call.get("args") {
                            let mut converter = StreamingJsonXmlConverter::new();
                            append_converter_events_to_string(
                                &mut content_builder,
                                converter.feed(&args.to_string()),
                            );
                            append_converter_events_to_string(
                                &mut content_builder,
                                converter.flush(),
                            );
                        }
                        content_builder.push_str(&format!("\n</{tag}>\n"));
                    }
                    if let Some(signature) = opt_gemini_thought_signature(part) {
                        pending_thought_signatures.push(signature);
                    }
                }
            }
            let inline_data = part.get("inline_data").or_else(|| part.get("inlineData"));
            if let Some(inline_data) = inline_data {
                let mime_type = inline_data
                    .get("mime_type")
                    .or_else(|| inline_data.get("mimeType"))
                    .and_then(Value::as_str)
                    .unwrap_or("");
                let b64 = inline_data
                    .get("data")
                    .and_then(Value::as_str)
                    .unwrap_or("");
                if mime_type.starts_with("image/") && !b64.is_empty() {
                    has_output = true;
                    if self.isInThinkingMode {
                        content_builder.push_str("</think>");
                        self.isInThinkingMode = false;
                    }
                    content_builder.push_str(&format!(
                        "\n![gemini_image_{index}](data:{mime_type};base64,{b64})\n"
                    ));
                }
            }
            if let Some(text) = part.get("text").and_then(Value::as_str) {
                if !text.is_empty() {
                    has_output = true;
                    if is_thought && !self.isInThinkingMode {
                        content_builder.push_str("<think>");
                        self.isInThinkingMode = true;
                    } else if !is_thought && self.isInThinkingMode {
                        content_builder.push_str("</think>");
                        self.isInThinkingMode = false;
                    }
                    content_builder.push_str(text);
                    self.add_output_tokens(((text.chars().count() + 3) / 4) as i64);
                }
            }
        }
        for signature in pending_thought_signatures {
            if !signature.is_empty() {
                if !content_builder.is_empty() && !content_builder.ends_with('\n') {
                    content_builder.push('\n');
                }
                let encoded = general_purpose::STANDARD.encode(signature.as_bytes());
                content_builder.push_str(&ChatMarkupRegex::gemini_thought_signature_meta_tag(
                    &encoded,
                ));
            }
        }
        self.apply_usage(json_response.get("usageMetadata"));
        Ok((format!("{search_sources_builder}{content_builder}"), has_output))
    }

    fn apply_usage(&mut self, usage: Option<&Value>) {
        let Some(usage) = usage else {
            return;
        };
        let Some(fields) = usage.as_object() else { return; };
        let accumulated = {
            let mut state = self.state.lock().expect("GeminiProvider state mutex poisoned");
            state.reportedUsageFields.extend(fields.clone());
            let accumulated = Value::Object(state.reportedUsageFields.clone());
            state.reportedUsage = super::ProviderUsageNormalizer::gemini(&accumulated);
            accumulated
        };
        let usage = &accumulated;
        let prompt = usage
            .get("promptTokenCount")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0) as i64;
        let cached = usage
            .get("cachedContentTokenCount")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0) as i64;
        let candidates = usage
            .get("candidatesTokenCount")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0) as i64;
        let thoughts = usage
            .get("thoughtsTokenCount")
            .and_then(Value::as_i64)
            .unwrap_or(0)
            .max(0) as i64;
        if usage.get("thoughtsTokenCount").is_some() {
            if let Ok(mut state) = self.state.lock() {
                state.reasoningTokenCount = thoughts;
            }
        }
        if ["promptTokenCount", "cachedContentTokenCount", "candidatesTokenCount"]
            .iter().any(|key| usage.get(*key).is_some()) {
            self.set_token_counts(TokenCounts {
                input: (prompt - cached).max(0),
                cached_input: cached,
                output: candidates,
            });
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for GeminiProvider {
    /// Returns cumulative server metadata independently of locally estimated counters.
    fn reported_token_usage(&self) -> Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot> {
        self.state.lock().expect("GeminiProvider state mutex poisoned").reportedUsage.clone()
    }

    fn input_token_count(&self) -> i64 {
        self.state
            .lock()
            .expect("GeminiProvider state mutex poisoned")
            .inputTokenCount
    }
    fn cached_input_token_count(&self) -> i64 {
        self.state
            .lock()
            .expect("GeminiProvider state mutex poisoned")
            .cachedInputTokenCount
    }
    fn output_token_count(&self) -> i64 {
        self.state
            .lock()
            .expect("GeminiProvider state mutex poisoned")
            .outputTokenCount
    }
    fn reasoning_token_count(&self) -> i64 {
        self.state
            .lock()
            .expect("GeminiProvider state mutex poisoned")
            .reasoningTokenCount
    }
    fn provider_model(&self) -> String {
        format!("{}:{}", self.provider_type, self.model_name)
    }

    fn reset_token_counts(&mut self) {
        self.set_token_counts(TokenCounts {
            input: 0,
            cached_input: 0,
            output: 0,
        });
        if let Ok(mut state) = self.state.lock() {
            state.reasoningTokenCount = 0;
            state.reportedUsage = None;
            state.reportedUsageFields.clear();
        }
        self.isInThinkingMode = false;
    }

    fn cancel_streaming(&mut self) {
        self.set_cancelled(true);
    }

    /// Sends a Gemini request while preserving producer failures through the cold wrapper.
    async fn send_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn RevisableTextStreamLike>, AiServiceError> {
        self.set_cancelled(false);
        self.reset_token_counts();
        if request.stream {
            let output = SharedAiResponseStream::new_ordered(
                operit_util::stream::HotStream::mutable_shared_stream(usize::MAX),
                operit_util::stream::HotStream::mutable_shared_stream(usize::MAX),
            );
            let producer = output.clone();
            let mut provider = self.clone();
            defaultHostRuntimeTaskSchedulerHost()
                .scheduleHostRuntimeAsyncTask(
                    "gemini-response-stream",
                    Box::new(move || {
                        Box::pin(async move {
                            match provider.send_streaming_message(request, &producer).await {
                                Ok(()) | Err(AiServiceError::RequestCancelled) => {}
                                Err(error) => producer.set_terminal_failure(error.to_string()),
                            }
                            producer.close();
                        })
                    }),
                )
                .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
            return Ok(Box::new(output));
        }
        let event_channel = empty_revisable_event_channel();
        let streamEventChannel = event_channel.clone();
        let terminalFailure = TerminalFailureState::new();
        let producerTerminalFailure = terminalFailure.clone();
        let mut ownedProvider = Some(self.clone());
        let mut ownedRequest = Some(request);
        let coldStream = FnStream::new(move |emit| {
            let request = ownedRequest
                .take()
                .expect("GeminiProvider non-stream request must only be collected once");
            let mut provider = ownedProvider
                .take()
                .expect("GeminiProvider non-stream request must only be collected once");
            let eventChannel = streamEventChannel.clone();
            let producerTerminalFailure = producerTerminalFailure.clone();
            Box::pin(async move {
                match provider.send_non_streaming_message(request).await {
                    Ok(mut responseStream) => {
                        responseStream.collect(emit).await;
                        if let Some(error) = responseStream.terminal_failure() {
                            producerTerminalFailure.set(error);
                        }
                    }
                    Err(AiServiceError::RequestCancelled) => {}
                    Err(error) => producerTerminalFailure.set(error.to_string()),
                }
                eventChannel.close();
            })
        });
        Ok(Box::new(with_event_channel_and_failure(
            coldStream,
            event_channel,
            terminalFailure,
        )))
    }

    async fn calculate_input_tokens(
        &self,
        chat_history: &[PromptTurn],
        available_tools: &[ToolPrompt],
    ) -> Result<i64, AiServiceError> {
        let tools_json = if self.external_tools_enabled() && !available_tools.is_empty() {
            Some(Value::Array(self.build_tool_definitions_for_gemini(available_tools)).to_string())
        } else if self.gemini_google_search_enabled() {
            Some(json!([{"googleSearch": {}}]).to_string())
        } else {
            None
        };
        let (_, _, token_count) =
            self.build_contents_and_count_tokens(chat_history, tools_json.as_deref(), false)?;
        Ok(token_count)
    }
}

/// Emits queued Gemini function calls as one model content entry.
fn emit_queued_function_calls_if_needed(
    contents_array: &mut Vec<Value>,
    queued_assistant_tool_text: &mut Option<String>,
    queued_assistant_thought_signature: &mut Option<String>,
    queued_function_calls: &mut Vec<Value>,
    open_function_calls: &mut Vec<OpenToolCall>,
) {
    if queued_function_calls.is_empty() {
        return;
    }
    let mut parts = Vec::new();
    if let Some(text) = queued_assistant_tool_text.take() {
        if !text.trim().is_empty() {
            parts.push(json!({"text": text}));
        }
    }
    for (index, function_call) in queued_function_calls.iter().enumerate() {
        let mut part = Map::new();
        part.insert("functionCall".to_string(), function_call.clone());
        if index == 0 {
            if let Some(signature) = queued_assistant_thought_signature.take() {
                part.insert("thought_signature".to_string(), json!(signature));
            }
        }
        parts.push(Value::Object(part));
        let function_name = function_call
            .get("name")
            .and_then(Value::as_str)
            .unwrap_or("")
            .trim()
            .to_string();
        open_function_calls.push(OpenToolCall {
            id: function_name.clone(),
            function_name,
            matching_name: StructuredToolCallBridge::toolCallName(function_call),
        });
    }
    contents_array.push(json!({"role": "model", "parts": parts}));
    queued_function_calls.clear();
}

/// Appends Gemini function responses for open calls that did not receive results.
fn append_unmatched_open_function_responses(
    contents_array: &mut Vec<Value>,
    target: &mut Vec<Value>,
    queued_assistant_tool_text: &mut Option<String>,
    queued_assistant_thought_signature: &mut Option<String>,
    queued_function_calls: &mut Vec<Value>,
    open_function_calls: &mut Vec<OpenToolCall>,
    reason: &str,
) -> bool {
    emit_queued_function_calls_if_needed(
        contents_array,
        queued_assistant_tool_text,
        queued_assistant_thought_signature,
        queued_function_calls,
        open_function_calls,
    );
    if open_function_calls.is_empty() {
        return false;
    }
    for open_function_call in open_function_calls.iter() {
        let response_name = if open_function_call.function_name.trim().is_empty() {
            "unmatched_function"
        } else {
            open_function_call.function_name.as_str()
        };
        target.push(json!({
            "functionResponse": {
                "name": response_name,
                "response": {
                    "result": StructuredToolCallBridge::unmatchedToolResultContent(
                        reason,
                        &open_function_call.matching_name,
                    ),
                },
            }
        }));
    }
    open_function_calls.clear();
    true
}

/// Emits open Gemini function calls as one user content entry when results are absent.
fn flush_open_function_calls_as_unmatched(
    contents_array: &mut Vec<Value>,
    queued_assistant_tool_text: &mut Option<String>,
    queued_assistant_thought_signature: &mut Option<String>,
    queued_function_calls: &mut Vec<Value>,
    open_function_calls: &mut Vec<OpenToolCall>,
    reason: &str,
) {
    emit_queued_function_calls_if_needed(
        contents_array,
        queued_assistant_tool_text,
        queued_assistant_thought_signature,
        queued_function_calls,
        open_function_calls,
    );
    let mut parts = Vec::new();
    if append_unmatched_open_function_responses(
        contents_array,
        &mut parts,
        queued_assistant_tool_text,
        queued_assistant_thought_signature,
        queued_function_calls,
        open_function_calls,
        reason,
    ) {
        contents_array.push(json!({"role": "user", "parts": parts}));
    }
}

/// Queues Gemini function calls until the next model or user boundary.
fn queue_function_calls(
    queued_assistant_tool_text: &mut Option<String>,
    queued_assistant_thought_signature: &mut Option<String>,
    queued_function_calls: &mut Vec<Value>,
    text_content: &str,
    function_calls: Vec<Value>,
    thought_signature: Option<String>,
) {
    if !text_content.trim().is_empty() {
        *queued_assistant_tool_text = Some(match queued_assistant_tool_text.take() {
            Some(existing) if !existing.trim().is_empty() => format!("{existing}\n{text_content}"),
            _ => text_content.to_string(),
        });
    }
    if queued_assistant_thought_signature.is_none() {
        *queued_assistant_thought_signature = thought_signature;
    }
    queued_function_calls.extend(function_calls);
}

fn build_schema_from_structured(params: &[operit_model::ToolPrompt::ToolParameterSchema]) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for param in params {
        let mut property = Map::new();
        property.insert("type".to_string(), json!(param.r#type));
        property.insert("description".to_string(), json!(param.description));
        if let Some(default) = &param.default {
            property.insert("default".to_string(), json!(default));
        }
        properties.insert(param.name.clone(), Value::Object(property));
        if param.required {
            required.push(Value::String(param.name.clone()));
        }
    }
    let mut schema = Map::new();
    schema.insert("type".to_string(), json!("object"));
    schema.insert("properties".to_string(), Value::Object(properties));
    if !required.is_empty() {
        schema.insert("required".to_string(), Value::Array(required));
    }
    Value::Object(schema)
}

fn determine_base_url(endpoint: &str) -> String {
    let trimmed = endpoint.trim_end_matches('/');
    if let Some(index) = trimmed.find("/v1beta") {
        return trimmed[..index].to_string();
    }
    trimmed.to_string()
}

fn opt_gemini_thought_signature(value: &Value) -> Option<String> {
    value
        .get("thoughtSignature")
        .or_else(|| value.get("thought_signature"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToOwned::to_owned)
}

fn append_converter_events_to_string(target: &mut String, events: Vec<StreamingJsonXmlEvent>) {
    for event in events {
        match event {
            StreamingJsonXmlEvent::Tag(text) | StreamingJsonXmlEvent::Content(text) => {
                target.push_str(&text)
            }
        }
    }
}

fn remove_thinking_content(content: &str) -> String {
    let mut output = String::new();
    let mut cursor = 0;
    let mut ranges = ChatMarkupRegex::think_ranges(content);
    ranges.sort_by_key(|range| range.0);
    for (start, end) in ranges {
        // think/thinking ranges can nest or overlap; never slice backwards.
        if start < cursor {
            cursor = cursor.max(end);
            continue;
        }
        output.push_str(&content[cursor..start]);
        cursor = end;
    }
    output.push_str(&content[cursor..]);
    output
}

fn xml_unescape(text: &str) -> String {
    text.replace("&lt;", "<")
        .replace("&gt;", ">")
        .replace("&quot;", "\"")
        .replace("&apos;", "'")
        .replace("&amp;", "&")
}

#[cfg(test)]
#[path = "../../../../tests/GeminiProviderTests.rs"]
mod tests;

/// Recognizes documented terminal finish reasons and explicit prompt blocking.
fn gemini_stream_completed(json: &Value) -> bool {
    let blocked = json
        .pointer("/promptFeedback/blockReason")
        .and_then(Value::as_str)
        .is_some_and(|reason| !reason.is_empty() && reason != "BLOCK_REASON_UNSPECIFIED");
    blocked
        || json
            .pointer("/candidates/0/finishReason")
            .and_then(Value::as_str)
            .is_some_and(|reason| {
                matches!(
                    reason,
                    "STOP"
                        | "MAX_TOKENS"
                        | "SAFETY"
                        | "RECITATION"
                        | "LANGUAGE"
                        | "OTHER"
                        | "BLOCKLIST"
                        | "PROHIBITED_CONTENT"
                        | "SPII"
                        | "MALFORMED_FUNCTION_CALL"
                        | "IMAGE_SAFETY"
                        | "IMAGE_PROHIBITED_CONTENT"
                        | "IMAGE_OTHER"
                        | "NO_IMAGE"
                        | "IMAGE_RECITATION"
                        | "UNEXPECTED_TOOL_CALL"
                        | "TOO_MANY_TOOL_CALLS"
                        | "MISSING_THOUGHT_SIGNATURE"
                        | "MALFORMED_RESPONSE"
                )
            })
}
