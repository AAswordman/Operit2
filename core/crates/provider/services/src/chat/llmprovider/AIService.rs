use std::sync::Arc;

use async_trait::async_trait;
use operit_model::ModelConfigData::{ApiProviderType, ResolvedModelConfig};
use operit_model::ModelParameter::{ModelParameter, ParameterCategory, ParameterValueType};
use operit_model::OpenAIModels::ModelOption;
use operit_model::PromptTurn::PromptTurn;
use operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot;
use operit_model::ToolPrompt::ToolPrompt;
pub use operit_model::AiResponseStream::{AiResponseEvent, AiResponseStream, SharedAiResponseStream};
use operit_model::AiResponseStream::{AiResponseState, ColdAiResponseStream, TerminalFailureState};
use operit_model::MessagePart::MessagePartKind;
use operit_util::stream::Stream::{Stream, VecStream};

use super::ThinkingDialect::RequestThinking;

use serde_json::Value;
use thiserror::Error;

/// Resolves the wire protocol used for per-request generation parameters.
pub fn request_protocol(config: &ResolvedModelConfig) -> Result<ApiProviderType, String> {
    match config.apiProviderType {
        ApiProviderType::LOCAL_GATEWAY => super::LocalGatewayTransport::protocol(&config.apiEndpoint),
        _ => Ok(config.apiProviderType.clone()),
    }
}

/// Matches every supported spelling of the same output budget.
pub fn is_output_limit(name: &str) -> bool {
    matches!(name, "max_tokens" | "max_completion_tokens" | "max_output_tokens" | "maxOutputTokens")
}

/// Builds the generation parameter consumed by the selected provider's serializer.
pub fn output_limit_parameter(protocol: &ApiProviderType, tokens: u64) -> ModelParameter<Value> {
    let name = match protocol {
        ApiProviderType::OPENAI => "max_completion_tokens",
        ApiProviderType::OPENAI_RESPONSES
        | ApiProviderType::OPENAI_RESPONSES_GENERIC
        | ApiProviderType::OPENAI_CODEX => "max_output_tokens",
        _ => "max_tokens",
    };
    let mut limit = ModelParameter::new(
        name.into(), "Output token limit".into(), name.into(),
        tokens.into(), tokens.into(), true, ParameterValueType::INT,
    );
    limit.category = ParameterCategory::GENERATION;
    limit
}

/// Keeps transport retries distinct from provider warnings until they reach the UI.
#[derive(Debug, Error)]
pub enum ProviderNotice {
    #[error("{message}，正在进行第 {attempt} 次重试...")]
    Retry { message: String, attempt: i32 },
    #[error("{0}")]
    Warning(String),
}

pub type ProviderNoticeCallback = Arc<dyn Fn(ProviderNotice) + Send + Sync>;

/// Complete request payload passed to an AI provider service.
#[derive(Default)]
pub struct SendMessageRequest {
    pub chat_history: Vec<PromptTurn>,
    pub model_parameters: Vec<ModelParameter<Value>>,
    /// The thinking the request asks for.
    pub thinking: RequestThinking,
    pub stream: bool,
    pub available_tools: Vec<ToolPrompt>,
    pub preserve_think_in_history: bool,
    pub enable_retry: bool,
    pub on_non_fatal_error: Option<ProviderNoticeCallback>,
    pub on_tool_invocation: Option<Arc<dyn Fn(String) + Send + Sync>>,
}

impl SendMessageRequest {
    /// Counts typed thinking passed through as part of a text transcript.
    pub(super) fn markup_thinking_tokens(&self) -> i64 {
        self.chat_history.iter().flat_map(|turn| &turn.parts)
            .filter(|part| part.kind == MessagePartKind::Thinking)
            .map(|part| operit_util::ChatUtils::ChatUtils::estimate_token_count(&part.content))
            .sum()
    }
}

/// Local estimate and message identities from a single serialized model input.
#[derive(Clone, Debug, Default)]
pub struct InputEstimate {
    pub tokens: i64,
    pub thinking: i64,
    pub(crate) prefix: Arc<[u64]>,
}

