use std::collections::{BTreeMap, BTreeSet, HashMap, VecDeque};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;
use std::sync::Mutex;

use operit_store::PreferencesDataStore::mutableStateFlow;
use operit_store::PreferencesDataStore::MutableStateFlow;
use regex::Regex;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};

use crate::chat::config::SystemPromptConfig::{
    PackageInfo, SystemPromptConfig, SystemPromptOptions, SystemPromptWithCustomOptions,
};
use crate::chat::config::SystemToolPrompts::SystemToolPrompts;
use crate::chat::enhance::ConversationService::{
    ConversationService, HistoryHookContext, PrepareConversationHistoryRequest,
    PromptHistoryHookDispatcher, SystemPromptComposer,
};
use crate::chat::enhance::MultiServiceManager::{MultiServiceManager, SharedAIServiceHandle};
use crate::chat::enhance::ConversationContext::{ConversationContext, ConversationContextCache};
use crate::chat::hooks::PromptHookRegistry::{PromptHookContext, PromptHookRegistry};
use crate::chat::llmprovider::StructuredToolCallBridge::StructuredToolCallBridge;
use crate::chat::llmprovider::ThinkingDialect::RequestThinking;
use crate::chat::llmprovider::AIService::{
    ensure_response_completed, response_stream_from_chunks, AiServiceError, SendMessageRequest, SharedAiResponseStream,
    TokenCounts,
};
use crate::runtime_support::{
    ChatConfigurationPurpose, ChatConfigurationRequest, ChatConfigurationResult, ProviderFunctionModelBinding,
    ProviderRuntimeContext, ProviderRuntimeSupport,
};
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_link::CoreValue;
use operit_model::ContextWindowBreakdown::ContextWindowBreakdown;
use operit_model::FunctionType::FunctionType;
use operit_model::InputProcessingState::InputProcessingState;
use operit_model::ModelConfigData::ResolvedModelConfig;
use operit_model::ModelParameter::{
    ModelParameter, ParameterCategory, ParameterValueType,
};
use operit_model::PromptFunctionType::PromptFunctionType;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_model::ToolPrompt::{ToolParameterSchema, ToolPrompt};
use operit_model::ProviderQuota::{mask_api_key_fingerprint, UsageRequestStatus};
use operit_store::repository::UsageStatisticsStore::UsageRequestSource;
pub use super::TurnTokenUsage::TurnTokenSnapshot;
use super::TurnTokenUsage::{RequestTokenUsage, TurnTokenUsage};
use operit_vfs::VisualFileSystem::VisualFileSystem;
use crate::chat::config::SystemPromptConfig::WorkspacePathMapping;
use operit_tools::runtime_support::{CoreRouteResumeContext, ToolRuntimeSupport};
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_tools::ConversationMarkupManager::{
    ConversationMarkupManager, ToolResult, ENHANCED_EMPTY_RESPONSE_WARNING,
    ENHANCED_PURE_THINKING_ONLY_WARNING,
};
use operit_tools::ToolExecutionManager::{
    AITool as RuntimeAITool, RouteChangeIntent, ToolExecutionBatch, ToolExecutionManager,
    ToolInvocation, ToolRuntimeContext,
};
use operit_util::stream::RevisableTextStream::{ResponseStreamItem, RevisableTextStream};
use operit_util::stream::RevisableTextStream::{TextStreamEvent, TextStreamEventType};
use operit_util::stream::Stream::Stream;
use operit_util::stream::TextStreamRevisionTracker::TextStreamRevisionTracker;
use operit_util::AppLogger::AppLogger;
use operit_util::ChatMarkupRegex::ChatMarkupRegex;
use operit_util::ChatUtils::ChatUtils;
use operit_util::MarkdownRenderStream::MarkdownStreamEvent;

const TAG: &str = "EnhancedAIService";
/// Carries the finalized result of one tool or warning round to the next model request.
struct ToolResultContinuation {
    results: Vec<ToolResult>,
    message: String,
}

/// Describes the next action without retaining a previous round's execution future.
enum ResponseRoundAction {
    Complete,
    ExecuteTools(Vec<ToolInvocation>),
    Continue(ToolResultContinuation),
}

pub struct EnhancedAIService {
    pub multi_service_manager: MultiServiceManager,
    pub init_scope: InitScopeMirror,
    pub init_mutex: InitMutexMirror,
    pub conversation_service: ConversationService,
    pub tool_handler: AIToolHandler,
    pub input_processing_state: MutableStateFlow<InputProcessingState>,
    pub request_window_estimate_flow: MutableStateFlow<Option<i64>>,
    pub request_window_breakdown_flow: MutableStateFlow<Option<ContextWindowBreakdown>>,
    pub api_preferences: ApiPreferencesMirror,
    pub tool_processing_scope: ToolProcessingScopeMirror,
    pub package_manager: PackageManagerMirror,
    pub provider_runtime_context: ProviderRuntimeContext,
    pub shared_state: Arc<Mutex<EnhancedAISharedState>>,
}

#[derive(Clone, Debug, Default)]
pub struct EnhancedAISharedState {
    /// Actual model response rounds in the current main send.
    pub responseRound: i32,
    pub turn_token_usage: TurnTokenUsage,
    pub request_window_estimate: Option<i64>,
    pub request_window_breakdown: Option<ContextWindowBreakdown>,
    pub active_execution_contexts: BTreeMap<i32, MessageExecutionContext>,
    pub next_execution_context_id: i32,
    /// Invalidates sends that are still waiting to register their response task.
    pub execution_generation: u64,
    pub tool_execution_jobs: BTreeMap<String, ToolExecutionJobMirror>,
    pub current_response_callback_registered: bool,
    pub current_complete_callback_registered: bool,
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
        let mut context = MessageExecutionContext::new(
            self.next_execution_context_id,
            options.chatHistory.clone(),
            options.workspacePath.clone(),
            options.workspaceFolders.clone(),
            options.proxySenderName.clone(),
            MutableSharedStreamMirror::new(usize::MAX),
        );
        context.cancellationToken = options.cancellationToken.clone();
        context.guidanceInbox = options.guidanceInbox.clone();
        self.active_execution_contexts
            .insert(context.executionId, context.clone());
        Ok(context)
    }

    /// Atomically invalidates running executions and sends not yet registered.
    fn invalidateExecutionContexts(&mut self) {
        self.execution_generation = self
            .execution_generation
            .checked_add(1)
            .expect("execution generation must not overflow");
        for context in self.active_execution_contexts.values_mut() {
            context.isConversationActive = false;
            context.executionCancellation.cancel();
        }
    }

    /// Publishes the selected model before the background response task starts.
    fn beginTurn(&mut self, config: &ResolvedModelConfig, providerModel: String) {
        self.setRequestModel(config, providerModel);
        self.last_reply_content = None;
        self.turn_token_usage = TurnTokenUsage::default();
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
    /// Reports a provider error while its request is being retried.
    fn onNonFatalError(&self, error: String);

    /// Reports that the current request window requires compaction.
    fn onTokenLimitExceeded(&self);
}

