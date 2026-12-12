use operit_model::MessagePartData::{MessageProviderData, MessageSearchResult, ResponseReasoning};
use super::ProviderResponse::{decode_metadata, provider_data};
use operit_model::AiResponseStream::{AiResponseStream, AiResponseEvent};
use super::ApiKeyProvider::KeyGetter;
use super::CodexOAuth::{CODEX_CLIENT_VERSION, CODEX_ORIGINATOR};
use super::ProviderHttp::KeyAuthentication;
use async_trait::async_trait;
use base64::{engine::general_purpose::STANDARD as BASE64_STANDARD, Engine as _};
use http::header::{HeaderMap, HeaderName, HeaderValue, CONTENT_TYPE};
use serde_json::{json, Map, Value};
use sha2::{Digest, Sha256};
use std::sync::{Arc, Mutex};

use super::OpenAIProvider::OpenAIProvider;
use super::StructuredToolCallBridge::StructuredToolCallBridge;
use super::ThinkingDialect::ThinkingDialect;
use crate::chat::llmprovider::AIService::{
    response_stream_from_events, AIService, AiServiceError, ExtendedTokenCounts,
    SendMessageRequest, TokenCounts, parse_extended_usage_counts,
};
use crate::runtime_support::ProviderRuntimeContext;
use operit_model::ModelConfigData::{BuiltinToolRequestFormat, ModelBuiltinTool};
use operit_model::PromptTurn::PromptTurn;
use operit_model::ToolPrompt::ToolPrompt;
use operit_util::stream::RevisableTextStream::TerminalFailureState;
use operit_util::stream::Stream::FnStream;
use operit_util::ChatUtils::ChatUtils;

pub(crate) const RESPONSES_REASONING_META_PROVIDER: &str = "responsesReasoning";
pub(crate) const RESPONSES_OUTPUT_ITEM_META_PROVIDER: &str = "responsesOutputItems";

#[derive(Clone)]
pub struct OpenAIResponsesProvider {
    pub responsesApiEndpoint: String,
    pub key_getter: KeyGetter,

    pub modelName: String,
    pub responsesProviderType: String,
    pub supportsVision: bool,
    pub supportsAudio: bool,
    pub supportsVideo: bool,
    pub enableToolCall: bool,
    pub builtinTools: Vec<ModelBuiltinTool>,
    pub customHeaders: Vec<(String, String)>,
    runtimeContext: ProviderRuntimeContext,
    gatewayBinding: Option<String>,
    state: Arc<Mutex<OpenAIResponsesProviderState>>,
}

#[derive(Default)]
struct OpenAIResponsesProviderState {
    reportedUsage: Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot>,
    inputTokenCount: i64,
    cachedInputTokenCount: i64,
    cacheWriteInputTokenCount: i64,
    reasoningTokenCount: i64,
    outputTokenCount: i64,
    cancelled: bool,
    activeParent: Option<OpenAIProvider>,
    activeParentGeneration: u64,
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct UsageCounts {
    pub totalInputTokens: i64,
    pub actualInputTokens: i64,
    pub cachedInputTokens: i64,
    pub outputTokens: i64,
}

#[derive(Clone, Debug, PartialEq)]
pub struct ParsedResponseOutput {
    pub events: Vec<AiResponseEvent>,
    pub usage: Option<UsageCounts>,
}

pub struct OpenAIResponsesPayloadAdapter;

#[derive(Clone, Copy, Eq, PartialEq)]
enum ResponsesHistoryProtocol {
    OpenAi,
    Deepseek,
}

impl OpenAIResponsesProvider {
    /// Creates a Responses API provider bound to one provider runtime context.
    #[allow(clippy::too_many_arguments)]
    pub fn new(
        responsesApiEndpoint: String,
        key_getter: KeyGetter,
        modelName: String,
        responsesProviderType: String,
        customHeaders: Vec<(String, String)>,
        supportsVision: bool,
        supportsAudio: bool,
        supportsVideo: bool,
        builtinTools: Vec<ModelBuiltinTool>,
        enableToolCall: bool,
        runtimeContext: ProviderRuntimeContext,
    ) -> Self {
        Self {
            responsesApiEndpoint,
            key_getter,
            modelName,
            responsesProviderType,
            supportsVision,
            supportsAudio,
            supportsVideo,
            builtinTools,
            enableToolCall,
            customHeaders,
            runtimeContext,
            gatewayBinding: None,
            state: Arc::new(Mutex::new(OpenAIResponsesProviderState::default())),
        }
    }

    /// Binds Responses HTTP traffic to the device owning a local gateway.
    pub fn with_gateway_binding(mut self, binding: String) -> Self {
        self.gatewayBinding = Some(binding);
        self
    }

    fn apply_usage_counts(&self, usage: &UsageCounts) {
        if let Ok(mut state) = self.state.lock() {
            state.inputTokenCount = usage.actualInputTokens;
            state.cachedInputTokenCount = usage.cachedInputTokens;
            state.outputTokenCount = usage.outputTokens;
        }
    }

    fn apply_extended_usage_counts(&self, extended: &ExtendedTokenCounts) {
        if let Ok(mut state) = self.state.lock() {
            if extended.cache_write_input > 0 {
                state.cacheWriteInputTokenCount = extended.cache_write_input;
            }
            if extended.reasoning > 0 {
                state.reasoningTokenCount = extended.reasoning;
            }
        }
    }

    /// Reads the active transport's live counters until its final usage is committed locally.
    fn currentTokenCounts(&self) -> TokenCounts {
        let state = self.state.lock().expect("OpenAIResponsesProvider state mutex poisoned");
        match state.activeParent.as_ref() {
            Some(parent) => TokenCounts {
                input: parent.input_token_count(),
                cached_input: parent.cached_input_token_count(),
                output: parent.output_token_count(),
            },
            None => TokenCounts {
                input: state.inputTokenCount,
                cached_input: state.cachedInputTokenCount,
                output: state.outputTokenCount,
            },
        }
    }

    fn currentExtendedCounts(&self) -> ExtendedTokenCounts {
        let state = self.state.lock().expect("OpenAIResponsesProvider state mutex poisoned");
        match state.activeParent.as_ref() {
            Some(parent) => ExtendedTokenCounts {
                cache_write_input: parent.cache_write_input_token_count(),
                reasoning: parent.reasoning_token_count(),
            },
            None => ExtendedTokenCounts {
                cache_write_input: state.cacheWriteInputTokenCount,
                reasoning: state.reasoningTokenCount,
            },
        }
    }

