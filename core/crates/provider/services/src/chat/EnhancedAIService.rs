use crate::snapshot::Snapshot;
use std::collections::{BTreeMap, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use crate::chat::enhance::AttachmentPaths::use_relative_attachment_paths;
use crate::chat::enhance::PromptHookPayload::{
    deserialize_model_parameters, deserialize_tools, serialize_model_parameters, serialize_tools,
};
pub use crate::chat::enhance::RequestWindow::calculate_context_window_breakdown;
use crate::chat::enhance::RequestWindow::{PreparedRequestWindow, WindowMeasurement};
use operit_store::PreferencesDataStore::mutableStateFlow;
use operit_store::PreferencesDataStore::MutableStateFlow;
use serde_json::{json, Value};

pub use super::TurnTokenUsage::TurnTokenSnapshot;
use super::TurnTokenUsage::{RequestTokenUsage, TurnTokenUsage};
use crate::chat::config::SystemPromptConfig::WorkspacePathMapping;
use crate::chat::config::SystemPromptConfig::{
    PackageInfo, SystemPromptConfig, SystemPromptOptions, SystemPromptWithCustomOptions,
};
use crate::chat::config::SystemToolPrompts::SystemToolPrompts;
use crate::chat::enhance::ConversationContext::{ConversationContext, ConversationContextCache};
use crate::chat::enhance::ConversationService::{
    ConversationService, HistoryHookContext, PrepareConversationHistoryRequest, PromptHistoryHookDispatcher,
    SystemPromptComposer,
};
use crate::chat::enhance::MultiServiceManager::{MultiServiceManager, SharedAIServiceHandle};
use crate::chat::hooks::PromptHookRegistry::{PromptHookContext, PromptHookRegistry};
use crate::chat::llmprovider::AIService::{
    ensure_response_completed, AiServiceError, InputEstimate, ProviderNotice, ProviderNoticeCallback,
    SendMessageRequest, SharedAiResponseStream, TokenCounts,
};
use crate::chat::llmprovider::ThinkingDialect::RequestThinking;
use crate::runtime_support::{
    ChatConfigurationPurpose, ChatConfigurationRequest, ChatConfigurationResult,
    ProviderFunctionModelBinding, ProviderRuntimeContext,
};
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_model::AiResponseStream::{AiResponseEvent, AiResponseState};
use operit_model::AttachmentInfo::AttachmentInfo;
use operit_model::ChatMessage::SWITCH_EXTENSION;
use operit_model::ContextWindowBreakdown::ContextWindowBreakdown;
use operit_model::FunctionType::FunctionType;
use operit_model::InputProcessingState::InputProcessingState;
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::ModelConfigData::ResolvedModelConfig;
use operit_model::ModelParameter::ModelParameter;
use operit_model::PromptFunctionType::PromptFunctionType;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ProviderQuota::{mask_api_key_fingerprint, UsageRequestStatus};
use operit_model::ToolPrompt::{ToolParameterSchema, ToolPrompt};
use operit_store::repository::UsageStatisticsStore::UsageRequestSource;
use operit_tools::runtime_support::CoreRouteResumeContext;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_tools::tools::ToolPermissionSystem::AiPermissionMode;
use operit_tools::ConversationMarkupManager::{
    ToolResult, ENHANCED_EMPTY_RESPONSE_WARNING, ENHANCED_PURE_THINKING_ONLY_WARNING,
};
use operit_tools::ToolExecutionManager::{
    AITool as RuntimeAITool, RouteChangeIntent, ToolExecutionBatch, ToolExecutionManager, ToolInvocation,
    ToolRuntimeContext,
};
use operit_util::stream::Stream::Stream;
use operit_util::AppLogger::AppLogger;
use operit_vfs::VisualFileSystem::VisualFileSystem;

const TAG: &str = "EnhancedAIService";

/// Carries the finalized result of one tool or warning round to the next model request.
struct ToolResultContinuation {
    results: Vec<ToolResult>,
    parts: Vec<MessagePart>,
}

/// Describes the next action without retaining a previous round's execution future.
enum ResponseRoundAction {
    Complete,
    ExecuteTools(Vec<ToolInvocation>),
    Continue(ToolResultContinuation),
}

#[derive(Clone)]
pub struct EnhancedAIService {
    pub multi_service_manager: MultiServiceManager,
    pub conversation_service: ConversationService,
    pub tool_handler: AIToolHandler,
    pub input_processing_state: MutableStateFlow<InputProcessingState>,
    pub request_window_estimate_flow: MutableStateFlow<Option<(i64, Option<ContextWindowBreakdown>)>>,
    pub provider_runtime_context: ProviderRuntimeContext,
    shared_state: Arc<Snapshot<EnhancedAISharedState>>,
}

#[derive(Clone, Debug, Default)]
struct EnhancedAISharedState {
    /// Actual model response rounds in the current main send.
    pub responseRound: i32,
    turn_token_usage: TurnTokenUsage,
    current_request: Option<Arc<RequestTokenUsage>>,
    window_measurement: Option<WindowMeasurement>,
    pub request_window_estimate: Option<i64>,
    pub request_window_breakdown: Option<ContextWindowBreakdown>,
    pub active_execution_contexts: BTreeMap<i32, MessageExecutionContext>,
    pub next_execution_context_id: i32,
    /// Invalidates sends that are still waiting to register their response task.
    pub execution_generation: u64,
    pub last_reply_content: Option<String>,
    pub last_provider_model: Option<String>,
    pub last_turn_model_identity: Option<TurnModelIdentity>,
    pub last_turn_context_window: Option<i64>,
    pub pendingRouteChange: Option<RouteChangeIntent>,
    /// Prepared history is reusable only after the application commits its source messages.
    pub conversation_contexts: ConversationContextCache,
}

/// Display metadata captured from the resolved model configuration for one turn.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct TurnModelIdentity {
    pub providerName: String,
    pub modelName: String,
}

impl EnhancedAISharedState {
    /// Registers the execution before its worker can be queued or cancelled.
    fn createExecutionContext(
        &mut self,
        expectedGeneration: u64,
        options: &SendMessageOptions,
    ) -> Result<MessageExecutionContext, AiServiceError> {
        if self.execution_generation != expectedGeneration
            || options
                .cancellationToken
                .as_ref()
                .is_some_and(MessageCancellationToken::isCancelled)
        {
            return Err(AiServiceError::RequestCancelled);
        }
        self.next_execution_context_id = self
            .next_execution_context_id
            .checked_add(1)
            .expect("execution context id must not overflow");
        let context = MessageExecutionContext::new(self.next_execution_context_id, options);
        self.active_execution_contexts
            .insert(context.executionId, context.clone());
        Ok(context)
    }

    /// Atomically invalidates running executions and sends not yet registered.
    fn invalidateExecutionContexts(&mut self) -> Vec<MessageCancellationToken> {
        self.execution_generation = self
            .execution_generation
            .checked_add(1)
            .expect("execution generation must not overflow");
        self.active_execution_contexts.values_mut().map(|context| {
            context.isConversationActive = false;
            context.executionCancellation.clone()
        }).collect()
    }

    /// Publishes the selected model before the background response task starts.
    fn beginTurn(&mut self, config: &ResolvedModelConfig, providerModel: String) {
        self.setRequestModel(config, providerModel);
        self.last_reply_content = None;
        self.turn_token_usage = TurnTokenUsage::default();
        self.current_request = None;
        self.last_turn_context_window = None;
    }

    /// Updates model identity between requests without resetting the turn's token totals.
    fn setRequestModel(&mut self, config: &ResolvedModelConfig, providerModel: String) {
        self.last_provider_model = Some(providerModel);
        self.last_turn_model_identity = Some(TurnModelIdentity {
            providerName: config.providerName.clone(),
            modelName: config.modelId.clone(),
        });
    }
}

pub trait SendMessageCallbacks: Send + Sync {
    /// Commits a device transition against the finalized prompt before the new input is appended.
    fn onSystemPrompt<'a>(&'a self, _system: &'a mut String, _toolsEnabled: bool) -> futures_util::future::BoxFuture<'a, Result<Option<PromptTurn>, String>> {
        Box::pin(async move {
            Ok(None)
        })
    }

    /// Reports transport retry attempts and provider warnings separately.
    fn onNonFatalError(&self, notice: ProviderNotice);

    /// Reports that the current request window requires compaction.
    fn onTokenLimitExceeded(&self);
}

/// Bridges provider retry errors to both supported chat callback channels.
fn provider_error_callback(
    callback: Option<fn(String)>,
    callbacks: Option<Arc<dyn SendMessageCallbacks + Send + Sync>>,
) -> Option<ProviderNoticeCallback> {
    if callback.is_none() && callbacks.is_none() {
        return None;
    }
    Some(Arc::new(move |notice| {
        if let Some(callback) = callback {
            callback(notice.to_string());
        }
        if let Some(callbacks) = callbacks.as_ref() {
            callbacks.onNonFatalError(notice);
        }
    }))
}

/// Monotonic per-send cancellation gate, including work not yet registered or started.
#[derive(Clone, Debug, Default)]
pub struct MessageCancellationToken(Arc<MessageCancellationState>);

/// Keeps the monotonic cancellation flag and its wake signal in the same shared allocation.
#[derive(Debug, Default)]
struct MessageCancellationState {
    cancelled: AtomicBool,
    changed: tokio::sync::Notify,
}

impl MessageCancellationToken {
    /// Permanently closes the gate and wakes every pending invocation owned by this send.
    pub fn cancel(&self) {
        self.0.cancelled.store(true, Ordering::Release);
        self.0.changed.notify_waiters();
    }

    /// Reports cancellation without changing the monotonic gate.
    pub fn isCancelled(&self) -> bool {
        self.0.cancelled.load(Ordering::Acquire)
    }

    /// Waits without missing cancellation before or during waiter registration.
    async fn cancelled(&self) {
        let notified = self.0.changed.notified();
        tokio::pin!(notified);
        notified.as_mut().enable();
        if !self.isCancelled() {
            notified.await;
        }
    }

    /// Drops pending preparation or provider work as soon as this send is cancelled.
    pub async fn runUntilCancelled<T>(&self, execution: impl std::future::Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            _ = self.cancelled() => None,
            result = execution => Some(result),
        }
    }
}

/// Keeps each guidance submission intact until the chat commits it to history.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatGuidanceMessage {
    pub text: String,
    pub attachments: Vec<AttachmentInfo>,
}

/// Shares user guidance between the owning chat turn and its provider worker.
///
/// The provider reserves the batch before pausing. Only the outer chat turn
/// commits it to history and starts the continuation.
#[derive(Clone, Debug, Default)]
pub struct ChatGuidanceInbox {
    state: Arc<Snapshot<ChatGuidanceInboxState>>,
    waitingChanged: Arc<tokio::sync::Notify>,
}

#[derive(Clone, Debug)]
struct ChatGuidanceInboxState {
    pending: VecDeque<ChatGuidance>,
    reserved: usize,
    // Includes drained entries until the writer takes ownership for the synchronous commit.
    waiting: Vec<i64>,
    accepting: bool,
}

/// The application retains attachments and reply targets in its per-chat queue.
#[derive(Clone, Debug, PartialEq)]
pub enum ChatGuidance {
    Text(ChatGuidanceMessage),
    Waiting(i64),
}

impl Default for ChatGuidanceInboxState {
    fn default() -> Self {
        Self {
            pending: VecDeque::new(),
            reserved: 0,
            waiting: Vec::new(),
            accepting: true,
        }
    }
}

#[allow(non_snake_case)]
impl ChatGuidanceInbox {
    /// Accepts one nonempty guidance message while the logical turn remains open.
    pub fn enqueue(&self, message: &str, attachments: &[AttachmentInfo]) -> Result<(), String> {
        let text = message.trim();
        if text.is_empty() && attachments.is_empty() {
            return Err("Guidance message cannot be empty".to_string());
        }
        self.state.update(|state| {
            if !state.accepting {
                return Err("The current chat turn is no longer accepting guidance".to_string());
            }
            state.pending.push_back(ChatGuidance::Text(ChatGuidanceMessage { text: text.into(), attachments: attachments.to_vec() }));
            Ok(())
        })
    }

    pub fn enqueueWaiting(&self, id: i64) -> bool {
        let accepted = self.state.update(|state| {
            if !state.accepting || state.waiting.contains(&id) { return false; }
            state.waiting.push(id);
            state.pending.push_back(ChatGuidance::Waiting(id));
            true
        });
        if accepted { self.waitingChanged.notify_one(); }
        accepted
    }

    /// Race only model I/O. Never drop a tool future or a partially received tool call.
    async fn modelRequest<T>(
        inbox: Option<&Self>, toolCall: &AtomicBool, request: impl std::future::Future<Output = T>,
    ) -> Option<T> {
        let Some(inbox) = inbox else { return Some(request.await); };
        let waiting = async {
            loop {
                let notified = inbox.waitingChanged.notified();
                if !toolCall.load(Ordering::Acquire) && inbox.state.update(|state| {
                    if !state.pending.iter().any(|item| matches!(item, ChatGuidance::Waiting(_))) {
                        return false;
                    }
                    state.reserved = state.pending.len();
                    true
                }) { return; }
                notified.await;
            }
        };
        tokio::select! {
            biased;
            _ = waiting => None,
            output = request => Some(output),
        }
    }

    /// A withdrawal racing the final tool result either wins or leaves delivery intact.
    pub fn withdrawWaiting(&self, id: i64) -> bool {
        self.state.update(|state| {
            let Some(index) = state.pending.iter().position(|entry| *entry == ChatGuidance::Waiting(id)) else {
                return false;
            };
            if index < state.reserved { return false; }
            state.pending.remove(index);
            state.waiting.retain(|item| *item != id);
            true
        })
    }

    /// Cancellation and the synchronous history writer must never both own the same item.
    pub fn claimWaitingCommit(&self, id: i64) -> bool {
        self.state.update(|state| {
            let Some(index) = state.waiting.iter().position(|item| *item == id) else { return false; };
            state.waiting.remove(index);
            true
        })
    }

    /// Never stop a tool continuation on the strength of a revocable peek.
    fn reserveAtToolBoundary(&self) -> bool {
        self.state.update(|state| {
            state.reserved = state.pending.len();
            state.reserved != 0
        })
    }

    /// Reports whether a model-round boundary should suspend for guidance.
    pub fn hasPending(&self) -> bool {
        !self.state.load().pending.is_empty()
    }

    /// Drains a completed segment, or atomically closes an idle turn.
    ///
    /// An empty return therefore means no continuation is needed and later
    /// enqueue calls are rejected. A nonempty return leaves the inbox open so
    /// guidance can also be accepted between physical response segments.
    pub fn drainOrClose(&self) -> Vec<ChatGuidance> {
        self.state.update(|state| {
            if state.pending.is_empty() {
                state.accepting = false;
            }
            state.reserved = 0;
            state.pending.drain(..).collect()
        })
    }

    /// Drains entries that arrived while a guidance batch was being committed.
    pub fn drainPending(&self) -> Vec<ChatGuidance> {
        self.state.update(|state| state.pending.drain(..).collect())
    }

    /// Return outstanding user submissions so cancellation cannot silently discard them.
    pub fn closeAndClear(&self) -> Vec<i64> {
        self.state.update(|state| {
            state.accepting = false;
            state.pending.clear();
            state.reserved = 0;
            std::mem::take(&mut state.waiting)
        })
    }

    /// Reports whether this inbox can still be inherited by a continuation.
    pub fn isAccepting(&self) -> bool {
        self.state.load().accepting
    }
}

pub struct SendMessageOptions {
    pub cancellationToken: Option<MessageCancellationToken>,
    pub guidanceInbox: Option<ChatGuidanceInbox>,
    pub message: String,
    pub maxTokens: i32,
    pub tokenUsageThreshold: f64,
    pub chatId: Option<String>,
    pub chatHistory: Vec<PromptTurn>,
    pub workspacePath: Option<String>,
    pub workspaceFolders: Vec<String>,
    pub functionType: FunctionType,
    pub promptFunctionType: PromptFunctionType,
    /// Lets the model think at the level set on it; `false` asks it not to think.
    pub enableThinking: bool,
    pub onNonFatalError: Option<fn(String)>,
    pub onTokenLimitExceeded: Option<fn()>,
    pub isSubTask: bool,
    pub participantName: Option<String>,
    /// Explicit participant selected from a plugin-resolved execution plan.
    pub executionParticipantId: Option<String>,
    /// Resolved neutral context propagated unchanged through prompt and tool execution.
    pub chatConfiguration: Option<ChatConfigurationResult>,
    pub proxySenderName: Option<String>,
    pub callbacks: Option<Arc<dyn SendMessageCallbacks + Send + Sync>>,
    pub onToolInvocation: Option<Arc<dyn Fn(String) + Send + Sync>>,
    pub chatProviderIdOverride: Option<String>,
    pub chatModelIdOverride: Option<String>,
    pub stream: bool,
    pub disableWarning: bool,
    /// Restricts preparation calls to assistant text without exposing or executing tools.
    pub textOnly: bool,
}

/// Describes the model round that should resume after a completed route change.
pub struct ResumeRequest {
    pub options: SendMessageOptions,
}

/// Supplies ordinary chat preparation inputs for a conversation summary.
#[derive(Clone, Debug)]
pub struct SummaryConversationOptions {
    pub summaryPrompt: crate::chat::config::SummaryPrompt::SummaryPromptConfig,
    pub workspacePath: Option<String>,
    pub workspaceFolders: Vec<String>,
    pub promptFunctionType: PromptFunctionType,
}

impl SendMessageOptions {
    fn provider_request(
        &self,
        runtime: &SendMessageRuntime,
        history: &[PromptTurn],
        tools: &[ToolPrompt],
    ) -> SendMessageRequest {
        SendMessageRequest {
            chat_history: history.to_vec(),
            model_parameters: runtime.modelParameters.clone(),
            thinking: RequestThinking::for_model(
                &runtime.modelConfig.thinking,
                runtime.modelConfig.thinkingLevel,
                self.enableThinking,
            ),
            stream: self.stream,
            available_tools: tools.to_vec(),
            preserve_think_in_history: false,
            enable_retry: true,
            on_non_fatal_error: provider_error_callback(self.onNonFatalError, self.callbacks.clone()),
            on_tool_invocation: self.onToolInvocation.clone(),
        }
    }

    /// Creates explicit send controls before the configuration owner supplies an execution profile.
    pub fn new() -> Self {
        Self {
            cancellationToken: None,
            guidanceInbox: None,
            message: String::new(),
            maxTokens: 0,
            tokenUsageThreshold: 0.0,
            chatId: None,
            chatHistory: Vec::new(),
            workspacePath: None,
            workspaceFolders: Vec::new(),
            functionType: FunctionType::CHAT,
            promptFunctionType: PromptFunctionType::CHAT,
            enableThinking: false,
            onNonFatalError: None,
            onTokenLimitExceeded: None,
            isSubTask: false,
            participantName: None,
            executionParticipantId: None,
            chatConfiguration: None,
            proxySenderName: None,
            callbacks: None,
            onToolInvocation: None,
            chatProviderIdOverride: None,
            chatModelIdOverride: None,
            stream: true,
            disableWarning: false,
            textOnly: false,
        }
    }
}

#[derive(Clone, Debug)]
pub struct MessageExecutionContext {
    pub executionId: i32,
    pub cancellationToken: Option<MessageCancellationToken>,
    executionCancellation: MessageCancellationToken,
    pub guidanceInbox: Option<ChatGuidanceInbox>,
    pub roundManager: ResponseRound,
    pub isConversationActive: bool,
    pub conversationHistory: Vec<PromptTurn>,
    pub workspacePath: Option<String>,
    pub workspaceFolders: Vec<String>,
    preparedRequest: Option<PreparedRequestWindow>,
    accountingRequest: Arc<Snapshot<Option<Arc<RequestTokenUsage>>>>,
}

impl MessageExecutionContext {
    /// Creates the generic request context for one provider execution.
    fn new(executionId: i32, options: &SendMessageOptions) -> Self {
        Self {
            executionId,
            cancellationToken: options.cancellationToken.clone(),
            executionCancellation: MessageCancellationToken::default(),
            guidanceInbox: options.guidanceInbox.clone(),
            roundManager: ResponseRound::new(),
            isConversationActive: true,
            conversationHistory: options.chatHistory.clone(),
            workspacePath: options.workspacePath.clone(),
            workspaceFolders: options.workspaceFolders.clone(),
            preparedRequest: None,
            accountingRequest: Arc::new(Snapshot::default()),
        }
    }

