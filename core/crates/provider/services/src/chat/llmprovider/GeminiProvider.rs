use super::AIService::InputEstimate;
use super::ApiKeyProvider::KeyGetter;
use super::FirstOutputDeadline::FirstOutputDeadline;
use super::ProviderHttp::KeyAuthentication;
use async_trait::async_trait;
use base64::{Engine as _, engine::general_purpose};
use http::header::{CONTENT_TYPE, HeaderMap, HeaderName, HeaderValue};
use operit_model::AiResponseStream::{AiResponseEvent, AiResponseStream};
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::MessagePartData::MessageProviderData;
use serde_json::{Map, Value, json};
use std::sync::Arc;

use crate::snapshot::Snapshot;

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
use operit_model::ModelConfigData::{
    BuiltinToolExclusivity, BuiltinToolRequestFormat, ModelBuiltinTool,
};
use operit_model::ModelParameter::{ModelParameter, ParameterCategory};
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot;
use operit_model::ToolPrompt::ToolPrompt;
use operit_util::stream::RevisableTextStream::{
    TextStreamEvent, TextStreamEventType,
};
use operit_util::ChatMarkupRegex::{attr_value, tag_ranges, ChatMarkupRegex};

#[derive(Clone)]
pub struct GeminiProvider {
    pub api_endpoint: String,
    pub key_getter: KeyGetter,
    http_options: operit_model::ModelConfigData::ProviderHttpOptions,

    pub model_name: String,
    pub provider_type: String,
    pub custom_headers: Vec<(String, String)>,
    pub builtin_tools: Vec<ModelBuiltinTool>,
    pub enable_tool_call: bool,
    pub api_key_header_name: Option<String>,
    state: Arc<Snapshot<GeminiProviderState>>,
    cancel_signal: Arc<tokio::sync::Notify>,
    after_signature: bool,
}