    fn setActiveParent(&self, parent: OpenAIProvider) -> u64 {
        let mut state = self
            .state
            .lock()
            .expect("OpenAIResponsesProvider state mutex poisoned");
        state.activeParentGeneration = state.activeParentGeneration.wrapping_add(1);
        state.activeParent = Some(parent);
        state.activeParentGeneration
    }

    fn isCancelled(&self) -> bool {
        self.state
            .lock()
            .expect("OpenAIResponsesProvider state mutex poisoned")
            .cancelled
    }

    /// Commits only this transport's usage; a paused request cannot overwrite a newer request.
    fn finishActiveParent(&self, generation: u64, usage: &UsageCounts) {
        let mut state = self
            .state
            .lock()
            .expect("OpenAIResponsesProvider state mutex poisoned");
        if state.activeParentGeneration == generation {
            state.reportedUsage = state.activeParent.as_ref().and_then(AIService::reported_token_usage);
            state.inputTokenCount = usage.actualInputTokens;
            state.cachedInputTokenCount = usage.cachedInputTokens;
            state.outputTokenCount = usage.outputTokens;
            if let Some((cw, r)) = state.activeParent.as_ref().map(|parent| {
                (
                    parent.cache_write_input_token_count(),
                    parent.reasoning_token_count(),
                )
            }) {
                state.cacheWriteInputTokenCount = cw;
                state.reasoningTokenCount = r;
            }
            state.activeParent = None;
        }
    }

    /// Creates the transport that owns both request token counting and live response usage.
    fn parentProvider(&self) -> OpenAIProvider {
        let mut parent = OpenAIProvider::new_with_capabilities(
            self.responsesApiEndpoint.clone(),
            self.key_getter.clone(),
            self.modelName.clone(),
            self.responsesProviderType.clone(),
            self.customHeaders.clone(),
            self.supportsVision,
            self.supportsAudio,
            self.supportsVideo,
            self.enableToolCall,
        )

        .with_responses_api(true);
        if let Some(binding) = &self.gatewayBinding {
            parent = parent.with_gateway_binding(binding.clone());
        }
        parent
    }

    /// Encodes a Responses payload with the same provider serializer used for transmission.
    pub fn create_request_body(&self, request: &SendMessageRequest) -> Result<Value, AiServiceError> {
        self.createRequestBodyWithParent(request, &self.parentProvider())
    }

    /// Retains preflight token counters on the parent that will send this request.
    fn createRequestBodyWithParent(
        &self,
        request: &SendMessageRequest,
        parent: &OpenAIProvider,
    ) -> Result<Value, AiServiceError> {
        let request_history = super::ProviderResponse::history_for_thinking(&request.chat_history, request.thinking.is_on());
        let mut requestObject = OpenAIResponsesPayloadAdapter::to_responses_request(
            parent.create_request_body_without_thinking_for_history(request, &request_history)?,
        );
        ThinkingDialect::Responses.apply(&mut requestObject, &request.thinking)?;

        let messagesArray = requestObject
            .get("input")
            .and_then(Value::as_array)
            .cloned()
            .unwrap_or_default();
        if self.open_ai_web_search_enabled() {
            append_web_search_tool(&mut requestObject);
        }
        let toolsJson = requestObject.get("tools").map(Value::to_string);
        self.customize_final_request_object(
            &mut requestObject,
            &messagesArray,
            toolsJson.as_deref(),
        );
        if self.responsesProviderType == "OPENAI_CODEX" {
            normalize_codex_responses_body(&mut requestObject);
        }
        Ok(requestObject)
    }

    /// Loads a fresh Codex access token before a Codex Responses request.
    async fn apply_codex_access(&mut self) -> Result<(), AiServiceError> {
        if self.responsesProviderType != "OPENAI_CODEX" {
            return Ok(());
        }
        let tokens = self
            .runtimeContext
            .support()
            .loadCodexTokens()
            .map_err(AiServiceError::RequestFailed)?;
        let tokens = crate::chat::llmprovider::CodexOAuth::ensure_fresh_tokens(tokens).await?;
        self.runtimeContext
            .support()
            .saveCodexTokens(tokens.clone())
            .map_err(AiServiceError::RequestFailed)?;
        let account_id = crate::chat::llmprovider::CodexOAuth::account_id_from_tokens(&tokens)?;
        self.key_getter = tokens.accessToken.into();
        self.customHeaders
            .retain(|(name, _)| !name.eq_ignore_ascii_case("ChatGPT-Account-Id") && !name.eq_ignore_ascii_case("Authorization"));
        self.customHeaders
            .push(("ChatGPT-Account-Id".to_string(), account_id));
        Ok(())
    }

    /// Returns whether the model configuration enables Responses web search.
    fn open_ai_web_search_enabled(&self) -> bool {
        self.builtinTools.iter().any(|tool| {
            tool.enabled && tool.requestFormat == BuiltinToolRequestFormat::OpenAiWebSearch
        })
    }

    pub fn customize_final_request_object(
        &self,
        requestObject: &mut Value,
        messagesArray: &[Value],
        toolsJson: Option<&str>,
    ) {
        if !self.should_attach_prompt_cache_key() {
            return;
        }
        let Some(object) = requestObject.as_object_mut() else {
            return;
        };
        if object.contains_key("prompt_cache_key") {
            return;
        }
        let Some(promptCacheKey) = self.build_prompt_cache_key(messagesArray, toolsJson) else {
            return;
        };
        object.insert("prompt_cache_key".to_string(), json!(promptCacheKey));
    }

    fn should_attach_prompt_cache_key(&self) -> bool {
        self.responsesProviderType == "OPENAI_RESPONSES"
    }