    fn cancelled(&self) -> impl std::future::Future<Output = ()> + 'static {
        let executionCancellation = self.executionCancellation.clone();
        let cancellationToken = self.cancellationToken.clone();
        async move {
            let sendCancelled = async {
                match &cancellationToken {
                    Some(token) => token.cancelled().await,
                    None => std::future::pending::<()>().await,
                }
            };
            tokio::select! {
                biased;
                _ = executionCancellation.cancelled() => (),
                _ = sendCancelled => (),
            }
        }
    }

    /// Drops pending provider, stream or tool work when either execution owner cancels it.
    async fn awaitExecution<T>(&self, execution: impl std::future::Future<Output = T>) -> Option<T> {
        tokio::select! {
            biased;
            _ = self.cancelled() => None,
            result = execution => Some(result),
        }
    }
}

/// Request-specific values applied once history hooks have finalized the current input.
#[derive(Default)]
pub struct HistoryFinalization {
    pinnedSystem: Option<String>,
    toolsDisabled: bool,
    fileDirectory: Option<String>,
}

pub struct SendMessageRuntime {
    pub textOnly: bool,
    pub permissionMode: AiPermissionMode,
    pub chatConfiguration: ChatConfigurationResult,
    pub promptMetadata: BTreeMap<String, String>,
    pub useEnglish: bool,
    pub userPreferencesText: String,
    pub introPrompt: String,
    pub disableUserPreferenceDescription: bool,
    pub aiName: String,
    pub hasImageRecognition: bool,
    pub hasAudioRecognition: bool,
    pub hasVideoRecognition: bool,
    pub chatModelHasDirectAudio: bool,
    pub chatModelHasDirectVideo: bool,
    pub chatModelHasDirectImage: bool,
    pub useToolCallApi: bool,
    pub modelConfig: ResolvedModelConfig,
    pub modelParameters: Vec<ModelParameter<Value>>,
    pub availableTools: Vec<ToolPrompt>,
    pub aiService: SharedAIServiceHandle,
}

#[derive(Clone, Debug)]
pub struct ResponseRound {
    pub state: AiResponseState,
    pub roundIndex: i32,
}

impl ResponseRound {
    fn hasToolCall(&self) -> bool {
        self.state.parts().iter().any(|part| part.kind == MessagePartKind::ToolCall)
    }

    /// Creates the single semantic accumulator for a provider round.
    pub fn new() -> Self {
        Self { state: AiResponseState::default(), roundIndex: 0 }
    }

    fn is_empty(&self) -> bool {
        self.state
            .parts()
            .iter()
            .all(|part| part.content.trim().is_empty() && part.kind != MessagePartKind::ToolCall)
    }

    /// Starts a new round without retaining a duplicate text buffer.
    pub fn startNewRound(&mut self) {
        self.roundIndex += 1;
        self.state = AiResponseState::default();
    }

    /// Projects a completed round only for text-based consumers of the service.
    pub fn getDisplayContent(&self) -> String {
        MessagePartCodec::assistantMarkup(self.state.parts())
    }

    /// Returns the current structured history without serialization.
    pub fn parts(&self) -> Vec<MessagePart> {
        self.state.parts().to_vec()
    }
}

/// Selects explicit send or estimate hooks without invoking the other family's handlers.
#[derive(Clone, Copy)]
pub enum PromptPreparationPurpose {
    Send,
    Estimate,
}

pub struct RuntimePromptHistoryHooks {
    toolsEnabled: bool,
    purpose: PromptPreparationPurpose,
    prompt_hooks: Arc<PromptHookRegistry>,
}

/// Finalizes an independent estimate through its own handlers in send-stage order.
async fn finalize_estimate_prompt(
    mut context: PromptHookContext,
    prompt_hooks: &PromptHookRegistry,
) -> Result<PromptHookContext, String> {
    for stage in ["before_finalize_prompt", "before_send_to_model"] {
        context.stage = stage.into();
        context = prompt_hooks.dispatchPromptEstimateFinalizeHooks(context).await?;
    }
    Ok(context)
}

impl PromptHistoryHookDispatcher for RuntimePromptHistoryHooks {
    fn dispatch_prompt_history_hooks(
        &self,
        context: HistoryHookContext,
    ) -> std::pin::Pin<
        Box<dyn std::future::Future<Output = Result<HistoryHookContext, String>> + Send + '_>,
    > {
        Box::pin(async move {
            let context = PromptHookContext {
                stage: context.stage.clone(),
                chat_id: context.chat_id.clone(),
                function_type: None,
                prompt_function_type: Some(context.prompt_function_type.clone()),
                use_english: context.use_english,
                tools_enabled: Some(self.toolsEnabled),
                raw_input: None,
                processed_input: Some(context.processed_input.clone()),
                chat_history: context.chat_history.clone(),
                prepared_history: context.prepared_history.clone(),
                system_prompt: None,
                tool_prompt: None,
                model_parameters: Vec::new(),
                available_tools: Vec::new(),
                metadata: btree_to_value_map(&context.metadata),
            };
            let dispatched = match self.purpose {
                PromptPreparationPurpose::Send => self.prompt_hooks.dispatchPromptHistoryHooks(context).await?,
                PromptPreparationPurpose::Estimate => self.prompt_hooks.dispatchPromptEstimateHistoryHooks(context).await?,
            };

            Ok(HistoryHookContext {
                stage: dispatched.stage,
                chat_id: dispatched.chat_id,
                prompt_function_type: dispatched
                    .prompt_function_type
                    .expect("PromptHistoryHook must preserve prompt_function_type"),
                processed_input: dispatched
                    .processed_input
                    .expect("PromptHistoryHook must preserve processed_input"),
                chat_history: dispatched.chat_history,
                prepared_history: dispatched.prepared_history,
                use_english: dispatched.use_english,
                metadata: value_to_btree_map(dispatched.metadata),
            })
        })
    }
}

pub struct RuntimeSystemPromptComposer {
    tool_handler: AIToolHandler,
    provider_runtime_context: ProviderRuntimeContext,
    executionContext: Value,
    permissionMode: AiPermissionMode,
}

impl SystemPromptComposer for RuntimeSystemPromptComposer {
    /// Composes prompts with the actual resolved participant context available to registered hooks.
    fn get_system_prompt_with_custom_prompts<'a>(
        &'a self,
        request: &'a PrepareConversationHistoryRequest,
        use_english: bool,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<String, String>> + Send + 'a>> {
        Box::pin(async move {
            let host_environment = self.tool_handler.getHostEnvironmentDescriptor();
            // Use the same host-owned roots as file tools, not a guessed storage location.
            // Resolve afresh for every request so workspace switches cannot retain stale paths.
            let context = self.tool_handler.getContext();
            let output_path = if self.permissionMode != AiPermissionMode::Disabled
                && request.workspace_path.as_deref().filter(|p| !p.trim().is_empty()).is_none()
            {
                match (context.runtimeStorageHost.as_ref(), request.chat_id.as_deref()) {
                    (Some(storage), Some(chat)) => operit_store::ChatOutputStore::ChatOutputStore::new(storage.clone()).prepare(chat)?,
                    _ => None,
                }
            } else { None };
            let filesystem = context.runtimeStorageHost.as_ref().map(|_| context.vfs()).transpose()?;
            let qualified_folders = request.workspace_path.iter().chain(request.workspace_folders.iter())
                .any(|path| operit_vfs::VfsPath::splitNodePath(path).is_some());
            let local_node_id = if qualified_folders {
                let storage = context.runtimeStorageHost.clone()
                    .ok_or("Runtime storage is required for workspace ownership")?;
                Some(operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storage).identity()?.nodeId)
            } else { None };
            let (workspace_path, workspace_folders) = normalize_workspace_prompt_paths(
                request.workspace_path.as_deref(), &request.workspace_folders, local_node_id.as_deref(),
            )?;
            let primary_directory = workspace_path.as_deref().or(output_path.as_deref());
            let workspace_path_mappings = filesystem.as_ref().map(|filesystem| {
                resolve_workspace_path_mappings(filesystem, primary_directory, &workspace_folders)
            }).unwrap_or_default();
            let mut mount_names = HashMap::new();
            if let Some(storage) = &context.runtimeStorageHost {
                if workspace_folders.iter().any(|path| operit_vfs::VfsPath::workspaceFolderSharing(path).is_none()) {
                    for mount in operit_vfs::MountRegistry::MountRegistry::withStorage(storage.clone()).list()? {
                        mount_names.insert(mount.vfsPath(), mount.name);
                    }
                }
            }
            let package_manager = self.tool_handler.getOrCreatePackageManager();
            let (enabled_packages, mcp_servers) = {
                let package_manager_guard = package_manager.load_full();
                let mut enabled_packages = Vec::new();
                for package_name in package_manager_guard.getEnabledPackageNames().await {
                    if let Some(tool_package) = package_manager_guard
                        .getEffectivePackageTools(&package_name)
                        .await
                        .filter(|_| !package_manager_guard.isToolPkgContainer(&package_name))
                    {
                        enabled_packages.push(PackageInfo {
                            name: package_name,
                            description: tool_package.description.resolve(use_english),
                        });
                    }
                }
                let mcp_servers = package_manager_guard
                    .getAvailableServerPackages()
                    .into_iter()
                    .map(|(name, server_config)| PackageInfo {
                        name,
                        description: server_config.description,
                    })
                    .collect::<Vec<_>>();
                (enabled_packages, mcp_servers)
            };
            let skill_packages = self
                .provider_runtime_context
                .support()
                .aiVisibleSkillPackages()
                .await
                .expect("provider runtime support must provide skill packages")
                .into_iter()
                .map(|package| PackageInfo {
                    name: package.name,
                    description: package.description,
                })
                .collect::<Vec<_>>();
            let mut hookMetadata = btree_to_value_map(&request.prompt_metadata);
            hookMetadata.insert(
                "executionContext".to_string(),
                self.executionContext.clone(),
            );
            let prompt_hooks = self.provider_runtime_context.prompt_hooks();
            SystemPromptConfig::getSystemPromptWithCustomPrompts(prompt_hooks, SystemPromptWithCustomOptions {
                base: SystemPromptOptions {
                    chat_id: request.chat_id.clone(),
                    prompt_function_type: Some(request.prompt_function_type.clone()),
                    workspace_path,
                    output_path,
                    workspace_folders,
                    workspace_path_mappings,
                    mount_names,
                    use_english,
                    permission_mode: self.permissionMode.clone(),
                    has_image_recognition: request.has_image_recognition,
                    chat_model_has_direct_image: request.chat_model_has_direct_image,
                    has_audio_recognition: request.has_audio_recognition,
                    has_video_recognition: request.has_video_recognition,
                    chat_model_has_direct_audio: request.chat_model_has_direct_audio,
                    chat_model_has_direct_video: request.chat_model_has_direct_video,
                    use_tool_call_api: request.use_tool_call_api,
                    host_environment,
                    enabled_packages,
                    mcp_servers,
                    skill_packages,
                    hook_metadata: hookMetadata,
                    ..SystemPromptOptions::default()
                },
                custom_intro_prompt: request.intro_prompt.clone(),
            })
            .await
        })
    }
}

impl EnhancedAIService {
    /// Creates the enhanced AI service with explicit runtime dependencies.
    pub fn new(
        tool_handler: AIToolHandler,
        provider_runtime_context: ProviderRuntimeContext,
    ) -> Self {
        let conversation_service = ConversationService::new(provider_runtime_context.clone());
        Self {
            multi_service_manager: MultiServiceManager::from_runtime_context(
                provider_runtime_context.clone(),
            )
            .expect("provider runtime support must provide a data directory"),
            conversation_service,
            tool_handler,
            input_processing_state: mutableStateFlow(InputProcessingState::Idle),
            request_window_estimate_flow: mutableStateFlow(None),
            provider_runtime_context,
            shared_state: Arc::new(Snapshot::new(EnhancedAISharedState::default())),
        }
    }

    /// Reads the current immutable chat state.
    fn shared_state(&self) -> Arc<EnhancedAISharedState> {
        self.shared_state.load()
    }

    /// Returns the number of model response rounds in the current send.
    pub fn responseRound(&self) -> i32 {
        self.shared_state().responseRound
    }

    /// Resets the shared response round count for a new send.
    pub fn resetResponseRound(&self) {
        self.shared_state.update(|shared| shared.responseRound = 0);
    }

    pub fn getProviderAndModelForFunction(&self, providerModel: &str) -> (String, String) {
        let colonIndex = providerModel
            .find(':')
            .expect("providerModel must contain ':'");
        (
            providerModel[..colonIndex].to_string(),
            providerModel[colonIndex + 1..].to_string(),
        )
    }

    pub async fn refreshServiceForFunction(&mut self, functionType: FunctionType) {
        self.multi_service_manager
            .refreshServiceForFunction(functionType)
            .await
            .expect("refreshServiceForFunction must succeed");
    }

    pub async fn refreshAllServices(&mut self) {
        self.multi_service_manager
            .refreshAllServices()
            .await
            .expect("refreshAllServices must succeed");
    }

    pub fn publishRequestWindowEstimate(&mut self, windowSize: i64) {
        self.publishRequestWindowEstimateWithBreakdown(windowSize, None);
    }

    pub fn publishRequestWindowEstimateWithBreakdown(
        &mut self,
        windowSize: i64,
        breakdown: Option<ContextWindowBreakdown>,
    ) {
        self.shared_state.update(|shared| {
            shared.request_window_estimate = Some(windowSize);
            shared.request_window_breakdown = breakdown;
        });
        self.request_window_estimate_flow.set_value(Some((windowSize, breakdown)));
    }

    /// Uses the transport's projection for every preview, tool round and completed reply.
    async fn estimate_input_window(
        &self,
        service: &SharedAIServiceHandle,
        request: &mut SendMessageRequest,
    ) -> Result<(i64, InputEstimate), AiServiceError> {
        super::llmprovider::ProviderResponse::prepare_history(&mut request.chat_history);
        let input = {
            let provider = operit_host_api::tracked_lock!("aiService", service);
            operit_host_api::anr::observe("context.calculateInputTokens", provider.estimate_input(request)).await?
        };
        let size = self.shared_state().window_measurement.as_ref()
            .map_or(input.tokens, |measurement| measurement.size(service, &input));
        Ok((size, input))
    }

    /// Publishes a baseline only after the corresponding response completed successfully.
    fn record_window_measurement(&self, context: &MessageExecutionContext, request: &RequestTokenUsage) {
        let Some(measured) = request.measured_input() else { return };
        let window = context.preparedRequest.as_ref().expect("a sent request has a prepared input");
        let measurement = WindowMeasurement::new(request.service(), window.input.clone(), measured);
        self.shared_state.update(|state| {
            if state.active_execution_contexts.contains_key(&context.executionId) {
                state.window_measurement = Some(measurement.clone());
            }
        });
    }

    pub async fn estimatePreparedRequestWindow(
        &mut self,
        serviceForFunction: SharedAIServiceHandle,
        preparedHistory: &[PromptTurn],
        availableTools: &[ToolPrompt],
        publishEstimate: bool,
    ) -> Result<i64, AiServiceError> {
        let (windowSize, _) = self
            .estimatePreparedRequestWindowWithBreakdown(
                serviceForFunction,
                preparedHistory,
                availableTools,
                publishEstimate,
            )
            .await?;
        Ok(windowSize)
    }

    pub async fn estimatePreparedRequestWindowWithBreakdown(
        &mut self,
        serviceForFunction: SharedAIServiceHandle,
        preparedHistory: &[PromptTurn],
        availableTools: &[ToolPrompt],
        publishEstimate: bool,
    ) -> Result<(i64, Option<ContextWindowBreakdown>), AiServiceError> {
        let request = SendMessageRequest {
            chat_history: preparedHistory.to_vec(),
            available_tools: availableTools.to_vec(),
            ..Default::default()
        };
        self.preview_window(serviceForFunction, request, publishEstimate).await
    }

    /// Previews the projected input without replacing the last successful measurement.
    async fn preview_window(
        &mut self,
        service: SharedAIServiceHandle,
        mut request: SendMessageRequest,
        publishEstimate: bool,
    ) -> Result<(i64, Option<ContextWindowBreakdown>), AiServiceError> {
        let (windowSize, input) = self.estimate_input_window(&service, &mut request).await?;
        let mut window = PreparedRequestWindow::default();
        window.input = input;
        let breakdown = operit_host_api::anr::run("context.calculateBreakdown", || {
            window.preview(&request.chat_history, &request.available_tools, windowSize)
        });
        if publishEstimate {
            self.publishRequestWindowEstimateWithBreakdown(windowSize, breakdown);
        }
        Ok((windowSize, breakdown))
    }

    /// Applies final prompt hooks and preserves execution failures for the caller.
    pub async fn applyPromptFinalizeHooks(
        &self,
        initialContext: PromptHookContext,
        prompt_hooks: &PromptHookRegistry,
    ) -> Result<PromptHookContext, String> {
        prompt_hooks.dispatchPromptFinalizeHooks(initialContext).await
    }

    /// Correlates final prompt hooks with the same resolved execution participant used by tools.
    pub fn buildPromptFinalizeMetadata(
        &self,
        chatId: Option<String>,
        participantId: Option<String>,
        workspacePath: Option<String>,
        permissionMode: &AiPermissionMode,
        enableThinking: bool,
        stream: bool,
        isSubTask: bool,
    ) -> Result<HashMap<String, Value>, AiServiceError> {
        let context = self.tool_handler.getContext();
        let outputPath = match (permissionMode, context.runtimeStorageHost.as_ref(), chatId.as_deref()) {
            (AiPermissionMode::Disabled, _, _) => None,
            (_, Some(storage), Some(chat)) => operit_store::ChatOutputStore::ChatOutputStore::new(storage.clone())
                .directory(chat).map_err(AiServiceError::RequestFailed)?,
            _ => None,
        };
        let mut metadata = HashMap::from([
            ("enableThinking".to_string(), json!(enableThinking)),
            ("stream".to_string(), json!(stream)),
            ("isSubTask".to_string(), json!(isSubTask)),
            ("chatId".to_string(), json!(chatId)),
            (
                "executionContext".to_string(),
                json!({ "chatId": chatId, "participantId": participantId }),
            ),
        ]);
        if *permissionMode != AiPermissionMode::Disabled {
            metadata.insert("outputPath".to_string(), json!(outputPath));
            metadata.insert("workspacePath".to_string(), json!(workspacePath));
        }
        Ok(metadata)
    }

    /// Removes automatic device prompts before hooks see tool-free history, preserving user-written handoffs.
    fn takeDevicePrompt(history: &mut Vec<PromptTurn>, toolsDisabled: bool) -> Option<String> {
        if toolsDisabled {
            history.retain(|turn| !turn.metadata.contains_key(SWITCH_EXTENSION));
            return None;
        }
        history.first().is_some_and(|turn| {
            turn.kind == PromptTurnKind::SYSTEM && turn.metadata.contains_key(SWITCH_EXTENSION)
        }).then(|| history.remove(0).content)
    }

    /// Applies the committed prefix after hooks, then places a new switch before the current input.
    async fn finalizeHistory(
        mut preparedHistory: Vec<PromptTurn>,
        context: HistoryFinalization,
        callbacks: Option<&(dyn SendMessageCallbacks + Send + Sync)>,
        originalCurrentMessage: &str,
        finalizedCurrentMessage: &str,
    ) -> Result<Vec<PromptTurn>, AiServiceError> {
        let HistoryFinalization { pinnedSystem, fileDirectory, toolsDisabled } = context;
        let mut switch = None;
        if pinnedSystem.is_some() || callbacks.is_some() {
            let system = preparedHistory
                .iter_mut()
                .find(|turn| turn.kind == PromptTurnKind::SYSTEM)
                .ok_or_else(|| AiServiceError::RequestFailed("Finalized chat has no system prompt".into()))?;
            if let Some(callbacks) = callbacks {
                switch = callbacks.onSystemPrompt(&mut system.content, !toolsDisabled).await
                    .map_err(AiServiceError::RequestFailed)?;
            }
            if let Some(prefix) = pinnedSystem {
                system.content = prefix;
            }
        }
        let mut history = apply_finalized_current_user_turn(
            preparedHistory,
            originalCurrentMessage,
            finalizedCurrentMessage,
        );
        if let Some(switch) = switch {
            let position =
                if !finalizedCurrentMessage.is_empty() { history.len() - 1 } else { history.len() };
            history.insert(position, switch);
        }
        // Signed thinking binds the preceding text, including paths in image attachment tags.
        if let Some(base) = fileDirectory {
            use_relative_attachment_paths(&mut history, &base);
        }
        Ok(history)
    }

