use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};

use async_trait::async_trait;
use serde_json::Value;

use crate::chat::EnhancedAIService::MessageCancellationToken;
use crate::chat::llmprovider::AIService::{
    AIService, AiServiceError, SendMessageRequest, SharedAiResponseStream,
};
use crate::runtime_support::{ProviderRuntimeContext, ProviderToolPkgAiProviderRegistration};
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_model::ModelConfigData::ResolvedModelConfig;
use operit_model::ModelConfigData::{ModelCapabilities, ModelContextSpec, ModelListedSpec};
use operit_model::ModelThinking::{ModelThinkingSpec, ThinkingLevel};
use operit_model::OpenAIModels::ModelOption;
use operit_model::PromptTurn::PromptTurn;
use operit_model::ToolPrompt::ToolPrompt;
use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::{
    TOOLPKG_EVENT_AI_PROVIDER_CALCULATE_INPUT_TOKENS, TOOLPKG_EVENT_AI_PROVIDER_LIST_MODELS,
    TOOLPKG_EVENT_AI_PROVIDER_SEND_MESSAGE, TOOLPKG_EVENT_AI_PROVIDER_TEST_CONNECTION,
};
use operit_util::ChatMarkupRegex::ChatMarkupRegex;
use operit_util::stream::HotStream::mutable_shared_stream;
use operit_model::AiResponseStream::{AiResponseStream, AiResponseEvent};

#[derive(Clone)]
pub struct ToolPkgJsAiProviderService {
    config: ResolvedModelConfig,
    provider: ProviderToolPkgAiProviderRegistration,
    tokenCounts: Arc<Mutex<ToolPkgProviderTokenCounts>>,
    cancellation: MessageCancellationToken,
    executionChatId: String,
    providerRuntimeContextKey: String,
    runtimeContext: ProviderRuntimeContext,
    keyGetter: super::ApiKeyProvider::KeyGetter,
}

#[derive(Clone, Debug, Default)]
struct ToolPkgProviderTokenCounts {
    reportedUsageFields: serde_json::Map<String, Value>,
    reportedUsage: Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot>,
    input: i64,
    cachedInput: i64,
    output: i64,
}

/// Collects calls by request-local index until the provider hook completes.
#[derive(Default)]
struct ToolPkgToolCallStreamState {
    calls: BTreeMap<i64, ToolPkgToolCallAccumulator>,
    progress: Vec<AiResponseEvent>,
}

#[derive(Default)]
struct ToolPkgToolCallAccumulator {
    id: String,
    name: String,
    arguments: String,
    complete: bool,
    published: bool,
}

#[derive(Clone, Copy)]
enum ToolPkgToolCallUpdate {
    Intermediate { done: bool },
    Complete,
}

impl ToolPkgJsAiProviderService {
    /// Creates a ToolPkg-backed provider bound to one provider runtime context.
    pub fn new(
        config: ResolvedModelConfig,
        provider: ProviderToolPkgAiProviderRegistration,
        runtimeContext: ProviderRuntimeContext,
        keyGetter: super::ApiKeyProvider::KeyGetter,
    ) -> Self {
        let normalizedProviderId = provider.providerId.trim().to_ascii_lowercase();
        Self {
            executionChatId: format!(
                "toolpkg-ai-provider:{}:{}",
                provider.providerId,
                operit_host_api::TimeUtils::currentTimeMillis()
            ),
            providerRuntimeContextKey: format!(
                "toolpkg_provider:{}:{}",
                provider.containerPackageName, normalizedProviderId
            ),
            config,
            provider,
            tokenCounts: Arc::new(Mutex::new(ToolPkgProviderTokenCounts::default())),
            cancellation: MessageCancellationToken::default(),
            runtimeContext,
            keyGetter,
        }
    }