impl InputEstimate {
    /// Identifies tools and instructions before messages, without keeping a second transcript.
    pub fn new(
        tokens: i64,
        thinking: i64,
        instructions: &Value,
        tools: &Value,
        messages: &[Value],
    ) -> Self {
        use std::hash::{DefaultHasher, Hash, Hasher};
        let prefix = [instructions, tools].into_iter().chain(messages).map(|item| {
            let mut hasher = DefaultHasher::new();
            item.hash(&mut hasher);
            hasher.finish()
        }).collect();
        Self { tokens, thinking, prefix }
    }
}

/// Provider counters: input is the total; cached input is a subset of that total.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TokenCounts {
    pub input: i64,
    pub cached_input: i64,
    pub output: i64,
}

impl TokenCounts {
    /// Counts only reported usage. Missing fields contribute nothing to message totals.
    pub(crate) fn from_reported(usage: Option<&ProviderUsageSnapshot>) -> Self {
        Self {
            input: usage.and_then(|u| u.totalInputTokens).unwrap_or(0),
            cached_input: usage.and_then(|u| u.cachedInputTokens).unwrap_or(0),
            output: usage.and_then(ProviderUsageSnapshot::billed_output_tokens).unwrap_or(0),
        }
    }
}

#[derive(Clone, Debug, Default, PartialEq, Eq)]
pub struct ExtendedTokenCounts {
    pub cache_write_input: i64,
    pub reasoning: i64,
}

/// Extracts optional cache-write and reasoning token counts from OpenAI-style usage payloads.
pub fn parse_extended_usage_counts(usage: &serde_json::Value) -> ExtendedTokenCounts {
    let cache_write_input = usage
        .get("cache_creation_input_tokens")
        .and_then(serde_json::Value::as_i64)
        .or_else(|| {
            usage
                .pointer("/prompt_tokens_details/cache_write_tokens")
                .and_then(serde_json::Value::as_i64)
        })
        .or_else(|| {
            usage
                .pointer("/input_tokens_details/cache_write_tokens")
                .and_then(serde_json::Value::as_i64)
        })
        .or_else(|| {
            let creation = usage.get("cache_creation")?;
            let m5 = creation
                .get("ephemeral_5m_input_tokens")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            let h1 = creation
                .get("ephemeral_1h_input_tokens")
                .and_then(serde_json::Value::as_i64)
                .unwrap_or(0);
            Some((m5 + h1).max(0))
        })
        .unwrap_or(0)
        .max(0);
    let reasoning = usage
        .pointer("/completion_tokens_details/reasoning_tokens")
        .and_then(serde_json::Value::as_i64)
        .or_else(|| {
            usage
                .pointer("/output_tokens_details/reasoning_tokens")
                .and_then(serde_json::Value::as_i64)
        })
        .or_else(|| {
            usage
                .get("reasoning_tokens")
                .and_then(serde_json::Value::as_i64)
        })
        .unwrap_or(0)
        .max(0);
    ExtendedTokenCounts {
        cache_write_input,
        reasoning,
    }
}

/// Error surface shared by all AI provider services.
#[derive(Clone, Debug, PartialEq, Eq, Error)]
pub enum AiServiceError {
    #[error("provider is not implemented: {0}")]
    ProviderNotImplemented(String),
    #[error("request cancelled")]
    RequestCancelled,
    #[error("AI first output timed out after {seconds} seconds")]
    FirstOutputTimeout { seconds: u32 },
    #[error("connection failed: {0}")]
    ConnectionFailed(String),
    #[error("request failed: {0}")]
    RequestFailed(String),
    #[error("chat.context.limit:{0}")]
    ContextLimit(String),
    #[error("Summary model {0} returned no usable summary")]
    EmptySummary(String),
    #[error("token calculation failed: {0}")]
    TokenCalculationFailed(String),
}

impl AiServiceError {
    /// Restore the structured limit code across the text-only stream failure boundary.
    fn streamFailure(message: String) -> Self {
        match message.strip_prefix("chat.context.limit:") {
            Some(limit) if limit.is_empty() || limit.parse::<u64>().is_ok() => Self::ContextLimit(limit.into()),
            _ => Self::RequestFailed(message),
        }
    }
}