    fn build_prompt_cache_key(
        &self,
        messagesArray: &[Value],
        toolsJson: Option<&str>,
    ) -> Option<String> {
        if messagesArray.is_empty() && toolsJson.is_none_or(str::is_empty) {
            return None;
        }

        let mut anchorParts = Vec::new();
        let mut assistantOrToolSeen = false;

        for message in messagesArray {
            let Some(messageObject) = message.as_object() else {
                continue;
            };
            let role = messageObject
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if role.is_empty() {
                continue;
            }

            if role == "assistant" || role == "tool" {
                assistantOrToolSeen = true;
                break;
            }

            if role == "system" || role == "developer" {
                anchorParts.push(format!(
                    "{}:{}",
                    role,
                    messageObject
                        .get("content")
                        .map(Value::to_string)
                        .unwrap_or_default()
                ));
                continue;
            }

            if role == "user" {
                anchorParts.push(format!(
                    "{}:{}",
                    role,
                    messageObject
                        .get("content")
                        .map(Value::to_string)
                        .unwrap_or_default()
                ));
                break;
            }
        }

        if anchorParts.is_empty() && assistantOrToolSeen {
            if let Some(firstMessage) = messagesArray.first().and_then(Value::as_object) {
                anchorParts.push(format!(
                    "{}:{}",
                    firstMessage
                        .get("role")
                        .and_then(Value::as_str)
                        .unwrap_or("unknown"),
                    firstMessage
                        .get("content")
                        .map(Value::to_string)
                        .unwrap_or_default()
                ));
            }
        }

        let mut digestInput = String::new();
        digestInput.push_str("operit:responses_prompt_cache:v1");
        digestInput.push_str("|model=");
        digestInput.push_str(&self.modelName);
        digestInput.push_str("|toolCall=");
        digestInput.push_str(if self.enableToolCall { "true" } else { "false" });
        if let Some(toolsJson) = toolsJson {
            if !toolsJson.trim().is_empty() {
                digestInput.push_str("|tools=");
                digestInput.push_str(toolsJson);
            }
        }
        for part in anchorParts {
            digestInput.push_str("|anchor=");
            digestInput.push_str(&part);
        }

        let digest = Sha256::digest(digestInput.as_bytes());
        let hex = digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        Some(format!("operit_resp_{}", &hex[..48]))
    }

    fn headers(&self) -> Result<HeaderMap, AiServiceError> {
        let mut headers = HeaderMap::new();
        headers.insert(CONTENT_TYPE, HeaderValue::from_static("application/json"));
        for (name, value) in &self.customHeaders {
            headers.insert(
                HeaderName::from_bytes(name.as_bytes())
                    .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?,
                HeaderValue::from_str(value)
                    .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?,
            );
        }
        if self.responsesProviderType == "OPENAI_CODEX" {
            apply_codex_headers(&mut headers, &self.customHeaders)?;
        }
        Ok(headers)
    }
}

/// Adds the account and client identity shared by Codex discovery and inference.
pub(crate) fn apply_codex_headers(
    headers: &mut HeaderMap,
    custom_headers: &[(String, String)],
) -> Result<(), AiServiceError> {
    let account_id = custom_headers
        .iter()
        .find(|(name, _)| name.eq_ignore_ascii_case("ChatGPT-Account-Id"))
        .map(|(_, value)| value.clone())
        .filter(|value| !value.trim().is_empty())
        .ok_or_else(|| {
            AiServiceError::RequestFailed(
                "Codex authorization is missing the ChatGPT account id".to_string(),
            )
        })?;
    headers.insert(
        HeaderName::from_static("chatgpt-account-id"),
        HeaderValue::from_str(&account_id)
            .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?,
    );
    headers.insert(
        HeaderName::from_static("originator"),
        HeaderValue::from_static(CODEX_ORIGINATOR),
    );
    headers.insert(
        HeaderName::from_static("user-agent"),
        HeaderValue::from_str(&format!("{CODEX_ORIGINATOR}/{CODEX_CLIENT_VERSION} operit"))
            .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?,
    );
    Ok(())
}

/// Rewrites a Responses body into the shape accepted by the ChatGPT Codex endpoint.
fn normalize_codex_responses_body(request: &mut Value) {
    let Some(object) = request.as_object_mut() else {
        return;
    };
    object.insert("store".to_string(), json!(false));
    object.insert("stream".to_string(), json!(true));
    object.remove("max_output_tokens");
    object.remove("max_completion_tokens");
    object.remove("max_tokens");
    object.remove("temperature");
    object.remove("top_p");
    object.remove("user");
    object.remove("truncation");
    object.remove("prompt_cache_key");
    object.remove("prompt_cache_options");
    object.remove("prompt_cache_retention");
    if object
        .get("instructions")
        .is_none_or(|value| value.is_null())
    {
        object.insert("instructions".to_string(), json!(""));
    }
    match object.get_mut("include") {
        Some(Value::Array(include)) => {
            let present = include.iter().any(|value| value.as_str() == Some("reasoning.encrypted_content"));
            if !present {
                include.push(json!("reasoning.encrypted_content"));
            }
        }
        _ => {
            object.insert(
                "include".to_string(),
                json!(["reasoning.encrypted_content"]),
            );
        }
    }
    if object.contains_key("tools") {
        object.insert("parallel_tool_calls".to_string(), json!(true));
    }
    let is_fast = if let Some(Value::String(model)) = object.get_mut("model") {
        if model.ends_with("-fast") {
            *model = model.trim_end_matches("-fast").to_string();
            true
        } else {
            false
        }
    } else {
        false
    };
    if is_fast {
        object.insert("service_tier".to_string(), json!("priority"));
    } else if let Some(tier) = object.get("service_tier").and_then(Value::as_str) {
        match tier.to_ascii_lowercase().as_str() {
            "priority" | "fast" => {
                object.insert("service_tier".to_string(), json!("priority"));
            }
            "ultrafast" => {}
            _ => {
                object.remove("service_tier");
            }
        }
    } else {
        object.remove("service_tier");
    }
}

impl OpenAIResponsesPayloadAdapter {
    pub fn map_parameter_name_for_responses(apiName: &str) -> String {
        match apiName {
            "max_tokens" => "max_output_tokens".to_string(),
            _ => apiName.to_string(),
        }
    }

    pub fn parse_usage_counts(usage: Option<&Value>) -> Option<UsageCounts> {
        let usage = usage?;
        let hasInput = usage.get("prompt_tokens").is_some() || usage.get("input_tokens").is_some();
        let hasOutput =
            usage.get("completion_tokens").is_some() || usage.get("output_tokens").is_some();
        let cachedDetails = usage
            .get("prompt_tokens_details")
            .or_else(|| usage.get("input_tokens_details"));
        let hasCached = usage.get("cached_tokens").is_some()
            || cachedDetails
                .and_then(|details| details.get("cached_tokens"))
                .is_some();
        if !hasInput && !hasOutput && !hasCached {
            return None;
        }
        let totalInputTokens = opt_i64(usage, "prompt_tokens")
            .or_else(|| opt_i64(usage, "input_tokens"))
            .unwrap_or(0)
            .max(0);
        let outputTokens = opt_i64(usage, "completion_tokens")
            .or_else(|| opt_i64(usage, "output_tokens"))
            .unwrap_or(0)
            .max(0);
        let cachedInputTokens = cachedDetails
            .and_then(|details| opt_i64(details, "cached_tokens"))
            .or_else(|| opt_i64(usage, "cached_tokens"))
            .unwrap_or(0)
            .max(0);
        let actualInputTokens = (totalInputTokens - cachedInputTokens).max(0);

        Some(UsageCounts {
            totalInputTokens,
            actualInputTokens,
            cachedInputTokens,
            outputTokens,
        })
    }