    #[allow(non_snake_case)]
    async fn invokeProviderFunction(
        &self,
        functionName: &str,
        functionSource: Option<&str>,
        event: &str,
        eventPayload: Value,
        onIntermediateResult: Option<Arc<dyn Fn(String) + Send + Sync>>,
    ) -> Result<Value, AiServiceError> {
        let mut payload = eventPayload;
        let credential = self
            .runtimeContext
            .support()
            .toolPkgProviderCredential(
                &self.config.apiProviderTypeId,
                &self.config.providerId,
                &self.config.apiEndpoint,
            )
            .await
            .map_err(AiServiceError::RequestFailed)?;
        let apiKey = match credential {
            None => self
                .keyGetter
                .acquire()
                .map_err(AiServiceError::RequestFailed)?,
            Some(token) => token,
        };
        payload["config"]["apiKey"] = Value::String(apiKey);
        // The signed-in facts (auth method, account label, plugin data) travel beside the
        // token so a plugin can address the vendor as the account it signed in as.
        let auth = self
            .runtimeContext
            .support()
            .toolPkgProviderAuthContext(
                &self.config.apiProviderTypeId,
                &self.config.providerId,
                &self.config.apiEndpoint,
            )
            .await
            .map_err(AiServiceError::RequestFailed)?;
        if let (Some(auth), Value::Object(object)) = (auth, &mut payload) {
            object.insert(
                "auth".to_string(),
                serde_json::json!({
                    "authMethodId": auth.authMethodId,
                    "accountLabel": auth.accountLabel,
                    "pluginData": auth.pluginData,
                }),
            );
        }
        if let Value::Object(object) = &mut payload {
            object.insert(
                "chatId".to_string(),
                Value::String(self.executionChatId.clone()),
            );
        }
        let sourceKey = format!("{}:{}", self.provider.providerId, event);
        let raw = self
            .runtimeContext
            .support()
            .runToolPkgAiProviderHook(
                &self.provider.containerPackageName,
                functionName,
                functionSource,
                event,
                None,
                Some(sourceKey),
                payload,
                Some(self.providerRuntimeContextKey.clone()),
                Some("provider".to_string()),
                onIntermediateResult,
            )
            .await
            .map_err(AiServiceError::RequestFailed)?;
        self.runtimeContext
            .support()
            .decodeToolPkgHookResult(raw)
            .ok_or_else(|| {
                AiServiceError::RequestFailed("ToolPkg AI provider call returned null".to_string())
            })
    }

    #[allow(non_snake_case)]
    fn buildBasePayload(&self) -> Value {
        serde_json::json!({
            "providerId": self.provider.providerId,
            "providerDisplayName": self.provider.displayName,
            "providerDescription": self.provider.description,
            "config": self.serializeModelConfig(),
        })
    }

    #[allow(non_snake_case)]
    fn serializeModelConfig(&self) -> Value {
        serde_json::json!({
            "providerId": self.config.providerId,
            "providerName": self.config.providerName,
            "modelId": self.config.modelId,
            "modelName": self.config.modelId,
            "apiProviderType": self.config.apiProviderTypeId,
            "apiProviderTypeId": self.config.apiProviderTypeId,
            "apiEndpoint": self.config.apiEndpoint,
            "customHeaders": decodeJsonObjectString(&self.config.customHeaders),
            "modelParameters": self.config.parameters,
            "enableDirectImageProcessing": self.config.capabilities.directImage,
            "enableDirectAudioProcessing": self.config.capabilities.directAudio,
            "enableDirectVideoProcessing": self.config.capabilities.directVideo,
            "builtinTools": self.config.builtinTools,
            "enableToolCall": self.config.capabilities.toolCall,
            "requestLimitPerMinute": self.config.requestLimitPerMinute,
            "maxConcurrentRequests": self.config.maxConcurrentRequests,
            "locale": Value::Null,
        })
    }

    #[allow(non_snake_case)]
    /// Applies provider usage while holding the counters once.
    fn applyUsage(&self, decoded: &Value) {
        applyTokenUsage(&self.tokenCounts, decoded);
    }