/// Bridges provider retry errors to both supported chat callback channels.
fn provider_error_callback(
    callback: Option<fn(String)>,
    callbacks: Option<Arc<dyn SendMessageCallbacks + Send + Sync>>,
) -> Option<Arc<dyn Fn(String) + Send + Sync>> {
    if callback.is_none() && callbacks.is_none() {
        return None;
    }
    Some(Arc::new(move |error: String| {
        if let Some(callback) = callback {
            callback(error.clone());
        }
        if let Some(callbacks) = callbacks.as_ref() {
            callbacks.onNonFatalError(error);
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

/// Shares user guidance between the owning chat turn and its provider worker.
///
/// The provider only peeks at pending entries. The outer chat turn is the sole
/// consumer and commits each entry before starting the continuation that reads it.
#[derive(Clone, Debug, Default)]
pub struct ChatGuidanceInbox {
    state: Arc<Mutex<ChatGuidanceInboxState>>,
}

#[derive(Debug)]
struct ChatGuidanceInboxState {
    pending: VecDeque<String>,
    accepting: bool,
}

impl Default for ChatGuidanceInboxState {
    fn default() -> Self {
        Self {
            pending: VecDeque::new(),
            accepting: true,
        }
    }
}

#[allow(non_snake_case)]
impl ChatGuidanceInbox {
    /// Accepts one nonempty guidance message while the logical turn remains open.
    pub fn enqueue(&self, message: String) -> Result<(), String> {
        let message = message.trim().to_string();
        if message.is_empty() {
            return Err("Guidance message cannot be empty".to_string());
        }
        let mut state = self.state.lock().expect("chat guidance inbox mutex poisoned");
        if !state.accepting {
            return Err("The current chat turn is no longer accepting guidance".to_string());
        }
        state.pending.push_back(message);
        Ok(())
    }

    /// Reports whether a model-round boundary should suspend for guidance.
    pub fn hasPending(&self) -> bool {
        !self
            .state
            .lock()
            .expect("chat guidance inbox mutex poisoned")
            .pending
            .is_empty()
    }

    /// Drains a completed segment, or atomically closes an idle turn.
    ///
    /// An empty return therefore means no continuation is needed and later
    /// enqueue calls are rejected. A nonempty return leaves the inbox open so
    /// guidance can also be accepted between physical response segments.
    pub fn drainOrClose(&self) -> Vec<String> {
        let mut state = self.state.lock().expect("chat guidance inbox mutex poisoned");
        if state.pending.is_empty() {
            state.accepting = false;
            return Vec::new();
        }
        state.pending.drain(..).collect()
    }

    /// Drains entries that arrived while a guidance batch was being committed.
    pub fn drainPending(&self) -> Vec<String> {
        self.state
            .lock()
            .expect("chat guidance inbox mutex poisoned")
            .pending
            .drain(..)
            .collect()
    }

    /// Rejects later entries and discards guidance not yet committed by the turn.
    pub fn closeAndClear(&self) {
        let mut state = self.state.lock().expect("chat guidance inbox mutex poisoned");
        state.accepting = false;
        state.pending.clear();
    }

    /// Reports whether this inbox can still be inherited by a continuation.
    pub fn isAccepting(&self) -> bool {
        self.state
            .lock()
            .expect("chat guidance inbox mutex poisoned")
            .accepting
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
    pub workspacePath: Option<String>,
    pub workspaceFolders: Vec<String>,
    pub promptFunctionType: PromptFunctionType,
}

impl SendMessageOptions {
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
    pub streamBuffer: String,
    pub roundManager: ConversationRoundManagerMirror,
    pub isConversationActive: bool,
    pub conversationHistory: Vec<PromptTurn>,
    pub workspacePath: Option<String>,
    pub workspaceFolders: Vec<String>,
    pub proxySenderName: Option<String>,
    pub eventChannel: MutableSharedStreamMirror<TextStreamEventMirror>,
    preparedRequest: Option<PreparedRequestWindow>,
}

impl MessageExecutionContext {
    /// Creates the generic request context for one provider execution.
    pub fn new(
        executionId: i32,
        conversationHistory: Vec<PromptTurn>,
        workspacePath: Option<String>,
        workspaceFolders: Vec<String>,
        proxySenderName: Option<String>,
        eventChannel: MutableSharedStreamMirror<TextStreamEventMirror>,
    ) -> Self {
        Self {
            executionId,
            cancellationToken: None,
            executionCancellation: MessageCancellationToken::default(),
            guidanceInbox: None,
            streamBuffer: String::new(),
            roundManager: ConversationRoundManagerMirror::new(),
            isConversationActive: true,
            conversationHistory,
            workspacePath,
            workspaceFolders,
            proxySenderName,
            eventChannel,
            preparedRequest: None,
        }
    }

    /// Captures cancellation gates without retaining the context or copying its history.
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

/// Retains the exact tools of the latest actual request. History already lives
/// in the execution context, so completing the estimate needs no copied prefix.
#[derive(Clone, Debug)]
struct PreparedRequestWindow {
    historyLength: usize,
    availableTools: Vec<ToolPrompt>,
}

impl PreparedRequestWindow {
    fn completeHistory(&self, history: &mut Vec<PromptTurn>, pendingResponse: impl FnOnce() -> String) {
        // Normal completion has appended this round already. Empty/pure-thinking
        // completion can return earlier; include that response at most once.
        if history.len() == self.historyLength {
            let response = pendingResponse();
            if response.is_empty() {
                return;
            }
            history.push(PromptTurn {
                kind: PromptTurnKind::ASSISTANT,
                content: response,
                tool_name: None,
                metadata: HashMap::new(),
            });
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
pub enum SendMessageLifecycleStage {
    SetProcessingState,
    PrepareConversationHistory,
    SyncPreparedHistoryToExecutionContext,
    SetConnectingState,
    GetModelParametersForFunction,
    GetAIServiceForFunction,
    GetAvailableToolsForFunction,
    BeforeFinalizePromptHook,
    BeforeSendToModelHook,
    ApplyPromptHookModelParameters,
    StripGeminiThoughtSignatureMeta,
    ApplyFinalizedCurrentUserTurn,
    SyncRequestHistoryToExecutionContext,
    EstimatePreparedRequestWindow,
    SendMessageRequest,
    StartAssistantResponseRound,
    CollectResponseStream,
    ExtractToolInvocations,
    ExecuteToolInvocations,
    ProcessToolResults,
    PersistTokenUsage,
    ProcessStreamCompletion,
    UnregisterExecutionContext,
}

#[derive(Clone, Debug)]
pub struct SendMessageExecution {
    pub processedInput: String,
    pub requestHistory: Vec<PromptTurn>,
    pub responseChunks: Vec<String>,
    pub tokenSnapshot: TurnTokenSnapshot,
    pub requestWindowSize: i64,
    pub providerModel: String,
    pub lifecycle: Vec<SendMessageLifecycleStage>,
}

pub struct SendMessageRuntime {
    pub textOnly: bool,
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
pub struct InitScopeMirror;

#[derive(Clone, Debug)]
pub struct InitMutexMirror;

#[derive(Clone, Debug)]
pub struct ApiPreferencesMirror;

#[derive(Clone, Debug)]
pub struct PackageManagerMirror;

#[derive(Clone, Debug)]
pub struct ToolProcessingScopeMirror;

#[derive(Clone, Debug)]
pub struct ToolExecutionJobMirror;

#[derive(Clone, Debug)]
pub struct MutableSharedStreamMirror<T> {
    pub replay: usize,
    pub events: Vec<T>,
}

impl<T> MutableSharedStreamMirror<T> {
    pub fn new(replay: usize) -> Self {
        Self {
            replay,
            events: Vec::new(),
        }
    }
}

#[derive(Clone, Debug)]
pub struct TextStreamEventMirror;

#[derive(Clone, Debug)]
pub struct ConversationRoundManagerMirror {
    pub content: String,
    pub roundIndex: i32,
}

impl ConversationRoundManagerMirror {
    /// Creates an empty mirror for conversation round content.
    pub fn new() -> Self {
        Self {
            content: String::new(),
            roundIndex: 0,
        }
    }

    /// Starts a new mirrored conversation round and clears mirrored content.
    pub fn startNewRound(&mut self) {
        self.roundIndex += 1;
        self.content.clear();
    }

    /// Replaces the mirrored content for the current conversation round.
    pub fn updateContent(&mut self, content: String) {
        self.content = content;
    }

    /// Appends text to the mirrored content for the current conversation round.
    pub fn appendContent(&mut self, content: &str) {
        self.content.push_str(content);
    }

    /// Returns the mirrored content formatted for display.
    pub fn getDisplayContent(&self) -> String {
        self.content.clone()
    }

    /// Returns the mirrored content for the current conversation round.
    pub fn getCurrentRoundContent(&self) -> String {
        self.content.clone()
    }
}

/// Selects explicit send or estimate hooks without invoking the other family's handlers.
#[derive(Clone, Copy)]
pub enum PromptPreparationPurpose {
    Send,
    Estimate,
}

pub struct RuntimePromptHistoryHooks {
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
            let output_path = if request.workspace_path.as_deref().filter(|p| !p.trim().is_empty()).is_none() {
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
            let terminal_path_mappings = resolve_terminal_path_mappings(
                context.terminalHost.as_deref(), filesystem.as_ref(), primary_directory, &workspace_folders,
            );
            let package_manager = self.tool_handler.getOrCreatePackageManager();
            let (enabled_packages, mcp_servers) = {
                let package_manager_guard = package_manager
                    .lock()
                    .expect("package manager mutex poisoned");
                let enabled_packages = package_manager_guard
                    .getEnabledPackageNames()
                    .into_iter()
                    .filter_map(|package_name| {
                        package_manager_guard
                            .getEffectivePackageTools(&package_name)
                            .filter(|_| !package_manager_guard.isToolPkgContainer(&package_name))
                            .map(|tool_package| PackageInfo {
                                name: package_name,
                                description: tool_package.description.resolve(use_english),
                            })
                    })
                    .collect::<Vec<_>>();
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
                    terminal_path_mappings,
                    use_english,
                    enable_tools: true,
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
            init_scope: InitScopeMirror,
            init_mutex: InitMutexMirror,
            conversation_service,
            tool_handler,
            input_processing_state: mutableStateFlow(InputProcessingState::Idle),
            request_window_estimate_flow: mutableStateFlow(None),
            request_window_breakdown_flow: mutableStateFlow(None),
            api_preferences: ApiPreferencesMirror,
            tool_processing_scope: ToolProcessingScopeMirror,
            package_manager: PackageManagerMirror,
            provider_runtime_context,
            shared_state: Arc::new(Mutex::new(EnhancedAISharedState::default())),
        }
    }

    fn shared_state(&self) -> std::sync::MutexGuard<'_, EnhancedAISharedState> {
        self.shared_state
            .lock()
            .expect("EnhancedAIService shared_state mutex poisoned")
    }

    /// Returns the model service configured for a functional prompt role.
    pub fn getAIServiceForFunction(
        &mut self,
        _functionType: FunctionType,
        _chatProviderIdOverride: Option<String>,
        _chatModelIdOverride: Option<String>,
        runtime: &SendMessageRuntime,
    ) -> SharedAIServiceHandle {
        runtime.aiService.clone()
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

    pub fn getModelConfigForFunction(
        &mut self,
        _functionType: FunctionType,
        _chatProviderIdOverride: Option<String>,
        _chatModelIdOverride: Option<String>,
        runtime: &SendMessageRuntime,
    ) -> ResolvedModelConfig {
        runtime.modelConfig.clone()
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

    pub fn getModelParametersForFunction(
        &mut self,
        _functionType: FunctionType,
        _chatProviderIdOverride: Option<String>,
        _chatModelIdOverride: Option<String>,
        runtime: &SendMessageRuntime,
    ) -> Vec<ModelParameter<Value>> {
        runtime.modelParameters.clone()
    }

    pub fn publishRequestWindowEstimate(&mut self, windowSize: i64) {
        self.publishRequestWindowEstimateWithBreakdown(windowSize, None);
    }

    pub fn publishRequestWindowEstimateWithBreakdown(
        &mut self,
        windowSize: i64,
        breakdown: Option<ContextWindowBreakdown>,
    ) {
        {
            let mut shared = self.shared_state();
            shared.request_window_estimate = Some(windowSize);
            shared.request_window_breakdown = breakdown;
        }
        self.request_window_breakdown_flow.set_value(breakdown);
        self.request_window_estimate_flow
            .set_value(Some(windowSize));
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
        let windowSize = {
            let service = serviceForFunction.lock().await;
            service
                .calculate_input_tokens(preparedHistory, availableTools)
                .await?
        };
        let breakdown =
            calculate_context_window_breakdown(preparedHistory, availableTools, windowSize);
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
        enableThinking: bool,
        stream: bool,
        isSubTask: bool,
    ) -> Result<HashMap<String, Value>, AiServiceError> {
        let context = self.tool_handler.getContext();
        let outputPath = match (context.runtimeStorageHost.as_ref(), chatId.as_deref()) {
            (Some(storage), Some(chat)) => operit_store::ChatOutputStore::ChatOutputStore::new(storage.clone())
                .directory(chat).map_err(AiServiceError::RequestFailed)?,
            _ => None,
        };
        Ok(HashMap::from([
            ("outputPath".to_string(), json!(outputPath)),
            ("workspacePath".to_string(), json!(workspacePath)),
            ("enableThinking".to_string(), json!(enableThinking)),
            ("stream".to_string(), json!(stream)),
            ("isSubTask".to_string(), json!(isSubTask)),
            ("chatId".to_string(), json!(chatId)),
            (
                "executionContext".to_string(),
                json!({ "chatId": chatId, "participantId": participantId }),
            ),
        ]))
    }

    /// Reconciles finalized input with the current user turn before counting or sending.
    pub fn applyFinalizedCurrentUserTurn(
        &self,
        preparedHistory: Vec<PromptTurn>,
        originalCurrentMessage: &str,
        finalizedCurrentMessage: &str,
    ) -> Vec<PromptTurn> {
        apply_finalized_current_user_turn(
            preparedHistory,
            originalCurrentMessage,
            finalizedCurrentMessage,
        )
    }

    /// Prepares provider-facing history with the complete workspace folder set.
    pub async fn prepareConversationHistory(
        &mut self,
        chatHistory: Vec<PromptTurn>,
        processedInput: String,
        chatId: Option<String>,
        workspacePath: Option<String>,
        workspaceFolders: Vec<String>,
        promptFunctionType: PromptFunctionType,
        participantId: Option<String>,
        proxySenderName: Option<String>,
        isSubTask: bool,
        functionType: FunctionType,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        purpose: PromptPreparationPurpose,
        runtime: &SendMessageRuntime,
    ) -> Result<Vec<PromptTurn>, AiServiceError> {
        let config = self.getModelConfigForFunction(
            functionType,
            chatProviderIdOverride,
            chatModelIdOverride,
            runtime,
        );
        let useToolCallApi = config.capabilities.toolCall;
        let chatModelHasDirectImage = config.capabilities.directImage;
        let chatModelHasDirectAudio = config.capabilities.directAudio;
        let chatModelHasDirectVideo = config.capabilities.directVideo;

        let history_hooks = RuntimePromptHistoryHooks {
            purpose,
            prompt_hooks: self.provider_runtime_context.prompt_hooks(),
        };
        let system_prompt_composer = RuntimeSystemPromptComposer {
            tool_handler: self.tool_handler.clone(),
            provider_runtime_context: self.provider_runtime_context.clone(),
            executionContext: json!({
                "chatId": chatId,
                "participantId": runtime.chatConfiguration.profile.id,
            }),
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
        let mut history = ToolExecutionManager::scopeToolRuntimeContext(toolContext, self.conversation_service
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
        if let Some(base) = fileDirectory {
            ConversationService::use_relative_attachment_paths(&mut history, &base);
        }
        Ok(history)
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
        let response = self.sendMessageWithConfiguration(options, configuration.clone()).await?;
        let mut firstChunkAt = None;
        response.chunk_stream().collect(&mut |chunk| {
            if !chunk.is_empty() { firstChunkAt.get_or_insert_with(currentTimeMillis); }
        }).await;
        if let Some(error) = response.terminal_failure() { return Err(AiServiceError::RequestFailed(error)); }
        let parts = operit_model::MessagePartCodec::MessagePartCodec::parseAssistantMarkup(&response.current_render_content())
            .map_err(AiServiceError::RequestFailed)?;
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
        progress: Option<crate::chat::enhance::ConversationService::SummaryProgressCallback>,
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
            self.conversation_service.generateSummaryWithProgress(prepared, previousSummary, &mut manager, progress, trigger, onNonFatalError),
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
        let mut runtime = self.createSendMessageRuntime(&sendOptions, configuration.clone())?;
        runtime.promptMetadata.insert("promptPreparationId".into(), uuid::Uuid::new_v4().to_string());
        let history = self.prepareConversationHistory(
            messages, String::new(), sendOptions.chatId.clone(), options.workspacePath.clone(),
            options.workspaceFolders.clone(), options.promptFunctionType.clone(),
            sendOptions.executionParticipantId.clone(), None, false, FunctionType::CHAT,
            None, None, PromptPreparationPurpose::Send, &runtime,
        ).await?;
        let tools = self.composeAvailableTools(
            FunctionType::CHAT, sendOptions.chatId.clone(), options.promptFunctionType.clone(),
            options.workspacePath.clone(), options.workspaceFolders.clone(), &runtime,
        ).await?;
        let mut metadata = btree_to_value_map(&runtime.promptMetadata);
        metadata.extend(self.buildPromptFinalizeMetadata(
            sendOptions.chatId, sendOptions.executionParticipantId, options.workspacePath.clone(),
            true, true, false,
        )?);
        let prompt_hooks = self.provider_runtime_context.prompt_hooks();
        let finalized = self.applyPromptFinalizeHooks(PromptHookContext {
            stage: "before_send_to_model".into(),
            function_type: Some(function_type_name(&FunctionType::CHAT).into()),
            prompt_function_type: Some(prompt_function_type_name(&options.promptFunctionType).into()),
            raw_input: Some(String::new()), processed_input: Some(String::new()),
            prepared_history: history,
            model_parameters: serializePromptHookModelParameters(&runtime.modelParameters),
            available_tools: serializePromptHookToolPrompts(&tools), metadata,
            ..PromptHookContext::default()
        }, &prompt_hooks).await.map_err(AiServiceError::RequestFailed)?;
        let finalized = self.applyPromptFinalizeHooks(PromptHookContext {
            stage: "before_send_to_model".into(), ..finalized
        }, &prompt_hooks).await.map_err(AiServiceError::RequestFailed)?;
        let processed = finalized.processed_input.ok_or_else(||
            AiServiceError::RequestFailed("Summary preparation removed processed input".into()))?;
        Ok(Self::conversationContext(
            &runtime, self.applyFinalizedCurrentUserTurn(finalized.prepared_history, "", &processed),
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
            self.shared_state().conversation_contexts.record(
                chatId.to_string(), runtime.chatConfiguration.profile.id.clone(),
                Self::conversationContext(runtime, history.to_vec(), tools.to_vec(), enableThinking),
            );
        }
    }

    /// Associates completed provider context with the exact persisted application history.
    pub fn commitConversationContext(&self, chatId: &str, participantId: &str, source: Vec<PromptTurn>) {
        self.shared_state().conversation_contexts.commit(chatId, participantId, source);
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
        let package_param_schemas = self.collectPackageProxyParamSchemas();
        available_tools.push(buildPackageProxyToolPrompt(&package_param_schemas));
        available_tools
    }

    /// Collects per-tool parameter schemas from enabled packages so package_proxy's
    /// `params` object advertises concrete properties. Some upstream models emit an
    /// empty object for schema-less nested objects; explicit properties prevent that.
    fn collectPackageProxyParamSchemas(&self) -> Vec<(String, Vec<(String, String, String, bool)>)> {
        let package_manager = self.tool_handler.getOrCreatePackageManager();
        let guard = package_manager
            .lock()
            .expect("package manager mutex poisoned");
        let mut result = Vec::new();
        for package_name in guard.getEnabledPackageNames() {
            if guard.isToolPkgContainer(&package_name) {
                continue;
            }
            let Some(tool_package) = guard.getEffectivePackageTools(&package_name) else {
                continue;
            };
            for tool in &tool_package.tools {
                if tool.advice {
                    continue;
                }
                let params = tool
                    .parameters
                    .iter()
                    .map(|p| {
                        (
                            p.name.clone(),
                            p.parameter_type.clone(),
                            p.description.resolve(false),
                            p.required,
                        )
                    })
                    .collect::<Vec<_>>();
                result.push((format!("{}:{}", package_name, tool.name), params));
            }
        }
        result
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
        if runtime.textOnly { return Ok(Vec::new()); }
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
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        publishEstimate: bool,
        mut runtime: SendMessageRuntime,
    ) -> Result<(i64, Option<ContextWindowBreakdown>), AiServiceError> {
        let preparedHistory = self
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
                FunctionType::CHAT,
                chatProviderIdOverride.clone(),
                chatModelIdOverride.clone(),
                PromptPreparationPurpose::Estimate,
                &runtime,
            )
            .await?;
        let availableTools = self.composeAvailableTools(
            FunctionType::CHAT, chatId.clone(), promptFunctionType.clone(),
            workspacePath.clone(), workspaceFolders, &runtime,
        ).await?;
        let modelParameters = self.getModelParametersForFunction(
            FunctionType::CHAT,
            chatProviderIdOverride.clone(),
            chatModelIdOverride.clone(),
            &runtime,
        );
        let serviceForFunction = self.getAIServiceForFunction(
            FunctionType::CHAT,
            chatProviderIdOverride,
            chatModelIdOverride,
            &mut runtime,
        );
        let mut metadata = btree_to_value_map(&runtime.promptMetadata);
        metadata.extend(self.buildPromptFinalizeMetadata(
            chatId.clone(),
            Some(runtime.chatConfiguration.profile.id.clone()),
            workspacePath,
            false,
            false,
            false,
        )?);
        let context = PromptHookContext {
            stage: "before_finalize_prompt".into(),
            chat_id: chatId,
            function_type: Some(function_type_name(&FunctionType::CHAT).into()),
            prompt_function_type: Some(prompt_function_type_name(&promptFunctionType).into()),
            raw_input: Some(message.clone()),
            processed_input: Some(message.clone()),
            prepared_history: preparedHistory,
            model_parameters: serializePromptHookModelParameters(&modelParameters),
            available_tools: serializePromptHookToolPrompts(&availableTools),
            metadata,
            ..PromptHookContext::default()
        };
        let finalized = {
            let prompt_hooks = self.provider_runtime_context.prompt_hooks();
            finalize_estimate_prompt(context, &prompt_hooks)
                .await.map_err(AiServiceError::RequestFailed)?
        };
        let processedInput = finalized.processed_input
            .ok_or_else(|| AiServiceError::RequestFailed("Estimate hooks removed processed input".into()))?;
        let preparedHistory = self.applyFinalizedCurrentUserTurn(
            finalized.prepared_history, &message, &processedInput,
        );
        self.estimatePreparedRequestWindowWithBreakdown(
            serviceForFunction,
            &preparedHistory,
            &availableTools,
            publishEstimate,
        )
        .await
    }

    pub fn registerExecutionContext(&mut self, context: MessageExecutionContext) {
        self.shared_state()
            .active_execution_contexts
            .insert(context.executionId, context);
    }

    pub fn unregisterExecutionContext(&mut self, context: &MessageExecutionContext) {
        self.shared_state()
            .active_execution_contexts
            .remove(&context.executionId);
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
        if let Some(active) = self
            .shared_state()
            .active_execution_contexts
            .get_mut(&context.executionId)
        {
            active.isConversationActive = false;
        }
    }

    pub fn invalidateAllExecutionContexts(&mut self, reason: String) {
        AppLogger::v_with_level(TAG, &format!("准备失效全部执行上下文: reason={}", reason), operit_util::AppLogger::VERBOSE_LEVEL_2);
        self.shared_state().invalidateExecutionContexts();
    }

    fn isExecutionContextActiveInSharedState(
        shared_state: &Arc<Mutex<EnhancedAISharedState>>,
        context: &MessageExecutionContext,
    ) -> bool {
        context.isConversationActive
            && !context
                .cancellationToken
                .as_ref()
                .is_some_and(MessageCancellationToken::isCancelled)
            && shared_state
                .lock()
                .expect("EnhancedAIService shared_state mutex poisoned")
                .active_execution_contexts
                .get(&context.executionId)
                .map(|active| active.isConversationActive)
                .expect("execution context must be registered")
    }

    pub fn isExecutionContextActive(&self, context: &MessageExecutionContext) -> bool {
        Self::isExecutionContextActiveInSharedState(&self.shared_state, context)
    }

    pub fn startAssistantResponseRound(&mut self, context: &mut MessageExecutionContext) {
        context.roundManager.startNewRound();
        context.streamBuffer.clear();
    }

    pub fn setInputProcessingState(&mut self, newState: InputProcessingState) {
        self.input_processing_state.set_value(newState);
    }

    pub fn inputProcessingState(&self) -> MutableStateFlow<InputProcessingState> {
        self.input_processing_state.clone()
    }

    #[allow(non_snake_case)]
    pub fn requestWindowEstimateFlow(&self) -> MutableStateFlow<Option<i64>> {
        self.request_window_estimate_flow.clone()
    }

    #[allow(non_snake_case)]
    pub fn requestWindowBreakdownFlow(&self) -> MutableStateFlow<Option<ContextWindowBreakdown>> {
        self.request_window_breakdown_flow.clone()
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
        let runtime = self.createSendMessageRuntime(&options, configuration)?;
        self.sendMessageWithRuntime(options, runtime).await
    }

    /// Builds the canonical request shared by execution and current-participant context estimates.
    pub fn chatConfigurationRequestForOptions(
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
                .modelBindingForChat(options.chatId.as_deref(), options.functionType.clone())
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
            .resolveChatConfiguration(self.chatConfigurationRequestForOptions(options)?)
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
            let mut next = self.createSendMessageRuntime(options, configuration)?;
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
        self.shared_state().pendingRouteChange.take()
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
    pub fn createSendMessageRuntime(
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
            )?;
        let introPrompt = profile.introPrompt.clone();
        let aiName = profile.name.clone();
        let userPreferencesText = profile.userPreferencesText.clone();

        Ok(SendMessageRuntime {
            textOnly: options.textOnly,
            chatConfiguration: configuration,
            promptMetadata: BTreeMap::new(),
            useEnglish: false,
            userPreferencesText,
            introPrompt,
            // The plugin execution profile already applies its persisted USER.md policy.
            // Do not let the retired Core preference silently veto the plugin's switch.
            disableUserPreferenceDescription: false,
            aiName,
            hasImageRecognition: self.multi_service_manager.hasImageRecognitionConfigured()?,
            hasAudioRecognition: self.multi_service_manager.hasAudioRecognitionConfigured()?,
            hasVideoRecognition: self.multi_service_manager.hasVideoRecognitionConfigured()?,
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
        let providerModel = runtime.aiService.lock().await.provider_model();
        let execContext = {
            let mut shared = self.shared_state();
            let context = shared.createExecutionContext(executionGeneration, &options)?;
            shared.beginTurn(&runtime.modelConfig, providerModel);
            context
        };
        let schedulingContext = execContext.clone();
        operit_util::AppLogger::AppLogger::v_with_level(
            "CoreSend",
            "provider response task schedule start",
            operit_util::AppLogger::VERBOSE_LEVEL_5,
        );
        let responseStream = SharedAiResponseStream::new_ordered(
            operit_util::stream::HotStream::mutable_shared_stream(usize::MAX),
            operit_util::stream::HotStream::mutable_shared_stream(usize::MAX),
        );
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
                        service.shared_state().active_execution_contexts.remove(&executionId);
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
        // System composition and finalization belong to one preparation. Estimates
        // use their own runtime and intentionally do not inherit this identity.
        runtime.promptMetadata.insert(
            "promptPreparationId".to_string(),
            uuid::Uuid::new_v4().to_string(),
        );
        let message = options.message.clone();
        let chatId = options.chatId.clone();
        let logChatId = chatId
            .clone()
            .unwrap_or_else(|| "__DEFAULT_CHAT__".to_string());
        let workspacePath = options.workspacePath.clone();
        let functionType = options.functionType.clone();
        let promptFunctionType = options.promptFunctionType.clone();
        let enableThinking = options.enableThinking;
        let maxTokens = options.maxTokens;
        let tokenUsageThreshold = options.tokenUsageThreshold;
        let isSubTask = options.isSubTask;
        let participantName = options.participantName.clone();
        let participantId = Some(runtime.chatConfiguration.profile.id.clone());
        let proxySenderName = options.proxySenderName.clone();
        let callbacks = options.callbacks;
        let chatProviderIdOverride = options.chatProviderIdOverride.clone();
        let chatModelIdOverride = options.chatModelIdOverride.clone();
        let stream = options.stream;
        let disableWarning = options.disableWarning;
        let onNonFatalError = options.onNonFatalError;
        let onTokenLimitExceeded = options.onTokenLimitExceeded;
        let onToolInvocation = options.onToolInvocation;
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage调用开始: 功能类型={}, 提示词类型={}",
                function_type_name(&functionType),
                prompt_function_type_name(&promptFunctionType)
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        {
            let mut shared = self.shared_state();
            shared.pendingRouteChange = None;
        }

        let mut lifecycle = Vec::new();
        if !isSubTask {
            self.shared_state().responseRound = 0;
            lifecycle.push(SendMessageLifecycleStage::SetProcessingState);
            self.setInputProcessingState(InputProcessingState::Processing {
                message: "enhanced_processing_message".to_string(),
            });
        }

        let runtimeSupport = self.provider_runtime_context.shared_support();
        let startTime = runtimeSupport.messageTimingNow();
        lifecycle.push(SendMessageLifecycleStage::PrepareConversationHistory);
        let preparedHistory = self
            .prepareConversationHistory(
                execContext.conversationHistory.clone(),
                message.clone(),
                chatId.clone(),
                workspacePath.clone(),
                options.workspaceFolders.clone(),
                promptFunctionType.clone(),
                participantId.clone(),
                proxySenderName.clone(),
                isSubTask,
                functionType.clone(),
                chatProviderIdOverride.clone(),
                chatModelIdOverride.clone(),
                PromptPreparationPurpose::Send,
                &runtime,
            )
            .await?;
        let tAfterPrepareHistory = runtimeSupport.messageTimingNow();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage本地耗时: prepareConversationHistory={}ms",
                tAfterPrepareHistory
                    .startedAtMs
                    .saturating_sub(startTime.startedAtMs)
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        lifecycle.push(SendMessageLifecycleStage::SyncPreparedHistoryToExecutionContext);
        execContext.conversationHistory.clear();
        execContext
            .conversationHistory
            .extend(preparedHistory.clone());

        if !self.isExecutionContextActive(&execContext) {
            self.unregisterExecutionContext(&execContext);
            return Ok(());
        }

        if !isSubTask {
            lifecycle.push(SendMessageLifecycleStage::SetConnectingState);
            self.setInputProcessingState(InputProcessingState::Connecting {
                message: "enhanced_connecting_service".to_string(),
            });
        }

        lifecycle.push(SendMessageLifecycleStage::GetModelParametersForFunction);
        let modelParameters = self.getModelParametersForFunction(
            functionType.clone(),
            chatProviderIdOverride.clone(),
            chatModelIdOverride.clone(),
            &runtime,
        );
        let tAfterModelParams = runtimeSupport.messageTimingNow();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage本地耗时: getModelParametersForFunction={}ms",
                tAfterModelParams
                    .startedAtMs
                    .saturating_sub(tAfterPrepareHistory.startedAtMs)
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        lifecycle.push(SendMessageLifecycleStage::GetAvailableToolsForFunction);
        let availableTools = self.composeAvailableTools(
            functionType.clone(), chatId.clone(), promptFunctionType.clone(),
            workspacePath.clone(), options.workspaceFolders.clone(), &runtime,
        ).await?;
        let tAfterGetTools = runtimeSupport.messageTimingNow();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage本地耗时: getAvailableToolsForFunction={}ms",
                tAfterGetTools
                    .startedAtMs
                    .saturating_sub(tAfterModelParams.startedAtMs)
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        lifecycle.push(SendMessageLifecycleStage::GetAIServiceForFunction);
        let serviceForFunction = self.getAIServiceForFunction(
            functionType.clone(),
            chatProviderIdOverride.clone(),
            chatModelIdOverride.clone(),
            &mut runtime,
        );
        let tAfterGetService = runtimeSupport.messageTimingNow();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage本地耗时: getAIServiceForFunction={}ms",
                tAfterGetService
                    .startedAtMs
                    .saturating_sub(tAfterGetTools.startedAtMs)
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        let mut finalProcessedInput = message.clone();
        let mut finalPreparedHistory = preparedHistory;
        let mut finalizeMetadata = btree_to_value_map(&runtime.promptMetadata);
        finalizeMetadata.extend(self.buildPromptFinalizeMetadata(
            chatId.clone(),
            participantId.clone(),
            workspacePath.clone(),
            enableThinking,
            stream,
            isSubTask,
        )?);
        let prompt_hooks = self.provider_runtime_context.prompt_hooks();
        let beforeFinalizeContext = self
            .applyPromptFinalizeHooks(
                PromptHookContext {
                    stage: "before_finalize_prompt".to_string(),
                    chat_id: chatId.clone(),
                    function_type: Some(function_type_name(&functionType).to_string()),
                    prompt_function_type: Some(
                        prompt_function_type_name(&promptFunctionType).to_string(),
                    ),
                    raw_input: Some(message.clone()),
                    processed_input: Some(finalProcessedInput.clone()),
                    prepared_history: finalPreparedHistory.clone(),
                    model_parameters: serializePromptHookModelParameters(&modelParameters),
                    available_tools: serializePromptHookToolPrompts(&availableTools),
                    metadata: finalizeMetadata,
                    ..PromptHookContext::default()
                },
                &prompt_hooks,
            )
            .await
            .map_err(AiServiceError::RequestFailed)?;
        lifecycle.push(SendMessageLifecycleStage::BeforeFinalizePromptHook);
        if let Some(processedInput) = beforeFinalizeContext.processed_input.clone() {
            finalProcessedInput = processedInput;
        }
        finalPreparedHistory = beforeFinalizeContext.prepared_history.clone();

        let beforeSendContext = self
            .applyPromptFinalizeHooks(
                PromptHookContext {
                    stage: "before_send_to_model".to_string(),
                    processed_input: Some(finalProcessedInput.clone()),
                    prepared_history: finalPreparedHistory.clone(),
                    ..beforeFinalizeContext
                },
                &prompt_hooks,
            )
            .await
            .map_err(AiServiceError::RequestFailed)?;
        lifecycle.push(SendMessageLifecycleStage::BeforeSendToModelHook);
        if let Some(processedInput) = beforeSendContext.processed_input.clone() {
            finalProcessedInput = processedInput;
        }
        finalPreparedHistory = beforeSendContext.prepared_history.clone();

        // Finalize hooks own the request parameter override: the base list is
        // serialized into their payload, mutations replace it as a whole, and
        // the rebuilt list is written back so later tool rounds reuse it.
        lifecycle.push(SendMessageLifecycleStage::ApplyPromptHookModelParameters);
        let modelParameters = deserialize_prompt_hook_model_parameters(
            &beforeSendContext.model_parameters,
        )
        .map_err(AiServiceError::RequestFailed)?;
        runtime.modelParameters = modelParameters.clone();

        lifecycle.push(SendMessageLifecycleStage::StripGeminiThoughtSignatureMeta);

        lifecycle.push(SendMessageLifecycleStage::ApplyFinalizedCurrentUserTurn);
        let requestHistory = self.applyFinalizedCurrentUserTurn(
            finalPreparedHistory,
            &message,
            &finalProcessedInput,
        );
        lifecycle.push(SendMessageLifecycleStage::SyncRequestHistoryToExecutionContext);
        execContext.conversationHistory.clear();
        execContext
            .conversationHistory
            .extend(requestHistory.clone());
        lifecycle.push(SendMessageLifecycleStage::EstimatePreparedRequestWindow);
        let requestWindowSize = self
            .estimatePreparedRequestWindow(
                serviceForFunction.clone(),
                &requestHistory,
                &availableTools,
                true,
            )
            .await?;
        if !self.isExecutionContextActive(&execContext) {
            self.unregisterExecutionContext(&execContext);
            return Ok(());
        }
        let tBeforeRequest = runtimeSupport.messageTimingNow();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "sendMessage请求前准备耗时: {}ms, 流式输出: {}",
                tBeforeRequest
                    .startedAtMs
                    .saturating_sub(startTime.startedAtMs),
                stream
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        let requestStartTime = runtimeSupport.messageTimingNow();
        let _ = requestWindowSize;

        lifecycle.push(SendMessageLifecycleStage::SendMessageRequest);
        let providerModel = {
            let service = serviceForFunction.lock().await;
            service.provider_model()
        };
        AppLogger::v_with_level(
            TAG,
            &format!(
                "provider send_message begin chatId={} providerModel={}",
                logChatId, providerModel
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_3,
        );
        let providerOnNonFatalError = provider_error_callback(onNonFatalError, callbacks.clone());
        let (turnUsage, tokenRequest);
        let providerResult = {
            let mut service = serviceForFunction.lock().await;
            if !self.isExecutionContextActive(&execContext) {
                self.unregisterExecutionContext(&execContext);
                return Ok(());
            }
            service.reset_token_counts();
            (turnUsage, tokenRequest) = self.beginRequestTokenUsage(
                &execContext, serviceForFunction.clone(), functionType.clone(),
                UsageRequestSource::CHAT_RESPONSE, chatId.clone(),
            )?;
            tokenRequest.setAttribution(
                stream,
                runtime.modelConfig.providerId.clone(),
                String::new(),
                mask_api_key_fingerprint(&runtime.modelConfig.apiKey),
            );
            service
                .send_message(SendMessageRequest {
                    chat_history: requestHistory.clone(),
                    model_parameters: modelParameters.clone(),
                    thinking: RequestThinking::for_model(
                        &runtime.modelConfig.thinking,
                        runtime.modelConfig.thinkingLevel,
                        enableThinking,
                    ),
                    stream,
                    available_tools: availableTools.clone(),
                    preserve_think_in_history: false,
                    enable_retry: true,
                    on_non_fatal_error: providerOnNonFatalError,
                    on_tool_invocation: onToolInvocation.clone(),
                })
                .await
        };
        let mut provider_stream = match providerResult {
            Ok(stream) => stream,
            Err(error) => {
                tokenRequest.markStatus(if matches!(error, AiServiceError::RequestCancelled) {
                    UsageRequestStatus::CANCELLED
                } else {
                    UsageRequestStatus::FAILED
                });
                turnUsage.finishRequest(&tokenRequest, runtimeSupport.as_ref()).await;
                self.invalidateExecutionContext(
                    &mut execContext,
                    "sendMessage.provider.error".to_string(),
                );
                AppLogger::e(TAG, &format!("发送消息时发生错误: {}", error));
                self.unregisterExecutionContext(&execContext);
                return Err(error);
            }
        };
        execContext.preparedRequest = Some(PreparedRequestWindow {
            historyLength: requestHistory.len(),
            availableTools,
        });
        lifecycle.push(SendMessageLifecycleStage::StartAssistantResponseRound);
        self.startAssistantResponseRound(&mut execContext);
        if !isSubTask { self.shared_state().responseRound = execContext.roundManager.roundIndex; }

        lifecycle.push(SendMessageLifecycleStage::CollectResponseStream);
        let mut totalChars = 0;
        let mut isFirstChunk = true;
        let mut chunkCount = 0;
        let mut lastLogTime = runtimeSupport.messageTimingNow().startedAtMs;
        let mut responseRevisions = TextStreamRevisionTracker::new("");
        let activeExecutionState = self.shared_state.clone();
        operit_util::AppLogger::AppLogger::v_with_level(
            "CoreSend",
            &format!("provider stream collect enter chatId={}", logChatId),
            operit_util::AppLogger::VERBOSE_LEVEL_5,
        );
        provider_stream
            .collect_ordered(&mut |item| match item {
                ResponseStreamItem::Chunk(content) => {
                    if !Self::isExecutionContextActiveInSharedState(
                        &activeExecutionState,
                        &execContext,
                    ) {
                        return;
                    }
                    if isFirstChunk {
                        if !isSubTask {
                            self.setInputProcessingState(InputProcessingState::Receiving {
                                message: "enhanced_receiving_response".to_string(),
                            });
                        }
                        isFirstChunk = false;
                        runtimeSupport.logMessageTiming(
                            "enhanced.sendMessage.firstResponseChunk",
                            requestStartTime.clone(),
                            Some(format!(
                                "functionType={}, stream={}",
                                function_type_name(&functionType),
                                stream
                            )),
                        );
                    }
                    if !content.is_empty() {
                        tokenRequest.markFirstOutput();
                    }
                    let _ = responseRevisions.append(&content);
                    chunkCount += 1;
                    totalChars += content.len() as i32;
                    let currentTime = runtimeSupport.messageTimingNow().startedAtMs;
                    if currentTime.saturating_sub(lastLogTime) > 5000 {
                        AppLogger::trace_detail(
                            TAG,
                            &format!("已接收 {} 个内容块，总计 {} 个字符", chunkCount, totalChars),
                        );
                        lastLogTime = currentTime;
                    }
                    execContext.streamBuffer.push_str(&content);
                    execContext.roundManager.appendContent(&content);
                    responseStream.emit_chunk(content.clone());
                }
                ResponseStreamItem::Revision(event) => {
                    match event.event_type {
                        operit_util::stream::RevisableTextStream::TextStreamEventType::Savepoint => {
                            responseRevisions.savepoint(&event.id);
                        }
                        operit_util::stream::RevisableTextStream::TextStreamEventType::Rollback => {
                            match responseRevisions.rollback(&event.id) {
                                Some(content) => {
                                    let content = content.to_owned();
                                    execContext.streamBuffer = content.clone();
                                    execContext.roundManager.updateContent(content);
                                }
                                None => {
                                    AppLogger::w(
                                        TAG,
                                        &format!(
                                            "response rollback savepoint missing; keeping current content id={}",
                                            event.id
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    responseStream.emit_revision(event);
                }
            })
            .await;
        if !self.isExecutionContextActive(&execContext) {
            tokenRequest.markStatus(UsageRequestStatus::CANCELLED);
        } else if provider_stream.terminal_failure().is_some() {
            tokenRequest.markStatus(UsageRequestStatus::FAILED);
        }
        let tokens = turnUsage.finishRequest(&tokenRequest, runtimeSupport.as_ref()).await;
        if !self.isExecutionContextActive(&execContext) {
            self.unregisterExecutionContext(&execContext);
            return Ok(());
        }

        if let Err(error) = ensure_response_completed(provider_stream.as_ref()) {
            self.invalidateExecutionContext(&mut execContext, "sendMessage.providerStream.error".to_string());
            self.unregisterExecutionContext(&execContext);
            return Err(error);
        }

        lifecycle.push(SendMessageLifecycleStage::PersistTokenUsage);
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
                function_type_name(&functionType),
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
                function_type_name(&functionType),
                totalChars,
                stream
            )),
        );
        let _ = totalChars;

        lifecycle.push(SendMessageLifecycleStage::ProcessStreamCompletion);
        if let Err(error) = self
            .processStreamCompletion(
                &responseStream,
                &mut execContext,
                functionType,
                promptFunctionType,
                enableThinking,
                onNonFatalError,
                onTokenLimitExceeded,
                maxTokens,
                tokenUsageThreshold,
                isSubTask,
                participantName,
                participantId,
                chatId.clone(),
                onToolInvocation,
                chatProviderIdOverride.clone(),
                chatModelIdOverride,
                stream,
                disableWarning,
                callbacks,
                &mut runtime,
            )
            .await
        {
            self.invalidateExecutionContext(
                &mut execContext,
                "processStreamCompletion.error".to_string(),
            );
            AppLogger::e(TAG, &format!("处理流完成时发生错误: {}", error));
            self.unregisterExecutionContext(&execContext);
            return Err(error);
        }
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

        let preparedRequest = execContext.preparedRequest.take()
            .expect("completed execution must retain its last prepared request");
        preparedRequest.completeHistory(
            &mut execContext.conversationHistory,
            || execContext.roundManager.getCurrentRoundContent(),
        );
        let contextWindowStart = runtimeSupport.messageTimingNow();
        let completedContextWindow = match self.estimatePreparedRequestWindowWithBreakdown(
            runtime.aiService.clone(),
            &execContext.conversationHistory,
            &preparedRequest.availableTools,
            false,
        ).await {
            Ok((windowSize, breakdown)) => Some((windowSize, breakdown)),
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
        if !isSubTask && !runtime.textOnly {
            self.recordConversationContext(
                chatId.as_deref(), &runtime, &execContext.conversationHistory,
                &preparedRequest.availableTools, enableThinking,
            );
        }
        AppLogger::v_with_level(TAG, &format!(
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

        lifecycle.push(SendMessageLifecycleStage::UnregisterExecutionContext);
        self.unregisterExecutionContext(&execContext);

        {
            let mut shared = self.shared_state();
            shared.last_reply_content = Some(execContext.roundManager.getDisplayContent());
            shared.last_turn_context_window =
                completedContextWindow.map(|(windowSize, _)| windowSize);
        }
        let _ = finalProcessedInput;
        let _ = requestHistory;
        let _ = requestWindowSize;
        let _ = lifecycle;
        responseStream.close();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "response stream closed chatId={} executionId={}",
                logChatId, execContext.executionId
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        Ok(())
    }

    #[allow(clippy::too_many_arguments)]
    /// Applies finalized results and collects exactly one model response round.
    async fn processToolResults(
        &mut self,
        collector: &SharedAiResponseStream,
        results: Vec<operit_tools::ConversationMarkupManager::ToolResult>,
        context: &mut MessageExecutionContext,
        functionType: FunctionType,
        promptFunctionType: PromptFunctionType,
        enableThinking: bool,
        onNonFatalError: Option<fn(String)>,
        onTokenLimitExceeded: Option<fn()>,
        maxTokens: i32,
        tokenUsageThreshold: f64,
        isSubTask: bool,
        chatId: Option<String>,
        onToolInvocation: Option<Arc<dyn Fn(String) + Send + Sync>>,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        stream: bool,
        toolResultMessage: String,
        callbacks: Option<Arc<dyn SendMessageCallbacks + Send + Sync>>,
        runtime: &mut SendMessageRuntime,
    ) -> Result<bool, AiServiceError> {
        let toolNames = results
            .iter()
            .map(|result| result.toolName.clone())
            .collect::<Vec<_>>()
            .join(", ");
        let toolResultMessageLen = toolResultMessage.len();
        if toolResultMessage.trim().is_empty() {
            return Err(AiServiceError::RequestFailed(
                "Tool continuation requires a nonblank finalized result message".to_string(),
            ));
        }

        let displayToolNames = if toolNames.trim().is_empty() {
            "warning".to_string()
        } else {
            toolNames.clone()
        };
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

        if !isSubTask {
            self.setInputProcessingState(InputProcessingState::ProcessingToolResult {
                toolName: displayToolNames.clone(),
            });
        }

        if !self.isExecutionContextActive(context) {
            return Ok(false);
        }

        context.conversationHistory.push(PromptTurn {
            kind: PromptTurnKind::TOOL_RESULT,
            content: toolResultMessage,
            tool_name: if toolNames.trim().is_empty() {
                None
            } else {
                Some(toolNames.clone())
            },
            metadata: HashMap::new(),
        });

        let normalizedChatHistory = self
            .conversation_service
            .normalize_conversation_history_for_model(&context.conversationHistory);
        context.conversationHistory.clear();
        context.conversationHistory.extend(normalizedChatHistory);
        let currentChatHistory = context.conversationHistory.clone();

        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.tool_result.history_ready executionId={} round={} historyTurns={} messageBytes={}",
                context.executionId,
                context.roundManager.roundIndex,
                currentChatHistory.len(),
                toolResultMessageLen
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        if context
            .guidanceInbox
            .as_ref()
            .is_some_and(ChatGuidanceInbox::hasPending)
        {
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
        if !isSubTask { self.shared_state().responseRound = context.roundManager.roundIndex; }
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
                chatId: chatId.clone(),
                functionType: functionType.clone(),
                promptFunctionType: promptFunctionType.clone(),
                executionParticipantId: Some(runtime.chatConfiguration.profile.id.clone()),
                chatProviderIdOverride: chatProviderIdOverride.clone(),
                chatModelIdOverride: chatModelIdOverride.clone(),
                textOnly: runtime.textOnly,
                ..SendMessageOptions::new()
            },
            runtime,
        ).await?;

        let modelParameters = self.getModelParametersForFunction(
            functionType.clone(),
            chatProviderIdOverride.clone(),
            chatModelIdOverride.clone(),
            runtime,
        );

        let availableTools = self.composeAvailableTools(
            functionType.clone(), chatId.clone(), promptFunctionType.clone(),
            context.workspacePath.clone(), context.workspaceFolders.clone(), runtime,
        ).await?;

        let currentTokens = self
            .estimatePreparedRequestWindow(
                runtime.aiService.clone(),
                &currentChatHistory,
                &availableTools,
                true,
            )
            .await?;
        if !self.isExecutionContextActive(context) {
            return Ok(false);
        }

        if maxTokens > 0 {
            let usageRatio = currentTokens as f64 / maxTokens as f64;
            if usageRatio >= tokenUsageThreshold {
                if !isSubTask && !runtime.textOnly {
                    self.recordConversationContext(
                        chatId.as_deref(), runtime, &currentChatHistory, &availableTools, enableThinking,
                    );
                }
                AppLogger::w(
                    TAG,
                    &format!(
                        "chat.token_limit executionId={} round={} currentTokens={} maxTokens={} usageRatio={:.4} threshold={:.4}",
                        context.executionId,
                        context.roundManager.roundIndex,
                        currentTokens,
                        maxTokens,
                        usageRatio,
                        tokenUsageThreshold
                    ),
                );
                // Compaction retains this request window while request accounting stays on the turn.
                {
                    let mut shared = self.shared_state();
                    shared.last_turn_context_window = Some(currentTokens);
                    shared.last_reply_content = Some(context.roundManager.getDisplayContent());
                }
                if let Some(callback) = onTokenLimitExceeded {
                    callback();
                }
                if let Some(callbacks) = callbacks.as_ref() {
                    callbacks.onTokenLimitExceeded();
                }
                self.invalidateExecutionContext(
                    context,
                    "processToolResults.tokenLimit".to_string(),
                );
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
                stream
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        let (turnUsage, tokenRequest);
        let responseResult = {
            let providerOnNonFatalError = provider_error_callback(onNonFatalError, callbacks.clone());
            let mut service = runtime.aiService.lock().await;
            if !self.isExecutionContextActive(context) {
                return Ok(false);
            }
            self.shared_state().setRequestModel(&runtime.modelConfig, service.provider_model());
            service.reset_token_counts();
            (turnUsage, tokenRequest) = self.beginRequestTokenUsage(
                context, runtime.aiService.clone(), functionType.clone(),
                UsageRequestSource::TOOL_RESULT_RESPONSE, chatId.clone(),
            )?;
            tokenRequest.setAttribution(
                stream,
                runtime.modelConfig.providerId.clone(),
                String::new(),
                mask_api_key_fingerprint(&runtime.modelConfig.apiKey),
            );
            service
                .send_message(SendMessageRequest {
                    chat_history: currentChatHistory,
                    model_parameters: modelParameters,
                    thinking: RequestThinking::for_model(
                        &runtime.modelConfig.thinking,
                        runtime.modelConfig.thinkingLevel,
                        enableThinking,
                    ),
                    stream,
                    available_tools: availableTools.clone(),
                    preserve_think_in_history: false,
                    enable_retry: true,
                    on_non_fatal_error: providerOnNonFatalError,
                    on_tool_invocation: onToolInvocation.clone(),
                })
                .await
        };
        let mut response = match responseResult {
            Ok(response) => response,
            Err(error) => {
                tokenRequest.markStatus(if matches!(error, AiServiceError::RequestCancelled) {
                    UsageRequestStatus::CANCELLED
                } else {
                    UsageRequestStatus::FAILED
                });
                turnUsage.finishRequest(&tokenRequest, self.provider_runtime_context.support()).await;
                return Err(error);
            }
        };

        context.preparedRequest = Some(PreparedRequestWindow {
            historyLength: context.conversationHistory.len(),
            availableTools,
        });

        if !self.isExecutionContextActive(context) {
            tokenRequest.markStatus(UsageRequestStatus::CANCELLED);
            turnUsage.finishRequest(&tokenRequest, self.provider_runtime_context.support()).await;
            return Ok(false);
        }

        if !isSubTask {
            self.setInputProcessingState(InputProcessingState::Receiving {
                message: "enhanced_receiving_tool_result".to_string(),
            });
        }

        if !self.isExecutionContextActive(context) {
            tokenRequest.markStatus(UsageRequestStatus::CANCELLED);
            turnUsage.finishRequest(&tokenRequest, self.provider_runtime_context.support()).await;
            return Ok(false);
        }

        let activeExecutionState = self.shared_state.clone();
        let mut chunkCount = 0usize;
        let mut totalChars = 0usize;
        let mut responseRevisions = TextStreamRevisionTracker::new("");
        response
            .collect_ordered(&mut |item| match item {
                ResponseStreamItem::Chunk(content) => {
                    if !Self::isExecutionContextActiveInSharedState(&activeExecutionState, context)
                    {
                        return;
                    }
                    if !content.is_empty() {
                        tokenRequest.markFirstOutput();
                    }
                    let _ = responseRevisions.append(&content);
                    chunkCount += 1;
                    totalChars += content.len();
                    context.streamBuffer.push_str(&content);
                    context.roundManager.appendContent(&content);
                    collector.emit_chunk(content);
                }
                ResponseStreamItem::Revision(event) => {
                    match event.event_type {
                        operit_util::stream::RevisableTextStream::TextStreamEventType::Savepoint => {
                            responseRevisions.savepoint(&event.id);
                        }
                        operit_util::stream::RevisableTextStream::TextStreamEventType::Rollback => {
                            match responseRevisions.rollback(&event.id) {
                                Some(content) => {
                                    let content = content.to_owned();
                                    context.streamBuffer = content.clone();
                                    context.roundManager.updateContent(content);
                                }
                                None => {
                                    AppLogger::w(
                                        TAG,
                                        &format!(
                                            "response rollback savepoint missing; keeping current content id={}",
                                            event.id
                                        ),
                                    );
                                }
                            }
                        }
                    }
                    collector.emit_revision(event);
                }
            })
            .await;
        if !self.isExecutionContextActive(context) {
            tokenRequest.markStatus(UsageRequestStatus::CANCELLED);
        } else if response.terminal_failure().is_some() {
            tokenRequest.markStatus(UsageRequestStatus::FAILED);
        }
        let tokens = turnUsage.finishRequest(&tokenRequest, self.provider_runtime_context.support()).await;
        if !self.isExecutionContextActive(context) {
            return Ok(false);
        }
        ensure_response_completed(response.as_ref())?;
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
                function_type_name(&functionType),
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

    #[allow(clippy::too_many_arguments)]
    /// Drives model and tool rounds iteratively so completed rounds release their futures.
    pub async fn processStreamCompletion(
        &mut self,
        collector: &SharedAiResponseStream,
        context: &mut MessageExecutionContext,
        functionType: FunctionType,
        promptFunctionType: PromptFunctionType,
        enableThinking: bool,
        onNonFatalError: Option<fn(String)>,
        onTokenLimitExceeded: Option<fn()>,
        maxTokens: i32,
        tokenUsageThreshold: f64,
        isSubTask: bool,
        participantName: Option<String>,
        participantId: Option<String>,
        chatId: Option<String>,
        onToolInvocation: Option<Arc<dyn Fn(String) + Send + Sync>>,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        stream: bool,
        disableWarning: bool,
        callbacks: Option<Arc<dyn SendMessageCallbacks + Send + Sync>>,
        runtime: &mut SendMessageRuntime,
    ) -> Result<(), AiServiceError> {
        let mut consecutiveEmptyResponses = 0;
        loop {
            if !self.isExecutionContextActive(context) {
                return Ok(());
            }

            if context.streamBuffer.trim().is_empty() {
                consecutiveEmptyResponses += 1;
                if consecutiveEmptyResponses >= 3 {
                    return Err(AiServiceError::RequestFailed(
                        "模型连续 3 次返回空内容，请检查你的 API 上游服务。".to_string(),
                    ));
                }
            } else {
                consecutiveEmptyResponses = 0;
            }

            let continuation = match self.completeResponseRound(collector, context, disableWarning) {
                ResponseRoundAction::Complete => return Ok(()),
                ResponseRoundAction::Continue(continuation) => continuation,
                ResponseRoundAction::ExecuteTools(invocations) => {
                    if runtime.textOnly { return Err(AiServiceError::RequestFailed("Text-only replies cannot execute tools".into())); }
                    let Some(continuation) = self
                        .handleToolInvocation(
                            collector,
                            invocations,
                            context,
                            isSubTask,
                            participantName.clone(),
                            participantId.clone(),
                            chatId.clone(),
                            onToolInvocation.clone(),
                            runtime,
                        )
                        .await?
                    else {
                        return Ok(());
                    };
                    continuation
                }
            };

            // Finish this request before inspecting and dispatching the next response round.
            let shouldContinue = self.processToolResults(
                collector,
                continuation.results,
                context,
                functionType.clone(),
                promptFunctionType.clone(),
                enableThinking,
                onNonFatalError,
                onTokenLimitExceeded,
                maxTokens,
                tokenUsageThreshold,
                isSubTask,
                chatId.clone(),
                onToolInvocation.clone(),
                chatProviderIdOverride.clone(),
                chatModelIdOverride.clone(),
                stream,
                continuation.message,
                callbacks.clone(),
                runtime,
            )
            .await?;
            if !shouldContinue {
                return Ok(());
            }
        }
    }

    /// Finalizes the current response or returns the next tool or warning action.
    fn completeResponseRound(
        &mut self,
        collector: &SharedAiResponseStream,
        context: &mut MessageExecutionContext,
        disableWarning: bool,
    ) -> ResponseRoundAction {
        if !self.isExecutionContextActive(context) {
            return ResponseRoundAction::Complete;
        }

        let content = context.streamBuffer.trim().to_string();
        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.response.complete_start executionId={} round={} contentChars={} historyTurns={}",
                context.executionId,
                context.roundManager.roundIndex,
                content.len(),
                context.conversationHistory.len()
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        if content.is_empty() {
            if !disableWarning {
                let emptyResponseWarning =
                    ConversationMarkupManager::createWarningStatus(ENHANCED_EMPTY_RESPONSE_WARNING);
                context
                    .roundManager
                    .appendContent(&format!("\n{emptyResponseWarning}"));
                collector.emit_chunk(emptyResponseWarning.clone());
                return ResponseRoundAction::Continue(ToolResultContinuation {
                    results: Vec::new(),
                    message: emptyResponseWarning,
                });
            }
            AppLogger::v_with_level(
                TAG,
                &format!(
                    "chat.response.finalize_empty executionId={} round={} disableWarning=true",
                    context.executionId, context.roundManager.roundIndex
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_2,
            );
            self.finalizeAssistantResponse(&content);
            return ResponseRoundAction::Complete;
        }

        let contentWithoutThinking = ChatUtils::remove_thinking_content(&content);
        if contentWithoutThinking.is_empty() {
            if disableWarning {
                let displayContent = context.roundManager.getDisplayContent();
                AppLogger::w(
                    TAG,
                    &format!(
                        "chat.response.finalize_pure_thinking executionId={} round={} disableWarning=true",
                        context.executionId, context.roundManager.roundIndex
                    ),
                );
                self.finalizeAssistantResponse(&displayContent);
                return ResponseRoundAction::Complete;
            }
            let pureThinkingWarning =
                ConversationMarkupManager::createWarningStatus(ENHANCED_PURE_THINKING_ONLY_WARNING);
            context
                .roundManager
                .appendContent(&format!("\n{pureThinkingWarning}"));
            collector.emit_chunk(pureThinkingWarning.clone());
            return ResponseRoundAction::Continue(ToolResultContinuation {
                results: Vec::new(),
                message: pureThinkingWarning,
            });
        }

        let finalContent = self.enhanceToolDetection(&content);
        if finalContent != content {
            AppLogger::v_with_level(
                TAG,
                &format!(
                    "chat.tool_call.normalized_xml executionId={} round={} beforeChars={} afterChars={}",
                    context.executionId,
                    context.roundManager.roundIndex,
                    content.len(),
                    finalContent.len()
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_2,
            );
            context.streamBuffer.clear();
            context.streamBuffer.push_str(&finalContent);
            context.roundManager.updateContent(finalContent.clone());
        }

        let extractedToolInvocations = ToolExecutionManager::extractToolInvocations(&finalContent);
        let extractedToolNames = extractedToolInvocations
            .iter()
            .map(|invocation| invocation.tool.name.clone())
            .collect::<Vec<_>>()
            .join(", ");
        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.tool_call.detected executionId={} round={} toolCount={} tools=[{}] finalChars={}",
                context.executionId,
                context.roundManager.roundIndex,
                extractedToolInvocations.len(),
                extractedToolNames,
                finalContent.len()
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        if !self.isExecutionContextActive(context) {
            return ResponseRoundAction::Complete;
        }

        context.conversationHistory.push(PromptTurn {
            kind: PromptTurnKind::ASSISTANT,
            content: context.roundManager.getCurrentRoundContent(),
            tool_name: None,
            metadata: HashMap::new(),
        });

        if !self.isExecutionContextActive(context) {
            return ResponseRoundAction::Complete;
        }

        if !extractedToolInvocations.is_empty() {
            AppLogger::v_with_level(
                TAG,
                &format!(
                    "chat.tool_call.dispatch executionId={} round={} toolCount={} tools=[{}]",
                    context.executionId,
                    context.roundManager.roundIndex,
                    extractedToolInvocations.len(),
                    extractedToolNames
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_2,
            );
            return ResponseRoundAction::ExecuteTools(extractedToolInvocations);
        }

        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.response.finalize_no_tools executionId={} round={} displayChars={} historyTurns={}",
                context.executionId,
                context.roundManager.roundIndex,
                context.roundManager.getDisplayContent().len(),
                context.conversationHistory.len()
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        self.finalizeAssistantResponse(&context.roundManager.getDisplayContent());
        ResponseRoundAction::Complete
    }

    #[allow(clippy::too_many_arguments)]
    /// Executes one nonempty batch and returns its continuation unless execution stops.
    async fn handleToolInvocation(
        &mut self,
        collector: &SharedAiResponseStream,
        mut toolInvocations: Vec<operit_tools::ToolExecutionManager::ToolInvocation>,
        context: &mut MessageExecutionContext,
        isSubTask: bool,
        participantName: Option<String>,
        participantId: Option<String>,
        chatId: Option<String>,
        onToolInvocation: Option<Arc<dyn Fn(String) + Send + Sync>>,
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

        let recognitionIntent = if (runtime.hasImageRecognition && !runtime.chatModelHasDirectImage)
            || (runtime.hasAudioRecognition && !runtime.chatModelHasDirectAudio)
            || (runtime.hasVideoRecognition && !runtime.chatModelHasDirectVideo)
        {
            context.conversationHistory.iter().rev()
                .find(|turn| turn.kind == PromptTurnKind::USER)
                .map(|turn| turn.content.as_str())
        } else {
            None
        };
        for invocation in &mut toolInvocations {
            configureModelFileRead(
                &mut invocation.tool,
                runtime.chatModelHasDirectImage,
                runtime.chatModelHasDirectAudio,
                runtime.chatModelHasDirectVideo,
                recognitionIntent,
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
            if let Some(callback) = onToolInvocation.as_ref() {
                callback(resolveToolDisplayName(&invocation.tool));
            }
        }

        if !isSubTask && !toolInvocations.is_empty() {
            self.setInputProcessingState(InputProcessingState::ExecutingTool {
                toolName: toolNames.clone(),
            });
        }

        if !self.isExecutionContextActive(context) {
            return Ok(None);
        }

        let toolBatch = context.awaitExecution(
            ToolExecutionManager::executeInvocations(
                &toolInvocations,
                &self.tool_handler,
                participantName.clone(),
                chatId.clone(),
                participantId.clone(),
                context.workspacePath.clone(),
                context.workspaceFolders.clone(),
                runtime.chatConfiguration.extensionOwner.clone(),
                runtime.chatConfiguration.executionData.clone(),
            ),
        ).await;
        let Some(toolBatch) = toolBatch else {
            return Ok(None);
        };
        let ToolExecutionBatch {
            results: allToolResults,
            message: toolResultMessage,
            displayMessage,
            blobHashes: _,
            routeChangeIntent,
        } = toolBatch.map_err(AiServiceError::RequestFailed)?;
        let routeChangeTargetNodeId = routeChangeIntent
            .as_ref()
            .map(|intent| intent.targetNodeId.clone());
        if let Some(routeChangeIntent) = routeChangeIntent {
            self.shared_state().pendingRouteChange = Some(routeChangeIntent);
        }
        AppLogger::v_with_level(
            TAG,
            &format!(
                "chat.tool_call.handle_executed executionId={} round={} toolCount={} resultCount={} messageBytes={}",
                context.executionId,
                context.roundManager.roundIndex,
                toolInvocations.len(),
                allToolResults.len(),
                toolResultMessage.len()
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        if !self.isExecutionContextActive(context) {
            return Ok(None);
        }

        let content = format!("\n{displayMessage}\n");
        context.streamBuffer.push_str(&content);
        context.roundManager.appendContent(&content);
        collector.emit_chunk(content);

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

        Ok(Some(ToolResultContinuation {
            results: allToolResults,
            message: toolResultMessage,
        }))
    }

    fn enhanceToolDetection(&self, content: &str) -> String {
        if !ChatMarkupRegex::contains_tool_tag(content) {
            return content.to_string();
        }
        let mut output = String::new();
        let mut cursor = 0;
        for tool_match in ChatMarkupRegex::tool_call_matches(content) {
            output.push_str(&content[cursor..tool_match.start]);
            let xml = &content[tool_match.start..tool_match.end];
            let tagName = ChatMarkupRegex::extract_opening_tag_name(xml);
            if tagName
                .as_deref()
                .map(|name| {
                    ChatMarkupRegex::is_tool_tag_name(Some(name)) && self.isToolXmlBlock(xml, name)
                })
                .unwrap_or(false)
            {
                output.push_str(&self.normalizeToolXml(xml));
            } else {
                output.push_str(xml);
            }
            cursor = tool_match.end;
        }
        output.push_str(&content[cursor..]);
        output
    }

    fn normalizeToolXml(&self, xml: &str) -> String {
        let mut result = xml.trim().to_string();
        if let Some(toolTagName) = ChatMarkupRegex::extract_opening_tag_name(&result) {
            if ChatMarkupRegex::is_tool_tag_name(Some(&toolTagName)) {
                let tool_attr = Regex::new(&format!(
                    r#"(?i)<{}\s+name\s*="#,
                    regex::escape(&toolTagName)
                ))
                .expect("tool regex must compile");
                result = tool_attr
                    .replace_all(&result, format!("<{} name=", toolTagName))
                    .to_string();
            }
        }
        Regex::new(r#"<param\s+name\s*="#)
            .expect("param regex must compile")
            .replace_all(&result, "<param name=")
            .to_string()
    }

    fn isToolXmlBlock(&self, xml: &str, tagName: &str) -> bool {
        let trimmed = xml.trim();
        trimmed.ends_with("/>") || trimmed.contains(&format!("</{tagName}>"))
    }

    /// Retains the completed reply for the runtime that owns state and notifications.
    fn finalizeAssistantResponse(&mut self, content: &str) {
        self.shared_state().last_reply_content = Some(content.to_string());
    }

    /// Cancels the producer and settles its request before releasing turn accounting.
    pub async fn cancelConversation(&mut self) -> Result<(), AiServiceError> {
        let turnUsage = self.turnTokenUsage();
        self.invalidateAllExecutionContexts("cancelConversation".to_string());
        self.multi_service_manager.cancelAllStreaming().await;
        turnUsage
            .finishCurrentRequest(self.provider_runtime_context.support()).await;
        self.input_processing_state
            .set_value(InputProcessingState::Idle);
        AppLogger::v_with_level(TAG, "Conversation canceled", operit_util::AppLogger::VERBOSE_LEVEL_2);
        {
            let mut shared = self.shared_state();
            shared.last_turn_context_window = None;
            shared.current_response_callback_registered = false;
            shared.current_complete_callback_registered = false;
        }
        AppLogger::v_with_level(TAG, "Conversation cancellation complete", operit_util::AppLogger::VERBOSE_LEVEL_2);
        Ok(())
    }

    pub fn cancelAllToolExecutions(&mut self) {
        self.shared_state().tool_execution_jobs.clear();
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
        let shared = self.shared_state();
        if !context.isConversationActive
            || context.cancellationToken.as_ref().is_some_and(MessageCancellationToken::isCancelled)
            || !shared.active_execution_contexts.get(&context.executionId)
                .is_some_and(|active| active.isConversationActive)
        {
            return Err(AiServiceError::RequestCancelled);
        }
        let usage = shared.turn_token_usage.clone();
        let request = usage.beginRequest(service, functionType, source, chatId);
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

impl Clone for EnhancedAIService {
    fn clone(&self) -> Self {
        Self {
            multi_service_manager: self.multi_service_manager.clone(),
            init_scope: self.init_scope.clone(),
            init_mutex: self.init_mutex.clone(),
            conversation_service: self.conversation_service.clone(),
            tool_handler: self.tool_handler.clone(),
            input_processing_state: self.input_processing_state.clone(),
            request_window_estimate_flow: self.request_window_estimate_flow.clone(),
            request_window_breakdown_flow: self.request_window_breakdown_flow.clone(),
            api_preferences: self.api_preferences.clone(),
            tool_processing_scope: self.tool_processing_scope.clone(),
            package_manager: self.package_manager.clone(),
            provider_runtime_context: self.provider_runtime_context.clone(),
            shared_state: self.shared_state.clone(),
        }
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

    history.push(PromptTurn {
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
fn buildPackageProxyToolPrompt(
    package_param_schemas: &[(String, Vec<(String, String, String, bool)>)],
) -> ToolPrompt {
    // Merge every enabled package tool's parameter names into `params.properties`.
    // A schema-less nested object makes some upstream models emit `{}` unconditionally;
    // concrete properties (even a permissive union) keep them filling real arguments.
    let mut param_properties = serde_json::Map::new();
    let mut param_doc_lines: Vec<String> = Vec::new();
    for (tool_full_name, params) in package_param_schemas {
        let required_names: Vec<&str> = params
            .iter()
            .filter(|(_, _, _, required)| *required)
            .map(|(name, _, _, _)| name.as_str())
            .collect();
        if !required_names.is_empty() {
            param_doc_lines.push(format!("{} requires: {}", tool_full_name, required_names.join(", ")));
        }
        for (name, value_type, description, _required) in params {
            param_properties
                .entry(name.clone())
                .or_insert_with(|| {
                    let mut property = json!({
                        "type": normalizePackageParamType(value_type),
                        "description": description,
                    });
                    if property["type"] == "array" {
                        // Manifests do not supply item schemas. Keep every element type valid,
                        // but supply the explicit items member required by provider validators.
                        property["items"] = json!({});
                    }
                    property
                });
        }
    }
    let params_description = if param_doc_lines.is_empty() {
        "JSON object of parameters to forward to the target tool. Include every required parameter of the target tool.".to_string()
    } else {
        format!(
            "JSON object of parameters to forward to the target tool. Include every required parameter of the target tool. {}",
            param_doc_lines.join("; ")
        )
    };
    let params_schema = json!({
        "type": "object",
        "description": params_description,
        "properties": param_properties,
        "additionalProperties": true,
    });
    let parameters_json = {
        let mut root = serde_json::Map::new();
        root.insert("type".to_string(), json!("object"));
        let mut properties = serde_json::Map::new();
        properties.insert(
            "tool_name".to_string(),
            json!({
                "type": "string",
                "description": "Target tool name from an activated package (for example: packageName:toolName)",
            }),
        );
        properties.insert("params".to_string(), params_schema.clone());
        properties.insert(
            "timeout_ms".to_string(),
            json!({
                "type": "integer",
                "description": "Foreground wait from 0 to 20000 milliseconds, default 20000. Expiry keeps the execution running; 0 returns immediately.",
                "default": "20000",
            }),
        );
        root.insert("properties".to_string(), Value::Object(properties));
        root.insert("required".to_string(), json!(["tool_name", "params"]));
        Value::Object(root).to_string()
    };
    ToolPrompt {
        name: "package_proxy".to_string(),
        description: "Execute an activated package tool and wait up to 20 seconds. Completed calls return business results directly. Running work returns execution_id. Use package_wait to wait for completion. Read extra output pages only if needed.".to_string(),
        parameters: parameters_json,
        parametersStructured: Some(vec![
            ToolParameterSchema {
                name: "tool_name".to_string(),
                r#type: "string".to_string(),
                description:
                    "Target tool name from an activated package (for example: packageName:toolName)"
                        .to_string(),
                required: true,
                default: None,
                schema: None,
            },
            ToolParameterSchema {
                name: "params".to_string(),
                r#type: "object".to_string(),
                description: params_description,
                required: true,
                default: None,
                schema: Some(params_schema),
            },
            ToolParameterSchema {
                name: "timeout_ms".to_string(), r#type: "integer".to_string(),
                description: "Foreground wait from 0 to 20000 milliseconds, default 20000; expiry keeps execution running.".to_string(),
                required: false, default: Some("20000".to_string()),
                schema: None,
            },
        ]),
        details: String::new(),
        notes: String::new(),
    }
}

/// Maps package manifest parameter types onto JSON Schema types.
fn normalizePackageParamType(value_type: &str) -> &'static str {
    match value_type.trim().to_ascii_lowercase().as_str() {
        "integer" | "int" | "long" => "integer",
        "number" | "float" | "double" => "number",
        "boolean" | "bool" => "boolean",
        "object" | "json" | "map" => "object",
        "array" | "list" => "array",
        _ => "string",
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
                    schema: parameter.schema,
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

fn serializePromptHookModelParameters(
    modelParameters: &[ModelParameter<Value>],
) -> Vec<HashMap<String, Value>> {
    modelParameters
        .iter()
        .map(|parameter| {
            HashMap::from([
                ("id".to_string(), json!(parameter.id.clone())),
                ("name".to_string(), json!(parameter.name.clone())),
                ("apiName".to_string(), json!(parameter.apiName.clone())),
                (
                    "description".to_string(),
                    json!(parameter.description.clone()),
                ),
                ("defaultValue".to_string(), parameter.defaultValue.clone()),
                ("currentValue".to_string(), parameter.currentValue.clone()),
                ("isEnabled".to_string(), json!(parameter.isEnabled)),
                (
                    "valueType".to_string(),
                    json!(format!("{:?}", parameter.valueType)),
                ),
                ("minValue".to_string(), json!(parameter.minValue.clone())),
                ("maxValue".to_string(), json!(parameter.maxValue.clone())),
                (
                    "category".to_string(),
                    json!(format!("{:?}", parameter.category)),
                ),
                ("isCustom".to_string(), json!(parameter.isCustom)),
            ])
        })
        .collect()
}

/// Rebuilds request parameters from a finalize-stage prompt hook result.
///
/// Hooks receive every parameter through `serializePromptHookModelParameters`
/// and return the complete edited list, so this strict round trip replaces
/// `runtime.modelParameters` for the request and every later tool round.
fn deserialize_prompt_hook_model_parameters(
    modelParameters: &[HashMap<String, Value>],
) -> Result<Vec<ModelParameter<Value>>, String> {
    fn field<'a>(
        parameter: &'a HashMap<String, Value>,
        name: &str,
    ) -> Result<&'a Value, String> {
        parameter
            .get(name)
            .ok_or_else(|| format!("Prompt-hook model parameter field {name} is missing"))
    }
    let text = |parameter: &HashMap<String, Value>, name: &str| -> Result<String, String> {
        serde_json::from_value(field(parameter, name)?.clone())
            .map_err(|error| format!("Prompt-hook model parameter field {name}: {error}"))
    };
    let value = |parameter: &HashMap<String, Value>, name: &str| -> Result<Value, String> {
        Ok(field(parameter, name)?.clone())
    };
    let flag = |parameter: &HashMap<String, Value>, name: &str| -> Result<bool, String> {
        serde_json::from_value(field(parameter, name)?.clone())
            .map_err(|error| format!("Prompt-hook model parameter field {name}: {error}"))
    };
    let optional_value =
        |parameter: &HashMap<String, Value>, name: &str| -> Result<Option<Value>, String> {
            Ok(match field(parameter, name)? {
                Value::Null => None,
                value => Some(value.clone()),
            })
        };
    let mut parsed = Vec::with_capacity(modelParameters.len());
    for parameter in modelParameters {
        parsed.push(ModelParameter {
            id: text(parameter, "id")?,
            name: text(parameter, "name")?,
            apiName: text(parameter, "apiName")?,
            description: text(parameter, "description")?,
            defaultValue: value(parameter, "defaultValue")?,
            currentValue: value(parameter, "currentValue")?,
            isEnabled: flag(parameter, "isEnabled")?,
            valueType: parse_prompt_hook_parameter_value_type(&text(parameter, "valueType")?)?,
            minValue: optional_value(parameter, "minValue")?,
            maxValue: optional_value(parameter, "maxValue")?,
            category: parse_prompt_hook_parameter_category(&text(parameter, "category")?)?,
            isCustom: flag(parameter, "isCustom")?,
        });
    }
    Ok(parsed)
}

/// Maps one serialized parameter value type back to its enum form without accepting unknown names.
fn parse_prompt_hook_parameter_value_type(value: &str) -> Result<ParameterValueType, String> {
    match value {
        "INT" => Ok(ParameterValueType::INT),
        "FLOAT" => Ok(ParameterValueType::FLOAT),
        "STRING" => Ok(ParameterValueType::STRING),
        "BOOLEAN" => Ok(ParameterValueType::BOOLEAN),
        "OBJECT" => Ok(ParameterValueType::OBJECT),
        _ => Err(format!(
            "Prompt-hook model parameter value type is unknown: {value}"
        )),
    }
}

/// Maps one serialized parameter category back to its enum form without accepting unknown names.
fn parse_prompt_hook_parameter_category(value: &str) -> Result<ParameterCategory, String> {
    match value {
        "GENERATION" => Ok(ParameterCategory::GENERATION),
        "CREATIVITY" => Ok(ParameterCategory::CREATIVITY),
        "REPETITION" => Ok(ParameterCategory::REPETITION),
        "OTHER" => Ok(ParameterCategory::OTHER),
        _ => Err(format!(
            "Prompt-hook model parameter category is unknown: {value}"
        )),
    }
}

#[cfg(test)]
mod prompt_hook_model_parameter_tests {
    use super::{deserialize_prompt_hook_model_parameters, serializePromptHookModelParameters};
    use operit_model::ModelParameter::{
        ModelParameter, ParameterCategory, ParameterValueType,
    };
    use serde_json::{json, Value};

    fn sample() -> ModelParameter<Value> {
        ModelParameter {
            id: "temperature".into(),
            name: "Temperature".into(),
            apiName: "temperature".into(),
            description: "Sampling temperature".into(),
            defaultValue: Value::from(1.0),
            currentValue: Value::from(0.7),
            isEnabled: true,
            valueType: ParameterValueType::FLOAT,
            minValue: Some(Value::from(0.0)),
            maxValue: Some(Value::from(2.0)),
            category: ParameterCategory::CREATIVITY,
            isCustom: false,
        }
    }

    /// Round-trips every serialized field so hook edits survive the rebuild.
    #[test]
    fn model_parameters_round_trip_through_hook_payload() {
        let temperature = sample();
        let serialized = serializePromptHookModelParameters(&[temperature.clone()]);
        let rebuilt = deserialize_prompt_hook_model_parameters(&serialized).unwrap();
        assert_eq!(rebuilt.len(), 1);
        assert_eq!(rebuilt[0], temperature);
    }

    /// Rejects unknown enum names and missing fields instead of silently dropping parameters.
    #[test]
    fn model_parameter_rebuild_rejects_unknown_enums_and_missing_fields() {
        let serialized = serializePromptHookModelParameters(&[sample()]);
        let mut corrupted = serialized.clone();
        corrupted[0].insert("valueType".into(), json!("DECIMAL"));
        assert!(deserialize_prompt_hook_model_parameters(&corrupted).is_err());

        let mut incomplete = serialized;
        incomplete[0].remove("currentValue");
        assert!(deserialize_prompt_hook_model_parameters(&incomplete).is_err());

        let mut unbounded = serializePromptHookModelParameters(&[sample()]);
        unbounded[0].insert("minValue".into(), Value::Null);
        unbounded[0].insert("maxValue".into(), Value::Null);
        let rebuilt = deserialize_prompt_hook_model_parameters(&unbounded).unwrap();
        assert_eq!(rebuilt[0].minValue, None);
        assert_eq!(rebuilt[0].maxValue, None);
    }
}

fn serializePromptHookToolPrompts(toolPrompts: &[ToolPrompt]) -> Vec<HashMap<String, Value>> {
    toolPrompts
        .iter()
        .map(|tool| {
            HashMap::from([
                ("categoryName".to_string(), json!("")),
                ("name".to_string(), json!(tool.name.clone())),
                ("description".to_string(), json!(tool.description.clone())),
                ("parameters".to_string(), json!(tool.parameters.clone())),
                ("details".to_string(), json!(tool.details.clone())),
                ("notes".to_string(), json!(tool.notes.clone())),
                (
                    "parametersStructured".to_string(),
                    json!(serializePromptHookToolParameters(
                        tool.parametersStructured.as_ref()
                    )),
                ),
            ])
        })
        .collect()
}

fn serializePromptHookToolParameters(
    parametersStructured: Option<&Vec<ToolParameterSchema>>,
) -> Vec<HashMap<String, Value>> {
    match parametersStructured {
        Some(parametersStructured) => parametersStructured
            .iter()
            .map(|parameter| {
                HashMap::from([
                    ("name".to_string(), json!(parameter.name.clone())),
                    ("type".to_string(), json!(parameter.r#type.clone())),
                    (
                        "description".to_string(),
                        json!(parameter.description.clone()),
                    ),
                    ("required".to_string(), json!(parameter.required)),
                    ("default".to_string(), json!(parameter.default.clone())),
                ])
            })
            .collect(),
        None => Vec::new(),
    }
}

/// Rejects malformed hook descriptors instead of dropping tools or fabricating schemas.
fn deserializePromptHookToolPrompts(
    toolItems: Vec<HashMap<String, Value>>,
) -> Result<Vec<ToolPrompt>, AiServiceError> {
    let mut names = BTreeSet::new();
    toolItems
        .into_iter()
        .map(|item| {
            let value = serde_json::to_value(item)
                .map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
            let tool: ToolPrompt = serde_json::from_value(value).map_err(|error| {
                AiServiceError::RequestFailed(format!("Invalid prompt hook tool: {error}"))
            })?;
            if tool.name.trim().is_empty() || !names.insert(tool.name.clone()) {
                return Err(AiServiceError::RequestFailed(format!(
                    "Invalid or duplicate prompt tool: {}",
                    tool.name
                )));
            }
            Ok(tool)
        })
        .collect()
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
        chat_id: chatId.clone(),
        function_type: Some(function_type_name(&functionType).to_string()),
        prompt_function_type: promptFunctionType
            .as_ref()
            .map(prompt_function_type_name)
            .map(ToOwned::to_owned),
        use_english: Some(useEnglish),
        available_tools: serializePromptHookToolPrompts(&availableTools),
        metadata: HashMap::from([(
            "executionContext".to_string(),
            json!({
                "chatId": chatId,
                "participantId": configuration.profile.id,
            }),
        )]),
        ..PromptHookContext::default()
    })).await.map_err(AiServiceError::RequestFailed)?;
    deserializePromptHookToolPrompts(hookContext.available_tools)
}

/// Supplies model-only media policy from this turn without changing direct plugin SDK calls.
fn configureModelFileRead(
    tool: &mut RuntimeAITool,
    directImage: bool,
    directAudio: bool,
    directVideo: bool,
    recognitionIntent: Option<&str>,
) {
    if tool.name != "read_file" { return; }
    tool.parameters.retain(|parameter| !matches!(parameter.name.as_str(),
        "direct_image" | "direct_audio" | "direct_video" | "intent"));
    for (name, value) in [
        ("direct_image", directImage), ("direct_audio", directAudio), ("direct_video", directVideo),
    ] {
        tool.parameters.push(operit_tools::ToolExecutionManager::ToolParameter {
            name: name.into(), value: value.to_string(),
        });
    }
    if let Some(intent) = recognitionIntent {
        tool.parameters.push(operit_tools::ToolExecutionManager::ToolParameter {
            name: "intent".into(), value: intent.into(),
        });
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
            configureModelFileRead(&mut tool, true, false, false, Some("current question"));
            if name == "read_file" {
                let values = tool.parameters.iter().map(|p| (p.name.as_str(), p.value.as_str())).collect::<std::collections::BTreeMap<_, _>>();
                assert_eq!(values["direct_image"], "true");
                assert_eq!(values["direct_audio"], "false");
                assert_eq!(values["intent"], "current question");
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

/// Resolves the primary root and every mounted folder without searching for directories.
/// Uses the exact same Host resolver as terminal execution. Prompt composition
/// has no platform policy and never turns a physical root into a guest path.
fn resolve_terminal_path_mappings(
    host: Option<&dyn operit_host_api::TerminalHost>,
    filesystem: Option<&VisualFileSystem>,
    primary: Option<&str>,
    folders: &[String],
) -> Vec<crate::chat::config::SystemPromptConfig::TerminalPathMapping> {
    use crate::chat::config::SystemPromptConfig::TerminalPathMapping;
    let Some(host) = host else { return Vec::new(); };
    let info = match host.terminalInfo() {
        Ok(info) => info,
        Err(error) => return primary.into_iter().map(|path| TerminalPathMapping {
            terminal: "Host".into(), terminal_type: String::new(), vfs_path: path.into(), path: Err(error.to_string()),
        }).collect(),
    };
    let directories = workspace_prompt_directories(primary, folders);
    let resolve_host = |path: &str| {
        filesystem.ok_or_else(|| operit_host_api::HostError::new("File path mapping is unavailable"))?
            .terminalDirectory(host, path)
            .map_err(operit_host_api::HostError::new)
    };
    let mut kinds = info.types.into_iter().filter(|kind| kind.available).collect::<Vec<_>>();
    if !kinds.iter().any(|kind| kind.terminal == info.terminal && kind.terminalType == info.terminalType) {
        kinds.insert(0, operit_host_api::TerminalTypeInfo {
            nameKey: None,
            terminal: info.terminal, terminalType: info.terminalType, available: true, description: String::new(),
        });
    }
    kinds.into_iter().flat_map(|kind| directories.iter().map(|path| {
        TerminalPathMapping {
            terminal: kind.terminal.clone(), terminal_type: kind.terminalType.clone(), vfs_path: (*path).into(),
            path: match operit_vfs::VfsPath::splitNodePath(path) {
                Some((owner, _)) => Err(format!("Directory belongs to device '{owner}'; use switch_core before running terminal commands there")),
                None => host.resolveWorkingDirectory(&kind.terminal, &kind.terminalType, path, &resolve_host)
                    .map_err(|error| error.to_string()),
            },
        }
    }).collect::<Vec<_>>()).collect()
}

fn resolve_workspace_path_mappings(
    filesystem: &VisualFileSystem,
    workspace_path: Option<&str>,
    workspace_folders: &[String],
) -> Vec<WorkspacePathMapping> {
    workspace_prompt_directories(workspace_path, workspace_folders).into_iter()
        .filter_map(|path| filesystem.validatePath(path, "workspace").ok().and_then(|_| operit_vfs::VfsPath::canonicalizeVfsPath(path).ok()))
        .map(|vfsPath| WorkspacePathMapping { vfsPath })
        .collect()
}

#[cfg(test)]
mod provider_error_callback_tests {
    use super::*;

    /// Records retry errors and token-window events through the real callback contract.
    #[derive(Default)]
    struct CallbackEvents {
        errors: Mutex<Vec<String>>,
        tokenLimitExceeded: AtomicBool,
    }

    impl SendMessageCallbacks for CallbackEvents {
        /// Retains the complete provider error without altering its text.
        fn onNonFatalError(&self, error: String) {
            self.errors.lock().unwrap().push(error);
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
        callback("HTTP 503: no_healthy_account，正在进行第 1 次重试...".to_string());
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
        callback("HTTP 400: context length exceeded".to_string());
        assert_eq!(*LEGACY_ERRORS.lock().unwrap(), ["HTTP 400: context length exceeded"]);
        assert_eq!(*events.errors.lock().unwrap(), ["HTTP 400: context length exceeded"]);
    }
}

#[cfg(test)]
mod completed_request_window_tests {
    use super::PreparedRequestWindow;
    use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
    use std::collections::HashMap;

    fn turn(kind: PromptTurnKind, content: &str) -> PromptTurn {
        PromptTurn { kind, content: content.into(), tool_name: None, metadata: HashMap::new() }
    }

    #[test]
    fn completed_reply_reuses_the_prepared_prefix_without_copying_or_duplicating_response() {
        let mut history = vec![
            turn(PromptTurnKind::SYSTEM, "plugin-modified system prompt"),
            turn(PromptTurnKind::USER, "plugin-modified current input"),
            turn(PromptTurnKind::ASSISTANT, "completed reply"),
        ];
        let prefix = history.as_ptr();
        let request = PreparedRequestWindow { historyLength: 2, availableTools: Vec::new() };
        request.completeHistory(&mut history, || panic!("already recorded response must not be copied"));
        assert_eq!(history.as_ptr(), prefix);
        assert_eq!(history.len(), 3);
        assert_eq!(history[1].content, "plugin-modified current input");
        assert_eq!(history[2].content, "completed reply");
    }

    #[test]
    fn pure_thinking_completion_is_included_once_when_normal_history_append_was_skipped() {
        let mut history = vec![turn(PromptTurnKind::USER, "question")];
        let request = PreparedRequestWindow { historyLength: 1, availableTools: Vec::new() };
        request.completeHistory(&mut history, || "<think>thinking only</think>".into());
        request.completeHistory(&mut history, || panic!("response must be included only once"));
        assert_eq!(history.len(), 2);
        assert_eq!(history[1].kind, PromptTurnKind::ASSISTANT);
    }

    #[test]
    fn empty_completion_does_not_create_a_synthetic_assistant_turn() {
        let mut history = vec![turn(PromptTurnKind::USER, "question")];
        let request = PreparedRequestWindow { historyLength: 1, availableTools: Vec::new() };
        request.completeHistory(&mut history, String::new);
        assert_eq!(history.len(), 1);
    }

    #[test]
    fn tool_continuation_keeps_all_prior_rounds_and_the_latest_response_once() {
        let mut history = vec![
            turn(PromptTurnKind::USER, "question"),
            turn(PromptTurnKind::ASSISTANT, "tool invocation"),
            turn(PromptTurnKind::TOOL_RESULT, "tool result"),
        ];
        let request = PreparedRequestWindow { historyLength: 3, availableTools: Vec::new() };
        request.completeHistory(&mut history, || "reply after tool result".into());
        request.completeHistory(&mut history, || panic!("last round must not be duplicated"));
        assert_eq!(history.len(), 4);
        assert_eq!(history[2].kind, PromptTurnKind::TOOL_RESULT);
        assert_eq!(history[3].content, "reply after tool result");
    }
}

#[cfg(test)]
mod estimate_hook_tests {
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

    /// Reproduces a local primary paired with qualified folder records through the real VFS.
    #[tokio::test(flavor = "current_thread")]
    async fn qualified_local_folders_share_the_primary_prompt_namespace() {
        use crate::chat::config::SystemPromptConfig::{SystemPromptConfig, SystemPromptOptions, TerminalPathMapping};
        use operit_host_api::FileSource;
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
        let terminal_path_mappings: Vec<TerminalPathMapping> = mappings.iter().map(|mapping| TerminalPathMapping {
            terminal: "native".into(), terminal_type: "shell".into(), vfs_path: mapping.vfsPath.clone(),
            path: files.file(&mapping.vfsPath).unwrap().nativePath().map_err(|error| error.to_string()),
        }).collect();
        for use_english in [false, true] {
            let promptHooks = std::sync::Arc::new(crate::chat::hooks::PromptHookRegistry::PromptHookRegistry::new());
            let prompt = SystemPromptConfig::getSystemPrompt(&promptHooks, SystemPromptOptions {
                workspace_path: primary.clone(), workspace_folders: folders.clone(),
                workspace_path_mappings: mappings.clone(), terminal_path_mappings: terminal_path_mappings.clone(),
                use_english, ..Default::default()
            }).await.unwrap();
            assert_eq!(prompt.matches("`native/shell`: `.`").count(), 1);
            assert!(prompt.contains("../library"));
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
    use std::sync::{Arc, Mutex};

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
            if cancelSend { token.cancel(); } else { state.invalidateExecutionContexts(); }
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
            if cancelSend { token.cancel(); } else { state.invalidateExecutionContexts(); }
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
        state.invalidateExecutionContexts();
        let mut cancelled = Box::pin(context.awaitExecution(async { panic!("cancelled batch started") }));
        assert!(matches!(futures_util::poll!(&mut cancelled), std::task::Poll::Ready(None)));
    }

    #[test]
    fn queued_response_context_is_invalidated_before_worker_starts() {
        let state = Arc::new(Mutex::new(EnhancedAISharedState::default()));
        let context = state
            .lock()
            .unwrap()
            .createExecutionContext(0, &SendMessageOptions::new())
            .unwrap();
        state.lock().unwrap().invalidateExecutionContexts();

        // This is the worker's entry guard, before it publishes Processing or runs hooks.
        assert!(!EnhancedAIService::isExecutionContextActiveInSharedState(
            &state, &context
        ));
    }

    #[test]
    fn cancelled_generation_cannot_register_a_late_response_task() {
        let mut state = EnhancedAISharedState::default();
        let generation = state.execution_generation;
        state.invalidateExecutionContexts();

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
        state.invalidateExecutionContexts();
        let newContext = state
            .createExecutionContext(state.execution_generation, &SendMessageOptions::new())
            .unwrap();
        let state = Arc::new(Mutex::new(state));

        assert_ne!(oldContext.executionId, newContext.executionId);
        assert!(!EnhancedAIService::isExecutionContextActiveInSharedState(
            &state,
            &oldContext
        ));
        assert!(EnhancedAIService::isExecutionContextActiveInSharedState(
            &state,
            &newContext
        ));
        state
            .lock()
            .unwrap()
            .active_execution_contexts
            .remove(&oldContext.executionId);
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
        state.invalidateExecutionContexts();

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
        let state = Arc::new(Mutex::new(state));
        token.cancel();

        // Even before cancelConversation invalidates shared contexts or obtains
        // the provider mutex, stream callbacks and tool rounds must stop.
        assert!(
            state.lock().unwrap().active_execution_contexts[&context.executionId]
                .isConversationActive
        );
        assert!(!EnhancedAIService::isExecutionContextActiveInSharedState(
            &state, &context
        ));
    }
}

#[cfg(test)]
mod guidance_tests {
    use super::{ChatGuidanceInbox, EnhancedAISharedState, SendMessageOptions};

    #[test]
    fn inbox_clones_share_fifo_guidance_with_the_provider_worker() {
        let inbox = ChatGuidanceInbox::default();
        let worker = inbox.clone();
        inbox.enqueue("first".to_string()).unwrap();
        worker.enqueue("second".to_string()).unwrap();

        assert!(worker.hasPending());
        assert_eq!(
            worker.drainOrClose(),
            vec!["first".to_string(), "second".to_string()]
        );
        assert!(inbox.isAccepting());
        assert!(!inbox.hasPending());
    }

    #[test]
    fn empty_final_segment_atomically_closes_the_inbox() {
        let inbox = ChatGuidanceInbox::default();

        assert!(inbox.drainOrClose().is_empty());
        assert!(!inbox.isAccepting());
        assert!(inbox.enqueue("too late".to_string()).is_err());
    }

    #[test]
    fn cancellation_discards_only_uncommitted_guidance() {
        let inbox = ChatGuidanceInbox::default();
        inbox.enqueue("pending".to_string()).unwrap();

        inbox.closeAndClear();
        assert!(!inbox.hasPending());
        assert!(inbox.enqueue("after cancellation".to_string()).is_err());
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
            .enqueue("guide the next request".to_string())
            .unwrap();
        assert!(registered.guidanceInbox.as_ref().unwrap().hasPending());
    }
}

#[cfg(test)]
mod package_proxy_json_tests {
    use super::buildPackageProxyToolPrompt;

    #[test]
    fn package_proxy_advertises_json_objects_in_both_schema_representations() {
        let prompt = buildPackageProxyToolPrompt(&[]);
        let schema: serde_json::Value = serde_json::from_str(&prompt.parameters).unwrap();
        assert_eq!(schema["properties"]["params"]["type"], "object");
        let parameter = prompt.parametersStructured.unwrap().into_iter().find(|p| p.name == "params").unwrap();
        assert_eq!(parameter.r#type, "object");
        assert!(parameter.description.contains("JSON"));
        assert!(!parameter.description.contains("YAML"));
    }

    /// A schema-less nested object makes some upstream models emit `{}`; the merged
    /// properties union must advertise every enabled tool's parameter names.
    #[test]
    fn package_proxy_params_advertise_enabled_tool_properties() {
        let schemas = vec![
            (
                "super_admin:terminal".to_string(),
                vec![
                    ("command".to_string(), "string".to_string(), "命令".to_string(), true),
                    ("profileId".to_string(), "string".to_string(), "配置".to_string(), false),
                ],
            ),
            (
                "network_test:http_get".to_string(),
                vec![("url".to_string(), "string".to_string(), "URL".to_string(), true)],
            ),
        ];
        let prompt = buildPackageProxyToolPrompt(&schemas);
        let schema: serde_json::Value = serde_json::from_str(&prompt.parameters).unwrap();
        let params = &schema["properties"]["params"];
        assert_eq!(params["type"], "object");
        assert_eq!(params["additionalProperties"], true);
        assert_eq!(params["properties"]["command"]["type"], "string");
        assert_eq!(params["properties"]["url"]["type"], "string");
        assert_eq!(params["properties"]["profileId"]["type"], "string");
        let description = params["description"].as_str().unwrap();
        assert!(description.contains("super_admin:terminal requires: command"));
        assert!(description.contains("network_test:http_get requires: url"));
        let structured = prompt.parametersStructured.unwrap();
        let params_structured = structured.into_iter().find(|p| p.name == "params").unwrap();
        assert!(params_structured.description.contains("super_admin:terminal requires: command"));
    }

    #[test]
    fn package_proxy_array_schemas_reach_final_provider_tools_with_unconstrained_items() {
        let prompt = buildPackageProxyToolPrompt(&[("operit_editor:exec".into(), vec![
            ("args".into(), "array".into(), "Command arguments".into(), true),
            ("paths".into(), "list".into(), "Selected paths".into(), false),
        ])]);
        let raw: serde_json::Value = serde_json::from_str(&prompt.parameters).unwrap();
        for name in ["args", "paths"] {
            let property = &raw["properties"]["params"]["properties"][name];
            assert_eq!(property["type"], "array");
            assert_eq!(property.get("items"), Some(&serde_json::json!({})));
        }
        let final_tools = super::StructuredToolCallBridge::buildToolsArray(Some(&[prompt]));
        let final_parameters = &final_tools[0]["function"]["parameters"];
        // Other parameter documentation may differ between the two representations.
        // The forwarded nested schema and required fields must remain lossless.
        assert_eq!(final_parameters["properties"]["params"], raw["properties"]["params"]);
        assert_eq!(final_parameters["required"], raw["required"]);
        assert_eq!(final_parameters["type"], "object");
        assert_eq!(raw["properties"]["params"]["additionalProperties"], true);
    }

    /// Without enabled packages the params object stays permissive but still carries
    /// an explicit properties map and additionalProperties, never a bare empty schema.
    #[test]
    fn package_proxy_params_without_packages_stay_permissive() {
        let prompt = buildPackageProxyToolPrompt(&[]);
        let schema: serde_json::Value = serde_json::from_str(&prompt.parameters).unwrap();
        let params = &schema["properties"]["params"];
        assert_eq!(params["additionalProperties"], true);
        assert!(params["properties"].is_object());
    }
}

/// Computes category token breakdown across system prompt, tools, files, tool results, and conversation.
pub fn calculate_context_window_breakdown(
    prepared_history: &[PromptTurn],
    available_tools: &[ToolPrompt],
    total_window_size: i64,
) -> Option<ContextWindowBreakdown> {
    if total_window_size <= 0 {
        return None;
    }
    let mut raw_system = 0i64;
    let mut raw_tools = if available_tools.is_empty() {
        0
    } else {
        let tools_json = StructuredToolCallBridge::buildToolsArray(Some(available_tools)).to_string();
        ChatUtils::estimate_token_count(&tools_json)
    };
    let mut raw_files = 0i64;
    let mut raw_tool_results = 0i64;
    let mut raw_conversation = 0i64;

    for turn in prepared_history {
        match turn.kind {
            PromptTurnKind::SYSTEM => {
                raw_system += ChatUtils::estimate_token_count(&turn.content);
            }
            PromptTurnKind::TOOL_CALL => {
                raw_tools += ChatUtils::estimate_token_count(&turn.content);
            }
            PromptTurnKind::TOOL_RESULT => {
                raw_tool_results += ChatUtils::estimate_token_count(&turn.content);
            }
            PromptTurnKind::ASSISTANT | PromptTurnKind::SUMMARY => {
                raw_conversation += ChatUtils::estimate_token_count(&turn.content);
            }
            PromptTurnKind::USER => {
                let (file_tokens, text_tokens) =
                    estimate_user_turn_file_and_text_tokens(&turn.content);
                raw_files += file_tokens;
                raw_conversation += text_tokens;
            }
        }
    }

    let raw = [
        raw_system,
        raw_tools,
        raw_files,
        raw_tool_results,
        raw_conversation,
    ];
    if raw.iter().all(|&value| value <= 0) {
        return None;
    }
    let allocated = distribute_tokens_proportionally(raw, total_window_size);
    Some(ContextWindowBreakdown {
        systemPromptTokens: allocated[0],
        toolTokens: allocated[1],
        fileTokens: allocated[2],
        toolResultTokens: allocated[3],
        conversationTokens: allocated[4],
    })
}

fn estimate_user_turn_file_and_text_tokens(content: &str) -> (i64, i64) {
    let mut ranges = ChatMarkupRegex::attachment_ranges(content);
    ranges.extend(ChatMarkupRegex::workspace_attachment_ranges(content));
    if ranges.is_empty() {
        return (0, ChatUtils::estimate_token_count(content));
    }
    ranges.sort_unstable();
    let mut merged: Vec<(usize, usize)> = Vec::with_capacity(ranges.len());
    for (start, end) in ranges {
        if start >= end {
            continue;
        }
        if let Some(last) = merged.last_mut() {
            if start <= last.1 {
                last.1 = last.1.max(end);
                continue;
            }
        }
        merged.push((start, end));
    }
    if merged.is_empty() {
        return (0, ChatUtils::estimate_token_count(content));
    }
    let mut file_tokens = 0i64;
    let mut remainder = String::with_capacity(content.len());
    let mut cursor = 0usize;
    for (start, end) in merged {
        if cursor < start {
            remainder.push_str(&content[cursor..start]);
        }
        file_tokens += ChatUtils::estimate_token_count(&content[start..end]);
        cursor = end;
    }
    if cursor < content.len() {
        remainder.push_str(&content[cursor..]);
    }
    let trimmed_remainder = remainder.trim();
    let text_tokens = if trimmed_remainder.is_empty() {
        0
    } else {
        ChatUtils::estimate_token_count(trimmed_remainder)
    };
    (file_tokens, text_tokens)
}

fn distribute_tokens_proportionally<const N: usize>(raw: [i64; N], total: i64) -> [i64; N] {
    let clean = raw.map(|value| value.max(0));
    let raw_sum: i128 = clean.iter().map(|&value| i128::from(value)).sum();
    if raw_sum <= 0 || total <= 0 {
        return [0; N];
    }
    let total_i128 = i128::from(total);
    let mut allocated = [0i64; N];
    let mut remainders = [(-1i128, 0usize); N];
    let mut assigned = 0i128;
    for (index, &value) in clean.iter().enumerate() {
        if value == 0 {
            remainders[index] = (-1, index);
            continue;
        }
        let numerator = i128::from(value) * total_i128;
        let base = numerator / raw_sum;
        allocated[index] = base as i64;
        assigned += base;
        remainders[index] = (numerator % raw_sum, index);
    }
    let mut leftover = (total_i128 - assigned) as usize;
    remainders.sort_by(|left, right| right.0.cmp(&left.0).then_with(|| left.1.cmp(&right.1)));
    for (remainder, index) in remainders {
        if leftover == 0 {
            break;
        }
        if remainder < 0 {
            continue;
        }
        allocated[index] += 1;
        leftover -= 1;
    }
    allocated
}

#[cfg(test)]
mod context_window_breakdown_tests {
    use super::calculate_context_window_breakdown;
    use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
    use operit_model::ToolPrompt::ToolPrompt;

    #[test]
    fn splits_all_five_categories_and_conserves_total_tokens() {
        let history = vec![
            PromptTurn::new(
                PromptTurnKind::SYSTEM,
                "You are an autonomous systems engineer working carefully.",
            ),
            PromptTurn::new(
                PromptTurnKind::USER,
                "Please review this config <attachment id=\"a\" filename=\"cfg.json\" type=\"application/json\">{\"port\":8080,\"tls\":true}</attachment> <workspace_attachment>/workspace/app</workspace_attachment>",
            ),
            PromptTurn::new(
                PromptTurnKind::TOOL_CALL,
                "<tool name=\"read_file\"><param name=\"path\">cfg.json</param></tool>",
            ),
            PromptTurn::new(
                PromptTurnKind::TOOL_RESULT,
                "<tool_result name=\"read_file\" status=\"success\">{\"port\":8080}</tool_result>",
            ),
            PromptTurn::new(
                PromptTurnKind::ASSISTANT,
                "Configuration verified cleanly.",
            ),
        ];
        let tools = vec![ToolPrompt::new(
            "read_file".to_string(),
            "Reads a UTF-8 file from the workspace.".to_string(),
        )];
        let breakdown = calculate_context_window_breakdown(&history, &tools, 1200)
            .expect("breakdown should be computed when turns or tools exist");
        assert!(breakdown.systemPromptTokens > 0);
        assert!(breakdown.toolTokens > 0);
        assert!(breakdown.fileTokens > 0);
        assert!(breakdown.toolResultTokens > 0);
        assert!(breakdown.conversationTokens > 0);
        assert_eq!(
            breakdown.systemPromptTokens
                + breakdown.toolTokens
                + breakdown.fileTokens
                + breakdown.toolResultTokens
                + breakdown.conversationTokens,
            1200
        );
    }

    #[test]
    fn zero_window_or_empty_categories_return_none_without_inventing_buckets() {
        let history = vec![PromptTurn::new(PromptTurnKind::USER, "Hello world")];
        assert!(calculate_context_window_breakdown(&history, &[], 0).is_none());
        assert!(calculate_context_window_breakdown(&[], &[], 500).is_none());
        let text_only = calculate_context_window_breakdown(&history, &[], 50)
            .expect("single user turn should produce conversation breakdown");
        assert_eq!(text_only.systemPromptTokens, 0);
        assert_eq!(text_only.toolTokens, 0);
        assert_eq!(text_only.fileTokens, 0);
        assert_eq!(text_only.toolResultTokens, 0);
        assert_eq!(text_only.conversationTokens, 50);
    }
}