    /// Prepares provider-facing history with the complete workspace folder set.
    pub async fn prepareConversationHistory(
        &mut self,
        mut chatHistory: Vec<PromptTurn>,
        processedInput: String,
        chatId: Option<String>,
        workspacePath: Option<String>,
        workspaceFolders: Vec<String>,
        promptFunctionType: PromptFunctionType,
        participantId: Option<String>,
        proxySenderName: Option<String>,
        isSubTask: bool,
        purpose: PromptPreparationPurpose,
        runtime: &SendMessageRuntime,
    ) -> Result<(Vec<PromptTurn>, HistoryFinalization), AiServiceError> {
        let toolsDisabled = runtime.permissionMode == AiPermissionMode::Disabled;
        let pinnedSystem = Self::takeDevicePrompt(&mut chatHistory, toolsDisabled);
        let config = &runtime.modelConfig;
        let useToolCallApi = config.capabilities.toolCall;
        let chatModelHasDirectImage = config.capabilities.directImage;
        let chatModelHasDirectAudio = config.capabilities.directAudio;
        let chatModelHasDirectVideo = config.capabilities.directVideo;

        let history_hooks = RuntimePromptHistoryHooks {
            toolsEnabled: !toolsDisabled,
            purpose,
            prompt_hooks: self.provider_runtime_context.prompt_hooks(),
        };
        let (workspacePath, workspaceFolders) = if toolsDisabled {
            (None, Vec::new())
        } else {
            (workspacePath, workspaceFolders)
        };
        let system_prompt_composer = RuntimeSystemPromptComposer {
            tool_handler: self.tool_handler.clone(),
            provider_runtime_context: self.provider_runtime_context.clone(),
            executionContext: json!({
                "chatId": chatId,
                "participantId": runtime.chatConfiguration.profile.id,
            }),
            permissionMode: runtime.permissionMode.clone(),
        };
        let toolContext = toolRuntimeContextForConfiguration(
            &runtime.chatConfiguration, chatId.clone(), workspacePath.clone(),
            workspaceFolders.clone(),
        )?;
        let hostContext = self.tool_handler.getContext();
        let fileDirectory = match hostContext.runtimeStorageHost {
            Some(storage) => toolContext.fileDirectory(storage).map_err(AiServiceError::RequestFailed)?,
            None => workspacePath.clone(),
        };
        let history = ToolExecutionManager::scopeToolRuntimeContext(toolContext, self.conversation_service
            .prepare_conversation_history(
                PrepareConversationHistoryRequest {
                    chat_history: chatHistory,
                    processed_input: processedInput,
                    chat_id: chatId,
                    workspace_path: workspacePath,
                    workspace_folders: workspaceFolders,
                    prompt_function_type: prompt_function_type_name(&promptFunctionType)
                        .to_string(),
                    participant_id: participantId,
                    proxy_sender_name: proxySenderName,
                    has_image_recognition: !isSubTask && runtime.hasImageRecognition,
                    has_audio_recognition: !isSubTask && runtime.hasAudioRecognition,
                    has_video_recognition: !isSubTask && runtime.hasVideoRecognition,
                    chat_model_has_direct_audio: chatModelHasDirectAudio,
                    chat_model_has_direct_video: chatModelHasDirectVideo,
                    use_tool_call_api: useToolCallApi,
                    chat_model_has_direct_image: chatModelHasDirectImage,
                    prompt_metadata: runtime.promptMetadata.clone(),
                    user_preferences_text: runtime.userPreferencesText.clone(),
                    intro_prompt: runtime.introPrompt.clone(),
                    disable_user_preference_description: runtime.disableUserPreferenceDescription,
                    ai_name: runtime.aiName.clone(),
                },
                &history_hooks,
                &system_prompt_composer,
                runtime.useEnglish,
            )).await.map_err(AiServiceError::RequestFailed)?;
        Ok((history, HistoryFinalization { pinnedSystem, fileDirectory, toolsDisabled }))
    }

    /// Prepares a text-only assistant reply through the real conversation prompt and accounting pipeline.
    pub async fn prepareScheduledReply(
        &mut self,
        options: SendMessageOptions,
        configuration: ChatConfigurationResult,
    ) -> Result<operit_model::ChatMessage::ChatMessage, AiServiceError> {
        let mut service = self.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask("prepare-scheduled-reply", Box::new(move || Box::pin(async move {
            let _ = sender.send(service.generateScheduledReply(options, configuration).await);
        }))).map_err(|e| AiServiceError::RequestFailed(e.to_string()))?;
        receiver.await.map_err(|_| AiServiceError::RequestFailed("Scheduled reply preparation was interrupted".into()))?
    }

    /// Collects an ordinary chat execution without adding a user or assistant row.
    async fn generateScheduledReply(
        &mut self,
        mut options: SendMessageOptions,
        configuration: ChatConfigurationResult,
    ) -> Result<operit_model::ChatMessage::ChatMessage, AiServiceError> {
        options.message = crate::chat::enhance::InputProcessor::InputProcessor::process_user_input(
            self.provider_runtime_context.prompt_hooks(),
            crate::chat::enhance::InputProcessor::ProcessUserInputRequest {
                input: options.message, chat_id: options.chatId.clone(),
                participant_id: Some(configuration.profile.id.clone()),
            },
        ).await.map_err(AiServiceError::RequestFailed)?;
        options.textOnly = true;
        let sentAt = currentTimeMillis();
        let mut response = self.sendMessageWithConfiguration(options, configuration.clone()).await?;
        let mut firstChunkAt = None;
        response.collect(&mut |event| {
            if event.has_model_output() { firstChunkAt.get_or_insert_with(currentTimeMillis); }
        }).await;
        if let Some(error) = response.terminal_failure() { return Err(AiServiceError::RequestFailed(error)); }
        let parts = response.current_parts();
        let text = operit_model::MessagePartCodec::MessagePartCodec::visibleText(&parts).trim().to_string();
        if text.is_empty() || text.len() > 65536 { return Err(AiServiceError::RequestFailed("Scheduled reply is empty or too long".into())); }
        let identity = self.getLastTurnModelIdentity().ok_or_else(|| AiServiceError::RequestFailed("Scheduled reply has no model identity".into()))?;
        let tokens = self.captureCurrentTurnTokenSnapshot();
        let mut message = operit_model::ChatMessage::ChatMessage::new_with_markdown("ai".into(), text);
        message.provider = identity.providerName;
        message.modelName = identity.modelName;
        message.roleName = configuration.profile.name;
        message.inputTokens = tokens.inputTokens;
        message.outputTokens = tokens.outputTokens;
        message.cachedInputTokens = tokens.cachedInputTokens;
        message.sentAt = sentAt;
        message.completedAt = currentTimeMillis();
        if let Some(firstChunkAt) = firstChunkAt {
            message.waitDurationMs = (firstChunkAt - sentAt).max(0);
            message.outputDurationMs = (message.completedAt - firstChunkAt).max(0);
        }
        Ok(message)
    }