    #[allow(non_snake_case)]
    fn ensureNoFatalError(&self, decoded: &Value) -> Result<(), AiServiceError> {
        if let Value::Object(object) = decoded {
            let success = object
                .get("success")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if !success {
                let message = object
                    .get("error")
                    .and_then(Value::as_str)
                    .filter(|value| !value.trim().is_empty())
                    .unwrap_or("ToolPkg AI provider call failed");
                return Err(AiServiceError::RequestFailed(message.to_string()));
            }
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    async fn runSendMessageHook(
        &self,
        payload: Value,
        request: &SendMessageRequest,
        producer: &SharedAiResponseStream,
    ) -> Result<(), AiServiceError> {
        let has_intermediate_text_chunk = Arc::new(Mutex::new(false));
        let has_intermediate_text_chunk_for_callback = has_intermediate_text_chunk.clone();
        let token_counts = self.tokenCounts.clone();
        let on_non_fatal_error = request.on_non_fatal_error.clone();
        let on_tool_invocation = request.on_tool_invocation.clone();
        let enable_tool_call = self.config.capabilities.toolCall;
        let runtime_support = self.runtimeContext.shared_support();
        let stream_for_intermediate = producer.clone();
        let tool_call_state = Arc::new(Mutex::new(ToolPkgToolCallStreamState::default()));
        let tool_call_state_for_callback = tool_call_state.clone();
        let decoded = self
            .invokeProviderFunction(
                &self.provider.sendMessageFunctionName,
                self.provider.sendMessageFunctionSource.as_deref(),
                TOOLPKG_EVENT_AI_PROVIDER_SEND_MESSAGE,
                payload,
                Some(Arc::new(move |raw| {
                    let Some(decoded) = runtime_support.decodeToolPkgHookResult(Some(raw)) else {
                        return;
                    };
                    applyTokenUsage(&token_counts, &decoded);
                    if let Some(error) = extractNonFatalError(&decoded) {
                        if let Some(callback) = &on_non_fatal_error {
                            callback(error);
                        }
                    }
                    for chunk in extractMessageChunks(&decoded) {
                        if !chunk.is_empty() {
                            *has_intermediate_text_chunk_for_callback
                                .lock()
                                .expect("intermediate chunk mutex poisoned") = true;
                            stream_for_intermediate.emit(AiResponseEvent::text(chunk));
                        }
                    }
                    if enable_tool_call {
                        let mut state = tool_call_state_for_callback.lock().expect("ToolPkg tool-call mutex poisoned");
                        state.record_intermediate(&decoded, on_tool_invocation.as_ref());
                        for event in state.progress.drain(..) { stream_for_intermediate.emit(event); }
                    }
                })),
            )
            .await?;
        self.ensureNoFatalError(&decoded)?;
        self.applyUsage(&decoded);
        if let Some(error) = extractNonFatalError(&decoded) {
            if let Some(callback) = &request.on_non_fatal_error {
                callback(error);
            }
        }
        if !*has_intermediate_text_chunk
            .lock()
            .expect("intermediate chunk mutex poisoned")
        {
            for chunk in extractMessageChunks(&decoded) {
                if !chunk.is_empty() {
                    producer.emit(AiResponseEvent::text(chunk));
                }
            }
        }
        if enable_tool_call {
            let mut state = std::mem::take(
                &mut *tool_call_state
                    .lock()
                    .expect("ToolPkg tool-call mutex poisoned"),
            );
            state.record_complete_calls(
                &extractFinalToolCalls(&decoded),
                request.on_tool_invocation.as_ref(),
            );
            for event in state.into_events()? { producer.emit(event); }
        }
        Ok(())
    }
}

impl ToolPkgToolCallStreamState {
    fn record_intermediate(
        &mut self,
        decoded: &Value,
        on_tool_invocation: Option<&Arc<dyn Fn(String) + Send + Sync>>,
    ) {
        if let Some(tool_call) = decoded.get("toolCall") {
            let done = decoded.get("toolCallDone").and_then(Value::as_bool) == Some(true);
            self.record_call(
                tool_call,
                0,
                ToolPkgToolCallUpdate::Intermediate { done },
                on_tool_invocation,
            );
        }
        if let Some(Value::Array(tool_calls)) = decoded.get("toolCalls") {
            self.record_complete_calls(tool_calls, on_tool_invocation);
        }
        if decoded.get("toolCallsDone").and_then(Value::as_bool) == Some(true) {
            for call in self.calls.values_mut() {
                call.complete = true;
            }
        }
    }

    fn record_complete_calls(
        &mut self,
        tool_calls: &[Value],
        on_tool_invocation: Option<&Arc<dyn Fn(String) + Send + Sync>>,
    ) {
        for (position, tool_call) in tool_calls.iter().enumerate() {
            self.record_call(
                tool_call,
                position as i64,
                ToolPkgToolCallUpdate::Complete,
                on_tool_invocation,
            );
        }
    }

    fn record_call(
        &mut self,
        raw: &Value,
        position: i64,
        update: ToolPkgToolCallUpdate,
        on_tool_invocation: Option<&Arc<dyn Fn(String) + Send + Sync>>,
    ) {
        let index = raw
            .get("index")
            .and_then(Value::as_i64)
            .unwrap_or(position);
        let function = raw.get("function");
        let call = self.calls.entry(index).or_default();
        if let Some(id) = raw.get("id").and_then(Value::as_str) { call.id = id.into(); }
        if call.id.is_empty() { call.id = format!("plugin-call-{}", uuid::Uuid::new_v4().simple()); }
        if let Some(name) = function
            .and_then(|function| function.get("name"))
            .and_then(Value::as_str)
            .or_else(|| raw.get("name").and_then(Value::as_str))
            .filter(|name| !name.is_empty())
        {
            let first_name = call.name.is_empty();
            name.clone_into(&mut call.name);
            if first_name {
                if let Some(callback) = on_tool_invocation {
                    callback(call.name.clone());
                }
            }
        }
        let snapshot = function.and_then(|function| function.get("arguments"));
        let delta = raw.get("argumentsDelta").and_then(Value::as_str);
        if let Some(arguments) = snapshot {
            call.arguments = match arguments { Value::String(arguments) => arguments.clone(), arguments => arguments.to_string() };
        } else if let Some(delta) = delta { call.arguments.push_str(delta); }
        let partId = format!("plugin-tool-{index}");
        if !call.published || snapshot.is_some() {
            let mut part = operit_model::MessagePart::MessagePart::new(partId, index as i32, operit_model::MessagePart::MessagePartKind::ToolCall, call.arguments.clone());
            part.toolCallId = Some(call.id.clone());
            part.toolName = (!call.name.is_empty()).then(|| call.name.clone());
            part.incomplete = true;
            self.progress.push(AiResponseEvent::Part(part));
            call.published = true;
        } else if let Some(delta) = delta {
            self.progress.push(AiResponseEvent::TextDelta { partId, kind: operit_model::MessagePart::MessagePartKind::ToolCall, text: delta.into() });
        }
        call.complete |= matches!(
            update,
            ToolPkgToolCallUpdate::Intermediate { done: true } | ToolPkgToolCallUpdate::Complete
        );
    }

    /// Publishes valid calls or retains incomplete payloads without parsing them as successful calls.
    fn into_events(self) -> Result<Vec<AiResponseEvent>, AiServiceError> {
        self.calls.into_iter().map(|(index, call)| {
            let raw = Value::String(call.arguments.clone());
            let mut event = super::ProviderResponse::received_tool_call(&call.id, &call.name, Some(&raw));
            if let AiResponseEvent::Part(part) = &mut event {
                part.partId = format!("plugin-tool-{index}");
                if !call.complete { part.incomplete = true; part.content = call.arguments; }
            }
            Ok(event)
        }).collect()
    }

}

fn extractFinalToolCalls(decoded: &Value) -> Vec<Value> {
    let Some(object) = decoded.as_object() else {
        return Vec::new();
    };
    if let Some(Value::Array(values)) = object.get("toolCalls").or_else(|| object.get("tool_calls")) {
        return values.clone();
    }
    let Some(message) = object
        .get("choices")
        .and_then(Value::as_array)
        .and_then(|choices| choices.first())
        .and_then(|choice| choice.get("message"))
    else {
        return Vec::new();
    };
    if let Some(Value::Array(values)) = message.get("tool_calls") {
        return values.clone();
    }
    if let Some(function_call) = message.get("function_call") {
        return vec![serde_json::json!({"index": 0, "function": function_call})];
    }
    Vec::new()
}

fn escape_xml(value: &str) -> String {
    value
        .replace('&', "&amp;")
        .replace('"', "&quot;")
        .replace('\'', "&apos;")
        .replace('<', "&lt;")
        .replace('>', "&gt;")
}

#[cfg_attr(not(target_arch = "wasm32"), async_trait)]
#[cfg_attr(target_arch = "wasm32", async_trait(?Send))]
impl AIService for ToolPkgJsAiProviderService {
    /// Returns only counters explicitly reported by the ToolPkg provider.
    fn reported_token_usage(&self) -> Option<operit_model::ProviderUsageSnapshot::ProviderUsageSnapshot> {
        self.tokenCounts.lock().expect("token mutex poisoned").reportedUsage.clone()
    }

    fn input_token_count(&self) -> i64 {
        self.tokenCounts.lock().expect("token mutex poisoned").input
    }

    fn cached_input_token_count(&self) -> i64 {
        self.tokenCounts
            .lock()
            .expect("token mutex poisoned")
            .cachedInput
    }

    fn output_token_count(&self) -> i64 {
        self.tokenCounts
            .lock()
            .expect("token mutex poisoned")
            .output
    }

    fn provider_model(&self) -> String {
        // Usage attribution resolves the persisted provider type id, not the display name.
        format!("{}:{}", self.config.apiProviderTypeId, self.config.modelId)
    }

    fn reset_token_counts(&mut self) {
        *self.tokenCounts.lock().expect("token mutex poisoned") =
            ToolPkgProviderTokenCounts::default();
    }

    /// Cancels the current hook without changing the gate held by an older worker.
    fn cancel_streaming(&mut self) {
        self.cancellation.cancel();
    }

    async fn get_models_list(&self) -> Result<Vec<ModelOption>, AiServiceError> {
        let decoded = self
            .invokeProviderFunction(
                &self.provider.listModelsFunctionName,
                self.provider.listModelsFunctionSource.as_deref(),
                TOOLPKG_EVENT_AI_PROVIDER_LIST_MODELS,
                self.buildBasePayload(),
                None,
            )
            .await?;
        self.ensureNoFatalError(&decoded)?;
        Ok(parseModelOptions(&decoded))
    }

    /// Returns immediately while the Host runs a separately cancellable plugin request.
    /// Parses model-authored tool markup only for plugins configured for text tools.
    fn uses_text_tool_protocol(&self) -> bool { !self.config.capabilities.toolCall }

    async fn send_provider_message(
        &mut self,
        request: SendMessageRequest,
    ) -> Result<Box<dyn AiResponseStream>, AiServiceError> {
        let mut payload = self.buildBasePayload();
        if let Value::Object(object) = &mut payload {
            object.insert(
                "chatHistory".to_string(),
                Value::Array(
                    request
                        .chat_history
                        .iter()
                        .map(serializePromptTurn)
                        .collect(),
                ),
            );
            object.insert(
                "modelParameters".to_string(),
                Value::Array(
                    request
                        .model_parameters
                        .iter()
                        .map(|parameter| serde_json::to_value(parameter).unwrap_or(Value::Null))
                        .collect(),
                ),
            );
            object.insert(
                "availableTools".to_string(),
                Value::Array(
                    request
                        .available_tools
                        .iter()
                        .map(serializeToolPrompt)
                        .collect(),
                ),
            );
            object.insert(
                "enableThinking".to_string(),
                Value::Bool(request.thinking.is_on()),
            );
            object.insert("stream".to_string(), Value::Bool(request.stream));
            object.insert(
                "preserveThinkInHistory".to_string(),
                Value::Bool(request.preserve_think_in_history),
            );
            object.insert("enableRetry".to_string(), Value::Bool(request.enable_retry));
        }
        // Background the hook so the service lock frees immediately and cancel_streaming can interrupt it.
        let output = SharedAiResponseStream::new();
        let producer = output.clone();
        self.cancellation = MessageCancellationToken::default();
        let provider = self.clone();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "toolpkg-ai-provider-response-stream",
                Box::new(move || {
                    Box::pin(async move {
                        match provider.cancellation.runUntilCancelled(
                            provider.runSendMessageHook(payload, &request, &producer),
                        ).await {
                            Some(Ok(())) => {},
                            Some(Err(error)) => producer.set_terminal_failure(error.to_string()),
                            None => producer.set_terminal_failure(AiServiceError::RequestCancelled.to_string()),
                        }
                        producer.close();
                    })
                }),
            )
            .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
        Ok(Box::new(output))
    }

    async fn test_connection(&self) -> Result<String, AiServiceError> {
        let decoded = self
            .invokeProviderFunction(
                &self.provider.testConnectionFunctionName,
                self.provider.testConnectionFunctionSource.as_deref(),
                TOOLPKG_EVENT_AI_PROVIDER_TEST_CONNECTION,
                self.buildBasePayload(),
                None,
            )
            .await?;
        self.ensureNoFatalError(&decoded)?;
        parseConnectionMessage(&decoded)
    }

    async fn calculate_input_tokens(
        &self,
        chat_history: &[PromptTurn],
        available_tools: &[ToolPrompt],
    ) -> Result<i64, AiServiceError> {
        let mut payload = self.buildBasePayload();
        if let Value::Object(object) = &mut payload {
            object.insert(
                "chatHistory".to_string(),
                Value::Array(chat_history.iter().map(serializePromptTurn).collect()),
            );
            object.insert(
                "availableTools".to_string(),
                Value::Array(available_tools.iter().map(serializeToolPrompt).collect()),
            );
        }
        let decoded = self
            .invokeProviderFunction(
                &self.provider.calculateInputTokensFunctionName,
                self.provider.calculateInputTokensFunctionSource.as_deref(),
                TOOLPKG_EVENT_AI_PROVIDER_CALCULATE_INPUT_TOKENS,
                payload,
                None,
            )
            .await?;
        self.ensureNoFatalError(&decoded)?;
        parseTokenCount(&decoded)
    }

    fn release(&mut self) {}
}

#[allow(non_snake_case)]
fn serializePromptTurn(turn: &PromptTurn) -> Value {
    serde_json::json!({
        "kind": turn.kind,
        "content": turn.content,
        "parts": turn.parts,
        "toolName": turn.tool_name,
        "metadata": turn.metadata,
    })
}

#[allow(non_snake_case)]
fn serializeToolPrompt(tool: &ToolPrompt) -> Value {
    serde_json::json!({
        "name": tool.name,
        "description": tool.description,
        "parameters": tool.parameters,
        "parametersStructured": tool.parametersStructured,
        "details": tool.details,
        "notes": tool.notes,
    })
}

#[allow(non_snake_case)]
fn parseModelOptions(decoded: &Value) -> Vec<ModelOption> {
    let items = match decoded {
        Value::Object(object) => object.get("models").unwrap_or(decoded),
        _ => decoded,
    };
    match items {
        Value::Array(values) => values.iter().filter_map(parseModelOption).collect(),
        value => parseModelOption(value).into_iter().collect(),
    }
}

#[allow(non_snake_case)]
fn parseModelOption(raw: &Value) -> Option<ModelOption> {
    match raw {
        Value::String(value) => {
            let id = value.trim();
            if id.is_empty() {
                None
            } else {
                Some(ModelOption {
                    id: id.to_string(),
                    name: id.to_string(),
                    listed: ModelListedSpec::default(),
                })
            }
        }
        Value::Object(object) => {
            let id = object
                .get("id")
                .and_then(Value::as_str)
                .or_else(|| object.get("name").and_then(Value::as_str))
                .or_else(|| object.get("model").and_then(Value::as_str))
                .unwrap_or_default()
                .trim()
                .to_string();
            if id.is_empty() {
                None
            } else {
                let name = object
                    .get("name")
                    .and_then(Value::as_str)
                    .or_else(|| object.get("displayName").and_then(Value::as_str))
                    .or_else(|| object.get("title").and_then(Value::as_str))
                    .unwrap_or(&id)
                    .trim()
                    .to_string();
                Some(ModelOption { id, name, listed: listedSpec(object) })
            }
        }
        _ => None,
    }
}

/// Reads what a plugin's model list says of one model, as Operit's listed spec.
///
/// The spec is what the vendor serves the model with: context and output windows, whether it
/// reads images and calls tools, the efforts it takes, and the multiple of the plan's credits
/// a request costs (0: the plan serves it free). Numbers may come as JSON strings.
#[allow(non_snake_case)]
fn listedSpec(object: &serde_json::Map<String, Value>) -> ModelListedSpec {
    let number = |name: &str| -> Option<f64> {
        match object.get(name) {
            None | Some(Value::Null) => None,
            Some(Value::Number(number)) => number.as_f64().filter(|value| value.is_finite()),
            // Vendors show a credit multiple as "x0.03", or counts as quoted numbers.
            Some(Value::String(text)) => text
                .trim()
                .trim_start_matches(|c: char| c == 'x' || c == 'X')
                .parse::<f64>()
                .ok()
                .filter(|value| value.is_finite()),
            Some(_) => None,
        }
    };
    let listed = object
        .get("capabilities")
        .and_then(Value::as_object)
        .cloned()
        .unwrap_or_default();
    let flag = |name: &str| listed.get(name).and_then(Value::as_bool);
    let capabilities = ModelCapabilities {
        directImage: flag("imageInput").unwrap_or(false),
        directAudio: false,
        directVideo: false,
        toolCall: flag("toolCall").unwrap_or(false),
    };
    let capabilities_listed = flag("imageInput").is_some() || flag("toolCall").is_some();
    let efforts = object
        .get("efforts")
        .and_then(Value::as_array)
        .map(|values| {
            let mut levels: Vec<ThinkingLevel> = values
                .iter()
                .filter_map(|value| value.as_str().and_then(ThinkingLevel::fromEffort))
                .filter(|level| *level != ThinkingLevel::Off)
                .collect();
            levels.sort_by_key(|level| level.rank());
            levels.dedup();
            levels
        });
    let thinking = efforts.map(|efforts| ModelThinkingSpec {
        supported: !efforts.is_empty(),
        toggle: object
            .get("canDisableThinking")
            .and_then(Value::as_bool)
            .unwrap_or(false),
        efforts,
        budget: None,
    });
    let context = number("contextTokens")
        .filter(|tokens| *tokens > 0.0)
        .map(|tokens| ModelContextSpec { maxContextTokens: tokens.min(i32::MAX as f64) as i32 });
    ModelListedSpec {
        pricing: None,
        context,
        capabilities: capabilities_listed.then_some(capabilities),
        supportsStructuredTools: flag("toolCall"),
        maxOutputTokens: number("outputTokens")
            .filter(|tokens| *tokens > 0.0)
            .map(|tokens| tokens.min(i32::MAX as f64) as i32),
        thinking,
        creditRate: number("creditRate").filter(|rate| *rate >= 0.0),
        name: listedName(object),
    }
}

/// The name a plugin's model list gives a model, when it is a name: `name`, `displayName` or
/// `title`, other than the id. Operit's labels show it in place of the formatted id, since
/// a vendor's keys (`qmodel_38max`) are not what its users read (`Qwen3.8-Max`).
fn listedName(object: &serde_json::Map<String, Value>) -> Option<String> {
    let id = object
        .get("id")
        .and_then(Value::as_str)
        .unwrap_or_default()
        .trim();
    object
        .get("name")
        .and_then(Value::as_str)
        .or_else(|| object.get("displayName").and_then(Value::as_str))
        .or_else(|| object.get("title").and_then(Value::as_str))
        .map(str::trim)
        .filter(|name| !name.is_empty() && *name != id)
        .map(str::to_string)
}

#[allow(non_snake_case)]
fn parseConnectionMessage(decoded: &Value) -> Result<String, AiServiceError> {
    match decoded {
        Value::String(value) => Ok(nonBlankOr(value, "Connection successful")),
        Value::Bool(true) => Ok("Connection successful".to_string()),
        Value::Bool(false) => Err(AiServiceError::ConnectionFailed(
            "Connection failed".to_string(),
        )),
        Value::Object(object) => {
            let success = object
                .get("success")
                .and_then(Value::as_bool)
                .unwrap_or(true);
            if !success {
                let message = object
                    .get("error")
                    .and_then(Value::as_str)
                    .unwrap_or("Connection failed");
                return Err(AiServiceError::ConnectionFailed(message.to_string()));
            }
            Ok(object
                .get("message")
                .and_then(Value::as_str)
                .map(|value| nonBlankOr(value, "Connection successful"))
                .unwrap_or_else(|| "Connection successful".to_string()))
        }
        _ => Ok("Connection successful".to_string()),
    }
}

#[allow(non_snake_case)]
fn parseTokenCount(decoded: &Value) -> Result<i64, AiServiceError> {
    match decoded {
        Value::Number(value) => value.as_i64().ok_or_else(|| {
            AiServiceError::TokenCalculationFailed("Invalid token count result".to_string())
        }),
        Value::String(value) => value.trim().parse::<i64>().map_err(|_| {
            AiServiceError::TokenCalculationFailed(format!("Invalid token count result: {value}"))
        }),
        Value::Object(object) => ["tokens", "inputTokens", "count"]
            .iter()
            .find_map(|key| object.get(*key).and_then(Value::as_i64))
            .ok_or_else(|| {
                AiServiceError::TokenCalculationFailed("Invalid token count result".to_string())
            }),
        _ => Err(AiServiceError::TokenCalculationFailed(
            "Invalid token count result".to_string(),
        )),
    }
}

#[derive(Clone, Debug)]
struct TokenUsage {
    input: i64,
    cachedInput: i64,
    output: i64,
}

/// Updates partial usage atomically without reacquiring the same non-reentrant mutex.
#[allow(non_snake_case)]
fn applyTokenUsage(counts: &Mutex<ToolPkgProviderTokenCounts>, decoded: &Value) {
    let mut counts = counts.lock().expect("token mutex poisoned");
    if let Some(fields) = decoded.get("usage").unwrap_or(decoded).as_object() {
        counts.reportedUsageFields.extend(fields.clone());
        counts.reportedUsage = super::ProviderUsageNormalizer::toolpkg(
            &Value::Object(counts.reportedUsageFields.clone()),
        );
    }
    if let Some(usage) = extractUsage(decoded, &counts) {
        counts.input = usage.input.max(0);
        counts.cachedInput = usage.cachedInput.max(0).min(counts.input);
        counts.output = usage.output.max(0);
    }
}

#[allow(non_snake_case)]
fn extractUsage(decoded: &Value, current: &ToolPkgProviderTokenCounts) -> Option<TokenUsage> {
    let Value::Object(object) = decoded else {
        return None;
    };
    let source = object
        .get("usage")
        .and_then(Value::as_object)
        .unwrap_or(object);
    let input = read_i64(source, "input").or_else(|| read_i64(source, "inputTokens"));
    let cachedInput =
        read_i64(source, "cachedInput").or_else(|| read_i64(source, "cachedInputTokens"));
    let output = read_i64(source, "output").or_else(|| read_i64(source, "outputTokens"));
    if input.is_none() && cachedInput.is_none() && output.is_none() {
        return None;
    }
    Some(TokenUsage {
        input: input.unwrap_or(current.input),
        cachedInput: cachedInput.unwrap_or(current.cachedInput),
        output: output.unwrap_or(current.output),
    })
}

#[allow(non_snake_case)]
fn extractNonFatalError(decoded: &Value) -> Option<String> {
    decoded
        .as_object()
        .and_then(|object| object.get("nonFatalError"))
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
}

#[allow(non_snake_case)]
fn extractMessageChunks(decoded: &Value) -> Vec<String> {
    match decoded {
        Value::String(value) => {
            if value.is_empty() {
                Vec::new()
            } else {
                vec![value.clone()]
            }
        }
        Value::Object(object) => {
            let mut chunks = Vec::new();
            if let Some(value) = object.get("chunk").and_then(Value::as_str) {
                if !value.is_empty() {
                    chunks.push(value.to_string());
                }
            }
            if let Some(Value::Array(values)) = object.get("chunks") {
                for value in values {
                    if let Some(chunk) = value.as_str() {
                        if !chunk.is_empty() {
                            chunks.push(chunk.to_string());
                        }
                    }
                }
            }
            if let Some(value) = object.get("text").and_then(Value::as_str) {
                if !value.is_empty() {
                    chunks.push(value.to_string());
                }
            } else if let Some(value) = object.get("content").and_then(Value::as_str) {
                if !value.is_empty() {
                    chunks.push(value.to_string());
                }
            }
            chunks
        }
        _ => Vec::new(),
    }
}

fn read_i64(object: &serde_json::Map<String, Value>, key: &str) -> Option<i64> {
    object.get(key).and_then(Value::as_i64)
}

#[allow(non_snake_case)]
fn decodeJsonObjectString(raw: &str) -> Value {
    let trimmed = raw.trim();
    if trimmed.is_empty() || trimmed == "{}" {
        return serde_json::json!({});
    }
    serde_json::from_str(trimmed).unwrap_or_else(|_| serde_json::json!({}))
}

#[allow(non_snake_case)]
fn nonBlankOr(value: &str, text: &str) -> String {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        text.to_string()
    } else {
        value.to_string()
    }
}