#[derive(Clone, Debug, Default)]
struct GeminiProviderState {
    reportedUsage: Option<ProviderUsageSnapshot>,
    previousAttemptUsage: Vec<Option<ProviderUsageSnapshot>>,
    reportedUsageFields: Map<String, Value>,
    inputTokenCount: i64,
    cachedInputTokenCount: i64,
    reasoningTokenCount: i64,
    outputTokenCount: i64,
    cancelled: bool,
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
            http_options: Default::default(),
            key_getter,
            model_name,
            provider_type,
            custom_headers,
            builtin_tools,
            enable_tool_call,
            api_key_header_name,
            state: Arc::new(Snapshot::new(GeminiProviderState::default())),
            cancel_signal: Arc::new(tokio::sync::Notify::new()),
            after_signature: false,
        }
    }

    fn set_cancelled(&self, cancelled: bool) {
        self.state.update(|state| state.cancelled = cancelled);
        if cancelled {
            self.cancel_signal.notify_waiters();
        }
    }

    fn is_cancelled(&self) -> bool {
        self.state.load().cancelled
    }

    fn set_token_counts(&self, token_counts: TokenCounts) {
        self.state.update(|state| {
            state.inputTokenCount = token_counts.input.max(0);
            state.cachedInputTokenCount =
                token_counts.cached_input.max(0).min(state.inputTokenCount);
            state.outputTokenCount = token_counts.output.max(0);
        });
    }

    /// Resets displayed progress after rollback, retaining the server report until retry dispatch.
    fn reset_live_attempt_counts(&mut self) {
        self.set_token_counts(TokenCounts { input: 0, cached_input: 0, output: 0 });
        self.state.update(|state| state.reasoningTokenCount = 0);
        self.after_signature = false;
    }

    /// Archives one final cumulative report exactly once, when another attempt actually begins.
    fn begin_usage_attempt(&self, retry: bool) {
        self.state.update(|state| {
            if retry {
                let previous = state.reportedUsage.take();
                state.previousAttemptUsage.push(previous);
            } else {
                state.previousAttemptUsage.clear();
            }
            state.reportedUsage = None;
            state.reportedUsageFields.clear();
        });
    }

    fn set_input_token_counts(&self, input: i64, cached_input: i64) {
        self.state.update(|state| {
            state.inputTokenCount = input.max(0);
            state.cachedInputTokenCount = cached_input.max(0).min(state.inputTokenCount);
        });
    }

    fn add_output_tokens(&self, output: i64) {
        self.state.update(|state| state.outputTokenCount += output);
    }

    /// Wakes blocked header and body reads immediately when cancellation is requested.
    async fn waitUntilCancelled(self) {
        loop {
            let cancelled = self.cancel_signal.notified();
            if self.is_cancelled() {
                return;
            }
            cancelled.await;
        }
    }

    async fn sendHttpRequest(
        &self,
        request: super::ProviderHttp::RequestBuilder,
    ) -> Result<super::ProviderHttp::Response, AiServiceError> {
        let request = request.http_options(&self.http_options)
            .key_getter(self.key_getter.clone(), self.key_authentication());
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

    /// Serializes the same system, tools and contents for preview and transmission.
    fn model_input(&self, request: &SendMessageRequest) -> Result<(Map<String, Value>, i64), AiServiceError> {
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
        if let Some(system_instruction) = system_instruction {
            root.insert("systemInstruction".to_string(), system_instruction);
        }
        root.insert("contents".to_string(), Value::Array(contents));

        Ok((root, token_count))
    }

    /// Adds generation options to the model input and starts live accounting.
    pub fn create_request_body(
        &mut self,
        request: &SendMessageRequest,
    ) -> Result<Value, AiServiceError> {
        let (mut root, token_count) = self.model_input(request)?;
        self.set_input_token_counts(token_count, 0);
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

    /// Encodes the shared compiled history directly as native Gemini parts.
    fn build_contents_and_count_tokens(&self, history: &[PromptTurn], tools_json: Option<&str>, preserve_think_in_history: bool) -> Result<(Vec<Value>, Option<Value>, i64), AiServiceError> {
        let history = StructuredToolCallBridge::compileHistoryForProvider(history, self.enable_tool_call);
        let mut system = Vec::new();
        let mut contents = Vec::new();
        for turn in history {
            if turn.kind == PromptTurnKind::SYSTEM { system.push(format!("{}{}", turn.content, MessagePartCodec::visibleText(&turn.parts))); continue; }
            let role = if matches!(turn.kind, PromptTurnKind::ASSISTANT | PromptTurnKind::TOOL_CALL) { "model" } else { "user" };
            let mut parts = Vec::new();
            if !turn.content.is_empty() { parts.extend(self.build_parts_array(&turn.content)); }
            for part in &turn.parts {
                let start = parts.len();
                let hidden = part.kind == MessagePartKind::Thinking && !preserve_think_in_history;
                if !self.enable_tool_call && !hidden {
                    let text = MessagePartCodec::assistantMarkup(std::slice::from_ref(part));
                    if !text.is_empty() { parts.extend(self.build_parts_array(&text)); }
                } else if !hidden {
                    match part.kind {
                        MessagePartKind::Markdown | MessagePartKind::Status if !part.content.is_empty() => parts.extend(self.build_parts_array(&part.content)),
                        MessagePartKind::Thinking if !part.content.is_empty() => parts.push(json!({"text": part.content, "thought": true})),
                        MessagePartKind::ToolCall if !part.incomplete => {
                            let (name, args) = StructuredToolCallBridge::toolFunction(part);
                            parts.push(json!({"functionCall": {"id": part.toolCallId, "name": name, "args": args}}));
                        }
                        MessagePartKind::ToolResult => {
                            let mut media = self.build_parts_array(&part.content);
                            let text: String = media.iter().filter_map(|part| part.get("text").and_then(Value::as_str)).collect();
                            media.retain(|part| part.get("text").is_none());
                            parts.push(json!({"functionResponse": {"id": part.toolCallId, "name": part.toolName, "response": {"result": text}}}));
                            parts.extend(media);
                        }
                        _ => {}
                    }
                }
                if let Some(signature) = &part.providerData.geminiThoughtSignature {
                    // A signature belongs to its own part, even without visible text.
                    if parts.len() == start {
                        parts.push(json!({"text": ""}));
                    }
                    parts[start]["thoughtSignature"] = json!(signature);
                }
            }
            if !parts.is_empty() {
                if let Some(previous) = contents.last_mut().filter(|previous: &&mut Value| previous["role"] == role) {
                    previous["parts"].as_array_mut().expect("parts is an array").extend(parts);
                } else { contents.push(json!({"role": role, "parts": parts})); }
            }
        }
        let system_instruction = (!system.is_empty()).then(|| json!({"parts": [{"text": system.join("\n\n")}]}));
        let bytes = serde_json::to_vec(&contents)
            .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?.len()
            + system_instruction.as_ref().map_or(0, |system| system.to_string().len())
            + tools_json.map_or(0, str::len);
        Ok((contents, system_instruction, ((bytes + 3) / 4) as i64))
    }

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

    fn build_tool_definitions_for_gemini(&self, tool_prompts: &[ToolPrompt]) -> Vec<Value> {
        tool_prompts
            .iter()
            .map(|tool| {
                let full_description = if !tool.details.is_empty() {
                    format!("{}\n{}", tool.description, tool.details)
                } else {
                    tool.description.clone()
                };
                let mut declaration = json!({
                    "name": tool.name,
                    "description": full_description,
                });
                if let Some(params) = tool.parametersStructured.as_deref().filter(|p| !p.is_empty()) {
                    // Open-ended objects such as package_proxy.params need JSON Schema maps.
                    let field = if params.iter().any(|param| param.r#type == "object") {
                        "parametersJsonSchema"
                    } else {
                        "parameters"
                    };
                    declaration[field] = build_schema_from_structured(params);
                }
                declaration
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
            let name = match parameter.apiName.as_str() {
                "temperature" => "temperature",
                "top_p" => "topP",
                "top_k" => "topK",
                "max_tokens" => "maxOutputTokens",
                "presence_penalty" if !parameter.isCustom => "presencePenalty",
                "frequency_penalty" if !parameter.isCustom => "frequencyPenalty",
                "repetition_penalty" if !parameter.isCustom => continue,
                name if parameter.category == ParameterCategory::OTHER => {
                    root.insert(name.to_string(), parameter.currentValue.clone());
                    continue;
                }
                name => name,
            };
            generation_config.insert(name.to_string(), parameter.currentValue.clone());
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
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        let maxRetries = super::LlmRetryPolicy::LlmRetryPolicy::MAX_RETRY_ATTEMPTS;
        let mut retryCount = 0;
        loop {
            let request_body = self.create_request_body(&request)?;
            self.begin_usage_attempt(retryCount > 0);
            let first_output = FirstOutputDeadline::new(Some(
                self.http_options.firstOutputTimeoutSeconds.unwrap_or(FirstOutputDeadline::DEFAULT_SECONDS),
            ));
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
            return Ok(response_stream_from_events(content));
        }
    }

    /// Streams every complete Gemini event and retracts failed attempts before retrying.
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
            self.reset_live_attempt_counts();
            let request_body = self.create_request_body(&request)?;
            self.begin_usage_attempt(retry_count > 0);
            let first_output = FirstOutputDeadline::new(Some(
                self.http_options.firstOutputTimeoutSeconds.unwrap_or(FirstOutputDeadline::DEFAULT_SECONDS),
            ));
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
                    output.emit(AiResponseEvent::revision(TextStreamEvent {
                        event_type: TextStreamEventType::Rollback,
                        id: savepoint.clone(),
                    }));
                    self.reset_live_attempt_counts();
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
                item = bytes_stream.next_chunk(first_output.has_output()) => item,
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
                for event in content { output.emit(event); }
                if gemini_stream_completed(&json) {
                    return Ok(());
                }
            }
        }
        decoder.finish()?;
        Err(AiServiceError::ConnectionFailed(
            "Gemini response stream ended before completion".to_string(),
        ))
    }

    /// Start a distinct part after a signature so later text cannot change signed content.
    fn text_delta(&mut self, kind: MessagePartKind, text: String) -> AiResponseEvent {
        let boundary = std::mem::take(&mut self.after_signature);
        if boundary && (self.enable_tool_call || kind == MessagePartKind::Thinking) {
            AiResponseEvent::TextDelta { partId: uuid::Uuid::new_v4().to_string(), kind, text }
        } else {
            AiResponseEvent::Text { kind, text }
        }
    }

    /// Maps native Gemini parts directly, retaining signatures outside visible text.
    fn extract_content_from_json(&mut self, response: &Value) -> Result<(Vec<AiResponseEvent>, bool), AiServiceError> {
        if let Some(error) = response.get("error") { return Err(AiServiceError::RequestFailed(error.to_string())); }
        let mut events = Vec::new();
        let mut has_output = false;
        if self.gemini_google_search_enabled() {
            if let Some(grounding) = response.pointer("/candidates/0/groundingMetadata") {
                events.push(super::ProviderResponse::provider_data(MessageProviderData { geminiGrounding: Some(super::ProviderResponse::decode_metadata(grounding)?), ..Default::default() }));
            }
        }
        if let Some(parts) = response.pointer("/candidates/0/content/parts").and_then(Value::as_array) {
            for (index, part) in parts.iter().enumerate() {
                if let Some(call) = part.get("functionCall").filter(|_| self.enable_tool_call) {
                    self.after_signature = false;
                    let mut event = super::ProviderResponse::received_tool_call(
                        call.get("id").and_then(Value::as_str).unwrap_or(""),
                        call.get("name").and_then(Value::as_str).unwrap_or(""),
                        call.get("args"),
                    );
                    if let AiResponseEvent::Part(tool) = &mut event {
                        if let Some(signature) = opt_gemini_thought_signature(part) {
                            tool.providerData.geminiThoughtSignature = Some(signature);
                        }
                    }
                    has_output = true;
                    events.push(event);
                    continue;
                }
                let text = part.get("text").and_then(Value::as_str).unwrap_or_default();
                let kind = if part.get("thought").and_then(Value::as_bool) == Some(true) {
                    MessagePartKind::Thinking
                } else {
                    MessagePartKind::Markdown
                };
                if !text.is_empty() {
                    has_output = true;
                    self.add_output_tokens(((text.chars().count() + 3) / 4) as i64);
                }
                if let Some(signature) = opt_gemini_thought_signature(part) {
                    self.after_signature = true;
                    if text.is_empty() || (!self.enable_tool_call && kind == MessagePartKind::Markdown) {
                        // XML markup must pass through the shared text decoder before metadata.
                        if !text.is_empty() { events.push(AiResponseEvent::text(text)); }
                        events.push(super::ProviderResponse::provider_data(MessageProviderData {
                            geminiThoughtSignature: Some(signature), ..Default::default()
                        }));
                    } else {
                        let mut signed = MessagePart::new(uuid::Uuid::new_v4().to_string(), 0, kind, text.into());
                        signed.providerData.geminiThoughtSignature = Some(signature);
                        events.push(AiResponseEvent::Part(signed));
                    }
                } else if !text.is_empty() {
                    events.push(self.text_delta(kind, text.into()));
                }
                if let Some(data) = part.get("inline_data").or_else(|| part.get("inlineData")) {
                    let mime = data.get("mime_type").or_else(|| data.get("mimeType")).and_then(Value::as_str).unwrap_or("");
                    let b64 = data.get("data").and_then(Value::as_str).unwrap_or("");
                    if mime.starts_with("image/") && !b64.is_empty() {
                        has_output = true;
                        events.push(self.text_delta(MessagePartKind::Markdown, format!("\n![gemini_image_{index}](data:{mime};base64,{b64})\n")));
                    }
                }
            }
        }
        self.apply_usage(response.get("usageMetadata"));
        Ok((events, has_output))
    }

    fn apply_usage(&mut self, usage: Option<&Value>) {
        let Some(usage) = usage else {
            return;
        };
        let Some(fields) = usage.as_object() else { return; };
        {
            self.state.update(|state| {
                state.reportedUsageFields.extend(fields.clone());
                let accumulated = Value::Object(state.reportedUsageFields.clone());
                let reported = super::ProviderUsageNormalizer::gemini(&accumulated);
                state.reportedUsage = reported.clone();
                if let Some(input) = reported.as_ref().and_then(|usage| usage.totalInputTokens) {
                    state.inputTokenCount = input;
                }
                if let Some(cached) = reported.as_ref().and_then(|usage| usage.cachedInputTokens) {
                    state.cachedInputTokenCount = cached.min(state.inputTokenCount);
                }
                if let Some(output) = reported.as_ref().and_then(|usage| usage.outputTokens) {
                    state.outputTokenCount = output;
                }
                if let Some(thoughts) = reported.as_ref().and_then(|usage| usage.reasoningTokens) {
                    state.reasoningTokenCount = thoughts;
                }
            });
        }
    }
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for GeminiProvider {
    /// Applies the profile settings to the transport used for model requests.
    fn set_http_options(&mut self, options: operit_model::ModelConfigData::ProviderHttpOptions) {
        self.http_options = options;
    }

    /// Returns received usage across attempts independently of live display counters.
    fn reported_token_usage(&self) -> Option<ProviderUsageSnapshot> {
        let state = self.state.load();
        super::ProviderUsageNormalizer::aggregate_retry_usage(
            &state.previousAttemptUsage, &state.reportedUsage, false, false,
        )
    }

    fn input_token_count(&self) -> i64 {
        self.state.load().inputTokenCount
    }
    fn cached_input_token_count(&self) -> i64 {
        self.state.load().cachedInputTokenCount
    }
    fn output_token_count(&self) -> i64 {
        self.state.load().outputTokenCount
    }
    fn reasoning_token_count(&self) -> i64 {
        self.state.load().reasoningTokenCount
    }
    fn provider_model(&self) -> String {
        format!("{}:{}", self.provider_type, self.model_name)
    }

    fn reset_token_counts(&mut self) {
        self.reset_live_attempt_counts();
        self.begin_usage_attempt(false);
    }

    fn cancel_streaming(&mut self) {
        self.set_cancelled(true);
    }

    /// Sends a Gemini request while preserving producer failures through the cold wrapper.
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
            "gemini-response",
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

    /// Estimates exactly the input selected by this request's serializer.
    async fn estimate_input(&self, request: &SendMessageRequest) -> Result<InputEstimate, AiServiceError> {
        let (root, tokens) = self.model_input(request)?;
        let body = Value::Object(root);
        let contents = body["contents"].as_array().expect("Gemini contents are an array");
        let thinking = if self.enable_tool_call {
            contents.iter().flat_map(|item| item["parts"].as_array().into_iter().flatten())
                .filter(|part| part["thought"] == true)
                .filter_map(|part| part["text"].as_str())
                .map(operit_util::ChatUtils::ChatUtils::estimate_token_count)
                .sum()
        } else if request.preserve_think_in_history {
            request.markup_thinking_tokens()
        } else {
            0
        };
        Ok(InputEstimate::new(tokens, thinking, &body["systemInstruction"], &body["tools"], contents))
    }
}

/// Describes the declared arguments of a Gemini function.
fn build_schema_from_structured(params: &[operit_model::ToolPrompt::ToolParameterSchema]) -> Value {
    let mut properties = Map::new();
    let mut required = Vec::new();
    for param in params {
        let mut property = Map::new();
        property.insert("type".to_string(), json!(param.r#type));
        let description = match &param.default {
            Some(default) => format!("{} (default: {default})", param.description),
            None => param.description.clone(),
        };
        property.insert("description".to_string(), Value::String(description));
        if param.r#type == "object" {
            property.insert("additionalProperties".to_string(), Value::Bool(true));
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