/// Creates a closed semantic response from decoded provider events.
pub fn response_stream_from_events(events: Vec<AiResponseEvent>) -> Box<dyn AiResponseStream> {
    Box::new(ColdAiResponseStream::new(VecStream::new(events), TerminalFailureState::new()))
}

/// Creates literal text output at a provider boundary.
pub fn response_stream_from_chunks(chunks: Vec<String>) -> Box<dyn AiResponseStream> {
    response_stream_from_events(chunks.into_iter().map(AiResponseEvent::text).collect())
}

/// Creates an empty closed response stream.
pub fn empty_response_stream() -> Box<dyn AiResponseStream> {
    response_stream_from_events(Vec::new())
}

/// Projects accepted assistant text for text-only consumers such as titles and summaries.
pub async fn collect_response_text(stream: Box<dyn AiResponseStream>) -> Result<String, AiServiceError> {
    collect_response_text_observed(stream, None, || {}).await
}

/// Mirrors accepted Markdown and retry boundaries without exposing reasoning to text-only consumers.
pub async fn collect_response_text_observed(
    mut stream: Box<dyn AiResponseStream>,
    preview: Option<&SharedAiResponseStream>,
    mut on_first_text: impl FnMut(),
) -> Result<String, AiServiceError> {
    let mut state = AiResponseState::default();
    let mut failure = None;
    let mut reported = false;
    stream.collect(&mut |event| {
        if !reported && matches!(&event, AiResponseEvent::Text { text, .. } | AiResponseEvent::TextDelta { text, .. } if !text.is_empty()) {
            reported = true;
            on_first_text();
        }
        if failure.is_some() { return; }
        failure = state.apply(&event).err();
        if let (Some(preview), None) = (preview, &failure) {
            match &event {
                AiResponseEvent::Text { kind: MessagePartKind::Markdown, .. }
                | AiResponseEvent::TextDelta { kind: MessagePartKind::Markdown, .. }
                | AiResponseEvent::Checkpoint(_) | AiResponseEvent::Restore(_)
                | AiResponseEvent::RoundCommitted => preview.emit(event),
                AiResponseEvent::Part(part) if part.kind == MessagePartKind::Markdown => preview.emit(event),
                _ => {}
            }
        }
    }).await;
    if let Some(error) = stream.terminal_failure().or(failure) { return Err(AiServiceError::streamFailure(error)); }
    if state.parts().iter().any(|part| part.kind == MessagePartKind::ToolCall) {
        return Err(AiServiceError::RequestFailed("Text-only response attempted to call a tool".into()));
    }
    Ok(state.parts().iter().filter(|part| part.kind == MessagePartKind::Markdown).map(|part| part.content.as_str()).collect())
}

/// Rejects failed producers before interpreting a response as a completed model round.
pub fn ensure_response_completed(stream: &dyn AiResponseStream) -> Result<(), AiServiceError> {
    match stream.terminal_failure() {
        Some(error) => Err(AiServiceError::streamFailure(error)),
        None => Ok(()),
    }
}

/// Converts provider errors into user-facing retry status text.
pub fn retry_error_text(error: &AiServiceError) -> String {
    if let AiServiceError::FirstOutputTimeout { seconds } = error {
        return format!("AI 首字等待超过 {seconds} 秒");
    }
    let message = error.to_string();
    let lower = message.to_ascii_lowercase();
    if lower.contains("timeout") || lower.contains("timed out") {
        "连接超时".to_string()
    } else if lower.contains("dns")
        || lower.contains("resolve")
        || lower.contains("unknown host")
        || lower.contains("failed to lookup address")
    {
        "无法解析主机".to_string()
    } else {
        match error {
            AiServiceError::ConnectionFailed(value) if value.trim().is_empty() => {
                "网络中断".to_string()
            }
            AiServiceError::ConnectionFailed(value) => value.clone(),
            AiServiceError::RequestFailed(value) if value.trim().is_empty() => {
                "网络中断".to_string()
            }
            AiServiceError::RequestFailed(value) => value.clone(),
            AiServiceError::RequestCancelled => "请求已取消".to_string(),
            _ => message,
        }
    }
}

/// Captures the provider failure and its one-based attempt without formatting UI text.
pub fn retry_message(error_text: &str, retry_number: i32) -> ProviderNotice {
    ProviderNotice::Retry { message: error_text.into(), attempt: retry_number }
}