    /// Runs chat summaries under the already-selected native participant, including all plugin hooks.
    pub async fn generateSummaryForConfiguration(
        &mut self,
        messages: Vec<PromptTurn>,
        previousSummary: Option<String>,
        chatId: String,
        configuration: &ChatConfigurationResult,
        options: SummaryConversationOptions,
        progress: Option<SharedAiResponseStream>,
        trigger: Option<crate::chat::enhance::ConversationService::SummaryTriggerContext>,
        onNonFatalError: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<(String, TokenCounts), AiServiceError> {
        let prepared = self.shared_state().conversation_contexts.get(
            &chatId, &configuration.profile.id, &messages,
        );
        AppLogger::v_with_level(TAG, &format!(
            "chat.summary.context chatId={} participantId={} reusedPreparedContext={} sourceTurns={}",
            chatId, configuration.profile.id, prepared.is_some(), messages.len(),
        ), operit_util::AppLogger::VERBOSE_LEVEL_2);
        let prepared = match prepared {
            Some(context) => context.as_ref().clone(),
            None => self.prepareSummaryConversation(messages, &chatId, configuration, &options).await?,
        };
        let context = toolRuntimeContextForConfiguration(
            configuration, Some(chatId), options.workspacePath, options.workspaceFolders,
        )?;
        let mut manager = self.multi_service_manager.clone();
        ToolExecutionManager::scopeToolRuntimeContext(context,
            self.conversation_service.generateSummaryWithProgress(prepared, previousSummary, options.summaryPrompt, &mut manager, progress, trigger, onNonFatalError),
        ).await
    }

    /// Prepares uncached or historical sources through the ordinary chat prompt pipeline.
    async fn prepareSummaryConversation(
        &mut self,
        messages: Vec<PromptTurn>,
        chatId: &str,
        configuration: &ChatConfigurationResult,
        options: &SummaryConversationOptions,
    ) -> Result<ConversationContext, AiServiceError> {
        let sendOptions = SendMessageOptions {
            chatId: Some(chatId.to_string()),
            workspacePath: options.workspacePath.clone(),
            workspaceFolders: options.workspaceFolders.clone(),
            promptFunctionType: options.promptFunctionType.clone(),
            executionParticipantId: Some(configuration.profile.id.clone()),
            ..SendMessageOptions::new()
        };
        let mut runtime = self.createSendMessageRuntime(&sendOptions, configuration.clone()).await?;
        runtime.promptMetadata.insert("promptPreparationId".into(), uuid::Uuid::new_v4().to_string());
        let (history, finalization) = self.prepareConversationHistory(
            messages, String::new(), sendOptions.chatId.clone(), options.workspacePath.clone(),
            options.workspaceFolders.clone(), options.promptFunctionType.clone(),
            sendOptions.executionParticipantId.clone(), None, false, PromptPreparationPurpose::Send, &runtime,
        ).await?;
        let tools = self.composeAvailableTools(
            FunctionType::CHAT, sendOptions.chatId.clone(), options.promptFunctionType.clone(),
            options.workspacePath.clone(), options.workspaceFolders.clone(), &runtime,
        ).await?;
        let mut metadata = btree_to_value_map(&runtime.promptMetadata);
        metadata.extend(self.buildPromptFinalizeMetadata(
            sendOptions.chatId, sendOptions.executionParticipantId, options.workspacePath.clone(),
            &runtime.permissionMode,
            true, true, false,
        )?);
        let prompt_hooks = self.provider_runtime_context.prompt_hooks();
        let finalized = self.applyPromptFinalizeHooks(PromptHookContext {
            tools_enabled: Some(runtime.permissionMode != AiPermissionMode::Disabled),
            stage: "before_send_to_model".into(),
            function_type: Some(function_type_name(&FunctionType::CHAT).into()),
            prompt_function_type: Some(prompt_function_type_name(&options.promptFunctionType).into()),
            raw_input: Some(String::new()), processed_input: Some(String::new()),
            prepared_history: history,
            model_parameters: serialize_model_parameters(&runtime.modelParameters),
            available_tools: serialize_tools(&tools), metadata,
            ..PromptHookContext::default()
        }, &prompt_hooks).await.map_err(AiServiceError::RequestFailed)?;
        let finalized = self.applyPromptFinalizeHooks(PromptHookContext {
            stage: "before_send_to_model".into(), ..finalized
        }, &prompt_hooks).await.map_err(AiServiceError::RequestFailed)?;
        let processed = finalized.processed_input.ok_or_else(||
            AiServiceError::RequestFailed("Summary preparation removed processed input".into()))?;
        Ok(Self::conversationContext(
            &runtime, Self::finalizeHistory(finalized.prepared_history, finalization, None, "", &processed).await?,
            tools, true,
        ))
    }

    /// Captures model-facing history without recomposing prompts or stripping protocol metadata.
    fn conversationContext(
        runtime: &SendMessageRuntime,
        history: Vec<PromptTurn>,
        tools: Vec<ToolPrompt>,
        enableThinking: bool,
    ) -> ConversationContext {
        ConversationContext {
            history, available_tools: tools,
            thinking: RequestThinking::for_model(
                &runtime.modelConfig.thinking, runtime.modelConfig.thinkingLevel, enableThinking,
            ),
            model_parameters: runtime.modelParameters.clone(),
            model_binding: runtime.chatConfiguration.profile.modelBinding.clone(),
        }
    }

    /// Publishes completed context for the application's subsequent persistence acknowledgement.
    fn recordConversationContext(
        &self, chatId: Option<&str>, runtime: &SendMessageRuntime,
        history: &[PromptTurn], tools: &[ToolPrompt], enableThinking: bool,
    ) {
        if let Some(chatId) = chatId {
            let conversation = Self::conversationContext(runtime, history.to_vec(), tools.to_vec(), enableThinking);
            self.shared_state.update(|shared| shared.conversation_contexts.record(
                chatId.to_string(), runtime.chatConfiguration.profile.id.clone(), conversation.clone(),
            ));
        }
    }

    /// Associates completed provider context with the exact persisted application history.
    pub fn commitConversationContext(&self, chatId: &str, participantId: &str, source: Vec<PromptTurn>) {
        self.shared_state.update(|shared| shared.conversation_contexts.commit(chatId, participantId, source.clone()));
    }

    /// Generates a concise title using the model bound to title generation.
    #[allow(non_snake_case)]
    pub async fn generateConversationTitle(
        &mut self,
        chatId: String,
        user_text: String,
        attachment_file_names: Vec<String>,
        onNonFatalError: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<String, AiServiceError> {
        let mut multi_service_manager = self.multi_service_manager.clone();
        self.conversation_service
            .generateConversationTitle(chatId, user_text, attachment_file_names, &mut multi_service_manager, onNonFatalError)
            .await
    }

    pub fn getAvailableToolsForFunction(
        &mut self,
        functionType: FunctionType,
        _chatId: Option<String>,
        _promptFunctionType: Option<PromptFunctionType>,
        _participantId: Option<String>,
        _chatProviderIdOverride: Option<String>,
        _chatModelIdOverride: Option<String>,
        runtime: &SendMessageRuntime,
    ) -> Vec<ToolPrompt> {
        if runtime.permissionMode == AiPermissionMode::Disabled {
            return Vec::new();
        }
        if !runtime.availableTools.is_empty() {
            return runtime.availableTools.clone();
        }
        if functionType != FunctionType::CHAT || !runtime.modelConfig.capabilities.toolCall {
            return Vec::new();
        }
        self.tool_handler.registerDefaultTools();
        let host_environment = self.tool_handler.getHostEnvironmentDescriptor();
        let registered_tool_names = self.tool_handler.getAllToolNames();
        let categories = if runtime.useEnglish {
            SystemToolPrompts::getAIAllCategoriesEnForHost(
                false,
                runtime.chatModelHasDirectImage,
                false,
                false,
                runtime.chatModelHasDirectAudio,
                runtime.chatModelHasDirectVideo,
                &[],
                &host_environment,
            )
        } else {
            SystemToolPrompts::getAIAllCategoriesCnForHost(
                false,
                runtime.chatModelHasDirectImage,
                false,
                false,
                runtime.chatModelHasDirectAudio,
                runtime.chatModelHasDirectVideo,
                &[],
                &host_environment,
            )
        };
        let mut available_tools = categories
            .into_iter()
            .flat_map(|category| category.tools)
            .filter(|tool| registered_tool_names.contains(&tool.name))
            .map(systemToolPromptToModelToolPrompt)
            .collect::<Vec<_>>();
        available_tools.push(buildPackageProxyToolPrompt());
        available_tools
    }

    /// Composes the same tool surface for estimates and execution, while keeping prepared text tool-free.
    async fn composeAvailableTools(
        &mut self,
        functionType: FunctionType,
        chatId: Option<String>,
        promptFunctionType: PromptFunctionType,
        workspacePath: Option<String>,
        workspaceFolders: Vec<String>,
        runtime: &SendMessageRuntime,
    ) -> Result<Vec<ToolPrompt>, AiServiceError> {
        if runtime.permissionMode == AiPermissionMode::Disabled { return Ok(Vec::new()); }
        let tools = self.getAvailableToolsForFunction(
            functionType.clone(), chatId.clone(), Some(promptFunctionType.clone()),
            Some(runtime.chatConfiguration.profile.id.clone()), None, None, runtime,
        );
        let prompt_hooks = self.provider_runtime_context.prompt_hooks();
        applyToolPromptComposeHooksToAvailableTools(
            &prompt_hooks, tools, chatId, functionType, Some(promptFunctionType), runtime.useEnglish,
            &runtime.chatConfiguration, workspacePath, workspaceFolders,
        ).await
    }

    /// Estimates the request window using the same workspace context as message sending.
    #[allow(clippy::too_many_arguments)]
    pub async fn estimateRequestWindowFromMemory(
        &mut self,
        message: String,
        chatHistory: Vec<PromptTurn>,
        chatId: Option<String>,
        workspacePath: Option<String>,
        workspaceFolders: Vec<String>,
        promptFunctionType: PromptFunctionType,
        participantId: Option<String>,
        proxySenderName: Option<String>,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        publishEstimate: bool,
        runtime: SendMessageRuntime,
    ) -> Result<i64, AiServiceError> {
        let (windowSize, _) = self
            .estimateRequestWindowFromMemoryWithBreakdown(
                message,
                chatHistory,
                chatId,
                workspacePath,
                workspaceFolders,
                promptFunctionType,
                participantId,
                proxySenderName,
                chatProviderIdOverride,
                chatModelIdOverride,
                publishEstimate,
                runtime,
            )
            .await?;
        Ok(windowSize)
    }

    /// Estimates the request window and category breakdown using the same workspace context as message sending.
    #[allow(clippy::too_many_arguments)]
    pub async fn estimateRequestWindowFromMemoryWithBreakdown(
        &mut self,
        message: String,
        chatHistory: Vec<PromptTurn>,
        chatId: Option<String>,
        workspacePath: Option<String>,
        workspaceFolders: Vec<String>,
        promptFunctionType: PromptFunctionType,
        participantId: Option<String>,
        proxySenderName: Option<String>,
        _chatProviderIdOverride: Option<String>,
        _chatModelIdOverride: Option<String>,
        publishEstimate: bool,
        runtime: SendMessageRuntime,
    ) -> Result<(i64, Option<ContextWindowBreakdown>), AiServiceError> {
        let (preparedHistory, finalization) = operit_host_api::anr::observe("context.prepareHistory", self
            .prepareConversationHistory(
                chatHistory,
                message.clone(),
                chatId.clone(),
                workspacePath.clone(),
                workspaceFolders.clone(),
                promptFunctionType.clone(),
                participantId.clone(),
                proxySenderName,
                false,
                PromptPreparationPurpose::Estimate,
                &runtime,
            )).await?;
        let availableTools = operit_host_api::anr::observe("context.composeTools", self.composeAvailableTools(
            FunctionType::CHAT, chatId.clone(), promptFunctionType.clone(),
            workspacePath.clone(), workspaceFolders, &runtime,
        )).await?;
        let mut metadata = btree_to_value_map(&runtime.promptMetadata);
        metadata.extend(self.buildPromptFinalizeMetadata(
            chatId.clone(),
            Some(runtime.chatConfiguration.profile.id.clone()),
            workspacePath,
            &runtime.permissionMode,
            false,
            false,
            false,
        )?);
        let context = PromptHookContext {
            tools_enabled: Some(runtime.permissionMode != AiPermissionMode::Disabled),
            stage: "before_finalize_prompt".into(),
            chat_id: chatId,
            function_type: Some(function_type_name(&FunctionType::CHAT).into()),
            prompt_function_type: Some(prompt_function_type_name(&promptFunctionType).into()),
            raw_input: Some(message.clone()),
            processed_input: Some(message.clone()),
            prepared_history: preparedHistory,
            model_parameters: serialize_model_parameters(&runtime.modelParameters),
            available_tools: serialize_tools(&availableTools),
            metadata,
            ..PromptHookContext::default()
        };
        let finalized = {
            let prompt_hooks = self.provider_runtime_context.prompt_hooks();
            operit_host_api::anr::observe("context.finalizeHooks", finalize_estimate_prompt(context, &prompt_hooks))
                .await.map_err(AiServiceError::RequestFailed)?
        };
        let processedInput = finalized.processed_input
            .ok_or_else(|| AiServiceError::RequestFailed("Estimate hooks removed processed input".into()))?;
        let preparedHistory = Self::finalizeHistory(
            finalized.prepared_history, finalization, None, &message, &processedInput,
        ).await?;
        let request = SendMessageRequest {
            chat_history: preparedHistory,
            available_tools: availableTools,
            model_parameters: deserialize_model_parameters(&finalized.model_parameters)
                .map_err(AiServiceError::RequestFailed)?,
            thinking: RequestThinking::for_model(
                &runtime.modelConfig.thinking, runtime.modelConfig.thinkingLevel, true,
            ),
            ..Default::default()
        };
        self.preview_window(runtime.aiService, request, publishEstimate).await
    }

    pub fn registerExecutionContext(&mut self, context: MessageExecutionContext) {
        self.shared_state.update(|shared| {
            shared.active_execution_contexts.insert(context.executionId, context.clone());
        });
    }

    pub fn unregisterExecutionContext(&mut self, context: &MessageExecutionContext) {
        self.shared_state.update(|shared| {
            shared.active_execution_contexts.remove(&context.executionId);
        });
    }

    pub fn invalidateExecutionContext(
        &mut self,
        context: &mut MessageExecutionContext,
        reason: String,
    ) {
        AppLogger::v_with_level(
            TAG,
            &format!(
                "执行上下文已失效: id={}, reason={}",
                context.executionId, reason
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        context.isConversationActive = false;
        context.executionCancellation.cancel();
        self.shared_state.update(|shared| {
            if let Some(active) = shared.active_execution_contexts.get_mut(&context.executionId) {
                active.isConversationActive = false;
            }
        });
    }

    /// Invalidates every active execution and signals its waiting tasks.
    pub fn invalidateAllExecutionContexts(&mut self, reason: String) {
        self.cancelExecutionContexts(&reason);
    }

    /// Captures accounting from the same revision that invalidates execution registration.
    fn cancelExecutionContexts(&self, reason: &str) -> (TurnTokenUsage, Option<Arc<RequestTokenUsage>>) {
        AppLogger::v_with_level(TAG, &format!("准备失效全部执行上下文: reason={reason}"), operit_util::AppLogger::VERBOSE_LEVEL_2);
        let (signals, usage, request) = self.shared_state.update(|shared| {
            (shared.invalidateExecutionContexts(), shared.turn_token_usage.clone(), shared.current_request.clone())
        });
        for signal in signals {
            signal.cancel();
        }
        (usage, request)
    }

    /// Checks whether the execution still belongs to the active revision.
    fn isExecutionContextActiveInSharedState(
        shared_state: &Arc<Snapshot<EnhancedAISharedState>>,
        context: &MessageExecutionContext,
    ) -> bool {
        context.isConversationActive
            && !context
                .cancellationToken
                .as_ref()
                .is_some_and(MessageCancellationToken::isCancelled)
            && shared_state.load()
                .active_execution_contexts
                .get(&context.executionId)
                .is_some_and(|active| active.isConversationActive)
    }

    pub fn isExecutionContextActive(&self, context: &MessageExecutionContext) -> bool {
        Self::isExecutionContextActiveInSharedState(&self.shared_state, context)
    }

    pub fn startAssistantResponseRound(&mut self, context: &mut MessageExecutionContext) {
        context.roundManager.startNewRound();
    }

    pub fn setInputProcessingState(&mut self, newState: InputProcessingState) {
        self.input_processing_state.set_value(newState);
    }

    pub fn inputProcessingState(&self) -> MutableStateFlow<InputProcessingState> {
        self.input_processing_state.clone()
    }

    #[allow(non_snake_case)]
    /// Publishes the size and its breakdown as one request snapshot.
    pub fn requestWindowEstimateFlow(&self) -> MutableStateFlow<Option<(i64, Option<ContextWindowBreakdown>)>> {
        self.request_window_estimate_flow.clone()
    }

    /// Sends a user message through the prompt, provider, and tool loop.
    pub async fn sendMessage(
        &mut self,
        options: SendMessageOptions,
    ) -> Result<SharedAiResponseStream, AiServiceError> {
        if options
            .cancellationToken
            .as_ref()
            .is_some_and(MessageCancellationToken::isCancelled)
        {
            return Err(AiServiceError::RequestCancelled);
        }
        let configuration = self.resolveChatConfigurationForOptions(&options).await?;
        self.sendMessageWithConfiguration(options, configuration)
            .await
    }

    /// Executes one already resolved profile without selecting or invoking another configuration provider.
    pub async fn sendMessageWithConfiguration(
        &mut self,
        mut options: SendMessageOptions,
        configuration: ChatConfigurationResult,
    ) -> Result<SharedAiResponseStream, AiServiceError> {
        if options
            .cancellationToken
            .as_ref()
            .is_some_and(MessageCancellationToken::isCancelled)
        {
            return Err(AiServiceError::RequestCancelled);
        }
        configuration
            .validate()
            .map_err(AiServiceError::RequestFailed)?;
        options.participantName = Some(configuration.profile.name.clone());
        options.executionParticipantId = Some(configuration.profile.id.clone());
        options.chatConfiguration = Some(configuration.clone());
        let runtime = self.createSendMessageRuntime(&options, configuration).await?;
        self.sendMessageWithRuntime(options, runtime).await
    }

    /// Builds the canonical request shared by execution and current-participant context estimates.
    pub async fn chatConfigurationRequestForOptions(
        &self,
        options: &SendMessageOptions,
    ) -> Result<ChatConfigurationRequest, AiServiceError> {
        let support = self.provider_runtime_context.support();
        let defaultModelBinding = match (
            options.chatProviderIdOverride.as_ref(),
            options.chatModelIdOverride.as_ref(),
        ) {
            (Some(providerId), Some(modelId))
                if !providerId.trim().is_empty() && !modelId.trim().is_empty() =>
            {
                ProviderFunctionModelBinding {
                    providerId: providerId.clone(),
                    modelId: modelId.clone(),
                }
            }
            (None, None) => support
                .modelBindingForChat(options.chatId.as_deref(), options.functionType.clone()).await
                .map_err(AiServiceError::RequestFailed)?,
            _ => {
                return Err(AiServiceError::RequestFailed(
                    "Chat provider and model override must be set together".to_string(),
                ))
            }
        };
        Ok(ChatConfigurationRequest {
            purpose: ChatConfigurationPurpose::Execution,
            chatId: options.chatId.clone(),
            // The native API reads this owner's current canonical conversation record.
            chatExtension: None,
            participantId: options.executionParticipantId.clone(),
            promptFunctionType: options.promptFunctionType.clone(),
            defaultModelBinding,
            defaultTtsConfigId: support
                .defaultTtsConfigId()
                .map_err(AiServiceError::RequestFailed)?,
        })
    }

    /// Resolves a fresh execution from the current conversation binding and explicit participant.
    pub async fn resolveChatConfigurationForOptions(
        &self,
        options: &SendMessageOptions,
    ) -> Result<ChatConfigurationResult, AiServiceError> {
        self.provider_runtime_context
            .support()
            .resolveChatConfiguration(self.chatConfigurationRequestForOptions(options).await?)
            .await
            .map_err(AiServiceError::RequestFailed)
    }

    /// Selects the next request's model without changing an in-flight provider request.
    async fn refreshRequestModel(
        &mut self,
        options: &SendMessageOptions,
        runtime: &mut SendMessageRuntime,
    ) -> Result<(), AiServiceError> {
        let configuration = self.resolveChatConfigurationForOptions(options).await?;
        if configuration.profile.modelBinding != runtime.chatConfiguration.profile.modelBinding {
            let mut next = self.createSendMessageRuntime(options, configuration).await?;
            next.promptMetadata = std::mem::take(&mut runtime.promptMetadata);
            next.useEnglish = runtime.useEnglish;
            *runtime = next;
        }
        Ok(())
    }

    /// Resumes model processing with history already synchronized on the target CoreNode.
    pub async fn resume(
        &mut self,
        request: ResumeRequest,
    ) -> Result<SharedAiResponseStream, AiServiceError> {
        self.sendMessage(request.options).await
    }

    /// Takes the route intent produced by the completed tool batch.
    #[allow(non_snake_case)]
    pub fn takePendingRouteChange(&self) -> Option<RouteChangeIntent> {
        self.shared_state.update(|shared| shared.pendingRouteChange.take())
    }

    /// Requests the runtime-owned route controller to complete one route change.
    #[allow(non_snake_case)]
    pub async fn requestCoreRouteChange(
        &self,
        chatId: String,
        targetNodeId: String,
        resumeContext: CoreRouteResumeContext,
    ) -> Result<(), String> {
        self.tool_handler
            .runtimeSupport()
            .requestCoreRouteChange(chatId, targetNodeId, resumeContext)
            .await
    }

    /// Builds the chat runtime from its execution profile and recognition function bindings.
    #[allow(non_snake_case)]
    pub async fn createSendMessageRuntime(
        &mut self,
        options: &SendMessageOptions,
        configuration: ChatConfigurationResult,
    ) -> Result<SendMessageRuntime, AiServiceError> {
        configuration
            .validate()
            .map_err(AiServiceError::RequestFailed)?;
        let profile = &configuration.profile;
        let (modelConfig, modelParameters, selectedService) =
            self.multi_service_manager.getServiceBundleForModel(
                profile.modelBinding.providerId.clone(),
                profile.modelBinding.modelId.clone(),
            ).await?;
        let introPrompt = profile.introPrompt.clone();
        let aiName = profile.name.clone();
        let userPreferencesText = profile.userPreferencesText.clone();
        let permissionMode = if options.textOnly {
            AiPermissionMode::Disabled
        } else {
            self.tool_handler.getToolPermissionSystem().getAiPermissionMode().await
                .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?
        };

        Ok(SendMessageRuntime {
            textOnly: options.textOnly,
            permissionMode,
            chatConfiguration: configuration,
            promptMetadata: BTreeMap::new(),
            useEnglish: false,
            userPreferencesText,
            introPrompt,
            // The plugin execution profile already applies its persisted USER.md policy.
            // Do not let the retired Core preference silently veto the plugin's switch.
            disableUserPreferenceDescription: false,
            aiName,
            hasImageRecognition: self.multi_service_manager.hasImageRecognitionConfigured().await?,
            hasAudioRecognition: self.multi_service_manager.hasAudioRecognitionConfigured().await?,
            hasVideoRecognition: self.multi_service_manager.hasVideoRecognitionConfigured().await?,
            chatModelHasDirectAudio: modelConfig.capabilities.directAudio,
            chatModelHasDirectVideo: modelConfig.capabilities.directVideo,
            chatModelHasDirectImage: modelConfig.capabilities.directImage,
            useToolCallApi: modelConfig.capabilities.toolCall,
            modelConfig,
            modelParameters,
            availableTools: Vec::new(),
            aiService: selectedService,
        })
    }

    pub async fn sendMessageWithRuntime(
        &mut self,
        options: SendMessageOptions,
        runtime: SendMessageRuntime,
    ) -> Result<SharedAiResponseStream, AiServiceError> {
        // Cancellation can occur while waiting for the provider handle. Do not
        // register or launch a task from a generation that has already been cancelled.
        let executionGeneration = self.shared_state().execution_generation;
        let providerModel = operit_host_api::tracked_lock!("aiService", runtime.aiService).provider_model();
        let execContext = self.shared_state.update(|shared| {
            let context = shared.createExecutionContext(executionGeneration, &options)?;
            shared.beginTurn(&runtime.modelConfig, providerModel.clone());
            Ok::<_, AiServiceError>(context)
        })?;
        let schedulingContext = execContext.clone();
        operit_util::AppLogger::AppLogger::v_with_level(
            "CoreSend",
            "provider response task schedule start",
            operit_util::AppLogger::VERBOSE_LEVEL_5,
        );
        let responseStream = SharedAiResponseStream::timed();
        let toolRuntimeContext = toolRuntimeContextForConfiguration(
            &runtime.chatConfiguration,
            options.chatId.clone(),
            options.workspacePath.clone(),
            options.workspaceFolders.clone(),
        )?;
        let mut service = self.clone();
        let producerStream = responseStream.clone();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "enhanced-ai-response",
                Box::new(move || {
                    Box::pin(async move {
                        operit_util::AppLogger::AppLogger::v_with_level(
                            "CoreSend",
                            "provider response task entered",
                            operit_util::AppLogger::VERBOSE_LEVEL_5,
                        );
                        let cancellationToken = execContext.cancellationToken.clone();
                        let cancelled = execContext.cancelled();
                        let executionId = execContext.executionId;
                        let accountingRequest = execContext.accountingRequest.clone();
                        let result = tokio::select! {
                            biased;
                            _ = cancelled => Err(AiServiceError::RequestCancelled),
                            result = ToolExecutionManager::scopeToolRuntimeContext(
                                toolRuntimeContext,
                                service.executeSendMessageWithRuntime(
                                    options,
                                    runtime,
                                    producerStream.clone(),
                                    execContext,
                                ),
                            ) => result,
                        };
                        if matches!(&result, Err(AiServiceError::RequestCancelled)) {
                            let request = accountingRequest.load();
                            if let Some(request) = request.as_ref() {
                                request.finishStartedRecord().await;
                            }
                        }
                        service.shared_state.update(|shared| {
                            shared.active_execution_contexts.remove(&executionId);
                        });
                        if let Err(error) = result {
                            let cancelled = matches!(error, AiServiceError::RequestCancelled)
                                || cancellationToken
                                    .as_ref()
                                    .is_some_and(MessageCancellationToken::isCancelled)
                                || service.shared_state().execution_generation
                                    != executionGeneration;
                            // A late cancellation error belongs to the old task, not
                            // the current chat state or a newly started response.
                            if !cancelled {
                                let message = error.to_string();
                                producerStream.set_terminal_failure(message.clone());
                                service.setInputProcessingState(InputProcessingState::Error {
                                    message,
                                });
                            }
                        }
                        producerStream.close();
                        operit_util::AppLogger::AppLogger::v_with_level(
                            "CoreSend",
                            "provider response task closed output streams",
                            operit_util::AppLogger::VERBOSE_LEVEL_5,
                        );
                    })
                }),
            )
            .map_err(|error| {
                self.unregisterExecutionContext(&schedulingContext);
                AiServiceError::RequestFailed(error.to_string())
            })?;
        operit_util::AppLogger::AppLogger::v_with_level(
            "CoreSend",
            "provider response task scheduled",
            operit_util::AppLogger::VERBOSE_LEVEL_5,
        );
        Ok(responseStream)
    }

    async fn prepareSendRequest(
        &mut self,
        options: &SendMessageOptions,
        runtime: &mut SendMessageRuntime,
        context: &mut MessageExecutionContext,
    ) -> Result<Option<(PreparedRequestWindow, SendMessageRequest)>, AiServiceError> {
        // System composition and finalization belong to one preparation. Estimates
        // use their own runtime and intentionally do not inherit this identity.
        runtime.promptMetadata.insert("promptPreparationId".to_string(), uuid::Uuid::new_v4().to_string());
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage调用开始: 功能类型={}, 提示词类型={}",
                function_type_name(&options.functionType),
                prompt_function_type_name(&options.promptFunctionType)
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        self.shared_state.update(|shared| shared.pendingRouteChange = None);
        if !options.isSubTask {
            self.resetResponseRound();
            self.setInputProcessingState(InputProcessingState::Processing {
                message: "enhanced_processing_message".to_string(),
            });
        }

        let runtimeSupport = self.provider_runtime_context.shared_support();
        let startTime = runtimeSupport.messageTimingNow();
        let (preparedHistory, finalization) = self
            .prepareConversationHistory(
                std::mem::take(&mut context.conversationHistory),
                options.message.clone(),
                options.chatId.clone(),
                options.workspacePath.clone(),
                options.workspaceFolders.clone(),
                options.promptFunctionType.clone(),
                Some(runtime.chatConfiguration.profile.id.clone()),
                options.proxySenderName.clone(),
                options.isSubTask,
                PromptPreparationPurpose::Send,
                runtime,
            )
            .await?;
        let tAfterPrepareHistory = runtimeSupport.messageTimingNow();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage本地耗时: prepareConversationHistory={}ms",
                tAfterPrepareHistory.startedAtMs.saturating_sub(startTime.startedAtMs)
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        if !self.isExecutionContextActive(context) {
            return Ok(None);
        }

        if !options.isSubTask {
            self.setInputProcessingState(InputProcessingState::Connecting {
                message: "enhanced_connecting_service".to_string(),
            });
        }

        let availableTools = self
            .composeAvailableTools(
                options.functionType.clone(),
                options.chatId.clone(),
                options.promptFunctionType.clone(),
                options.workspacePath.clone(),
                options.workspaceFolders.clone(),
                runtime,
            )
            .await?;
        let tAfterGetTools = runtimeSupport.messageTimingNow();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage本地耗时: getAvailableToolsForFunction={}ms",
                tAfterGetTools.startedAtMs.saturating_sub(tAfterPrepareHistory.startedAtMs)
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        let mut finalizeMetadata = btree_to_value_map(&runtime.promptMetadata);
        finalizeMetadata.extend(self.buildPromptFinalizeMetadata(
            options.chatId.clone(),
            Some(runtime.chatConfiguration.profile.id.clone()),
            options.workspacePath.clone(),
            &runtime.permissionMode,
            options.enableThinking,
            options.stream,
            options.isSubTask,
        )?);
        let mut prompt = PromptHookContext {
            tools_enabled: Some(runtime.permissionMode != AiPermissionMode::Disabled),
            chat_id: options.chatId.clone(),
            function_type: Some(function_type_name(&options.functionType).into()),
            prompt_function_type: Some(prompt_function_type_name(&options.promptFunctionType).into()),
            raw_input: Some(options.message.clone()),
            processed_input: Some(options.message.clone()),
            prepared_history: preparedHistory,
            model_parameters: serialize_model_parameters(&runtime.modelParameters),
            available_tools: serialize_tools(&availableTools),
            metadata: finalizeMetadata,
            ..PromptHookContext::default()
        };
        let hooks = self.provider_runtime_context.prompt_hooks();
        for stage in ["before_finalize_prompt", "before_send_to_model"] {
            prompt.stage = stage.into();
            let previousInput = prompt.processed_input.clone();
            prompt =
                hooks.dispatchPromptFinalizeHooks(prompt).await.map_err(AiServiceError::RequestFailed)?;
            prompt.processed_input = prompt.processed_input.or(previousInput);
        }

        // Later tool rounds must see the same parameter overrides as the first request.
        runtime.modelParameters =
            deserialize_model_parameters(&prompt.model_parameters).map_err(AiServiceError::RequestFailed)?;

        if !self.isExecutionContextActive(context) {
            return Ok(None);
        }
        context.conversationHistory = Self::finalizeHistory(
            prompt.prepared_history,
            finalization,
            options.callbacks.as_deref(),
            &options.message,
            prompt.processed_input.as_deref().unwrap_or(&options.message),
        ).await?;
        let mut request = options.provider_request(runtime, &context.conversationHistory, &availableTools);
        let (requestWindowSize, input) = self.estimate_input_window(&runtime.aiService, &mut request).await?;
        let mut window = PreparedRequestWindow::default();
        window.input = input;
        window.advance(&request.chat_history, availableTools);
        self.publishRequestWindowEstimateWithBreakdown(
            requestWindowSize,
            window.breakdown(requestWindowSize),
        );
        let tBeforeRequest = runtimeSupport.messageTimingNow();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage请求前准备耗时: {}ms, 流式输出: {}",
                tBeforeRequest.startedAtMs.saturating_sub(startTime.startedAtMs),
                options.stream
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        Ok(self.isExecutionContextActive(context).then_some((window, request)))
    }

    /// Marks the first output of each attempt, including a restored streaming request.
    fn startsAttemptOutput(event: &AiResponseEvent, waiting: &mut bool) -> bool {
        if matches!(event, AiResponseEvent::Restore(_)) {
            *waiting = true;
        }
        event.has_model_output() && std::mem::take(waiting)
    }

    async fn executeSendMessageWithRuntime(
        &mut self,
        options: SendMessageOptions,
        mut runtime: SendMessageRuntime,
        responseStream: SharedAiResponseStream,
        mut execContext: MessageExecutionContext,
    ) -> Result<(), AiServiceError> {
        // The context is registered before scheduling, so cancellation also covers
        // workers that have not started yet. They must not publish state or run hooks.
        if !self.isExecutionContextActive(&execContext) {
            self.unregisterExecutionContext(&execContext);
            return Ok(());
        }
        let Some((window, request)) = self.prepareSendRequest(&options, &mut runtime, &mut execContext).await? else {
            self.unregisterExecutionContext(&execContext);
            return Ok(());
        };
        let runtimeSupport = self.provider_runtime_context.shared_support();
        let logChatId = options.chatId.as_deref().unwrap_or("__DEFAULT_CHAT__");
        let requestStartTime = runtimeSupport.messageTimingNow();
        let providerModel = {
            let service = operit_host_api::tracked_lock!("aiService", runtime.aiService);
            service.provider_model()
        };
        AppLogger::v_with_level(
            TAG,
            &format!("provider send_message begin chatId={} providerModel={}", logChatId, providerModel),
            operit_util::AppLogger::VERBOSE_LEVEL_3,
        );
        let (turnUsage, tokenRequest);
        let toolCall = AtomicBool::new(false);
        let providerResult = {
            let mut service = operit_host_api::tracked_lock!("aiService", runtime.aiService);
            if !self.isExecutionContextActive(&execContext) {
                self.unregisterExecutionContext(&execContext);
                return Ok(());
            }
            service.reset_token_counts();
            (turnUsage, tokenRequest) = self.beginRequestTokenUsage(
                &execContext,
                runtime.aiService.clone(),
                options.functionType.clone(),
                UsageRequestSource::CHAT_RESPONSE,
                options.chatId.clone(),
            )?;
            tokenRequest.setAttribution(
                options.stream,
                runtime.modelConfig.providerId.clone(),
                String::new(),
                mask_api_key_fingerprint(&runtime.modelConfig.apiKey),
            );
            ChatGuidanceInbox::modelRequest(options.guidanceInbox.as_ref(), &toolCall,
                service.send_message(request)).await
        };
        let Some(providerResult) = providerResult else {
            self.pauseModelRequest(&runtime, &turnUsage, &tokenRequest).await;
            return Ok(());
        };
        let mut provider_stream = match providerResult {
            Ok(stream) => stream,
            Err(error) => {
                tokenRequest.markStatus(if matches!(error, AiServiceError::RequestCancelled) {
                    UsageRequestStatus::CANCELLED
                } else {
                    UsageRequestStatus::FAILED
                });
                turnUsage.finishRequest(&tokenRequest, runtimeSupport.clone()).await;
                self.invalidateExecutionContext(&mut execContext, "sendMessage.provider.error".to_string());
                AppLogger::e(TAG, &format!("发送消息时发生错误: {}", error));
                self.unregisterExecutionContext(&execContext);
                return Err(error);
            }
        };
        execContext.preparedRequest = Some(window);
        self.startAssistantResponseRound(&mut execContext);
        if !options.isSubTask {
            self.shared_state.update(|shared| shared.responseRound = execContext.roundManager.roundIndex);
        }

        let mut totalChars = 0usize;
        let mut isFirstChunk = true;
        let mut chunkCount = 0;
        let activeExecutionState = self.shared_state.clone();
        let mut collectionError = None;
        let completed = ChatGuidanceInbox::modelRequest(options.guidanceInbox.as_ref(), &toolCall, provider_stream
            .collect(&mut |event| {
                if !Self::isExecutionContextActiveInSharedState(&activeExecutionState, &execContext)
                    || collectionError.is_some()
                {
                    return;
                }
                if Self::startsAttemptOutput(&event, &mut isFirstChunk) {
                    if !options.isSubTask {
                        self.setInputProcessingState(InputProcessingState::Receiving {
                            message: "enhanced_receiving_response".into(),
                        });
                    }
                    runtimeSupport.logMessageTiming(
                        "enhanced.sendMessage.firstResponseChunk",
                        requestStartTime.clone(),
                        Some(format!(
                            "functionType={}, stream={}",
                            function_type_name(&options.functionType),
                            options.stream
                        )),
                    );
                }
                if event.has_model_output() {
                    tokenRequest.markFirstOutput();
                }
                chunkCount += 1;
                totalChars += event.payload_bytes();
                collectionError = Self::forwardResponseEvent(&mut execContext, &responseStream, event).err();
                toolCall.store(execContext.roundManager.hasToolCall(), Ordering::Release);
            })).await;
        if completed.is_none() {
            self.pauseModelRequest(&runtime, &turnUsage, &tokenRequest).await;
            return Ok(());
        }
        if let Some(error) = collectionError {
            return Err(AiServiceError::RequestFailed(error));
        }

        if !self.isExecutionContextActive(&execContext) {
            tokenRequest.markStatus(UsageRequestStatus::CANCELLED);
        } else if provider_stream.terminal_failure().is_some() {
            tokenRequest.markStatus(UsageRequestStatus::FAILED);
        }
        let tokens = turnUsage.finishRequest(&tokenRequest, runtimeSupport.clone()).await;
        if !self.isExecutionContextActive(&execContext) {
            self.unregisterExecutionContext(&execContext);
            return Ok(());
        }

        if let Err(error) = ensure_response_completed(provider_stream.as_ref()) {
            self.invalidateExecutionContext(&mut execContext, "sendMessage.providerStream.error".to_string());
            self.unregisterExecutionContext(&execContext);
            return Err(error);
        }

        self.record_window_measurement(&execContext, &tokenRequest);
        let (inputTokens, cachedInputTokens, outputTokens) =
            (tokens.input, tokens.cached_input, tokens.output);
        AppLogger::i(
            TAG,
            &format!(
                "provider send_message end chatId={} providerModel={} inputTokens={} outputTokens={} cachedInputTokens={} chunkCount={} totalChars={}",
                logChatId,
                providerModel,
                inputTokens,
                outputTokens,
                cachedInputTokens,
                chunkCount,
                totalChars
            ),
        );
        let snapshot = turnUsage.snapshot();
        let (accumulatedInputTokenCount, accumulatedOutputTokenCount, accumulatedCachedInputTokenCount) =
            (snapshot.inputTokens, snapshot.outputTokens, snapshot.cachedInputTokens);
        AppLogger::v_with_level(
            TAG,
            &format!(
                "Token count updated for {}. Input: {}, Output: {}, CachedInput: {}. Turn Accumulated: {}, {}, {}",
                function_type_name(&options.functionType),
                inputTokens,
                outputTokens,
                cachedInputTokens,
                accumulatedInputTokenCount,
                accumulatedOutputTokenCount,
                accumulatedCachedInputTokenCount
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        runtimeSupport.logMessageTiming(
            "enhanced.sendMessage.streamComplete",
            requestStartTime.clone(),
            Some(format!(
                "functionType={}, totalChars={}, stream={}",
                function_type_name(&options.functionType),
                totalChars,
                options.stream
            )),
        );

        if let Err(error) =
            self.processStreamCompletion(&responseStream, &mut execContext, &options, &mut runtime).await
        {
            self.invalidateExecutionContext(&mut execContext, "processStreamCompletion.error".to_string());
            AppLogger::e(TAG, &format!("处理流完成时发生错误: {}", error));
            self.unregisterExecutionContext(&execContext);
            return Err(error);
        }
        self.finishSendRequest(&options, &runtime, execContext, responseStream).await
    }

    /// Close only this provider request. The outer turn persists its partial output,
    /// commits the reserved submissions and continues using the same execution lease.
    async fn pauseModelRequest(&self, runtime: &SendMessageRuntime, usage: &TurnTokenUsage, request: &RequestTokenUsage) {
        request.markStatus(UsageRequestStatus::CANCELLED);
        runtime.aiService.lock().await.cancel_streaming();
        usage.finishRequest(request, self.provider_runtime_context.shared_support()).await;
    }

    async fn finishSendRequest(
        &mut self,
        options: &SendMessageOptions,
        runtime: &SendMessageRuntime,
        mut execContext: MessageExecutionContext,
        responseStream: SharedAiResponseStream,
    ) -> Result<(), AiServiceError> {
        let runtimeSupport = self.provider_runtime_context.shared_support();
        let logChatId = options.chatId.as_deref().unwrap_or("__DEFAULT_CHAT__");
        AppLogger::v_with_level(
            TAG,
            &format!(
                "response completion processing done chatId={} executionId={}",
                logChatId, execContext.executionId
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        if !self.isExecutionContextActive(&execContext) {
            AppLogger::v_with_level(
                TAG,
                &format!(
                    "response completion inactive chatId={} executionId={}",
                    logChatId, execContext.executionId
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_2,
            );
            self.unregisterExecutionContext(&execContext);
            return Ok(());
        }

        let mut preparedRequest = execContext
            .preparedRequest
            .take()
            .expect("completed execution must retain its last prepared request");
        preparedRequest
            .completeHistory(&mut execContext.conversationHistory, || execContext.roundManager.parts());
        let contextWindowStart = runtimeSupport.messageTimingNow();
        let mut request = options.provider_request(runtime, &execContext.conversationHistory, &preparedRequest.availableTools);
        let completedContextWindow = match self.estimate_input_window(&runtime.aiService, &mut request).await {
            Ok((windowSize, input)) => {
                preparedRequest.input = input;
                preparedRequest.appendHistory(&request.chat_history);
                Some((windowSize, preparedRequest.breakdown(windowSize)))
            }
            Err(error) => {
                AppLogger::w(TAG, &format!("Completed request window estimate failed: {error}"));
                None
            }
        };
        // Cancellation while the estimator was awaiting must not publish a
        // completed window or close a cancelled execution as a successful turn.
        if !self.isExecutionContextActive(&execContext) {
            self.unregisterExecutionContext(&execContext);
            return Ok(());
        }
        if let Some((windowSize, breakdown)) = completedContextWindow {
            self.publishRequestWindowEstimateWithBreakdown(windowSize, breakdown);
        }
        if !options.isSubTask && !runtime.textOnly {
            self.recordConversationContext(
                options.chatId.as_deref(),
                runtime,
                &execContext.conversationHistory,
                &preparedRequest.availableTools,
                options.enableThinking,
            );
        }
        AppLogger::v_with_level(
            TAG,
            &format!(
            "completed request window from prepared state chatId={} executionId={} elapsedMs={} success={}",
            logChatId, execContext.executionId,
            runtimeSupport.messageTimingNow().startedAtMs.saturating_sub(contextWindowStart.startedAtMs),
            completedContextWindow.is_some(),
        ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        AppLogger::v_with_level(
            TAG,
            &format!(
                "response post-processing done chatId={} executionId={}",
                logChatId, execContext.executionId
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        self.unregisterExecutionContext(&execContext);

        self.shared_state.update(|shared| {
            shared.last_reply_content = Some(execContext.roundManager.getDisplayContent());
            shared.last_turn_context_window = completedContextWindow.map(|(windowSize, _)| windowSize);
        });
        responseStream.close();
        AppLogger::v_with_level(
            TAG,
            &format!("response stream closed chatId={} executionId={}", logChatId, execContext.executionId),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        Ok(())
    }

    /// Applies finalized results and collects exactly one model response round.
    async fn processToolResults(
        &mut self,
        collector: &SharedAiResponseStream,
        continuation: ToolResultContinuation,
        context: &mut MessageExecutionContext,
        options: &SendMessageOptions,
        runtime: &mut SendMessageRuntime,
    ) -> Result<bool, AiServiceError> {
        let ToolResultContinuation { results, parts: toolResultParts } = continuation;
        let toolNames = results.iter().map(|result| result.toolName.clone()).collect::<Vec<_>>().join(", ");
        let toolResultMessageLen = toolResultParts.iter().map(|part| part.content.len()).sum::<usize>();
        if toolResultParts.is_empty() {
            return Err(AiServiceError::RequestFailed(
                "Tool continuation requires a nonblank finalized result message".to_string(),
            ));
        }

        let displayToolNames =
            if toolNames.trim().is_empty() { "warning".to_string() } else { toolNames.clone() };
        let successCount = results.iter().filter(|result| result.success).count();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.tool_result.start executionId={} round={} resultCount={} successCount={} tools=[{}] messageBytes={} historyTurns={}",
                context.executionId,
                context.roundManager.roundIndex,
                results.len(),
                successCount,
                displayToolNames,
                toolResultMessageLen,
                context.conversationHistory.len()
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        if !self.isExecutionContextActive(context) {
            return Ok(false);
        }

        if !options.isSubTask {
            self.setInputProcessingState(InputProcessingState::ProcessingToolResult {
                toolName: displayToolNames.clone(),
            });
        }

        if !self.isExecutionContextActive(context) {
            return Ok(false);
        }

        context.conversationHistory.push(PromptTurn::from_parts(
            if results.is_empty() { PromptTurnKind::USER } else { PromptTurnKind::TOOL_RESULT },
            toolResultParts,
        ));

        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.tool_result.history_ready executionId={} round={} historyTurns={} messageBytes={}",
                context.executionId,
                context.roundManager.roundIndex,
                context.conversationHistory.len(),
                toolResultMessageLen
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        if context.guidanceInbox.as_ref().is_some_and(ChatGuidanceInbox::reserveAtToolBoundary) {
            AppLogger::i(
                TAG,
                &format!(
                    "chat.guidance.pause_before_model_request executionId={} round={}",
                    context.executionId, context.roundManager.roundIndex
                ),
            );
            return Ok(false);
        }
        self.startAssistantResponseRound(context);
        if !options.isSubTask {
            self.shared_state.update(|shared| shared.responseRound = context.roundManager.roundIndex);
        }
        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.response.round_started executionId={} round={} reason=tool_result tools=[{}]",
                context.executionId, context.roundManager.roundIndex, displayToolNames
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        self.refreshRequestModel(
            &SendMessageOptions {
                chatId: options.chatId.clone(),
                functionType: options.functionType.clone(),
                promptFunctionType: options.promptFunctionType.clone(),
                executionParticipantId: Some(runtime.chatConfiguration.profile.id.clone()),
                chatProviderIdOverride: options.chatProviderIdOverride.clone(),
                chatModelIdOverride: options.chatModelIdOverride.clone(),
                textOnly: runtime.textOnly,
                ..SendMessageOptions::new()
            },
            runtime,
        )
        .await?;

        let availableTools = self
            .composeAvailableTools(
                options.functionType.clone(),
                options.chatId.clone(),
                options.promptFunctionType.clone(),
                context.workspacePath.clone(),
                context.workspaceFolders.clone(),
                runtime,
            )
            .await?;

        let mut request = options.provider_request(runtime, &context.conversationHistory, &availableTools);
        let (currentTokens, input) = self.estimate_input_window(&runtime.aiService, &mut request).await?;
        if !self.isExecutionContextActive(context) {
            return Ok(false);
        }
        let window = context.preparedRequest.as_mut().expect("tool round requires a prepared request");
        window.input = input;
        window.advance(&request.chat_history, availableTools);
        self.publishRequestWindowEstimateWithBreakdown(currentTokens, window.breakdown(currentTokens));
        let currentChatHistory = &request.chat_history;
        let availableTools = &request.available_tools;

        if options.maxTokens > 0 {
            let usageRatio = currentTokens as f64 / options.maxTokens as f64;
            if usageRatio >= options.tokenUsageThreshold {
                if !options.isSubTask && !runtime.textOnly {
                    self.recordConversationContext(
                        options.chatId.as_deref(),
                        runtime,
                        currentChatHistory,
                        availableTools,
                        options.enableThinking,
                    );
                }
                AppLogger::w(
                    TAG,
                    &format!(
                        "chat.token_limit executionId={} round={} currentTokens={} maxTokens={} usageRatio={:.4} threshold={:.4}",
                        context.executionId,
                        context.roundManager.roundIndex,
                        currentTokens,
                        options.maxTokens,
                        usageRatio,
                        options.tokenUsageThreshold
                    ),
                );
                // Compaction retains this request window while request accounting stays on the turn.
                self.shared_state.update(|shared| {
                    shared.last_turn_context_window = Some(currentTokens);
                    shared.last_reply_content = Some(context.roundManager.getDisplayContent());
                });
                if let Some(callback) = options.onTokenLimitExceeded {
                    callback();
                }
                if let Some(callbacks) = options.callbacks.as_ref() {
                    callbacks.onTokenLimitExceeded();
                }
                self.invalidateExecutionContext(context, "processToolResults.tokenLimit".to_string());
                return Ok(false);
            }
        }

        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.model_request.after_tool_result executionId={} round={} tools=[{}] historyTurns={} availableTools={} stream={}",
                context.executionId,
                context.roundManager.roundIndex,
                displayToolNames,
                currentChatHistory.len(),
                availableTools.len(),
                options.stream
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        let (turnUsage, tokenRequest);
        let toolCall = AtomicBool::new(false);
        let responseResult = {
            let mut service = operit_host_api::tracked_lock!("aiService", runtime.aiService);
            if !self.isExecutionContextActive(context) {
                return Ok(false);
            }
            let providerModel = service.provider_model();
            self.shared_state.update(|shared| shared.setRequestModel(&runtime.modelConfig, providerModel.clone()));
            service.reset_token_counts();
            (turnUsage, tokenRequest) = self.beginRequestTokenUsage(
                context,
                runtime.aiService.clone(),
                options.functionType.clone(),
                UsageRequestSource::TOOL_RESULT_RESPONSE,
                options.chatId.clone(),
            )?;
            tokenRequest.setAttribution(
                options.stream,
                runtime.modelConfig.providerId.clone(),
                String::new(),
                mask_api_key_fingerprint(&runtime.modelConfig.apiKey),
            );
            ChatGuidanceInbox::modelRequest(options.guidanceInbox.as_ref(), &toolCall,
                service.send_message(request)).await
        };
        let Some(responseResult) = responseResult else {
            self.pauseModelRequest(runtime, &turnUsage, &tokenRequest).await;
            return Ok(false);
        };
        let mut response = match responseResult {
            Ok(response) => response,
            Err(error) => {
                tokenRequest.markStatus(if matches!(error, AiServiceError::RequestCancelled) {
                    UsageRequestStatus::CANCELLED
                } else {
                    UsageRequestStatus::FAILED
                });
                turnUsage.finishRequest(&tokenRequest, self.provider_runtime_context.shared_support()).await;
                return Err(error);
            }
        };

        if !self.isExecutionContextActive(context) {
            tokenRequest.markStatus(UsageRequestStatus::CANCELLED);
            turnUsage.finishRequest(&tokenRequest, self.provider_runtime_context.shared_support()).await;
            return Ok(false);
        }

        let mut isFirstChunk = true;
        let activeExecutionState = self.shared_state.clone();
        let mut chunkCount = 0usize;
        let mut totalChars = 0usize;
        let mut collectionError = None;
        let completed = ChatGuidanceInbox::modelRequest(options.guidanceInbox.as_ref(), &toolCall, response
            .collect(&mut |event| {
                if !Self::isExecutionContextActiveInSharedState(&activeExecutionState, context)
                    || collectionError.is_some()
                {
                    return;
                }
                if !options.isSubTask && Self::startsAttemptOutput(&event, &mut isFirstChunk) {
                    self.setInputProcessingState(InputProcessingState::Receiving {
                        message: "enhanced_receiving_tool_result".into(),
                    });
                }
                if event.has_model_output() {
                    tokenRequest.markFirstOutput();
                }
                chunkCount += 1;
                totalChars += event.payload_bytes();
                collectionError = Self::forwardResponseEvent(context, collector, event).err();
                toolCall.store(context.roundManager.hasToolCall(), Ordering::Release);
            })).await;
        if completed.is_none() {
            self.pauseModelRequest(runtime, &turnUsage, &tokenRequest).await;
            return Ok(false);
        }
        if let Some(error) = collectionError {
            return Err(AiServiceError::RequestFailed(error));
        }

        if !self.isExecutionContextActive(context) {
            tokenRequest.markStatus(UsageRequestStatus::CANCELLED);
        } else if response.terminal_failure().is_some() {
            tokenRequest.markStatus(UsageRequestStatus::FAILED);
        }
        let tokens = turnUsage.finishRequest(&tokenRequest, self.provider_runtime_context.shared_support()).await;
        if !self.isExecutionContextActive(context) {
            return Ok(false);
        }
        ensure_response_completed(response.as_ref())?;
        self.record_window_measurement(context, &tokenRequest);
        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.model_response.after_tool_result_complete executionId={} round={} tools=[{}] chunkCount={} totalChars={}",
                context.executionId,
                context.roundManager.roundIndex,
                displayToolNames,
                chunkCount,
                totalChars
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        let (inputTokens, cachedInputTokens, outputTokens) =
            (tokens.input, tokens.cached_input, tokens.output);
        let snapshot = turnUsage.snapshot();
        let (accumulatedInputTokenCount, accumulatedOutputTokenCount, accumulatedCachedInputTokenCount) =
            (snapshot.inputTokens, snapshot.outputTokens, snapshot.cachedInputTokens);
        AppLogger::v_with_level(
            TAG,
            &format!(
                "Token count updated after tool result for {}. Input: {}, Output: {}, CachedInput: {}. Turn Accumulated: {}, {}, {}. executionId={}, round={}, tools=[{}]",
                function_type_name(&options.functionType),
                inputTokens,
                outputTokens,
                cachedInputTokens,
                accumulatedInputTokenCount,
                accumulatedOutputTokenCount,
                accumulatedCachedInputTokenCount,
                context.executionId,
                context.roundManager.roundIndex,
                displayToolNames
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        Ok(true)
    }

    /// Drives model and tool rounds iteratively so completed rounds release their futures.
    async fn processStreamCompletion(
        &mut self,
        collector: &SharedAiResponseStream,
        context: &mut MessageExecutionContext,
        options: &SendMessageOptions,
        runtime: &mut SendMessageRuntime,
    ) -> Result<(), AiServiceError> {
        let mut consecutiveEmptyResponses = 0;
        loop {
            if !self.isExecutionContextActive(context) {
                return Ok(());
            }

            if context.roundManager.is_empty() {
                consecutiveEmptyResponses += 1;
                if consecutiveEmptyResponses >= 3 {
                    return Err(AiServiceError::RequestFailed(
                        "模型连续 3 次返回空内容，请检查你的 API 上游服务。".to_string(),
                    ));
                }
            } else {
                consecutiveEmptyResponses = 0;
            }

            let continuation = match self.completeResponseRound(collector, context, options.disableWarning)? {
                ResponseRoundAction::Complete => return Ok(()),
                ResponseRoundAction::Continue(continuation) => continuation,
                ResponseRoundAction::ExecuteTools(invocations) => {
                    if runtime.textOnly {
                        return Err(AiServiceError::RequestFailed(
                            "Text-only replies cannot execute tools".into(),
                        ));
                    }
                    let Some(continuation) =
                        self.handleToolInvocation(collector, invocations, context, options, runtime).await?
                    else {
                        return Ok(());
                    };
                    continuation
                }
            };

            if !self.processToolResults(collector, continuation, context, options, runtime).await? {
                return Ok(());
            }
        }
    }

    /// Applies the canonical event once for tool coordination and forwards that same event downstream.
    fn forwardResponseEvent(
        context: &mut MessageExecutionContext,
        collector: &SharedAiResponseStream,
        event: AiResponseEvent,
    ) -> Result<(), String> {
        context.roundManager.state.apply(&event)?;
        collector.emit(event);
        Ok(())
    }

    /// Commits a valid round before selecting tools; text payloads never participate in dispatch.
    fn completeResponseRound(
        &mut self,
        collector: &SharedAiResponseStream,
        context: &mut MessageExecutionContext,
        disableWarning: bool,
    ) -> Result<ResponseRoundAction, AiServiceError> {
        if !self.isExecutionContextActive(context) {
            return Ok(ResponseRoundAction::Complete);
        }
        Self::forwardResponseEvent(context, collector, AiResponseEvent::RoundCommitted)
            .map_err(AiServiceError::RequestFailed)?;
        let parts = context.roundManager.parts();
        let invocations =
            ToolExecutionManager::invocationsFromParts(&parts).map_err(AiServiceError::RequestFailed)?;
        let hasBody = parts.iter().any(|part| {
            matches!(part.kind, MessagePartKind::Markdown | MessagePartKind::Status)
                && !part.content.trim().is_empty()
        });
        let hasThinking = parts
            .iter()
            .any(|part| part.kind == MessagePartKind::Thinking && !part.content.trim().is_empty());
        if !parts.is_empty() {
            context.conversationHistory.push(PromptTurn::from_parts(PromptTurnKind::ASSISTANT, parts));
        }
        if !invocations.is_empty() {
            return Ok(ResponseRoundAction::ExecuteTools(invocations));
        }
        if !hasBody && !disableWarning {
            let warning = if hasThinking {
                ENHANCED_PURE_THINKING_ONLY_WARNING
            } else {
                ENHANCED_EMPTY_RESPONSE_WARNING
            };
            let part = MessagePart::status(
                format!("warning-{}", uuid::Uuid::new_v4().simple()),
                0,
                warning.into(),
                BTreeMap::from([("type".into(), "warning".into())]),
            );
            collector.emit(AiResponseEvent::Part(part.clone()));
            return Ok(ResponseRoundAction::Continue(ToolResultContinuation {
                results: Vec::new(),
                parts: vec![part],
            }));
        }
        self.finalizeAssistantResponse(&context.roundManager.getDisplayContent());
        Ok(ResponseRoundAction::Complete)
    }

    async fn handleToolInvocation(
        &mut self,
        collector: &SharedAiResponseStream,
        mut toolInvocations: Vec<operit_tools::ToolExecutionManager::ToolInvocation>,
        context: &mut MessageExecutionContext,
        options: &SendMessageOptions,
        runtime: &mut SendMessageRuntime,
    ) -> Result<Option<ToolResultContinuation>, AiServiceError> {
        if !self.isExecutionContextActive(context) {
            return Ok(None);
        }

        if toolInvocations.is_empty() {
            return Err(AiServiceError::RequestFailed(
                "Tool dispatch requires at least one invocation".to_string(),
            ));
        }

        let userContext = context
            .conversationHistory
            .iter()
            .rev()
            .find(|turn| turn.kind == PromptTurnKind::USER)
            .map(|turn| turn.content.as_str());
        for invocation in &mut toolInvocations {
            configureModelFileRead(
                &mut invocation.tool,
                runtime.chatModelHasDirectImage,
                runtime.chatModelHasDirectAudio,
                runtime.chatModelHasDirectVideo,
                userContext.filter(|_| runtime.hasImageRecognition && !runtime.chatModelHasDirectImage),
                userContext.filter(|_| runtime.hasAudioRecognition && !runtime.chatModelHasDirectAudio),
            );
        }

        let toolNames = toolInvocations
            .iter()
            .map(|invocation| resolveToolDisplayName(&invocation.tool))
            .collect::<Vec<_>>()
            .join(", ");
        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.tool_call.handle_start executionId={} round={} toolCount={} tools=[{}] historyTurns={}",
                context.executionId,
                context.roundManager.roundIndex,
                toolInvocations.len(),
                toolNames,
                context.conversationHistory.len()
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        for invocation in &toolInvocations {
            if let Some(callback) = options.onToolInvocation.as_ref() {
                callback(resolveToolDisplayName(&invocation.tool));
            }
        }

        if !options.isSubTask && !toolInvocations.is_empty() {
            self.setInputProcessingState(InputProcessingState::ExecutingTool { toolName: toolNames.clone() });
        }

        if !self.isExecutionContextActive(context) {
            return Ok(None);
        }

        let toolBatch = context
            .awaitExecution(ToolExecutionManager::executeInvocations(
                &toolInvocations,
                &self.tool_handler,
                options.participantName.clone(),
                options.chatId.clone(),
                Some(runtime.chatConfiguration.profile.id.clone()),
                context.workspacePath.clone(),
                context.workspaceFolders.clone(),
                runtime.chatConfiguration.extensionOwner.clone(),
                runtime.chatConfiguration.executionData.clone(),
            ))
            .await;
        let Some(toolBatch) = toolBatch else {
            return Ok(None);
        };
        let ToolExecutionBatch { results: allToolResults, parts: toolResultParts, routeChangeIntent } =
            toolBatch.map_err(AiServiceError::RequestFailed)?;
        let routeChangeTargetNodeId = routeChangeIntent.as_ref().map(|intent| intent.targetNodeId.clone());
        if let Some(routeChangeIntent) = routeChangeIntent {
            self.shared_state.update(|shared| shared.pendingRouteChange = Some(routeChangeIntent.clone()));
        }
        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.tool_call.handle_executed executionId={} round={} toolCount={} resultCount={} messageBytes={}",
                context.executionId,
                context.roundManager.roundIndex,
                toolInvocations.len(),
                allToolResults.len(),
                toolResultParts.iter().map(|part| part.content.len()).sum::<usize>()
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        if !self.isExecutionContextActive(context) {
            return Ok(None);
        }

        for part in &toolResultParts {
            collector.emit(AiResponseEvent::Part(part.clone()));
        }

        if let Some(targetNodeId) = routeChangeTargetNodeId {
            AppLogger::i(
                TAG,
                &format!(
                    "chat.tool_call.route_pause executionId={} round={} targetNodeId={}",
                    context.executionId, context.roundManager.roundIndex, targetNodeId
                ),
            );
            return Ok(None);
        }

        Ok(Some(ToolResultContinuation { results: allToolResults, parts: toolResultParts }))
    }

    fn finalizeAssistantResponse(&mut self, content: &str) {
        self.shared_state.update(|shared| shared.last_reply_content = Some(content.to_string()));
    }

    /// Cancels the producer and settles its request before releasing turn accounting.
    pub async fn cancelConversation(&mut self) -> Result<(), AiServiceError> {
        let (turnUsage, request) = self.cancelExecutionContexts("cancelConversation");
        self.multi_service_manager.cancelAllStreaming().await;
        if let Some(request) = request {
            turnUsage.finishRequest(&request, self.provider_runtime_context.shared_support()).await;
        }
        self.input_processing_state
            .set_value(InputProcessingState::Idle);
        AppLogger::v_with_level(TAG, "Conversation canceled", operit_util::AppLogger::VERBOSE_LEVEL_2);
        self.shared_state.update(|shared| shared.last_turn_context_window = None);
        AppLogger::v_with_level(TAG, "Conversation cancellation complete", operit_util::AppLogger::VERBOSE_LEVEL_2);
        Ok(())
    }

    #[allow(non_snake_case)]
    pub fn getCurrentInputTokenCount(&self) -> i64 {
        self.captureCurrentTurnTokenSnapshot().inputTokens
    }

    #[allow(non_snake_case)]
    pub fn getCurrentOutputTokenCount(&self) -> i64 {
        self.captureCurrentTurnTokenSnapshot().outputTokens
    }

    #[allow(non_snake_case)]
    pub fn getCurrentCachedInputTokenCount(&self) -> i64 {
        self.captureCurrentTurnTokenSnapshot().cachedInputTokens
    }

    #[allow(non_snake_case)]
    pub fn getPerRequestTokenCounts(&self) -> Option<(i64, i64)> {
        self.turnTokenUsage().perRequestTokens()
    }

    #[allow(non_snake_case)]
    pub fn getRequestWindowEstimate(&self) -> Option<i64> {
        self.shared_state().request_window_estimate
    }

    #[allow(non_snake_case)]
    pub fn getRequestWindowBreakdown(&self) -> Option<ContextWindowBreakdown> {
        self.shared_state().request_window_breakdown
    }

    #[allow(non_snake_case)]
    pub fn getLastProviderModel(&self) -> Option<String> {
        self.shared_state().last_provider_model.clone()
    }

    /// Returns the configured display names, not the protocol provider type id.
    #[allow(non_snake_case)]
    pub fn getLastTurnModelIdentity(&self) -> Option<TurnModelIdentity> {
        self.shared_state().last_turn_model_identity.clone()
    }

    /// Shares accounting with the persistence owner for this exact turn.
    pub fn turnTokenUsage(&self) -> TurnTokenUsage {
        self.shared_state().turn_token_usage.clone()
    }

    /// Registers accounting atomically with execution invalidation while the provider is locked.
    fn beginRequestTokenUsage(
        &self, context: &MessageExecutionContext, service: SharedAIServiceHandle,
        functionType: FunctionType, source: UsageRequestSource, chatId: Option<String>,
    ) -> Result<(TurnTokenUsage, Arc<RequestTokenUsage>), AiServiceError> {
        let request = RequestTokenUsage::new(service, functionType, source, chatId);
        let usage = self.shared_state.update(|shared| {
            if !context.isConversationActive
                || context.cancellationToken.as_ref().is_some_and(MessageCancellationToken::isCancelled)
                || !shared.active_execution_contexts.get(&context.executionId)
                    .is_some_and(|active| active.isConversationActive)
            {
                return Err(AiServiceError::RequestCancelled);
            }
            shared.current_request = Some(request.clone());
            Ok(shared.turn_token_usage.clone())
        })?;
        context.accountingRequest.store(Some(request.clone()));
        usage.resetRequestTokens();
        Ok((usage, request))
    }

    /// Returns the completed estimate from this turn's actual prepared request.
    /// A failed or cancelled turn never falls back to a previous turn's value.
    #[allow(non_snake_case)]
    pub fn getLastTurnContextWindow(&self) -> Option<i64> {
        self.shared_state().last_turn_context_window
    }

    /// Returns settled request totals for the current turn regardless of terminal outcome.
    #[allow(non_snake_case)]
    pub fn captureCurrentTurnTokenSnapshot(&self) -> TurnTokenSnapshot {
        self.turnTokenUsage().snapshot()
    }

    #[allow(non_snake_case)]
    pub fn setCurrentTurnTokenCounts(
        &mut self,
        inputTokens: i64,
        outputTokens: i64,
        cachedInputTokens: i64,
    ) {
        self.turnTokenUsage().setSnapshot(TurnTokenSnapshot {
            inputTokens: inputTokens.max(0),
            outputTokens: outputTokens.max(0),
            cachedInputTokens: cachedInputTokens.max(0),
        });
    }

    #[allow(non_snake_case)]
    pub fn resetTokenCounters(&mut self) {
        self.turnTokenUsage().reset();
    }
}

impl std::fmt::Debug for EnhancedAIService {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("EnhancedAIService").finish_non_exhaustive()
    }
}

/// Replaces an existing current turn exactly, including explicit empty text.
fn apply_finalized_current_user_turn(
    preparedHistory: Vec<PromptTurn>,
    originalCurrentMessage: &str,
    finalizedCurrentMessage: &str,
) -> Vec<PromptTurn> {
    let mut history = preparedHistory;
    if let Some(lastTurn) = history.last_mut() {
        if lastTurn.kind == PromptTurnKind::USER && lastTurn.content == finalizedCurrentMessage {
            return history;
        }
        if lastTurn.kind == PromptTurnKind::USER && lastTurn.content == originalCurrentMessage {
            lastTurn.content = finalizedCurrentMessage.to_string();
            return history;
        }
    }

    if finalizedCurrentMessage.is_empty() {
        return history;
    }

    history.push(PromptTurn { parts: Vec::new(),
        kind: PromptTurnKind::USER,
        content: finalizedCurrentMessage.to_string(),
        tool_name: None,
        metadata: Default::default(),
    });
    history
}

/// Resolves proxy wrappers to the concrete tool name shown to users and callbacks.
fn resolveToolDisplayName(tool: &RuntimeAITool) -> String {
    if tool.name != "package_proxy" {
        return tool.name.clone();
    }
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == "tool_name")
        .map(|parameter| parameter.value.trim().to_string())
        .filter(|value| !value.is_empty())
        .unwrap_or_else(|| tool.name.clone())
}

#[allow(non_snake_case)]
fn buildPackageProxyToolPrompt() -> ToolPrompt {
    ToolPrompt {
        name: "package_proxy".to_string(),
        description: "Execute an activated package tool and wait up to 20 seconds. Completed calls return business results directly. Running work returns execution_id. Use package_wait to wait for completion. Read extra output pages only if needed.".to_string(),
        parameters: buildToolParametersJson(&[
            crate::chat::config::SystemToolPrompts::ToolParameterSchema {
                name: "tool_name".to_string(),
                value_type: "string".to_string(),
                description:
                    "Target tool name from an activated package (for example: packageName:toolName)"
                        .to_string(),
                required: true,
                default: None,
            },
            crate::chat::config::SystemToolPrompts::ToolParameterSchema {
                name: "params".to_string(),
                value_type: "object".to_string(),
                description: "JSON object of parameters to forward to the target tool".to_string(),
                required: true,
                default: None,
            },
            crate::chat::config::SystemToolPrompts::ToolParameterSchema {
                name: "timeout_ms".to_string(), value_type: "integer".to_string(),
                description: "Foreground wait from 0 to 20000 milliseconds, default 20000. Expiry keeps the execution running; 0 returns immediately.".to_string(),
                required: false, default: Some("20000".to_string()),
            },
        ]),
        parametersStructured: Some(vec![
            ToolParameterSchema {
                name: "tool_name".to_string(),
                r#type: "string".to_string(),
                description:
                    "Target tool name from an activated package (for example: packageName:toolName)"
                        .to_string(),
                required: true,
                default: None,
            },
            ToolParameterSchema {
                name: "params".to_string(),
                r#type: "object".to_string(),
                description: "JSON object of parameters to forward to the target tool".to_string(),
                required: true,
                default: None,
            },
            ToolParameterSchema {
                name: "timeout_ms".to_string(), r#type: "integer".to_string(),
                description: "Foreground wait from 0 to 20000 milliseconds, default 20000; expiry keeps execution running.".to_string(),
                required: false, default: Some("20000".to_string()),
            },
        ]),
        details: String::new(),
        notes: String::new(),
    }
}

fn systemToolPromptToModelToolPrompt(
    tool: crate::chat::config::SystemToolPrompts::ToolPrompt,
) -> ToolPrompt {
    ToolPrompt {
        name: tool.name,
        description: tool.description,
        parameters: buildToolParametersJson(&tool.parameters_structured),
        parametersStructured: Some(
            tool.parameters_structured
                .into_iter()
                .map(|parameter| ToolParameterSchema {
                    name: parameter.name,
                    r#type: parameter.value_type,
                    description: parameter.description,
                    required: parameter.required,
                    default: parameter.default,
                })
                .collect(),
        ),
        details: tool.details,
        notes: tool.notes,
    }
}

fn buildToolParametersJson(
    parameters: &[crate::chat::config::SystemToolPrompts::ToolParameterSchema],
) -> String {
    let mut properties = serde_json::Map::new();
    let mut required = Vec::new();
    for parameter in parameters {
        properties.insert(
            parameter.name.clone(),
            json!({
                "type": parameter.value_type,
                "description": parameter.description,
            }),
        );
        if parameter.required {
            required.push(parameter.name.clone());
        }
    }
    json!({
        "type": "object",
        "properties": properties,
        "required": required,
    })
    .to_string()
}

impl From<TokenCounts> for TurnTokenSnapshot {
    fn from(value: TokenCounts) -> Self {
        Self {
            inputTokens: value.input,
            outputTokens: value.output,
            cachedInputTokens: value.cached_input,
        }
    }
}

/// Filters actual model tools through existing hooks with the same resolved execution descriptor.
async fn applyToolPromptComposeHooksToAvailableTools(
    prompt_hooks: &PromptHookRegistry,
    availableTools: Vec<ToolPrompt>,
    chatId: Option<String>,
    functionType: FunctionType,
    promptFunctionType: Option<PromptFunctionType>,
    useEnglish: bool,
    configuration: &ChatConfigurationResult,
    workspacePath: Option<String>,
    workspaceFolders: Vec<String>,
) -> Result<Vec<ToolPrompt>, AiServiceError> {
    let toolContext = toolRuntimeContextForConfiguration(
        configuration, chatId.clone(), workspacePath, workspaceFolders,
    )?;
    let hookContext = ToolExecutionManager::scopeToolRuntimeContext(toolContext,
        prompt_hooks.dispatchToolPromptComposeHooks(PromptHookContext {
        stage: "filter_tool_call_tools".to_string(),
        tools_enabled: Some(true),
        chat_id: chatId.clone(),
        function_type: Some(function_type_name(&functionType).to_string()),
        prompt_function_type: promptFunctionType
            .as_ref()
            .map(prompt_function_type_name)
            .map(ToOwned::to_owned),
        use_english: Some(useEnglish),
        available_tools: serialize_tools(&availableTools),
        metadata: HashMap::from([(
            "executionContext".to_string(),
            json!({
                "chatId": chatId,
                "participantId": configuration.profile.id,
            }),
        )]),
        ..PromptHookContext::default()
    })).await.map_err(AiServiceError::RequestFailed)?;
    deserialize_tools(hookContext.available_tools)
}

/// Supplies model-only media policy from this turn without changing direct plugin SDK calls.
fn configureModelFileRead(
    tool: &mut RuntimeAITool,
    directImage: bool,
    directAudio: bool,
    directVideo: bool,
    imageIntent: Option<&str>,
    audioIntent: Option<&str>,
) {
    if tool.name != "read_file" { return; }
    tool.parameters.retain(|parameter| !matches!(parameter.name.as_str(),
        "direct_image" | "direct_audio" | "direct_video" | "intent" | "audio_intent"));
    for (name, value) in [
        ("direct_image", directImage), ("direct_audio", directAudio), ("direct_video", directVideo),
    ] {
        tool.parameters.push(operit_tools::ToolExecutionManager::ToolParameter {
            name: name.into(), value: value.to_string(),
        });
    }
    for (name, intent) in [("intent", imageIntent), ("audio_intent", audioIntent)] {
        if let Some(value) = intent {
            tool.parameters.push(operit_tools::ToolExecutionManager::ToolParameter {
                name: name.into(), value: value.into(),
            });
        }
    }
}

#[cfg(test)]
mod model_file_read_tests {
    use super::*;
    use operit_tools::ToolExecutionManager::ToolParameter;

    /// Uses captured model capabilities while keeping SDK full/part reads unchanged.
    #[test]
    fn configures_model_media_without_changing_plugin_reads() {
        for name in ["read_file", "read_file_full", "read_file_part"] {
            let mut tool = RuntimeAITool { name: name.into(), parameters: vec![
                ToolParameter { name: "path".into(), value: "image.png".into() },
                ToolParameter { name: "direct_image".into(), value: "false".into() },
                ToolParameter { name: "intent".into(), value: "old".into() },
            ] };
            let before = tool.clone();
            configureModelFileRead(&mut tool, true, false, false, None, Some("current question"));
            if name == "read_file" {
                let values = tool.parameters.iter().map(|p| (p.name.as_str(), p.value.as_str())).collect::<std::collections::BTreeMap<_, _>>();
                assert_eq!(values["direct_image"], "true");
                assert_eq!(values["direct_audio"], "false");
                assert_eq!(values["audio_intent"], "current question");
                assert!(!values.contains_key("intent"));
                assert_eq!(tool.parameters.len(), 5);
            } else {
                assert_eq!(tool, before);
            }
        }
    }


}

/// Constructs the native-authenticated tool snapshot from this turn's already-resolved configuration.
fn toolRuntimeContextForConfiguration(
    configuration: &ChatConfigurationResult,
    chatId: Option<String>,
    workspacePath: Option<String>,
    workspaceFolders: Vec<String>,
) -> Result<ToolRuntimeContext, AiServiceError> {
    configuration.validate().map_err(AiServiceError::RequestFailed)?;
    let context = ToolRuntimeContext {
        callerName: Some(configuration.profile.name.clone()),
        callerChatId: chatId,
        callerParticipantId: Some(configuration.profile.id.clone()),
        workspacePath,
        workspaceFolders,
        extensionOwner: configuration.extensionOwner.clone(),
        executionData: configuration.executionData.clone(),
    };
    context.validateExecutionContext().map_err(AiServiceError::RequestFailed)?;
    Ok(context)
}

/// Serializes one functional model role for prompt-hook metadata.
fn function_type_name(functionType: &FunctionType) -> &'static str {
    match functionType {
        FunctionType::CHAT => "CHAT",
        FunctionType::SUMMARY => "SUMMARY",
        FunctionType::TITLE_GENERATION => "TITLE_GENERATION",
        FunctionType::MEMORY => "MEMORY",
        FunctionType::UI_CONTROLLER => "UI_CONTROLLER",
        FunctionType::TRANSLATION => "TRANSLATION",
        FunctionType::GREP => "GREP",
        FunctionType::ROLE_RESPONSE_PLANNER => "ROLE_RESPONSE_PLANNER",
        FunctionType::IMAGE_RECOGNITION => "IMAGE_RECOGNITION",
        FunctionType::AUDIO_RECOGNITION => "AUDIO_RECOGNITION",
        FunctionType::VIDEO_RECOGNITION => "VIDEO_RECOGNITION",
    }
}

fn prompt_function_type_name(promptFunctionType: &PromptFunctionType) -> &'static str {
    match promptFunctionType {
        PromptFunctionType::CHAT => "CHAT",
        PromptFunctionType::VOICE => "VOICE",
    }
}

fn btree_to_value_map(source: &BTreeMap<String, String>) -> HashMap<String, Value> {
    source
        .iter()
        .map(|(key, value)| (key.clone(), Value::String(value.clone())))
        .collect()
}

fn value_to_btree_map(source: HashMap<String, Value>) -> BTreeMap<String, String> {
    source
        .into_iter()
        .map(|(key, value)| {
            let value = match value {
                Value::String(value) => value,
                other => other.to_string(),
            };
            (key, value)
        })
        .collect()
}

/// Projects persisted device-owned folders into one consistent local prompt namespace.
fn normalize_workspace_prompt_paths(
    primary: Option<&str>, folders: &[String], local_node_id: Option<&str>,
) -> Result<(Option<String>, Vec<String>), String> {
    let normalize = |path: &str| operit_vfs::VfsPath::addressOnNode(path, local_node_id);
    let primary = primary.filter(|path| !path.trim().is_empty()).map(normalize).transpose()?;
    let normalized_folders = folders.iter().filter(|path| !path.trim().is_empty())
        .map(|path| normalize(path)).collect::<Result<Vec<_>, _>>()?;
    let normalized_folders = workspace_prompt_directories(None, &normalized_folders)
        .into_iter().map(str::to_string).collect();
    Ok((primary, normalized_folders))
}

/// Deduplicates local VFS aliases while preserving distinct remote device addresses.
fn workspace_prompt_directories<'a>(primary: Option<&'a str>, folders: &'a [String]) -> Vec<&'a str> {
    let mut directories: Vec<&str> = Vec::new();
    for path in primary.into_iter().chain(folders.iter().map(String::as_str)).filter(|path| !path.trim().is_empty()) {
        if directories.iter().any(|existing| *existing == path
            || operit_vfs::VfsPath::relativeFileToolPath(existing, path).is_ok_and(|relative| relative == ".")) {
            continue;
        }
        directories.push(path);
    }
    directories
}

/// Exposes portable workspace roots to prompt hooks.
fn resolve_workspace_path_mappings(
    filesystem: &VisualFileSystem,
    workspace_path: Option<&str>,
    workspace_folders: &[String],
) -> Vec<WorkspacePathMapping> {
    workspace_prompt_directories(workspace_path, workspace_folders).into_iter()
        .filter_map(|path| filesystem.openWorkspacePath(path).ok())
        .map(|vfsPath| WorkspacePathMapping { vfsPath })
        .collect()
}

#[cfg(test)]
mod provider_error_callback_tests {
    use std::sync::Mutex;

    use super::*;

    /// Records retry errors and token-window events through the real callback contract.
    #[derive(Default)]
    struct CallbackEvents {
        errors: Mutex<Vec<String>>,
        tokenLimitExceeded: AtomicBool,
    }

    struct SwitchCallback;

    impl SendMessageCallbacks for SwitchCallback {
        /// Observes the fully composed target before restoring the previous device prompt.
        fn onSystemPrompt<'a>(&'a self, system: &'a mut String, toolsEnabled: bool) -> futures_util::future::BoxFuture<'a, Result<Option<PromptTurn>, String>> {
            Box::pin(async move {
                assert_eq!(system, "target after hooks");
                if !toolsEnabled { return Ok(None); }
                *system = "previous device".into();
                Ok(Some(PromptTurn::new(PromptTurnKind::SWITCH, "device delta")))
            })
        }

        /// Rejects unrelated error delivery in this prompt-only fixture.
        fn onNonFatalError(&self, _: ProviderNotice) { panic!("unexpected provider error"); }

        /// Rejects unrelated compaction in this prompt-only fixture.
        fn onTokenLimitExceeded(&self) { panic!("unexpected compaction"); }
    }

    /// Places a switch before the current input once, including when hooks already appended that input.
    #[tokio::test]
    async fn image_attachment_prefix_matches_when_replaying_signed_thinking() {
        use crate::chat::llmprovider::{
            ClaudeProvider::ClaudeProvider,
            ProviderMediaTestSupport::{send_request, TestImage},
        };
        use operit_model::{MessagePartData::AnthropicThinking, ModelConfigData::AnthropicPromptCachePolicy};

        let image = TestImage::new();
        let input = format!(
            r#"look {} <attachment path="/operitapp/workspaces/demo/photo.png">image</attachment>"#,
            image.link()
        );
        let provider = ClaudeProvider::new(
            "http://localhost".into(),
            String::new().into(),
            "test".into(),
            "CLAUDE".into(),
            vec![],
            true,
        )
        .with_anthropic_prompt_cache_policy(AnthropicPromptCachePolicy::Disabled);
        let request = async |history, current: &str| {
            let context = HistoryFinalization {
                fileDirectory: Some("/operitapp/workspaces/demo".into()),
                ..Default::default()
            };
            let turns = EnhancedAIService::finalizeHistory(history, context, None, current, current).await.unwrap();
            provider.create_request_body(&send_request(turns)).unwrap()
        };
        let first = request(vec![], &input).await;
        let mut thinking = MessagePart::thinking("t".into(), 0, "reason".into());
        thinking.providerData.anthropicThinking =
            Some(AnthropicThinking { thinking: "reason".into(), signature: Some("sig".into()) });
        let next = request(
            vec![
                PromptTurn::new(PromptTurnKind::USER, &input),
                PromptTurn::from_parts(
                    PromptTurnKind::ASSISTANT,
                    vec![thinking, MessagePart::markdown("a".into(), 1, "answer".into())],
                ),
            ],
            "continue",
        ).await;
        assert_eq!(first["messages"][0], next["messages"][0]);
        let blocks = &first["messages"][0]["content"];
        assert_eq!(blocks[0]["type"], "image");
        assert!(blocks[1]["text"].as_str().unwrap().contains(r#"path="photo.png""#));
        assert_eq!(next["messages"][1]["content"][0]["signature"], "sig");
    }

    /// Old device instructions must not replace the current tool-free system prompt.
    #[tokio::test]
    async fn disabled_tools_preserve_fresh_prompt_across_device_switches() {
        let mut prefix = PromptTurn::new(PromptTurnKind::SYSTEM, "previous device");
        let mut delta = PromptTurn::new(PromptTurnKind::SWITCH, "previous terminal");
        prefix.metadata.insert(SWITCH_EXTENSION.into(), true.into());
        delta.metadata.insert(SWITCH_EXTENSION.into(), true.into());
        let handoff = PromptTurn::new(PromptTurnKind::SWITCH, "user handoff");
        let mut history = vec![prefix, delta, handoff.clone()];
        let pinnedSystem = EnhancedAIService::takeDevicePrompt(&mut history, true);
        assert_eq!(history, [handoff.clone()]);
        history.insert(0, PromptTurn::new(PromptTurnKind::SYSTEM, "target after hooks"));
        let result = EnhancedAIService::finalizeHistory(
            history, HistoryFinalization { pinnedSystem, toolsDisabled: true, fileDirectory: None },
            Some(&SwitchCallback), "question", "question",
        ).await.unwrap();
        assert_eq!(result, [
            PromptTurn::new(PromptTurnKind::SYSTEM, "target after hooks"),
            handoff,
            PromptTurn::new(PromptTurnKind::USER, "question"),
        ]);
    }

    /// Keeps normal device replay intact when tools are enabled.
    #[tokio::test]
    async fn environment_switch_finalizes_prefix_and_current_input_once() {
        for hasCurrentInput in [false, true] {
            let mut prepared = vec![
                PromptTurn::new(PromptTurnKind::SYSTEM, "target after hooks"),
                PromptTurn::new(PromptTurnKind::ASSISTANT, "progress so far"),
            ];
            if hasCurrentInput { prepared.push(PromptTurn::new(PromptTurnKind::USER, "question")); }
            let finalized = EnhancedAIService::finalizeHistory(
                prepared, HistoryFinalization { pinnedSystem: Some("first device".into()), ..Default::default() }, Some(&SwitchCallback), "question", "processed question",
            ).await.unwrap();
            assert_eq!(finalized, [
                PromptTurn::new(PromptTurnKind::SYSTEM, "first device"),
                PromptTurn::new(PromptTurnKind::ASSISTANT, "progress so far"),
                PromptTurn::new(PromptTurnKind::SWITCH, "device delta"),
                PromptTurn::new(PromptTurnKind::USER, "processed question"),
            ]);
        }
        let resumed = EnhancedAIService::finalizeHistory(
            vec![
                PromptTurn::new(PromptTurnKind::SYSTEM, "target after hooks"),
                PromptTurn::new(PromptTurnKind::USER, "already submitted"),
            ], Default::default(), Some(&SwitchCallback), "", "",
        ).await.unwrap();
        assert_eq!(resumed[0].content, "previous device");
        assert_eq!(resumed[1].content, "already submitted");
        assert_eq!(resumed.last().unwrap().kind, PromptTurnKind::SWITCH);
        let estimate = EnhancedAIService::finalizeHistory(
            vec![PromptTurn::new(PromptTurnKind::SYSTEM, "fresh estimate")], HistoryFinalization { pinnedSystem: Some("first device".into()), ..Default::default() }, None, "", "",
        ).await.unwrap();
        assert_eq!(estimate, [PromptTurn::new(PromptTurnKind::SYSTEM, "first device")]);
    }

    impl SendMessageCallbacks for CallbackEvents {
        /// Retains the complete provider error without altering its text.
        fn onNonFatalError(&self, notice: ProviderNotice) {
            self.errors.lock().unwrap().push(notice.to_string());
        }

        /// Records compaction requests independently from retry failures.
        fn onTokenLimitExceeded(&self) {
            self.tokenLimitExceeded.store(true, Ordering::Release);
        }
    }

    /// Verifies the callback used by ordinary chat and post-tool requests preserves raw errors.
    #[test]
    fn retry_error_reaches_chat_callbacks_without_legacy_function() {
        let events = Arc::new(CallbackEvents::default());
        let callback = provider_error_callback(None, Some(events.clone())).unwrap();
        callback(ProviderNotice::Retry { message: "HTTP 503: no_healthy_account".into(), attempt: 1 });
        assert_eq!(
            *events.errors.lock().unwrap(),
            ["HTTP 503: no_healthy_account，正在进行第 1 次重试..."]
        );
        assert!(!events.tokenLimitExceeded.load(Ordering::Acquire));
    }

    /// Verifies the compatibility callback cannot hide the current chat callback.
    #[test]
    fn retry_error_reaches_both_registered_consumers_once() {
        static LEGACY_ERRORS: Mutex<Vec<String>> = Mutex::new(Vec::new());

        /// Records delivery through the legacy function callback.
        fn recordLegacyError(error: String) {
            LEGACY_ERRORS.lock().unwrap().push(error);
        }

        let events = Arc::new(CallbackEvents::default());
        let callback = provider_error_callback(Some(recordLegacyError), Some(events.clone())).unwrap();
        callback(ProviderNotice::Warning("HTTP 400: context length exceeded".into()));
        assert_eq!(*LEGACY_ERRORS.lock().unwrap(), ["HTTP 400: context length exceeded"]);
        assert_eq!(*events.errors.lock().unwrap(), ["HTTP 400: context length exceeded"]);
    }
}

#[cfg(test)]
mod estimate_hook_tests {
    use std::sync::Mutex;
    use super::*;
    use crate::chat::hooks::PromptHookRegistry::{
        PromptEstimateFinalizeHook, PromptEstimateHistoryHook, PromptFinalizeHook,
        PromptHistoryHook, PromptHookFuture, PromptHookMutation,
    };

    struct Probe {
        events: Arc<Mutex<Vec<String>>>,
    }

    macro_rules! probe_hook {
        ($hook:ident, $name:literal) => {
            impl $hook for Probe {
                /// Gives each hook family an independent registry identity.
                fn id(&self) -> &str { concat!("estimate-routing-test-", $name) }

                /// Records real registry dispatch and changes the history counted by the caller.
                fn on_event_async<'a>(&'a self, context: &'a PromptHookContext) -> PromptHookFuture<'a> {
                    Box::pin(async move {
                        if context.chat_id.as_deref() != Some("estimate-routing-test") { return Ok(None); }
                        assert_eq!(context.tools_enabled, Some(false));
                        self.events.lock().unwrap().push(format!("{}:{}", $name, context.stage));
                        if context.metadata.get("fail") == Some(&json!(true)) {
                            return Err("estimate hook failed".into());
                        }
                        let mut history = context.prepared_history.clone();
                        history.push(PromptTurn::new(PromptTurnKind::SYSTEM, format!("{}:{}", $name, context.stage)));
                        Ok(Some(PromptHookMutation { prepared_history: Some(history), ..Default::default() }))
                    })
                }
            }
        };
    }
    probe_hook!(PromptHistoryHook, "send-history");
    probe_hook!(PromptEstimateHistoryHook, "estimate-history");
    probe_hook!(PromptFinalizeHook, "send-finalize");
    probe_hook!(PromptEstimateFinalizeHook, "estimate-finalize");

    /// Runs the production dispatchers to verify estimate isolation, chaining and error propagation.
    #[tokio::test]
    async fn independent_estimates_run_only_their_own_hook_families() {
        let events = Arc::new(Mutex::new(Vec::new()));
        let probe = Arc::new(Probe { events: events.clone() });
        let prompt_hooks = Arc::new(PromptHookRegistry::new());
        prompt_hooks.registerPromptHistoryHook(probe.clone());
        prompt_hooks.registerPromptEstimateHistoryHook(probe.clone());
        prompt_hooks.registerPromptFinalizeHook(probe.clone());
        prompt_hooks.registerPromptEstimateFinalizeHook(probe);
        let dispatcher = RuntimePromptHistoryHooks {
            toolsEnabled: false,
            purpose: PromptPreparationPurpose::Estimate,
            prompt_hooks: prompt_hooks.clone(),
        };
        let mut history = HistoryHookContext {
            stage: "before_prepare_history".into(), chat_id: Some("estimate-routing-test".into()),
            prompt_function_type: "CHAT".into(), processed_input: "question".into(),
            chat_history: Vec::new(), prepared_history: Vec::new(), use_english: None,
            metadata: Default::default(),
        };
        history = dispatcher.dispatch_prompt_history_hooks(history).await.unwrap();
        history.stage = "after_prepare_history".into();
        history = dispatcher.dispatch_prompt_history_hooks(history).await.unwrap();
        let context = PromptHookContext {
            tools_enabled: Some(false),
            chat_id: history.chat_id, prepared_history: history.prepared_history,
            processed_input: Some(history.processed_input), ..Default::default()
        };
        let finalized = finalize_estimate_prompt(context.clone(), &prompt_hooks).await.unwrap();
        assert_eq!(finalized.prepared_history.len(), 4);
        assert_eq!(*events.lock().unwrap(), [
            "estimate-history:before_prepare_history", "estimate-history:after_prepare_history",
            "estimate-finalize:before_finalize_prompt", "estimate-finalize:before_send_to_model",
        ]);
        let mut failing = context;
        failing.metadata.insert("fail".into(), json!(true));
        assert_eq!(finalize_estimate_prompt(failing, &prompt_hooks).await.err().as_deref(), Some("estimate hook failed"));
    }

    /// Lets explicit clearing replace an existing current turn without adding a blank synthetic turn.
    #[test]
    fn empty_finalized_input_replaces_the_original_current_turn() {
        let history = vec![PromptTurn::new(PromptTurnKind::USER, "remove me")];
        let finalized = apply_finalized_current_user_turn(history, "remove me", "");
        assert_eq!(finalized.len(), 1);
        assert_eq!(finalized[0].content, "");
        assert!(apply_finalized_current_user_turn(Vec::new(), "remove me", "").is_empty());
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod workspace_path_tests {
    use super::{normalize_workspace_prompt_paths, resolve_workspace_path_mappings, workspace_prompt_directories};
    use operit_vfs::VisualFileSystem::VisualFileSystem;

    /// Keeps prompt workspace identities portable across backend roots and workspace switches.
    #[test]
    fn workspace_prompt_paths_remain_virtual() {
        let root = std::env::temp_dir().join("Operit workspace paths");
        let files = VisualFileSystem::builtinOnly(
            std::sync::Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()),
            root.join("runtime"), root.join("workspaces"),
        );
        let mappings = resolve_workspace_path_mappings(&files, Some("/operitapp/workspaces/main"), &[
            "/app/workspaces/main/".into(), "/operitapp/workspaces/other".into(), "/unknown/project".into(),
        ]);
        assert_eq!(mappings.iter().map(|item| item.vfsPath.as_str()).collect::<Vec<_>>(),
            ["/operitapp/workspaces/main", "/operitapp/workspaces/other"]);
        let next = resolve_workspace_path_mappings(&files, Some("/operitapp/workspaces/next"), &[]);
        assert_eq!(next[0].vfsPath, "/operitapp/workspaces/next");
        assert_eq!(workspace_prompt_directories(Some("/operitapp/workspaces/main"), &[
            "/app/workspaces/main/".into(), "core-remote://operitapp/workspaces/main".into(),
            "core-other://operitapp/workspaces/main".into(),
        ]), ["/operitapp/workspaces/main", "core-remote://operitapp/workspaces/main", "core-other://operitapp/workspaces/main"]);
    }

    /// Keeps the file-tool folder contract in the Rust prompt and leaves terminal mappings to its plugin.
    #[tokio::test(flavor = "current_thread")]
    async fn qualified_local_folders_share_the_primary_prompt_namespace() {
        use crate::chat::config::SystemPromptConfig::{SystemPromptConfig, SystemPromptOptions};
        let root = std::env::temp_dir().join("Operit qualified workspace paths");
        let files = VisualFileSystem::builtinOnly(
            std::sync::Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()),
            root.join("runtime"), root.join("workspaces"),
        );
        let (primary, folders) = normalize_workspace_prompt_paths(Some("/operitapp/workspaces/main"), &[
            "core-local://operitapp/workspaces/main".into(),
            "/operitapp/workspaces/main/".into(),
            "core-local://operitapp/workspaces/library".into(),
        ], Some("core-local")).unwrap();
        assert_eq!(folders, ["/operitapp/workspaces/main", "/operitapp/workspaces/library"]);
        let mappings = resolve_workspace_path_mappings(&files, primary.as_deref(), &folders);
        assert_eq!(mappings.len(), 2, "qualified local folders must not disappear from file mappings");
        for use_english in [false, true] {
            let promptHooks = std::sync::Arc::new(crate::chat::hooks::PromptHookRegistry::PromptHookRegistry::new());
            let prompt = SystemPromptConfig::getSystemPrompt(&promptHooks, SystemPromptOptions {
                workspace_path: primary.clone(), workspace_folders: folders.clone(),
                workspace_path_mappings: mappings.clone(),
                use_english, ..Default::default()
            }).await.unwrap();
            assert!(prompt.contains("../library"));
            assert!(!prompt.contains("TERMINAL WORKSPACE PATHS"));
            assert!(!prompt.contains("Native Shell"));
            assert!(!prompt.contains("core-local:"));
            assert!(!prompt.contains("Invalid VFS path"));
        }
    }

    #[test]
    fn explicit_node_addresses_are_not_reinterpreted_as_local_files() {
        let (primary, folders) = normalize_workspace_prompt_paths(
            Some("core-source://operitapp/workspaces/main"),
            &["core-source://operitapp/workspaces/main".into(), "core-source://virtual/local/project".into()],
            Some("core-target")).unwrap();
        assert_eq!(primary.as_deref(), Some("core-source://operitapp/workspaces/main"));
        assert_eq!(folders, ["core-source://operitapp/workspaces/main", "core-source://virtual/local/project"]);
    }

    /// Keeps other devices qualified and requires an explicit identity before stripping any owner.
    #[test]
    fn workspace_ownership_is_not_inferred_from_path_syntax() {
        let remote = "core-remote://virtual/local/library";
        let (primary, folders) = normalize_workspace_prompt_paths(Some("core-local://operitapp/workspaces/main"), &[
            remote.into(), "core-local://operitapp/workspaces/main".into(),
        ], Some("core-local")).unwrap();
        assert_eq!(primary.as_deref(), Some("/operitapp/workspaces/main"));
        assert_eq!(folders[0], remote);
        assert_eq!(normalize_workspace_prompt_paths(None, &[remote.into()], None).unwrap().1, [remote]);
        let (primary, _) = normalize_workspace_prompt_paths(Some(remote), &[], Some("core-local")).unwrap();
        assert_eq!(primary.as_deref(), Some(remote));
    }
}
#[cfg(test)]
mod model_identity_tests {
    use super::{EnhancedAISharedState, TurnModelIdentity, TurnTokenSnapshot};
    use operit_model::ModelConfigData::{ApiProviderType, ResolvedModelConfig};

    /// Keeps earlier request accounting when a continuation uses a different model.
    #[test]
    fn switching_request_model_preserves_turn_accounting() {
        let mut state = EnhancedAISharedState::default();
        let initial = model_config("Provider A", "model-a");
        state.beginTurn(&initial, initial.providerModelLabel());
        let tokens = TurnTokenSnapshot { inputTokens: 100, outputTokens: 20, cachedInputTokens: 30 };
        state.turn_token_usage.setSnapshot(tokens.clone());
        state.last_turn_context_window = Some(120);
        let next = model_config("Provider B", "model-b");
        state.setRequestModel(&next, next.providerModelLabel());
        assert_eq!(state.last_turn_model_identity.unwrap().modelName, "model-b");
        assert_eq!(state.last_provider_model.as_deref(), Some("OPENAI_CODEX:model-b"));
        assert_eq!(state.turn_token_usage.snapshot(), tokens);
        assert_eq!(state.last_turn_context_window, Some(120));
    }

    fn model_config(provider_name: &str, model_id: &str) -> ResolvedModelConfig {
        ResolvedModelConfig {
            providerId: "custom-provider".into(),
            providerName: provider_name.into(),
            modelId: model_id.into(),
            apiKey: String::new(),
            apiEndpoint: "https://example.test/v1/responses".into(),
            apiProviderType: ApiProviderType::OPENAI_CODEX,
            apiProviderTypeId: "OPENAI_CODEX".into(),
            useMultipleApiKeys: false,
            apiKeyPool: Vec::new(),
            currentKeyIndex: 0,
            keyRotationMode: "ROUND_ROBIN".into(),
            httpOptions: Default::default(),
            customHeaders: "{}".into(),
            requestLimitPerMinute: 0,
            maxConcurrentRequests: 0,
            pricing: None,
            context: Default::default(),
            capabilities: Default::default(),
            builtinTools: Vec::new(),
            request: Default::default(),
            parameters: Vec::new(),
            thinking: Default::default(),
            thinkingLevel: None,
            summary: Default::default(),
            localRuntime: Default::default(),
            priceRate: None,
            rateWindows: Vec::new(),
            pricingFromOverride: false,
        }
    }

    #[test]
    fn selected_model_names_are_available_before_response_task_runs() {
        let config = model_config("我的 Codex 供应商", "gpt-6.1-sol");
        let mut state = EnhancedAISharedState::default();
        state.beginTurn(&config, config.providerModelLabel());
        assert_eq!(
            state.last_turn_model_identity,
            Some(TurnModelIdentity {
                providerName: "我的 Codex 供应商".into(),
                modelName: "gpt-6.1-sol".into(),
            })
        );
        assert_eq!(
            state.last_provider_model.as_deref(),
            Some("OPENAI_CODEX:gpt-6.1-sol")
        );
    }

    #[test]
    fn display_names_preserve_colons_and_model_path_separators() {
        let config = model_config("代理: OpenAI", "org/model:latest");
        let mut state = EnhancedAISharedState::default();
        state.beginTurn(&config, "OPENAI_GENERIC:org/model:latest".into());
        let identity = state.last_turn_model_identity.unwrap();
        assert_eq!(identity.providerName, "代理: OpenAI");
        assert_eq!(identity.modelName, "org/model:latest");
    }

    #[test]
    fn switching_models_replaces_names_and_clears_previous_turn_results() {
        let mut state = EnhancedAISharedState::default();
        let first = model_config("供应商 A", "model-a");
        state.beginTurn(&first, first.providerModelLabel());
        let previous_identity = state.last_turn_model_identity.clone();
        state.last_reply_content = Some("previous reply".into());
        state.last_turn_context_window = Some(1234);
        let previous_usage = state.turn_token_usage.clone();
        state.turn_token_usage.setSnapshot(TurnTokenSnapshot {
            inputTokens: 100,
            outputTokens: 50,
            cachedInputTokens: 20,
        });
        let second = model_config("供应商 B", "model-b");
        state.beginTurn(&second, second.providerModelLabel());
        assert_eq!(
            state
                .last_turn_model_identity
                .as_ref()
                .unwrap()
                .providerName,
            "供应商 B"
        );
        assert_eq!(
            state.last_turn_model_identity.as_ref().unwrap().modelName,
            "model-b"
        );
        assert_eq!(previous_identity.unwrap().modelName, "model-a");
        assert!(state.last_reply_content.is_none());
        assert_eq!(state.turn_token_usage.snapshot(), TurnTokenSnapshot::default());
        assert_eq!(previous_usage.snapshot().inputTokens, 100);
        assert!(state.last_turn_context_window.is_none());
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::{
        AiServiceError, EnhancedAIService, EnhancedAISharedState, MessageCancellationToken,
        SendMessageOptions,
    };
    use crate::snapshot::Snapshot;
    use std::sync::Arc;

    /// Cancellation drops a pending send and its provider lock before the canceller needs it.
    #[tokio::test]
    async fn cancellation_releases_provider_lock_and_request_permit() {
        use crate::chat::llmprovider::RequestConcurrencyRegistry::RequestSemaphore;
        for cancelSend in [false, true] {
            let mut state = EnhancedAISharedState::default();
            let token = MessageCancellationToken::default();
            let options = SendMessageOptions {
                cancellationToken: Some(token.clone()),
                ..SendMessageOptions::new()
            };
            let context = state.createExecutionContext(0, &options).unwrap();
            let provider = tokio::sync::Mutex::new(());
            let semaphore = RequestSemaphore::new(1);
            let mut send = Box::pin(context.awaitExecution(async {
                let _provider = provider.lock().await;
                let _permit = semaphore.acquire().await;
                std::future::pending::<()>().await;
            }));
            assert!(futures_util::poll!(&mut send).is_pending());
            assert!(provider.try_lock().is_err());
            if cancelSend { token.cancel(); } else { for signal in state.invalidateExecutionContexts() { signal.cancel(); } }
            assert!(matches!(futures_util::poll!(&mut send), std::task::Poll::Ready(None)));
            assert!(provider.try_lock().is_ok());
            assert!(futures_util::poll!(Box::pin(semaphore.acquire())).is_ready());
        }
    }

    /// An occupied provider lock cannot prevent cancelling preparation or launch it afterwards.
    #[tokio::test]
    async fn cancellation_drops_preparation_waiting_for_provider_lock() {
        let token = MessageCancellationToken::default();
        let provider = tokio::sync::Mutex::new(());
        let held = provider.lock().await;
        let entered = std::sync::atomic::AtomicBool::new(false);
        let mut preparation = Box::pin(token.runUntilCancelled(async {
            let _provider = provider.lock().await;
            entered.store(true, std::sync::atomic::Ordering::SeqCst);
        }));
        assert!(futures_util::poll!(&mut preparation).is_pending());
        token.cancel();
        assert!(matches!(futures_util::poll!(&mut preparation), std::task::Poll::Ready(None)));
        drop(held);
        assert!(!entered.load(std::sync::atomic::Ordering::SeqCst));
        assert!(provider.try_lock().is_ok());
    }

    /// Wakes every observer and remains ready for observers created after cancellation.
    #[tokio::test]
    async fn cancellation_wakes_all_tool_waiters_without_losing_early_signals() {
        let token = MessageCancellationToken::default();
        let mut first = Box::pin(token.cancelled());
        let mut second = Box::pin(token.cancelled());
        assert!(futures_util::poll!(&mut first).is_pending());
        assert!(futures_util::poll!(&mut second).is_pending());
        token.cancel();
        assert!(futures_util::poll!(&mut first).is_ready());
        assert!(futures_util::poll!(&mut second).is_ready());
        assert!(futures_util::poll!(Box::pin(token.cancelled())).is_ready());
    }

    /// Stops a pending batch on either cancellation path before any later tool can run.
    #[tokio::test]
    async fn cancellation_drops_pending_tool_batch_and_prevents_later_invocations() {
        for cancelSend in [false, true] {
            let token = MessageCancellationToken::default();
            let mut options = SendMessageOptions::new();
            options.cancellationToken = Some(token.clone());
            let mut state = EnhancedAISharedState::default();
            let context = state.createExecutionContext(0, &options).unwrap();
            let (sender, receiver) = tokio::sync::oneshot::channel::<()>();
            let laterTool = std::sync::atomic::AtomicBool::new(false);
            let mut batch = Box::pin(context.awaitExecution(async {
                receiver.await.unwrap();
                laterTool.store(true, std::sync::atomic::Ordering::SeqCst);
            }));
            assert!(futures_util::poll!(&mut batch).is_pending());
            if cancelSend { token.cancel(); } else { for signal in state.invalidateExecutionContexts() { signal.cancel(); } }
            assert!(matches!(futures_util::poll!(&mut batch), std::task::Poll::Ready(None)));
            assert!(sender.is_closed(), "the cancelled invocation must be dropped immediately");
            assert!(!laterTool.load(std::sync::atomic::Ordering::SeqCst));
        }
    }

    /// Preserves successful results and never polls a batch cancelled before it begins.
    #[tokio::test]
    async fn tool_batch_preserves_completion_and_rejects_cancelled_start() {
        let mut state = EnhancedAISharedState::default();
        let context = state.createExecutionContext(0, &SendMessageOptions::new()).unwrap();
        assert_eq!(context.awaitExecution(async { 42 }).await, Some(42));
        for signal in state.invalidateExecutionContexts() { signal.cancel(); }
        let mut cancelled = Box::pin(context.awaitExecution(async { panic!("cancelled batch started") }));
        assert!(matches!(futures_util::poll!(&mut cancelled), std::task::Poll::Ready(None)));
    }

    #[test]
    fn queued_response_context_is_invalidated_before_worker_starts() {
        let state = Arc::new(Snapshot::new(EnhancedAISharedState::default()));
        let context = state.update(|shared| shared.createExecutionContext(0, &SendMessageOptions::new()))
            .unwrap();
        for signal in state.update(EnhancedAISharedState::invalidateExecutionContexts) { signal.cancel(); }

        // This is the worker's entry guard, before it publishes Processing or runs hooks.
        assert!(!EnhancedAIService::isExecutionContextActiveInSharedState(
            &state, &context
        ));
    }

    #[test]
    fn cancelled_generation_cannot_register_a_late_response_task() {
        let mut state = EnhancedAISharedState::default();
        let generation = state.execution_generation;
        for signal in state.invalidateExecutionContexts() { signal.cancel(); }

        let result = state.createExecutionContext(generation, &SendMessageOptions::new());
        assert!(matches!(result, Err(AiServiceError::RequestCancelled)));
        assert!(state.active_execution_contexts.is_empty());
        assert_eq!(state.next_execution_context_id, 0);
    }

    #[test]
    fn fresh_send_can_start_after_cancel_without_reactivating_old_execution() {
        let mut state = EnhancedAISharedState::default();
        let oldContext = state
            .createExecutionContext(state.execution_generation, &SendMessageOptions::new())
            .unwrap();
        for signal in state.invalidateExecutionContexts() { signal.cancel(); }
        let newContext = state
            .createExecutionContext(state.execution_generation, &SendMessageOptions::new())
            .unwrap();
        let state = Arc::new(Snapshot::new(state));

        assert_ne!(oldContext.executionId, newContext.executionId);
        assert!(!EnhancedAIService::isExecutionContextActiveInSharedState(
            &state,
            &oldContext
        ));
        assert!(EnhancedAIService::isExecutionContextActiveInSharedState(
            &state,
            &newContext
        ));
        state.update(|shared| shared.active_execution_contexts.remove(&oldContext.executionId));
        assert!(EnhancedAIService::isExecutionContextActiveInSharedState(
            &state,
            &newContext
        ));
    }

    #[test]
    fn cancelled_send_cannot_register_even_if_it_captures_the_latest_generation() {
        let mut state = EnhancedAISharedState::default();
        let token = MessageCancellationToken::default();
        let options = SendMessageOptions {
            cancellationToken: Some(token.clone()),
            ..SendMessageOptions::new()
        };
        token.cancel();
        for signal in state.invalidateExecutionContexts() { signal.cancel(); }

        // Cancellation can win before sendMessageWithRuntime captures its generation.
        let result = state.createExecutionContext(state.execution_generation, &options);
        assert!(matches!(result, Err(AiServiceError::RequestCancelled)));
        assert!(state.active_execution_contexts.is_empty());
    }

    #[test]
    fn per_send_gate_stops_execution_before_provider_cancellation_completes() {
        let mut state = EnhancedAISharedState::default();
        let token = MessageCancellationToken::default();
        let options = SendMessageOptions {
            cancellationToken: Some(token.clone()),
            ..SendMessageOptions::new()
        };
        let context = state
            .createExecutionContext(state.execution_generation, &options)
            .unwrap();
        let state = Arc::new(Snapshot::new(state));
        token.cancel();

        // Even before cancelConversation invalidates shared contexts or obtains
        // the provider mutex, stream callbacks and tool rounds must stop.
        assert!(
            state.load().active_execution_contexts[&context.executionId]
                .isConversationActive
        );
        assert!(!EnhancedAIService::isExecutionContextActiveInSharedState(
            &state, &context
        ));
    }
}

#[cfg(test)]
mod guidance_tests {
    use super::{ChatGuidanceMessage, AttachmentInfo, ChatGuidance, ChatGuidanceInbox, EnhancedAISharedState, SendMessageOptions};
    use std::sync::atomic::AtomicBool;

    #[tokio::test]
    async fn waiting_wakes_a_stalled_model_but_guidance_and_withdrawal_do_not() {
        let inbox = ChatGuidanceInbox::default();
        let tool = AtomicBool::new(false);
        let mut request = Box::pin(ChatGuidanceInbox::modelRequest(
            Some(&inbox), &tool, std::future::pending::<()>(),
        ));
        inbox.enqueue("next round", &[]).unwrap();
        assert!(futures_util::poll!(&mut request).is_pending());
        assert!(inbox.enqueueWaiting(1));
        assert!(inbox.withdrawWaiting(1));
        assert!(futures_util::poll!(&mut request).is_pending());
        assert!(inbox.enqueueWaiting(2));
        assert!(futures_util::poll!(&mut request).is_ready());
        assert!(!inbox.withdrawWaiting(2));
        assert_eq!(inbox.drainOrClose(), [ChatGuidance::Text(ChatGuidanceMessage { text: "next round".into(), attachments: vec![] }), ChatGuidance::Waiting(2)]);
    }

    #[tokio::test]
    async fn waiting_protects_tool_call_until_results_are_ready() {
        let inbox = ChatGuidanceInbox::default();
        assert!(inbox.enqueueWaiting(1));
        let tool = AtomicBool::new(true);
        let completed = ChatGuidanceInbox::modelRequest(Some(&inbox), &tool, async { "finished" }).await;
        assert_eq!(completed, Some("finished"));
        assert!(inbox.reserveAtToolBoundary());
        assert_eq!(inbox.drainOrClose(), [ChatGuidance::Waiting(1)]);
        assert!(inbox.enqueueWaiting(2));
        let next = ChatGuidanceInbox::modelRequest(Some(&inbox), &AtomicBool::new(false), async { "stale" }).await;
        assert_eq!(next, None);
    }

    #[test]
    fn guidance_withdrawal_and_tool_boundary_have_one_winner() {
        let inbox = ChatGuidanceInbox::default();
        assert!(inbox.enqueueWaiting(1));
        assert!(inbox.withdrawWaiting(1));
        assert!(!inbox.reserveAtToolBoundary());
        assert!(inbox.enqueueWaiting(2));
        inbox.enqueue("continue", &[]).unwrap();
        assert!(inbox.enqueueWaiting(3));
        assert!(inbox.reserveAtToolBoundary());
        assert!(!inbox.withdrawWaiting(2));
        assert!(inbox.enqueueWaiting(4));
        assert!(inbox.withdrawWaiting(4));
        assert_eq!(inbox.drainOrClose(), [ChatGuidance::Waiting(2), ChatGuidance::Text(ChatGuidanceMessage { text: "continue".into(), attachments: vec![] }), ChatGuidance::Waiting(3)]);
        assert!(inbox.claimWaitingCommit(2));
        assert!(!inbox.claimWaitingCommit(2));
        assert_eq!(inbox.closeAndClear(), [3]);
        assert!(!inbox.claimWaitingCommit(3));
        assert!(!inbox.enqueueWaiting(5));
    }

    #[test]
    fn inbox_clones_share_fifo_guidance_with_the_provider_worker() {
        let inbox = ChatGuidanceInbox::default();
        let worker = inbox.clone();
        let image = AttachmentInfo::new("/photo.png".into(), "photo.png".into(), "image/png".into(), 42);
        inbox.enqueue(" first ", &[]).unwrap();
        worker.enqueue("second", std::slice::from_ref(&image)).unwrap();

        assert!(worker.hasPending());
        assert_eq!(
            worker.drainOrClose(),
            vec![ChatGuidance::Text(ChatGuidanceMessage { text: "first".into(), attachments: vec![] }), ChatGuidance::Text(ChatGuidanceMessage { text: "second".into(), attachments: vec![image] })]
        );
        assert!(inbox.isAccepting());
        assert!(!inbox.hasPending());
    }

    /// A long paste can be the entire submission, including during a batch commit.
    #[test]
    fn guidance_accepts_inline_attachments_without_text() {
        let inbox = ChatGuidanceInbox::default();
        let mut paste = AttachmentInfo::new("pasted_text_1".into(), "paste.txt".into(), "text/plain".into(), 5);
        paste.content = "hello".into();
        assert!(inbox.enqueue(" ", &[]).is_err());
        inbox.enqueue(" ", std::slice::from_ref(&paste)).unwrap();
        assert_eq!(inbox.drainPending(), vec![ChatGuidance::Text(ChatGuidanceMessage {
            text: String::new(), attachments: vec![paste],
        })]);
        assert!(!inbox.hasPending());
    }

    #[test]
    fn empty_final_segment_atomically_closes_the_inbox() {
        let inbox = ChatGuidanceInbox::default();

        assert!(inbox.drainOrClose().is_empty());
        assert!(!inbox.isAccepting());
        assert!(inbox.enqueue("too late", &[]).is_err());
    }

    #[test]
    fn cancellation_discards_only_uncommitted_guidance() {
        let inbox = ChatGuidanceInbox::default();
        inbox.enqueue("pending", &[]).unwrap();

        inbox.closeAndClear();
        assert!(!inbox.hasPending());
        assert!(inbox.enqueue("after cancellation", &[]).is_err());
    }

    #[test]
    fn execution_context_clones_share_the_same_guidance_inbox() {
        let inbox = ChatGuidanceInbox::default();
        let options = SendMessageOptions {
            guidanceInbox: Some(inbox),
            ..SendMessageOptions::new()
        };
        let mut state = EnhancedAISharedState::default();
        let worker = state
            .createExecutionContext(state.execution_generation, &options)
            .unwrap();
        let registered = state.active_execution_contexts[&worker.executionId].clone();

        worker
            .guidanceInbox
            .as_ref()
            .unwrap()
            .enqueue("guide the next request", &[])
            .unwrap();
        assert!(registered.guidanceInbox.as_ref().unwrap().hasPending());
    }
}

#[cfg(test)]
mod package_proxy_json_tests {
    use super::buildPackageProxyToolPrompt;

    #[test]
    fn package_proxy_advertises_json_objects_in_both_schema_representations() {
        let prompt = buildPackageProxyToolPrompt();
        let schema: serde_json::Value = serde_json::from_str(&prompt.parameters).unwrap();
        assert_eq!(schema["properties"]["params"]["type"], "object");
        let parameter = prompt.parametersStructured.unwrap().into_iter().find(|p| p.name == "params").unwrap();
        assert_eq!(parameter.r#type, "object");
        assert!(parameter.description.contains("JSON"));
        assert!(!parameter.description.contains("YAML"));
    }
}