    pub fn to_responses_request(chatStyleRequest: Value) -> Value {
        Self::to_responses_request_for_protocol(chatStyleRequest, ResponsesHistoryProtocol::OpenAi)
    }

    /// Converts chat messages using DeepSeek's plaintext reasoning replay contract.
    pub(crate) fn to_deepseek_responses_request(chatStyleRequest: Value) -> Value {
        Self::to_responses_request_for_protocol(
            chatStyleRequest,
            ResponsesHistoryProtocol::Deepseek,
        )
    }

    /// Converts one chat-style request into the selected Responses history protocol.
    fn to_responses_request_for_protocol(
        chatStyleRequest: Value,
        protocol: ResponsesHistoryProtocol,
    ) -> Value {
        let mut converted = chatStyleRequest;
        if let Value::Object(object) = &mut converted {
            if object.contains_key("max_tokens") && !object.contains_key("max_output_tokens") {
                if let Some(maxTokens) = object.remove("max_tokens") {
                    object.insert("max_output_tokens".to_string(), maxTokens);
                }
            }

            if let Some(responseFormat) = object.remove("response_format") {
                let textConfig = object
                    .entry("text".to_string())
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Value::Object(textObject) = textConfig {
                    textObject.insert("format".to_string(), responseFormat);
                }
            }

            if let Some(reasoningEffort) = object.remove("reasoning_effort") {
                let reasoning = object
                    .entry("reasoning".to_string())
                    .or_insert_with(|| Value::Object(Map::new()));
                if let Value::Object(reasoningObject) = reasoning {
                    if !reasoningObject.contains_key("effort") {
                        reasoningObject.insert("effort".to_string(), reasoningEffort);
                    }
                }
            }

            if let Some(Value::Array(tools)) = object.get("tools") {
                object.insert(
                    "tools".to_string(),
                    Value::Array(Self::convert_tools_to_responses_format(tools)),
                );
            }

            if let Some(Value::Array(messages)) = object.remove("messages") {
                object.insert(
                    "input".to_string(),
                    Value::Array(Self::convert_messages_to_responses_input(
                        &messages, protocol,
                    )),
                );
            }
        }
        converted
    }

    /// Decodes buffered Responses output in the provider's original item order.
    pub fn parse_non_streaming_response(response: &Value) -> Result<ParsedResponseOutput, AiServiceError> {
        Self::parse_response_events(response, false)
    }

    /// Shares ordered Responses decoding while retaining DeepSeek's reasoning records.
    pub(crate) fn parse_response_events(response: &Value, deepseek: bool) -> Result<ParsedResponseOutput, AiServiceError> {
        use super::DeepseekProvider::DeepseekResponsesPayloadAdapter as Deepseek;
        let mut events = Vec::new();
        for item in response.get("output").and_then(Value::as_array).into_iter().flatten() {
            match item.get("type").and_then(Value::as_str) {
                Some("message") => {
                    let commentary = Deepseek::is_commentary_message(item);
                    if deepseek && commentary {
                        events.extend(Deepseek::create_commentary_metadata_tag(item)?);
                        continue;
                    }
                    for part in item.get("content").and_then(Value::as_array).into_iter().flatten() {
                        if let Some(text) = part.get("text").and_then(Value::as_str) {
                            match part.get("type").and_then(Value::as_str) {
                                Some("output_text" | "text") if !commentary => events.push(AiResponseEvent::text(text)),
                                Some("output_text" | "text" | "reasoning_text") => events.push(AiResponseEvent::thinking(text)),
                                _ => {}
                            }
                        }
                    }
                }
                Some("reasoning") => {
                    if deepseek {
                        events.extend(Deepseek::create_reasoning_metadata_tag(item)?);
                        events.extend(Deepseek::reasoning_texts(item).into_iter().map(AiResponseEvent::thinking));
                    } else {
                        events.extend(Self::create_reasoning_metadata_tag(item)?);
                        for part in item.get("summary").and_then(Value::as_array).into_iter().flatten() {
                            if let Some(text) = part.get("text").and_then(Value::as_str) { events.push(AiResponseEvent::thinking(text)); }
                        }
                    }
                }
                Some("web_search_call") => {
                    events.extend(Self::create_output_item_metadata_tag(item)?);
                    events.extend(build_responses_web_search_chunks(std::slice::from_ref(item), response)?);
                }
                Some("function_call") => events.extend(super::ProviderResponse::native_tool_calls(std::slice::from_ref(item))?),
                _ => {}
            }
        }
        Ok(ParsedResponseOutput { events, usage: Self::parse_usage_counts(response.get("usage")) })
    }

    fn convert_tools_to_responses_format(chatTools: &[Value]) -> Vec<Value> {
        let mut converted = Vec::new();
        for tool in chatTools {
            if tool.get("type").and_then(Value::as_str) != Some("function") {
                converted.push(tool.clone());
                continue;
            }
            let Some(function) = tool.get("function").and_then(Value::as_object) else {
                converted.push(tool.clone());
                continue;
            };
            let mut convertedFunction = Map::new();
            convertedFunction.insert("type".to_string(), json!("function"));
            convertedFunction.insert(
                "name".to_string(),
                json!(function
                    .get("name")
                    .and_then(Value::as_str)
                    .unwrap_or_default()),
            );
            for key in ["description", "parameters", "strict"] {
                if let Some(value) = function.get(key) {
                    convertedFunction.insert(key.to_string(), value.clone());
                }
            }
            converted.push(Value::Object(convertedFunction));
        }
        converted
    }