#[cfg(test)]
mod usage_tests {
    use super::*;

    /// Hook cancellation cannot discard argument bytes that were already received.
    #[test]
    fn plugin_tool_fragments_are_published_before_hook_completion() {
        let mut state = ToolPkgToolCallStreamState::default();
        let raw = "{\"text\":\"中文🌙partial";
        let mut observed = operit_model::AiResponseStream::AiResponseState::default();
        for ch in raw.chars() {
            state.record_intermediate(&serde_json::json!({"toolCall":{"index":0,"name":"write_file","argumentsDelta":ch.to_string()}}), None);
            for event in state.progress.drain(..) { observed.apply(&event).unwrap(); }
        }
        assert_eq!(observed.parts().last().unwrap().content, raw);
        assert!(observed.parts().last().unwrap().incomplete);
        for event in state.into_events().unwrap() { observed.apply(&event).unwrap(); }
        assert_eq!(observed.parts().last().unwrap().content, raw);
        assert!(observed.apply(&AiResponseEvent::RoundCommitted).is_err());
    }

    /// Streaming usage updates preserve omitted counters and release the mutex before text delivery.
    #[test]
    fn partial_usage_updates_release_counters_for_the_next_callback() {
        let counts = Mutex::new(ToolPkgProviderTokenCounts::default());
        applyTokenUsage(&counts, &serde_json::json!({"usage": {"input": 12, "cachedInput": 4}}));
        assert_eq!(counts.try_lock().unwrap().input, 12);
        applyTokenUsage(&counts, &serde_json::json!({"usage": {"output": 3}, "chunk": "hello"}));
        applyTokenUsage(&counts, &serde_json::json!({"chunk": "world"}));
        let counts = counts.try_lock().unwrap();
        assert_eq!((counts.input, counts.cachedInput, counts.output), (12, 4, 3));
    }