/// Common async interface implemented by every model provider.
#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
pub trait AIService: Send + Sync {
    /// Configures built-in HTTP providers; local and plugin services own their transport.
    fn set_http_options(&mut self, _options: operit_model::ModelConfigData::ProviderHttpOptions) {}

    /// Returns only provider-reported usage for this request, independently of live estimates.
    fn reported_token_usage(&self) -> Option<ProviderUsageSnapshot> {
        None
    }

    /// Returns the accumulated total input token count, including cached input.
    fn input_token_count(&self) -> i64 {
        0
    }

    /// Returns the accumulated cached input token count.
    fn cached_input_token_count(&self) -> i64 {
        0
    }

    /// Returns the accumulated output token count.
    fn output_token_count(&self) -> i64 {
        0
    }

    /// Returns cache-write input tokens reported by the provider when available.
    fn cache_write_input_token_count(&self) -> i64 {
        0
    }

    /// Returns reasoning tokens reported by the provider when available.
    fn reasoning_token_count(&self) -> i64 {
        0
    }

    /// Returns the provider/model identifier used in diagnostics.
    fn provider_model(&self) -> String {
        "UNKNOWN:unknown".to_string()
    }

    /// Resets token counters maintained by the service.
    fn reset_token_counts(&mut self) {}

    /// Cancels active streaming work owned by the service.
    fn cancel_streaming(&mut self) {}

    /// Lists models available from the provider.
    async fn get_models_list(&self) -> Result<Vec<ModelOption>, AiServiceError> {
        Err(AiServiceError::ProviderNotImplemented(
            self.provider_model(),
        ))
    }

    /// Returns whether this concrete provider uses a model-authored text tool protocol.
    fn uses_text_tool_protocol(&self) -> bool { false }

    /// Exposes an immutable admission policy, if this service is rate limited.
    fn request_limits(&self) -> Option<Arc<super::RateLimitedAIService::RequestLimits>> { None }

    /// Accepts a request whose admission was obtained before taking a shared service lock.
    async fn send_admitted_message(
        &mut self,
        request: SendMessageRequest,
        _admission: Option<super::RateLimitedAIService::RequestAdmission>,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        self.send_message(request).await
    }

    /// Sends a request and normalizes model-authored tool markup only inside AIService.
    async fn send_message(&mut self, mut request: SendMessageRequest) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        super::ProviderResponse::prepare_history(&mut request.chat_history);
        super::ProviderResponse::validate_history(&request.chat_history)?;
        let text_protocol = self.uses_text_tool_protocol();
        let tools = request.available_tools.clone();
        let stream = super::ProviderResponse::scope_response(self.send_provider_message(request).await?);
        if text_protocol {
            Ok(super::ProviderResponse::normalize_text_protocol(stream, tools))
        } else {
            Ok(stream)
        }
    }

    /// Decodes the vendor protocol into semantic events before exposing provider output.
    async fn send_provider_message(
        &mut self,
        _request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        Err(AiServiceError::ProviderNotImplemented(
            self.provider_model(),
        ))
    }

    /// Checks whether the provider can be reached with the current configuration.
    async fn test_connection(&self) -> Result<String, AiServiceError> {
        Err(AiServiceError::ProviderNotImplemented(
            self.provider_model(),
        ))
    }

    /// Projects the same request used for sending, without changing live counters.
    async fn estimate_input(&self, _request: &SendMessageRequest) -> Result<InputEstimate, AiServiceError> {
        Err(AiServiceError::ProviderNotImplemented(self.provider_model()))
    }

    /// Estimates a standalone prompt with no generation options.
    async fn calculate_input_tokens(
        &self,
        chat_history: &[PromptTurn],
        available_tools: &[ToolPrompt],
    ) -> Result<i64, AiServiceError> {
        let request = SendMessageRequest {
            chat_history: chat_history.to_vec(),
            available_tools: available_tools.to_vec(),
            ..Default::default()
        };
        Ok(self.estimate_input(&request).await?.tokens)
    }

    /// Releases provider resources held by the service.
    fn release(&mut self) {}
}