    fn convert_messages_to_responses_input(
        messages: &[Value],
        protocol: ResponsesHistoryProtocol,
    ) -> Vec<Value> {
        let mut input = Vec::new();
        for message in messages {
            let Some(messageObject) = message.as_object() else {
                continue;
            };
            let role = messageObject
                .get("role")
                .and_then(Value::as_str)
                .unwrap_or_default();
            if role.is_empty() {
                continue;
            }

            if role == "tool" {
                let callId = messageObject
                    .get("tool_call_id")
                    .and_then(Value::as_str)
                    .unwrap_or_default();
                if !callId.is_empty() {
                    input.push(json!({
                        "type": "function_call_output",
                        "call_id": callId,
                        "output": Self::extract_tool_output_content(messageObject.get("content")),
                    }));
                    continue;
                }
            }

            if role == "assistant" {
                let reasoningItems = match protocol {
                    ResponsesHistoryProtocol::OpenAi => {
                        Self::extract_reasoning_items_from_message(messageObject)
                    }
                    ResponsesHistoryProtocol::Deepseek => {
                        Self::extract_deepseek_reasoning_items_from_message(messageObject)
                    }
                };
                let outputItems = match protocol {
                    ResponsesHistoryProtocol::OpenAi => {
                        Self::extract_output_items_from_message(messageObject)
                    }
                    ResponsesHistoryProtocol::Deepseek => {
                        Self::extract_deepseek_output_items_from_message(messageObject)
                    }
                };
                input.extend(reasoningItems);
                input.extend(outputItems);

                if protocol == ResponsesHistoryProtocol::Deepseek {
                    let convertedContent = Self::convert_message_content_for_responses(
                        messageObject.get("content"),
                    );
                    if responses_content_is_not_empty(&convertedContent) {
                        input.push(json!({
                            "type": "message",
                            "role": "assistant",
                            "content": convertedContent,
                        }));
                    }
                }

                if let Some(toolCalls) = messageObject.get("tool_calls").and_then(Value::as_array) {
                    for call in toolCalls {
                        let Some(function) = call.get("function").and_then(Value::as_object) else {
                            continue;
                        };
                        let name = function
                            .get("name")
                            .and_then(Value::as_str)
                            .unwrap_or_default();
                        if name.is_empty() {
                            continue;
                        }
                        let mut callItem = Map::new();
                        callItem.insert("type".to_string(), json!("function_call"));
                        callItem.insert("name".to_string(), json!(name));
                        callItem.insert(
                            "arguments".to_string(),
                            json!(function
                                .get("arguments")
                                .and_then(Value::as_str)
                                .unwrap_or("{}")),
                        );
                        if let Some(callId) = call.get("id").and_then(Value::as_str) {
                            if !callId.is_empty() {
                                callItem.insert("call_id".to_string(), json!(callId));
                            }
                        }
                        input.push(Value::Object(callItem));
                    }
                }
                if protocol == ResponsesHistoryProtocol::Deepseek {
                    continue;
                }
            }

            let convertedContent =
                Self::convert_message_content_for_responses(messageObject.get("content"));
            if responses_content_is_not_empty(&convertedContent) {
                input.push(json!({
                    "type": "message",
                    "role": if role == "system" { "developer" } else { role },
                    "content": convertedContent,
                }));
            }
        }
        input
    }

    fn convert_message_content_for_responses(
        content: Option<&Value>,
    ) -> Value {
        match content {
            None | Some(Value::Null) => json!(""),
            Some(Value::String(value)) => {
                json!(value)
            }
            Some(Value::Array(parts)) => {
                let mut convertedParts = Vec::new();
                for part in parts {
                    let partType = part.get("type").and_then(Value::as_str).unwrap_or_default();
                    match partType {
                        "text" | "output_text" | "input_text" => {
                            if let Some(text) = part.get("text").and_then(Value::as_str) {
                                if !text.is_empty() {
                                    let text = text.to_string();
                                    if !text.is_empty() {
                                        convertedParts
                                            .push(json!({"type": "input_text", "text": text}));
                                    }
                                }
                            }
                        }
                        "image_url" | "input_image" => {
                            let imageUrl = if partType == "input_image" {
                                part.get("image_url")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                            } else {
                                part.pointer("/image_url/url")
                                    .and_then(Value::as_str)
                                    .or_else(|| part.get("image_url").and_then(Value::as_str))
                                    .unwrap_or_default()
                            };
                            if !imageUrl.is_empty() {
                                convertedParts
                                    .push(json!({"type": "input_image", "image_url": imageUrl}));
                            }
                        }
                        "input_audio" => {
                            if let Some(audioObject) = part.get("input_audio") {
                                convertedParts.push(
                                    json!({"type": "input_audio", "input_audio": audioObject}),
                                );
                            }
                        }
                        "video_url" | "input_video" => {
                            let videoUrl = if partType == "input_video" {
                                part.get("video_url")
                                    .and_then(Value::as_str)
                                    .unwrap_or_default()
                            } else {
                                part.pointer("/video_url/url")
                                    .and_then(Value::as_str)
                                    .or_else(|| part.get("video_url").and_then(Value::as_str))
                                    .unwrap_or_default()
                            };
                            if !videoUrl.is_empty() {
                                convertedParts
                                    .push(json!({"type": "input_video", "video_url": videoUrl}));
                            }
                        }
                        _ => {
                            if let Some(text) = part.get("text").and_then(Value::as_str) {
                                if !text.is_empty() {
                                    let text = text.to_string();
                                    if !text.is_empty() {
                                        convertedParts
                                            .push(json!({"type": "input_text", "text": text}));
                                    }
                                }
                            }
                        }
                    }
                }
                Value::Array(convertedParts)
            }
            Some(value) => json!(value.to_string()),
        }
    }

    /// Decodes encrypted reasoning once into its concrete continuation record.
    pub fn create_reasoning_metadata_tag(item: &Value) -> Result<Option<AiResponseEvent>, AiServiceError> {
        if item.get("type").and_then(Value::as_str) != Some("reasoning") { return Ok(None); }
        let Some(id) = item.get("id").and_then(Value::as_str).filter(|id| !id.trim().is_empty()) else { return Ok(None); };
        let Some(encrypted) = item.get("encrypted_content").and_then(Value::as_str).filter(|value| !value.trim().is_empty()) else { return Ok(None); };
        let summary = match item.get("summary") { Some(summary) => decode_metadata(summary)?, None => Vec::new() };
        Ok(Some(provider_data(MessageProviderData {
            responsesReasoning: vec![ResponseReasoning { reasoning_id: id.trim().into(), encrypted_content: Some(encrypted.trim().into()), summary, content: Vec::new() }],
            ..Default::default()
        })))
    }