    /// A plugin's list may describe its models; numbers may come as JSON strings and the
    /// "none" effort becomes the on/off switch rather than a level. The name a plugin gives
    /// a model is kept for the UI's labels, unless it only repeats the id.
    #[test]
    fn listed_facts_come_from_the_plugin_model_list() {
        let decoded = serde_json::json!({"models": [
            {"id": "glm-5.3", "name": "GLM-5.3", "contextTokens": "1000000", "outputTokens": 64000,
             "capabilities": {"imageInput": true, "toolCall": true},
             "efforts": ["high", "low", "none"], "canDisableThinking": true, "creditRate": "x0.03"},
            {"id": "hy4-flash-free", "name": "Hy4flash Free", "creditRate": 0},
            {"id": "ultimate", "displayName": "ultimate"},
            {"id": "smodel", "displayName": " Sonus "}
        ]});
        let options = parseModelOptions(&decoded);
        assert_eq!(options.len(), 4);
        let glm = &options[0];
        assert_eq!(glm.listed.context.as_ref().map(|c| c.maxContextTokens), Some(1_000_000));
        assert_eq!(glm.listed.maxOutputTokens, Some(64000));
        assert!(glm.listed.capabilities.as_ref().is_some_and(|c| c.directImage && c.toolCall));
        assert_eq!(glm.listed.supportsStructuredTools, Some(true));
        let thinking = glm.listed.thinking.as_ref().expect("efforts");
        assert!(thinking.supported && thinking.toggle);
        assert_eq!(thinking.efforts, vec![ThinkingLevel::Low, ThinkingLevel::High]);
        assert_eq!(glm.listed.creditRate, Some(0.03));
        let free = &options[1];
        assert_eq!(free.listed.creditRate, Some(0.0));
        assert_eq!(free.listed.thinking, None);
        assert_eq!(glm.listed.name.as_deref(), Some("GLM-5.3"));
        assert_eq!(free.listed.name.as_deref(), Some("Hy4flash Free"));
        assert_eq!(options[2].listed.name, None, "a name that only repeats the id is no name");
        assert_eq!(options[3].listed.name.as_deref(), Some("Sonus"), "displayName is read too, trimmed");
    }
}