    /// Decodes one complete web-search item into its concrete replay record.
    pub fn create_output_item_metadata_tag(item: &Value) -> Result<Option<AiResponseEvent>, AiServiceError> {
        if item.get("type").and_then(Value::as_str) != Some("web_search_call")
            || !item.get("id").and_then(Value::as_str).is_some_and(|id| !id.trim().is_empty()) { return Ok(None); }
        Ok(Some(provider_data(MessageProviderData {
            responsesOutputItems: vec![decode_metadata(item)?], ..Default::default()
        })))
    }

    /// Restores OpenAI encrypted reasoning items from assistant message metadata.
    fn extract_reasoning_items_from_message(message: &Map<String, Value>) -> Vec<Value> {
        provider_metadata(message, RESPONSES_REASONING_META_PROVIDER)
        .into_iter()
        .filter_map(|metadata| {
            let reasoningId = metadata.get("reasoning_id")?.as_str()?.trim();
            let encryptedContent = metadata.get("encrypted_content")?.as_str()?.trim();
            if reasoningId.is_empty() || encryptedContent.is_empty() {
                return None;
            }
            Some(json!({
                "type": "reasoning",
                "id": reasoningId,
                "encrypted_content": encryptedContent,
                "summary": metadata
                    .get("summary")
                    .and_then(Value::as_array)
                    .cloned()
                    .unwrap_or_default(),
            }))
        })
        .collect()
    }

    /// Restores Responses web-search output items from assistant message metadata.
    fn extract_output_items_from_message(message: &Map<String, Value>) -> Vec<Value> {
        provider_metadata(message, RESPONSES_OUTPUT_ITEM_META_PROVIDER)
        .into_iter()
        .filter(|metadata| {
            metadata.get("type").and_then(Value::as_str) == Some("web_search_call")
                && metadata
                    .get("id")
                    .and_then(Value::as_str)
                    .is_some_and(|id| !id.trim().is_empty())
        })
        .collect()
    }

    /// Restores DeepSeek plaintext reasoning items from assistant metadata.
    fn extract_deepseek_reasoning_items_from_message(message: &Map<String, Value>) -> Vec<Value> {
        provider_metadata(message, RESPONSES_REASONING_META_PROVIDER)
        .into_iter()
        .filter_map(|metadata| {
            let reasoningId = metadata.get("reasoning_id")?.as_str()?.trim();
            let content = metadata.get("content")?.as_array()?;
            if reasoningId.is_empty() || !contains_reasoning_text(content) {
                return None;
            }
            Some(json!({
                "type": "reasoning",
                "id": reasoningId,
                "content": content,
            }))
        })
        .collect()
    }

    /// Restores DeepSeek commentary and web-search output metadata.
    fn extract_deepseek_output_items_from_message(message: &Map<String, Value>) -> Vec<Value> {
        provider_metadata(message, RESPONSES_OUTPUT_ITEM_META_PROVIDER)
        .into_iter()
        .filter_map(
            |metadata| match metadata.get("type").and_then(Value::as_str) {
                Some("web_search_call") => {
                    let valid = metadata
                        .get("id")
                        .and_then(Value::as_str)
                        .is_some_and(|id| !id.trim().is_empty());
                    valid.then_some(metadata)
                }
                Some("message") => {
                    if metadata.get("role").and_then(Value::as_str) != Some("assistant") {
                        return None;
                    }
                    let reasoningContent =
                        commentary_to_reasoning_content(metadata.get("content")?.as_array()?);
                    if reasoningContent.is_empty() {
                        return None;
                    }
                    let mut item = Map::new();
                    item.insert("type".to_string(), json!("reasoning"));
                    if let Some(id) = metadata
                        .get("id")
                        .and_then(Value::as_str)
                        .filter(|id| !id.trim().is_empty())
                    {
                        item.insert("id".to_string(), json!(id));
                    }
                    item.insert("content".to_string(), Value::Array(reasoningContent));
                    Some(Value::Object(item))
                }
                _ => None,
            },
        )
        .collect()
    }

    /// Returns whether DeepSeek continuation metadata contains a commentary message.
    fn contains_deepseek_commentary_metadata(message: &Map<String, Value>) -> bool {
        provider_metadata(message, RESPONSES_OUTPUT_ITEM_META_PROVIDER)
        .into_iter()
        .any(|metadata| {
            metadata.get("type").and_then(Value::as_str) == Some("message")
                && metadata.get("role").and_then(Value::as_str) == Some("assistant")
                && metadata
                    .get("content")
                    .and_then(Value::as_array)
                    .is_some_and(|content| !commentary_to_reasoning_content(content).is_empty())
        })
    }

    fn extract_tool_output_text(content: Option<&Value>) -> String {
        match content {
            None | Some(Value::Null) => String::new(),
            Some(Value::String(value)) => value.clone(),
            Some(Value::Array(parts)) => {
                let mut textParts = Vec::new();
                for part in parts {
                    let partType = part.get("type").and_then(Value::as_str).unwrap_or_default();
                    if matches!(partType, "text" | "output_text" | "input_text") {
                        if let Some(text) = part.get("text").and_then(Value::as_str) {
                            if !text.is_empty() {
                                textParts.push(text.to_string());
                            }
                        }
                    }
                }
                if textParts.is_empty() {
                    Value::Array(parts.clone()).to_string()
                } else {
                    textParts.join("\n")
                }
            }
            Some(value) => value.to_string(),
        }
    }

    /// Converts a tool result into a Responses-compatible string or rich content value.
    fn extract_tool_output_content(content: Option<&Value>) -> Value {
        match content {
            Some(Value::Array(_)) => {
                let converted = Self::convert_message_content_for_responses(content);
                if responses_content_is_not_empty(&converted) {
                    converted
                } else {
                    json!(Self::extract_tool_output_text(content))
                }
            }
            Some(Value::String(value)) => {
                json!(value)
            }
            _ => json!(Self::extract_tool_output_text(content)),
        }
    }

    fn convert_function_call_item_to_chat_tool_call(item: &Value) -> Option<Value> {
        let name = item.get("name").and_then(Value::as_str).unwrap_or_default();
        if name.is_empty() {
            return None;
        }
        let arguments = item
            .get("arguments")
            .and_then(Value::as_str)
            .filter(|value| !value.trim().is_empty())
            .unwrap_or("{}");
        let callId = item
            .get("call_id")
            .and_then(Value::as_str)
            .or_else(|| item.get("id").and_then(Value::as_str))
            .unwrap_or_default();
        let mut root = Map::new();
        if !callId.is_empty() {
            root.insert("id".to_string(), json!(callId));
        }
        root.insert("type".to_string(), json!("function"));
        root.insert(
            "function".to_string(),
            json!({
                "name": name,
                "arguments": arguments,
            }),
        );
        Some(Value::Object(root))
    }
}

/// Checks whether a Responses content value contains visible input content.
fn responses_content_is_not_empty(content: &Value) -> bool {
    match content {
        Value::String(value) => !value.trim().is_empty(),
        Value::Array(value) => !value.is_empty(),
        _ => false,
    }
}

/// Returns whether one Responses content array contains reasoning text.
fn contains_reasoning_text(content: &[Value]) -> bool {
    content.iter().any(|part| {
        part.get("type").and_then(Value::as_str) == Some("reasoning_text")
            && part
                .get("text")
                .and_then(Value::as_str)
                .is_some_and(|text| !text.is_empty())
    })
}

/// Converts DeepSeek commentary output text into Responses reasoning text parts.
fn commentary_to_reasoning_content(content: &[Value]) -> Vec<Value> {
    content
        .iter()
        .filter_map(|part| {
            let partType = part.get("type").and_then(Value::as_str)?;
            if !matches!(partType, "output_text" | "text" | "reasoning_text") {
                return None;
            }
            let text = part.get("text").and_then(Value::as_str)?;
            if text.is_empty() {
                return None;
            }
            Some(json!({"type": "reasoning_text", "text": text}))
        })
        .collect()
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for OpenAIResponsesProvider {
    /// Reads the active transport's report and retains it after transport settlement.
    fn reported_token_usage(&self) -> Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot> {
        let state = self.state.lock().expect("OpenAIResponsesProvider state mutex poisoned");
        match &state.activeParent {
            Some(parent) => parent.reported_token_usage(),
            None => state.reportedUsage.clone(),
        }
    }

    fn input_token_count(&self) -> i64 {
        self.currentTokenCounts().input
    }

    fn cached_input_token_count(&self) -> i64 {
        self.currentTokenCounts().cached_input
    }

    fn output_token_count(&self) -> i64 {
        self.currentTokenCounts().output
    }

    fn cache_write_input_token_count(&self) -> i64 {
        self.currentExtendedCounts().cache_write_input
    }

    fn reasoning_token_count(&self) -> i64 {
        self.currentExtendedCounts().reasoning
    }

    fn provider_model(&self) -> String {
        let provider = match self.gatewayBinding {
            Some(_) => "LOCAL_GATEWAY",
            None => &self.responsesProviderType,
        };
        format!("{provider}:{}", self.modelName)
    }

    fn reset_token_counts(&mut self) {
        if let Ok(mut state) = self.state.lock() {
            state.activeParentGeneration = state.activeParentGeneration.wrapping_add(1);
            state.activeParent = None;
            state.reportedUsage = None;
            state.inputTokenCount = 0;
            state.cachedInputTokenCount = 0;
            state.cacheWriteInputTokenCount = 0;
            state.reasoningTokenCount = 0;
            state.outputTokenCount = 0;
        }
    }

    fn cancel_streaming(&mut self) {
        let activeParent = if let Ok(mut state) = self.state.lock() {
            state.cancelled = true;
            state.activeParent.clone()
        } else {
            None
        };
        if let Some(mut parent) = activeParent {
            parent.cancel_streaming();
        }
    }

    async fn calculate_input_tokens(
        &self,
        chat_history: &[PromptTurn],
        available_tools: &[ToolPrompt],
    ) -> Result<i64, AiServiceError> {
        // Responses requests use the same OpenAI-compatible history/tool shape
        // and token cache as the parent transport. Delegate the preflight
        // estimate instead of falling back to AIService's default
        // ProviderNotImplemented implementation.
        let parent = OpenAIProvider::new_with_capabilities(
            self.responsesApiEndpoint.clone(),
            self.key_getter.clone(),
            self.modelName.clone(),
            "OPENAI_RESPONSES_PARENT".to_string(),
            self.customHeaders.clone(),
            self.supportsVision,
            self.supportsAudio,
            self.supportsVideo,
            self.enableToolCall,
        )

        .with_responses_api(true);
        AIService::calculate_input_tokens(&parent, chat_history, available_tools).await
    }

    /// Sends an OpenAI Responses request through a failure-aware cold stream.
    /// Selects model-authored text tools explicitly when native function calls are disabled.
    fn uses_text_tool_protocol(&self) -> bool { !self.enableToolCall }

    async fn send_provider_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        if let Ok(mut state) = self.state.lock() {
            state.cancelled = false;
        }
        self.reset_token_counts();
        self.apply_codex_access().await?;
        let mut request = request;
        if self.responsesProviderType == "OPENAI_CODEX" {
            request.stream = true;
        }
        let mut parent = self.parentProvider();
        let requestBody = self.createRequestBodyWithParent(&request, &parent)?;
        if request.stream {
            let mut parent_stream = parent.send_prepared_request(request, requestBody).await?;
            let terminalFailure = TerminalFailureState::new();
            let producerTerminalFailure = terminalFailure.clone();
            let mut provider = self.clone();
            let activeParentGeneration = provider.setActiveParent(parent.clone());
            if provider.isCancelled() {
                parent.cancel_streaming();
            }
            let mut ownedParentStream = Some(parent_stream);
            let mut ownedParent = Some(parent);
            let mut ownedProvider = Some(provider);
            let cold_stream = FnStream::new(move |emit| {
                let mut parentStream = ownedParentStream
                    .take()
                    .expect("OpenAI Responses parent stream must only be collected once");
                let parent = ownedParent
                    .take()
                    .expect("OpenAI Responses parent stream must only be collected once");
                let mut provider = ownedProvider
                    .take()
                    .expect("OpenAI Responses parent stream must only be collected once");
                let producerTerminalFailure = producerTerminalFailure.clone();
                Box::pin(async move {
                    parentStream.collect(emit).await;
                    if let Some(error) = parentStream.terminal_failure() {
                        producerTerminalFailure.set(error);
                    }
                    provider.finishActiveParent(activeParentGeneration, &UsageCounts {
                        totalInputTokens: parent.input_token_count()
                            + parent.cached_input_token_count(),
                        actualInputTokens: parent.input_token_count(),
                        cachedInputTokens: parent.cached_input_token_count(),
                        outputTokens: parent.output_token_count(),
                    });
                })
            });
            return Ok(Box::new(operit_model::AiResponseStream::ColdAiResponseStream::new(cold_stream, terminalFailure)));
        }

        let response = super::ProviderHttp::post(&self.responsesApiEndpoint)
            .gateway_binding(self.gatewayBinding.clone())
            .key_getter(self.key_getter.clone(), KeyAuthentication::Bearer)
            .headers(self.headers()?)
            .json(&requestBody)
            .send()
            .await?;

        let status = response.status();
        if !status.is_success() {
            let message = response
                .text()
                .await?;
            return Err(AiServiceError::RequestFailed(format!(
                "{status}: {message}"
            )));
        }

        let jsonResponse: Value = response
            .json()
            .await?;
        let parsed = OpenAIResponsesPayloadAdapter::parse_non_streaming_response(&jsonResponse)?;
        if let Some(usage) = parsed.usage {
            self.apply_usage_counts(&usage);
        }
        if let Some(usageValue) = jsonResponse.get("usage") {
            self.state.lock().expect("OpenAIResponsesProvider state mutex poisoned").reportedUsage =
                super::ProviderUsageNormalizer::openai(usageValue);
            self.apply_extended_usage_counts(&parse_extended_usage_counts(usageValue));
        }

        Ok(response_stream_from_events(parsed.events))
    }
}

fn opt_i64(value: &Value, key: &str) -> Option<i64> {
    value.get(key).and_then(Value::as_i64)
}

/// Adds the official Responses web-search tool declaration once.
pub fn append_web_search_tool(request: &mut Value) {
    let object = request
        .as_object_mut()
        .expect("Responses request must remain a JSON object");
    let tools = object
        .entry("tools".to_string())
        .or_insert_with(|| Value::Array(Vec::new()))
        .as_array_mut()
        .expect("Responses tools must be a JSON array");
    if !tools
        .iter()
        .any(|tool| tool.get("type").and_then(Value::as_str) == Some("web_search"))
    {
        tools.push(json!({"type": "web_search"}));
    }
    object.insert("tool_choice".to_string(), json!("auto"));
}

/// Builds one structured search block from Responses output items and citations.
pub fn build_responses_web_search_chunks(items: &[Value], response: &Value) -> Result<Vec<AiResponseEvent>, AiServiceError> {
    if items.is_empty() { return Ok(Vec::new()); }
    let mut queries = Vec::new();
    let mut sources = Vec::new();
    for item in items {
        if let Some(action) = item.get("action") {
            collect_search_queries(action, &mut queries);
            collect_search_sources(action, &mut sources);
        }
    }
    collect_response_citations(response, &mut sources);
    let mut part = operit_model::MessagePart::MessagePart::status(
        format!("search-{}", uuid::Uuid::new_v4().simple()), 0,
        sources.iter().filter_map(|source| {
            let url = source.get("url")?.as_str()?;
            let title = source.get("title").and_then(Value::as_str).unwrap_or(url);
            Some(format!("[{title}]({url})\n"))
        }).collect(), std::collections::BTreeMap::from([("type".into(), "search".into())]),
    );
    part.providerData.search = Some(MessageSearchResult { queries, sources: decode_metadata(&json!(sources))?, items: decode_metadata(&json!(items))? });
    Ok(vec![AiResponseEvent::Part(part)])
}

/// Reads serialized typed continuation records at the final provider request boundary.
fn provider_metadata(message: &Map<String, Value>, field: &str) -> Vec<Value> {
    message.get("operit_provider_data").and_then(Value::as_array).into_iter().flatten()
        .filter_map(|data| data.get(field).and_then(Value::as_array)).flatten().cloned().collect()
}

/// Collects search query strings from a Responses action object.
fn collect_search_queries(action: &Value, queries: &mut Vec<String>) {
    if let Some(values) = action.get("queries").and_then(Value::as_array) {
        for value in values {
            if let Some(query) = value.as_str() {
                push_unique_string(queries, query);
            }
        }
    }
    if let Some(query) = action.get("query").and_then(Value::as_str) {
        push_unique_string(queries, query);
    }
}

/// Collects structured sources from a Responses search action.
fn collect_search_sources(action: &Value, sources: &mut Vec<Value>) {
    if let Some(values) = action.get("sources").and_then(Value::as_array) {
        for value in values {
            push_unique_source(sources, value);
        }
    }
    if let Some(url) = action.get("url").and_then(Value::as_str) {
        push_unique_source(
            sources,
            &json!({"url": url, "title": action.get("title").and_then(Value::as_str).unwrap_or("")}),
        );
    }
}

/// Collects URL citations from final Responses message content.
fn collect_response_citations(response: &Value, sources: &mut Vec<Value>) {
    let Some(output) = response.get("output").and_then(Value::as_array) else {
        return;
    };
    for item in output {
        let Some(content) = item.get("content").and_then(Value::as_array) else {
            continue;
        };
        for part in content {
            let Some(annotations) = part.get("annotations").and_then(Value::as_array) else {
                continue;
            };
            for annotation in annotations {
                if annotation.get("type").and_then(Value::as_str) == Some("url_citation") {
                    push_unique_source(sources, annotation);
                }
            }
        }
    }
}

/// Appends one non-empty string while retaining response order.
fn push_unique_string(values: &mut Vec<String>, value: &str) {
    let value = value.trim();
    if !value.is_empty() && !values.iter().any(|existing| existing == value) {
        values.push(value.to_string());
    }
}

/// Appends one URL source while retaining response order.
fn push_unique_source(values: &mut Vec<Value>, value: &Value) {
    let Some(url) = value.get("url").and_then(Value::as_str) else {
        return;
    };
    if url.is_empty()
        || values
            .iter()
            .any(|existing| existing.get("url").and_then(Value::as_str) == Some(url))
    {
        return;
    }
    values.push(value.clone());
}

/// Escapes text for XML element content.
fn escape_xml_text(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

/// Escapes text for a quoted XML attribute.
fn escape_xml_attribute(value: &str) -> String {
    escape_xml_text(value)
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
}

#[cfg(test)]
#[path = "../../../../tests/OpenAIResponsesProviderTests.rs"]
mod tests;

#[cfg(test)]
#[path = "../../../../tests/OpenAIResponsesProviderMediaRoleTests.rs"]
mod media_role_tests;
