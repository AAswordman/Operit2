#[path = "ChatAttachmentTask.rs"]
mod attachment_task;
use attachment_task::ChatAttachmentTask;
use crate::plugins::toolpkg::ToolPkgMessageTransformBridge::ToolPkgMessageTransformBridge;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use crate::core::chat::AIMessageManager::AIMessageManager;
use crate::core::chat::ChatEnvironment;
use crate::core::chat::ChatRuntimeHolder::ChatRuntimeHolder;
use crate::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;
use crate::data::preferences::ApiPreferences::ApiPreferences;
use crate::data::preferences::FunctionalConfigManager::{FunctionModelBinding, FunctionalConfigManager};
use crate::data::preferences::ModelConfigManager::ModelConfigManager;
use crate::plugins::toolpkg::ToolPkgChatInputHookBridge::{
    ChatInputHookContext, ChatInputHookResult, ToolPkgChatInputHookBridge,
    CHAT_INPUT_EVENT_INPUT_CHANGED, CHAT_INPUT_EVENT_SUBMITTED, CHAT_INPUT_EVENT_SUBMIT_REQUESTED,
    CHAT_INPUT_SUBMIT_ACTION_ALLOW, CHAT_INPUT_SUBMIT_ACTION_BLOCK,
    CHAT_INPUT_SUBMIT_ACTION_CONSUME, CHAT_INPUT_SUBMIT_ACTION_REPLACE,
};
use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;
use crate::plugins::toolpkg::ToolPkgInputMenuToggleBridge::InputMenuToggleDefinitionSnapshot;
use crate::plugins::toolpkg::ToolPkgInputMenuToggleBridge::ToolPkgInputMenuToggleBridge;
use crate::plugins::toolpkg::ToolPkgXmlRenderBridge::ToolPkgXmlRenderBridge;
use crate::services::core::ChatHistoryDelegate::{ChatHistoryDelegate, ChatSelectionMode};
use crate::services::core::MessageCoordinationDelegate::MessageCoordinationDelegate;
use crate::services::core::MessageProcessingDelegate::{
    ChatExecutionState, ChatTurnSubmission, MessageProcessingDelegate, SendUserMessageProcessingRequest,
};
use crate::services::core::TokenStatisticsDelegate::TokenStatisticsDelegate;
use crate::services::ChatModelBindingService::ChatModelBindingService;
use crate::services::ProviderRuntimeSupportService::{ChatConfigurationApi, MODEL_CONFIGURATION_OWNER};
use crate::services::RuntimeHostInteractionService::{
    chatToolPermissionRequestsFlow, respondChatToolPermission,
    RuntimeHostInteractionToolPermissionRequest,
};
use crate::ui::features::chat::webview::workspace::WorkspaceBackupManager::{
    WorkspaceBackupManager, WorkspaceFileChange, WorkspaceRewindOutcome,
};
use crate::ui::features::chat::webview::workspace::WorkspaceUtils;
use base64::engine::general_purpose::STANDARD;
use base64::Engine;
use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_link::{
    CoreEvent, CoreEventKind, CoreEventStream, CoreStream, CoreStreamSource, CoreValue,
};
use operit_model::AttachmentInfo::AttachmentInfo;
use operit_model::ChatMessageTimestampAllocator::ChatMessageTimestampAllocator;
use operit_model::ChatHistory::ChatHistory;
use operit_model::ChatHistoryListItem::ChatHistoryListItem;
use operit_model::ChatMessage::ChatMessage;
use operit_model::ChatMessageLocatorPreview::ChatMessageLocatorPreview;
use operit_model::ChatMessagePresentation::PRESENTATION_EXTENSION;
use operit_model::ChatTurnOptions::ChatTurnOptions;
use operit_model::ContextWindowBreakdown::ContextWindowBreakdown;
use operit_plugin_sdk::js_sdk::results::{JsOptional, MessageSendOutcome, MessageSendResultData};
use operit_model::FunctionType::FunctionType;
use operit_model::InputProcessingState::InputProcessingState;
use operit_model::MessagePart::MessagePart;
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::PendingQueueMessageItem::PendingQueueMessageItem;
use operit_model::PromptFunctionType::PromptFunctionType;
use operit_providers::chat::EnhancedAIService::EnhancedAIService;
use operit_providers::runtime_support::{
    ChatConfigurationDisplayResult, ChatConfigurationPurpose, ChatConfigurationRequest,
    ChatConfigurationResult, ProviderRuntimeSupport,
};
use operit_store::repository::ChatHistoryManager::ChatImportResult;
use operit_store::repository::UsageStatisticsStore::UsageStatisticsStore;
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use operit_store::PreferencesDataStore::{
    combine2, combine4, combine5, mutableStateFlow, MutableStateFlow, StateFlow,
};
use operit_vfs::VfsPath;

use operit_tools::runtime_support::CoreRouteResumeContext;
use operit_tools::tools::skill_runtime::SkillRepository::SkillRepository;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_tools::tools::ToolPermissionSystem::{AiPermissionMode, ToolPermissionSystem};
use operit_tools::ConversationMarkupManager::ToolResult;
use operit_tools::ToolExecutionManager::{AITool, ToolParameter};
use operit_util::AppLogger::AppLogger;
use operit_util::MarkdownRenderStream::{MarkdownRenderEventStream, MarkdownStreamEvent};
use operit_util::MediaLinkBuilder::MediaLinkBuilder;
use operit_util::OCRUtils::{OCRUtils, Quality as OCRQuality};
use operit_util::OperitPaths;
use serde::{Deserialize, Serialize};
use std::collections::{HashMap, HashSet};
use std::path::{Path, PathBuf};
use arc_swap::ArcSwap;
use std::sync::Arc;

use crate::services::core::snapshotEntry;
use url::Url;

const PACKAGE_ATTACHMENT_PREFIX: &str = "package_attach:";
const PASTED_TEXT_ATTACHMENT_PREFIX: &str = "pasted_text:";
const PASTED_IMAGE_ATTACHMENT_PREFIX: &str = "pasted_image:";
const WORKSPACE_MENTION_ATTACHMENT_PREFIX: &str = "workspace_mention:";
const OCR_INLINE_INSTRUCTION: &str = "Do not read the file, answer the user's question directly based on the attachment content and the user's question.";
pub trait ChatServiceUiBridge {}

pub struct EmptyChatServiceUiBridge;

impl ChatServiceUiBridge for EmptyChatServiceUiBridge {}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase")]
struct PastedImageAttachmentPayload {
    file_name: String,
    mime_type: String,
    file_size: i64,
    base64_content: String,
}

/// Serializes a ToolPkg chat input result into the proxy-facing JSON shape.
#[allow(non_snake_case)]
fn serializeChatInputHookResult(result: Option<ChatInputHookResult>) -> serde_json::Value {
    match result {
        Some(result) => serde_json::json!({
            "action": result.action,
            "text": result.text,
            "message": result.message,
            "clearInput": result.clearInput,
            "timedOut": result.timedOut,
            "metadata": result.metadata,
        }),
        None => serde_json::Value::Null,
    }
}

/// Settings belong to the execution Core selected by the chat binding, not the UI device.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatInputMenuSettings {
    pub permissionMode: AiPermissionMode,
    pub disableStreamOutput: bool,
    pub disableUserPreferenceDescription: bool,
    pub pluginChangeVersion: i64,
    pub pluginToggles: Vec<InputMenuToggleDefinitionSnapshot>,
}

/// Context and accounting for an explicit chat on its execution Core.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatInputMenuSummary {
    pub currentWindowSize: i64,
    pub inputTokenCount: i64,
    pub outputTokenCount: i64,
    #[serde(default)]
    pub cachedInputTokenCount: Option<i64>,
    #[serde(default)]
    pub cacheHitRate: Option<f64>,
    pub maxContextTokens: i64,
    #[serde(default)]
    pub breakdown: Option<ContextWindowBreakdown>,
    #[serde(default)]
    pub summaryThresholdRatio: Option<f64>,
}

/// Bounded read-only plugin projection for the chat's execution Core.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatPluginItem {
    pub id: String,
    pub name: String,
    pub available: bool,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatPluginTestResult {
    pub success: bool,
    pub message: String,
}
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatPluginPage {
    pub items: Vec<ChatPluginItem>,
    pub total: u32,
}

/// One selected package, never scripts/parameters or an unbounded tool catalog.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ChatPluginDetails {
    pub id: String,
    pub description: String,
    pub tools: Vec<String>,
    pub toolOffset: u32,
    pub toolTotal: u32,
    pub error: String,
}
fn pluginDisplayText(text: &str, bytes: usize) -> String {
    let clean: String = text.chars().filter(|c| !c.is_control()).collect();
    let mut end = clean.len().min(bytes);
    while !clean.is_char_boundary(end) { end -= 1; }
    clean[..end].to_string()
}
fn pluginExclusive(extensions: &std::collections::BTreeMap<String, serde_json::Value>) -> bool {
    extensions.get("edge").and_then(|v| v.get("exclusive")).and_then(|v| v.as_bool()) == Some(true)
}

/// Describes the runtime state of one explicitly routed chat.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ChatState {
    pub currentChatId: String,
    /// Whether the executing Core has received this conversation's metadata.
    pub chatExists: bool,
    pub currentChatTitle: String,
    pub currentWorkspacePath: Option<String>,
    /// Actual base shared by file tools and terminal launches, including unbound chats.
    #[serde(default)]
    pub currentFileDirectory: Option<String>,
    pub isLoading: bool,
    pub inputProcessingState: InputProcessingState,
    pub hasOlderDisplayHistory: bool,
    pub hasNewerDisplayHistory: bool,
    pub isLoadingDisplayWindow: bool,
    pub pendingQueueMessages: Vec<PendingQueueMessageItem>,
    pub isPendingQueueExpanded: bool,
    pub toolPermissionRequests: Vec<RuntimeHostInteractionToolPermissionRequest>,
}

/// Stores the runtime-owned pending message queue for one chat.
#[derive(Clone, Debug, PartialEq)]
struct PendingChatQueueState {
    messages: Vec<PendingQueueMessageItem>,
    isExpanded: bool,
    nextMessageId: i64,
    slot: ChatRuntimeSlot,
    delivery: QueueDelivery,
}

/// Only the owning Core may claim an automatic submission for a conversation.
#[derive(Clone, Copy, Debug, PartialEq)]
enum QueueDelivery {
    Ready,
    Submitting,
    ManualInterrupt,
    Blocked,
}

impl PendingChatQueueState {
    /// Creates the initial queue state for a chat.
    fn new(slot: ChatRuntimeSlot) -> Self {
        Self {
            messages: Vec::new(),
            isExpanded: true,
            nextMessageId: 1,
            slot,
            delivery: QueueDelivery::Ready,
        }
    }
}

/// Shares pending-message queues between every chat surface in one runtime.
#[derive(Clone)]
pub(crate) struct PendingChatQueueStore {
    stateFlow: MutableStateFlow<HashMap<String, PendingChatQueueState>>,
    holder: std::sync::Weak<tokio::sync::Mutex<ChatRuntimeHolder>>,
    scheduler: Option<Arc<dyn operit_host_api::HostRuntimeTaskSchedulerHost>>,
}

impl PendingChatQueueStore {
    /// Creates storage for a bootstrap Core without an execution runtime.
    pub(crate) fn new() -> Self {
        Self::withRuntime(std::sync::Weak::new(), None)
    }

    /// Keeps scheduled sends on the owning application without retaining its runtime.
    pub(crate) fn withRuntime(
        holder: std::sync::Weak<tokio::sync::Mutex<ChatRuntimeHolder>>,
        scheduler: Option<Arc<dyn operit_host_api::HostRuntimeTaskSchedulerHost>>,
    ) -> Self {
        Self { stateFlow: MutableStateFlow::new(HashMap::new()), holder, scheduler }
    }

    /// Ends a manual interruption only once its replacement turn is actually running.
    pub(crate) fn turnStarted(&self, chatId: &str) {
        self.stateFlow.update(|queues| {
            if let Some(queue) = queues.get_mut(chatId) {
                if matches!(queue.delivery, QueueDelivery::ManualInterrupt | QueueDelivery::Blocked) {
                    queue.delivery = QueueDelivery::Ready;
                }
            }
        });
    }

    /// Preserves the composer grace period, then checks the live conversation across all slots.
    pub(crate) fn schedule(&self, chatId: &str) {
        let Some(scheduler) = &self.scheduler else { return; };
        let queues = self.stateFlow.value();
        let Some(queue) = queues.get(chatId) else { return; };
        if queue.delivery != QueueDelivery::Ready || queue.messages.is_empty() { return; }
        let holder = self.holder.clone();
        let timer = scheduler.clone();
        let chatId = chatId.to_owned();
        let slot = queue.slot.clone();
        if let Err(error) = scheduler.scheduleHostRuntimeAsyncTask("chat-pending-queue", Box::new(move || Box::pin(async move {
            if let Err(error) = timer.waitForHostRuntimeDelay(250).await {
                AppLogger::e("ChatPendingQueue", &error.to_string());
                return;
            }
            let Some(holder) = holder.upgrade() else { return; };
            let pending = {
                let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
                if runtime.cores.values().any(|core| core.messageProcessingDelegate.isChatProcessing(&chatId)) {
                    return;
                }
                let Some(core) = runtime.cores.get_mut(&slot) else { return; };
                core.submitPendingQueueMessage(chatId)
            };
            pending.await;
        }))) {
            AppLogger::e("ChatPendingQueue", &error.to_string());
        }
    }

    /// Returns the queue-state flow shared by all chat runtime slots.
    fn stateFlow(&self) -> MutableStateFlow<HashMap<String, PendingChatQueueState>> {
        self.stateFlow.clone()
    }
}

pub struct ChatServiceCore {
    filesystem: Arc<VisualFileSystem>,
    /// Runtime-owned persistence dependencies, fixed before any delegate is constructed.
    storageHost: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
    sqliteHost: std::sync::Arc<dyn operit_host_api::RuntimeSqliteHost>,
    pub selectionMode: ChatSelectionMode,
    /// Carries the factory-authored slot supported by the current plugin send contract.
    pub(crate) chatInputRuntime: Option<operit_plugin_sdk::js_sdk::chat::ChatRuntime>,
    slot: ChatRuntimeSlot,
    pub enhancedAiService: Option<EnhancedAIService>,
    pub messageProcessingDelegate: MessageProcessingDelegate,
    pub chatHistoryDelegate: ChatHistoryDelegate,
    pub messageCoordinationDelegate: Option<MessageCoordinationDelegate>,
    pub initialized: bool,
    historyInitialization: Arc<tokio::sync::Mutex<()>>,
    historyInitialized: Arc<std::sync::atomic::AtomicBool>,
    pub onEnhancedAiServiceReady: Option<fn(&EnhancedAIService)>,
    pub additionalOnTurnComplete: Option<fn(Option<String>, i32, i32, i32)>,
    pub uiBridge: EmptyChatServiceUiBridge,
    attachments: MutableStateFlow<Vec<AttachmentInfo>>,
    pendingQueueStore: Arc<PendingChatQueueStore>,
    chatEnhancedAiServicesByChatId: Arc<ArcSwap<HashMap<String, EnhancedAIService>>>,
}

/// Owns one send's dependencies while every runtime slot remains available to navigation and routing.
struct ChatUserMessageStarter {
    chatId: String,
    runtime: Option<operit_plugin_sdk::js_sdk::chat::ChatRuntime>,
    service: Option<EnhancedAIService>,
    coordinationAvailable: bool,
    delegate: MessageCoordinationDelegate,
}

impl ChatUserMessageStarter {
    /// Returns this runtime's tool handler for owner-scoped plugin hook dispatch.
    #[allow(non_snake_case)]
    fn toolPkgHandlerForPluginHooks(
        &self,
    ) -> Result<operit_tools::tools::AIToolHandler::AIToolHandler, String> {
        self.service.as_ref().map(|service| service.tool_handler.clone())
            .ok_or_else(|| "Chat input hook runtime is not registered".to_string())
    }
}

impl ChatUserMessageStarter {
    /// Builds input callbacks against the captured originating conversation and its shared execution state.
    fn inputContext(&self, chatId: &str, text: &str, attachments: &[AttachmentInfo],
        replyToMessageTimestamp: Option<i64>, eventName: &str) -> ChatInputHookContext {
        ChatInputHookContext {
            chatId: chatId.to_string(), runtime: self.runtime.clone(), notifyReply: true,
            text: text.to_string(), selectionStart: text.chars().count() as i32,
            selectionEnd: text.chars().count() as i32,
            hasAttachments: !attachments.is_empty(), attachmentCount: attachments.len() as i32,
            attachments: Some(attachments.to_vec()), replyToMessageTimestamp,
            isProcessing: self.delegate.messageProcessingDelegate.isChatProcessing(chatId),
            inputStyle: "Runtime".to_string(), source: "Runtime".to_string(),
            submitSource: "Send".to_string(), eventName: eventName.to_string(),
        }
    }

    /// Runs the existing submit hooks and native turn pipeline without borrowing ChatRuntimeHolder.
    async fn start(mut self, promptFunctionType: PromptFunctionType, participantId: Option<String>,
        mut messageText: String, proxySenderNameOverride: Option<String>, chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>, attachments: Vec<AttachmentInfo>, replyToMessage: Option<ChatMessage>,
        turnOptions: ChatTurnOptions, admittedLease: Option<operit_store::ChatExecutionLease::ChatExecutionLease>,
    ) -> Result<ChatTurnSubmission, String> {
        let hookChatId = self.chatId.clone();
        if let Some(reply) = &replyToMessage {
            self.delegate.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant(&hookChatId, reply.timestamp, reply.selectedVariantIndex).await
                .map_err(|error| error.to_string())?;
        }
        AppLogger::i(
            "ChatServiceCore",
            &format!(
                "send accepted chatId={} persisted={} attachments={}",
                hookChatId,
                turnOptions.persistTurn,
                attachments.len()
            ),
        );
        if turnOptions.continuation.is_none() && !turnOptions.chatInputSubmitRequestedHandled {
            let mut context = self.inputContext(
                &hookChatId, &messageText, &attachments,
                replyToMessage.as_ref().map(|message| message.timestamp), CHAT_INPUT_EVENT_SUBMIT_REQUESTED,
            );
            context.notifyReply = turnOptions.notifyReply != Some(false);
            let submitDecision = ToolPkgChatInputHookBridge::dispatchRegisteredChatInputHooks(&self.toolPkgHandlerForPluginHooks()?, context)
            .await;
            let submitDecision = submitDecision?;
            if let Some(decision) = submitDecision {
                match decision.action.as_str() {
                    CHAT_INPUT_SUBMIT_ACTION_BLOCK | CHAT_INPUT_SUBMIT_ACTION_CONSUME => {
                        if let Some(message) = &decision.message {
                            self.delegate.messageProcessingDelegate.showToast(message.clone());
                        }
                        let outcome = if decision.action == CHAT_INPUT_SUBMIT_ACTION_CONSUME {
                            MessageSendOutcome::Consumed { metadata: decision.metadata.into_iter().collect() }
                        } else {
                            MessageSendOutcome::Blocked { message: decision.message }
                        };
                        return Ok(ChatTurnSubmission::Handled(MessageSendResultData {
                            chatId: hookChatId, message: messageText, aiResponse: JsOptional::Null,
                            receivedAt: JsOptional::Null, sentAt: currentTimeMillis(), outcome,
                        }));
                    }
                    CHAT_INPUT_SUBMIT_ACTION_REPLACE | CHAT_INPUT_SUBMIT_ACTION_ALLOW => {
                        if let Some(message) = &decision.message {
                            self.delegate.messageProcessingDelegate.showToast(message.clone());
                        }
                        if let Some(updatedText) = decision.text {
                            messageText = updatedText;
                        }
                    }
                    _ => return Err("Chat input returned an unvalidated submit action".to_string()),
                };
            }
        }
        if turnOptions.continuation.is_none() && !turnOptions.chatInputSubmittedHandled {
            let mut context = self.inputContext(&hookChatId, &messageText, &attachments,
                replyToMessage.as_ref().map(|message| message.timestamp), CHAT_INPUT_EVENT_SUBMITTED);
            context.notifyReply = turnOptions.notifyReply != Some(false);
            ToolPkgChatInputHookBridge::dispatchRegisteredChatInputHooks(&self.toolPkgHandlerForPluginHooks()?, context).await?;
        }
        ToolPkgInputMenuToggleBridge::invalidateToggleDefinitions(&self.toolPkgHandlerForPluginHooks()?);
        let mut service = self.service.ok_or_else(|| "Chat AI runtime is not initialized".to_string())?;
        if !self.coordinationAvailable { return Err("Chat coordination runtime is not initialized".to_string()); }
        self.delegate.sendUserMessage(&mut service, promptFunctionType, participantId,
            Some(hookChatId), messageText, proxySenderNameOverride, chatProviderIdOverride,
            chatModelIdOverride, attachments, replyToMessage, turnOptions, admittedLease).await
    }
}

/// Resolves storage-backed projections in source order and detaches with the last reader.
async fn mapChatStorageFlow<T, U, F, Fut>(source: &StateFlow<T>, project: F) -> StateFlow<U>
where
    T: Clone + PartialEq + Send + Sync + 'static,
    U: Clone + PartialEq + Send + Sync + 'static,
    F: Fn(T) -> Fut + Send + 'static,
    Fut: std::future::Future<Output = U> + Send + 'static,
{
    struct Observation<T: Clone + PartialEq + Send + Sync + 'static> {
        source: StateFlow<T>,
        subscription: usize,
        task: tokio::task::JoinHandle<()>,
    }
    impl<T: Clone + PartialEq + Send + Sync + 'static> Drop for Observation<T> {
        /// Removes the subscription and cancels any outstanding projection.
        fn drop(&mut self) {
            self.source.unsubscribe(self.subscription);
            self.task.abort();
        }
    }
    let (sender, mut values) = tokio::sync::watch::channel(source.value());
    let subscription = source.subscribe(move |value| { sender.send_replace(value); });
    let initial = values.borrow_and_update().clone();
    let state = StateFlow::new(project(initial).await);
    let emit = state.upstreamCollector(operit_store::PreferencesDataStore::FlowCancellation::new());
    let task = tokio::spawn(async move {
        while values.changed().await.is_ok() {
            let value = values.borrow_and_update().clone();
            if !emit(project(value).await) { break; }
        }
    });
    state.withObservationGuard(Observation { source: source.clone(), subscription, task })
}

impl ChatServiceCore {
    /// Creates a chat service core bound to the selected runtime's storage hosts.
    pub async fn new(
        selectionMode: ChatSelectionMode,
        filesystem: Arc<VisualFileSystem>,
        storageHost: Arc<dyn operit_host_api::RuntimeStorageHost>,
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
    ) -> Self {
        let slot = match selectionMode {
            ChatSelectionMode::FOLLOW_GLOBAL => ChatRuntimeSlot::MAIN,
            ChatSelectionMode::LOCAL_ONLY => ChatRuntimeSlot::FLOATING,
        };
        let historyManager = ChatHistoryDelegate::openManager(storageHost.clone(), sqliteHost.clone()).await;
        Self::newWithPendingQueueStore(
            selectionMode,
            slot,
            filesystem,
            Arc::new(PendingChatQueueStore::new()),
            storageHost,
            sqliteHost,
            historyManager,
        )
    }

    /// Creates a chat service core backed by a queue store shared with sibling runtime slots.
    pub(crate) fn newWithPendingQueueStore(
        selectionMode: ChatSelectionMode,
        slot: ChatRuntimeSlot,
        filesystem: Arc<VisualFileSystem>,
        pendingQueueStore: Arc<PendingChatQueueStore>,
        storageHost: Arc<dyn operit_host_api::RuntimeStorageHost>,
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
        historyManager: operit_store::repository::ChatHistoryManager::ChatHistoryManager,
    ) -> Self {
        let mut core = Self {
            filesystem,
            storageHost: storageHost.clone(),
            sqliteHost: sqliteHost.clone(),
            selectionMode: selectionMode.clone(),
            chatInputRuntime: match slot {
                ChatRuntimeSlot::MAIN => Some(operit_plugin_sdk::js_sdk::chat::ChatRuntime::Main),
                ChatRuntimeSlot::FLOATING => Some(operit_plugin_sdk::js_sdk::chat::ChatRuntime::Floating),
                ChatRuntimeSlot::DETACHED(_) => None,
            },
            slot,
            enhancedAiService: None,
            messageProcessingDelegate: MessageProcessingDelegate::new(
                FunctionalConfigManager::withStorage(storageHost.clone()),
                ModelConfigManager::withStorage(storageHost.clone()),
            ),
            chatHistoryDelegate: ChatHistoryDelegate::withManager(selectionMode, historyManager),
            messageCoordinationDelegate: None,
            initialized: false,
            historyInitialization: Arc::new(tokio::sync::Mutex::new(())),
            historyInitialized: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            onEnhancedAiServiceReady: None,
            additionalOnTurnComplete: None,
            uiBridge: EmptyChatServiceUiBridge,
            attachments: MutableStateFlow::new(Vec::new()),
            pendingQueueStore,
            chatEnhancedAiServicesByChatId: Arc::new(ArcSwap::from_pointee(HashMap::new())),
        };
        core.messageProcessingDelegate.pendingQueueStore = Arc::downgrade(&core.pendingQueueStore);
        core.initializeDelegates();
        core
    }

    /// Captures this slot's shared delegates and handles for a future that runs outside the holder.
    pub(crate) fn captureOperation(&self) -> Self {
        Self {
            filesystem: self.filesystem.clone(),
            storageHost: self.storageHost.clone(),
            sqliteHost: self.sqliteHost.clone(),
            selectionMode: self.selectionMode.clone(),
            chatInputRuntime: self.chatInputRuntime.clone(),
            slot: self.slot.clone(),
            enhancedAiService: self.enhancedAiService.clone(),
            messageProcessingDelegate: self.messageProcessingDelegate.clone_for_core(),
            chatHistoryDelegate: self.chatHistoryDelegate.clone_for_core(),
            messageCoordinationDelegate: self.messageCoordinationDelegate.as_ref().map(MessageCoordinationDelegate::clone_for_core),
            initialized: self.initialized,
            historyInitialization: self.historyInitialization.clone(),
            historyInitialized: self.historyInitialized.clone(),
            onEnhancedAiServiceReady: self.onEnhancedAiServiceReady,
            additionalOnTurnComplete: self.additionalOnTurnComplete,
            uiBridge: EmptyChatServiceUiBridge,
            attachments: self.attachments.clone(),
            pendingQueueStore: self.pendingQueueStore.clone(),
            chatEnhancedAiServicesByChatId: self.chatEnhancedAiServicesByChatId.clone(),
        }
    }

    /// Returns the SQLite host owned by this chat runtime.
    fn runtimeSqliteHost(&self) -> std::sync::Arc<dyn operit_host_api::RuntimeSqliteHost> {
        self.sqliteHost.clone()
    }

    /// Returns the storage host owned by this chat runtime.
    fn runtimeStorageHost(&self) -> std::sync::Arc<dyn operit_host_api::RuntimeStorageHost> {
        self.storageHost.clone()
    }

    /// Opens function bindings through this core's explicit storage host.
    fn functionalConfigManager(&self) -> FunctionalConfigManager {
        FunctionalConfigManager::withStorage(self.storageHost.clone())
    }

    /// Opens model configuration through this runtime's explicit storage host.
    fn modelConfigManager(&self) -> ModelConfigManager {
        ModelConfigManager::withStorage(self.storageHost.clone())
    }

    /// Opens API preferences through this core's explicit storage host.
    fn apiPreferences(&self) -> ApiPreferences {
        ApiPreferences::withStorage(self.storageHost.clone())
    }

    /// Returns the tool handler bound to this chat runtime core.
    fn runtimeToolHandler(&self) -> AIToolHandler {
        self.enhancedAiService
            .as_ref()
            .expect("ChatServiceCore requires an enhanced AI service for runtime tool access")
            .tool_handler
            .clone()
    }

    /// Executes only model inference on the Binding's owner; conversation and tools keep their own routes.
    #[operit_route_macros::operit_core_route(binding = bindingKey, permission = "target:runtime.execute")]
    pub fn generateLocalLlm(&self, bindingKey: String, modelBinding: String,
        requestJson: String, settingsJson: String) -> impl std::future::Future<Output = Result<operit_local_models::LocalInference::LocalChatResponse, String>> + 'static {
        let _ = bindingKey;
        let context = self.runtimeToolHandler().getContext();
        async move {
            context.runtimeStorageHost.as_ref().ok_or("Local inference requires runtime storage")?;
            super::LocalLlmService::executeLocalLlm(context, modelBinding, requestJson, settingsJson, None).await
        }
    }

    /// Opens the configured gateway on its owning device using ordinary route permissions.
    #[operit_route_macros::operit_core_route(binding = bindingKey, permission = "target:runtime.execute")]
    pub fn openLocalGatewayResponse(&self, bindingKey: String, requestJson: String)
        -> impl std::future::Future<Output = Result<operit_link::CoreStream<serde_json::Value>, String>> + 'static {
        let context = self.runtimeToolHandler().getContext();
        async move { super::LocalGatewayService::response(context, bindingKey, requestJson).await }
    }

    /// Fetches gateway models from the same device that owns its inference requests.
    #[operit_route_macros::operit_core_route(binding = bindingKey, permission = "target:runtime.execute")]
    pub fn listLocalGatewayModels(&self, bindingKey: String)
        -> impl std::future::Future<Output = Result<Vec<operit_model::ModelConfigData::AvailableProviderModel>, String>> + 'static {
        let context = self.runtimeToolHandler().getContext();
        let models = ModelConfigManager::withStorage(self.storageHost.clone());
        async move {
            super::LocalGatewayService::requireOwner(&context, &bindingKey).await?;
            models.availableProviderModelsLocal(&bindingKey).await.map_err(|error| error.to_string())
        }
    }

    /// Returns the persistent AI service instance owned by one chat id.
    fn newEnhancedAiServiceForChat(&self, chatId: &str) -> Option<EnhancedAIService> {
        let baseService = self.enhancedAiService.as_ref()?;
        Some(snapshotEntry(&self.chatEnhancedAiServicesByChatId, chatId.to_string(), || {
            EnhancedAIService::new(
                baseService.tool_handler.clone(),
                baseService.provider_runtime_context.clone(),
            )
        }))
    }

    /// Returns the shared pending-message queue state for this chat runtime.
    fn pendingQueueStateFlow(&self) -> MutableStateFlow<HashMap<String, PendingChatQueueState>> {
        self.pendingQueueStore.stateFlow()
    }

    /// Creates delegates without opening a chat before plugin runtime dependencies are ready.
    fn initializeDelegates(&mut self) {
        self.messageProcessingDelegate.filesystem = Some(self.filesystem.as_ref().clone());
        let summaryCancellationDelegate = self.messageProcessingDelegate.clone_for_core();
        self.chatHistoryDelegate.setBeforeDestructiveHistoryMutation(move |chatId| {
            summaryCancellationDelegate.cancelSummaryTasks(Some(&chatId));
        });
        let messageProcessingDelegate = self.messageProcessingDelegate.clone_for_core();
        self.messageCoordinationDelegate = Some(MessageCoordinationDelegate::new(
            self.chatHistoryDelegate.clone_for_core(),
            messageProcessingDelegate,
        ));
        self.syncTokenStatisticsForCurrentChat();
    }

    /// Restores persisted history once without resolving execution configuration and retains actual storage errors.
    pub fn initializeChatConfiguration(&mut self) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            operation.initializeChatHistory().await
        }
    }

    /// Initializes history once after success and leaves storage failures retryable.
    async fn initializeChatHistory(&mut self) -> Result<(), String> {
        let initialization = self.historyInitialization.clone();
        let _initialization = initialization.lock().await;
        if !self.isInitialized() {
            self.chatHistoryDelegate.initialize().await?;
            self.historyInitialized.store(true, std::sync::atomic::Ordering::Release);
            self.syncTokenStatisticsForCurrentChat();
        }
        self.initialized = true;
        Ok(())
    }

    /// Synchronizes token counters for the selected chat after navigation or initialization.
    #[allow(non_snake_case)]
    fn syncTokenStatisticsForCurrentChat(&mut self) {
        if let Some(delegate) = self.messageCoordinationDelegate.as_mut() {
            self.chatHistoryDelegate
                .syncTokenStatisticsForCurrentChat(&mut delegate.tokenStatisticsDelegate);
        }
    }

    /// Resolves the explicit or actually selected input conversation without manufacturing an empty target id.
    async fn inputChatId(&self, chatIdOverride: Option<String>) -> Result<String, String> {
        let id = match chatIdOverride {
            Some(id) => id,
            None => self.chatHistoryDelegate.currentChatIdFlow.value()
                .ok_or_else(|| "Chat input has no selected conversation".to_string())?,
        };
        self.chatHistoryDelegate.requireChatExists(&id).await?;
        Ok(id)
    }

    /// Builds the precise host input event, including real attachment records when they are actually available.
    #[allow(non_snake_case)]
    fn buildChatInputHookContext(
        &self, chatId: &str, text: &str, selectionStart: i32, selectionEnd: i32,
        attachmentCount: usize, attachments: Option<Vec<AttachmentInfo>>,
        replyToMessageTimestamp: Option<i64>, eventName: &str,
    ) -> ChatInputHookContext {
        ChatInputHookContext {
            chatId: chatId.to_string(), runtime: self.chatInputRuntime.clone(), notifyReply: true,
            text: text.to_string(), selectionStart, selectionEnd,
            hasAttachments: attachmentCount > 0, attachmentCount: attachmentCount as i32,
            attachments, replyToMessageTimestamp,
            isProcessing: self.messageProcessingDelegate.isChatProcessing(chatId),
            inputStyle: "Runtime".to_string(), source: "Runtime".to_string(),
            submitSource: "Send".to_string(), eventName: eventName.to_string(),
        }
    }

    /// Builds an authoritative submit event at the caret with complete original attachments and reply identity.
    #[allow(non_snake_case)]
    fn buildChatInputHookContextAtEnd(
        &self, chatId: &str, text: &str, attachments: &[AttachmentInfo],
        replyToMessageTimestamp: Option<i64>, eventName: &str,
    ) -> ChatInputHookContext {
        let textCharCount = text.chars().count() as i32;
        self.buildChatInputHookContext(chatId, text, textCharCount, textCharCount,
            attachments.len(), Some(attachments.to_vec()), replyToMessageTimestamp, eventName)
    }

    /// Captures count-only input notifications before releasing Holder for plugin callbacks.
    #[allow(non_snake_case)]
    pub fn dispatchChatInputChanged(
        &self, chatIdOverride: Option<String>, messageText: String, selectionStart: i32,
        selectionEnd: i32, attachmentCount: usize,
    ) -> impl std::future::Future<Output = ()> + 'static {
        let operation = self.captureOperation();
        async move {
            let context = operation.inputChatId(chatIdOverride).await.map(|chatId|
                operation.buildChatInputHookContext(&chatId, &messageText, selectionStart, selectionEnd,
                    attachmentCount, None, None, CHAT_INPUT_EVENT_INPUT_CHANGED));
            let handler = operation.toolPkgHandlerForPluginHooks();
            let handler = match handler {
                Ok(handler) => handler,
                Err(error) => { AppLogger::e("ChatInputHook", &error); return; }
            };
            let context = match context {
                Ok(context) => context,
                Err(error) => { AppLogger::e("ChatInputHook", &error); return; }
            };
            if let Err(error) = ToolPkgChatInputHookBridge::dispatchRegisteredChatInputHooks(&handler, context).await {
                AppLogger::e("ChatInputHook", &error);
            }
        }
    }

    /// Captures an immutable authoritative submit payload so native consumers can release Holder before calling plugins.
    pub(crate) async fn prepareChatInputSubmit(
        &self, chatId: String, text: String, attachments: Vec<AttachmentInfo>, replyToMessageTimestamp: Option<i64>,
    ) -> Result<ChatInputHookContext, String> {
        self.chatHistoryDelegate.requireChatExists(&chatId).await?;
        if let Some(timestamp) = replyToMessageTimestamp {
            self.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant(&chatId, timestamp, 0).await
                .map_err(|error| error.to_string())?;
        }
        Ok(self.buildChatInputHookContextAtEnd(&chatId, &text, &attachments, replyToMessageTimestamp, CHAT_INPUT_EVENT_SUBMIT_REQUESTED))
    }

    /// Returns this runtime's tool handler for owner-scoped plugin hook dispatch.
    #[allow(non_snake_case)]
    pub(crate) fn toolPkgHandlerForPluginHooks(
        &self,
    ) -> Result<operit_tools::tools::AIToolHandler::AIToolHandler, String> {
        self.messageProcessingDelegate.toolPkgHandler.clone()
            .ok_or_else(|| "Chat input hook runtime is not registered".to_string())
    }

    /// Captures validated input under Holder and dispatches hooks after releasing it so plugins can send.
    #[allow(non_snake_case)]
    pub fn dispatchChatInputSubmitRequested(
        &self, chatIdOverride: Option<String>, messageText: String, selectionStart: i32,
        selectionEnd: i32, attachments: Vec<AttachmentInfo>, replyToMessageTimestamp: Option<i64>,
    ) -> impl std::future::Future<Output = Result<serde_json::Value, String>> + 'static {
        let operation = self.captureOperation();
        async move {
            let chatId = operation.inputChatId(chatIdOverride).await?;
            let mut context = operation.prepareChatInputSubmit(chatId, messageText, attachments, replyToMessageTimestamp).await?;
            context.selectionStart = selectionStart;
            context.selectionEnd = selectionEnd;
            let handler = operation.toolPkgHandlerForPluginHooks()?;
            let decision = ToolPkgChatInputHookBridge::dispatchRegisteredChatInputHooks(&handler, context).await?;
            Ok(serializeChatInputHookResult(decision))
        }
    }

    /// Accepts a host-authored message through the same native turn pipeline and exposes immediate errors explicitly.
    #[operit_route_macros::operit_core_route(binding = chatIdOverride)]
    pub fn sendUserMessage(
        &mut self,
        promptFunctionType: PromptFunctionType,
        participantId: Option<String>,
        chatIdOverride: Option<String>,
        messageText: String,
        proxySenderNameOverride: Option<String>,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        attachments: Vec<AttachmentInfo>,
        replyToMessage: Option<ChatMessage>,
        turnOptions: ChatTurnOptions,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let pending = self.startUserMessage(promptFunctionType, participantId, chatIdOverride, messageText,
            proxySenderNameOverride, chatProviderIdOverride, chatModelIdOverride, attachments, replyToMessage, turnOptions, None);
        async move { pending.await.map(|_| ()) }
    }

    /// Receives bounded UTF-8 chunks, then enters the existing turn pipeline.
    /// An explicit empty commit chunk plus EOF is required; an interrupted
    /// upload must never turn its received prefix into a chat message.
    #[operit_route_macros::operit_core_route(binding = chatIdOverride)]
    pub fn sendUserMessageStream(
        &mut self,
        promptFunctionType: PromptFunctionType,
        participantId: Option<String>,
        chatIdOverride: Option<String>,
        expectedByteLength: i64,
        proxySenderNameOverride: Option<String>,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        attachments: Vec<AttachmentInfo>,
        replyToMessage: Option<ChatMessage>,
        turnOptions: ChatTurnOptions,
        text: operit_util::stream::ReverseStream::ReverseStream<String>,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let chatIdOverride = chatIdOverride.or_else(|| self.chatHistoryDelegate.currentChatIdFlow.value());
        let mut operation = self.captureOperation();
        async move {
            let starter = operation.captureUserMessageStarter(chatIdOverride, &turnOptions, None).await;
            let messageText = super::chat_input_stream::receive(text, expectedByteLength).await?;
            starter?.start(promptFunctionType, participantId, messageText,
                proxySenderNameOverride, chatProviderIdOverride, chatModelIdOverride,
                attachments, replyToMessage, turnOptions, None).await.map(|_| ())
        }
    }

    /// Starts the actual originating generation or returns an explicit hook ownership decision for native receipt observers.
    pub(crate) fn startUserMessage(
        &mut self,
        promptFunctionType: PromptFunctionType,
        participantId: Option<String>,
        chatIdOverride: Option<String>,
        messageText: String,
        proxySenderNameOverride: Option<String>,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        attachments: Vec<AttachmentInfo>,
        replyToMessage: Option<ChatMessage>,
        turnOptions: ChatTurnOptions,
        admittedLease: Option<operit_store::ChatExecutionLease::ChatExecutionLease>,
    ) -> impl std::future::Future<Output = Result<ChatTurnSubmission, String>> + 'static {
        let chatIdOverride = chatIdOverride.or_else(|| self.chatHistoryDelegate.currentChatIdFlow.value());
        let mut operation = self.captureOperation();
        async move {
            let starter = operation.captureUserMessageStarter(chatIdOverride, &turnOptions, admittedLease.as_ref()).await;
            starter?.start(promptFunctionType, participantId, messageText,
                proxySenderNameOverride, chatProviderIdOverride, chatModelIdOverride,
                attachments, replyToMessage, turnOptions, admittedLease).await
        }
    }

    /// Captures only shared chat state and the originating selection before any plugin or model wait.
    async fn captureUserMessageStarter(
        &mut self, chatIdOverride: Option<String>, turnOptions: &ChatTurnOptions,
        admittedLease: Option<&operit_store::ChatExecutionLease::ChatExecutionLease>,
    ) -> Result<ChatUserMessageStarter, String> {
        if admittedLease.is_some() != turnOptions.deferSequenceCompletion
            || turnOptions.deferSequenceCompletion != turnOptions.nativeExecutionId.is_some() {
            return Err("Native sequence execution requires its admitted lease and exact execution identity".to_string());
        }
        if chatIdOverride.is_none() { self.initializeChatHistory().await?; }
        let chatId = self.inputChatId(chatIdOverride).await?;
        let service = self.newEnhancedAiServiceForChat(&chatId);
        let delegate = MessageCoordinationDelegate::forBackgroundWork(
            self.chatHistoryDelegate.clone_for_core(), self.messageProcessingDelegate.clone_for_core());
        Ok(ChatUserMessageStarter {
            chatId, runtime: self.chatInputRuntime.clone(), service, delegate,
            coordinationAvailable: self.messageCoordinationDelegate.is_some(),
        })
    }

    /// Commits complete original input exactly once without requesting any participant, configuration, or model.
    pub(crate) async fn recordOnlySequenceInput(
        &mut self, chatId: &str, text: &str, attachments: &[AttachmentInfo], replyTimestamp: Option<i64>,
        lease: &operit_store::ChatExecutionLease::ChatExecutionLease,
    ) -> Result<MessageSendResultData, String> {
        self.chatHistoryDelegate.requireChatExists(chatId).await?;
        let reply = match replyTimestamp {
            Some(timestamp) => Some(self.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant(chatId, timestamp, 0).await.map_err(|error| error.to_string())?),
            None => None,
        };
        let content = AIMessageManager::buildRecordedUserMessageContent(text, attachments, reply.as_ref(), localAttachmentNodeId(self.runtimeStorageHost()).as_deref())?;
        let mut message = ChatMessage::new("user".to_string());
        message.roleName = "user".to_string();
        message.parts = vec![operit_model::MessagePart::MessagePart::markdown("part-0".to_string(), 0, content)];
        lease.protectRevision(message.timestamp, 0).map_err(|error| error.to_string())?;
        let committed = self.chatHistoryDelegate.commitUserMessage(chatId, message).await?;
        Ok(MessageSendResultData {
            chatId: chatId.to_string(), message: text.to_string(), aiResponse: JsOptional::Null,
            receivedAt: JsOptional::Null, sentAt: currentTimeMillis(),
            outcome: MessageSendOutcome::Committed {
                status: operit_plugin_sdk::js_sdk::results::MessageSendStatus::Completed,
                userMessageTimestamp: Some(committed.timestamp), assistant: None,
            },
        })
    }

    /// Cancels only the native execution that still owns this exact chat runtime, never a later admitted turn.
    pub(crate) fn cancelNativeChatExecution(&mut self, chatId: &str, executionId: &str) -> impl std::future::Future<Output = Result<bool, String>> + 'static {
        let pending = self.messageProcessingDelegate.isNativeExecutionActive(chatId, executionId)
            .then(|| self.cancelMessage(chatId.to_string()));
        async move {
            match pending {
                Some(pending) => pending.await.map(|()| true),
                None => Ok(false),
            }
        }
    }

    /// Validates aggregate locators against canonical records and prepares sequence completion publication.
    pub(crate) async fn finishNativeChatSequence(
        &mut self, result: &operit_tools::runtime_support::ChatSequenceFinishResultData, notifyReply: bool, hasSubmittedInput: bool,
    ) -> Result<Option<impl std::future::Future<Output = ()> + 'static>, String> {
        self.chatHistoryDelegate.requireChatExists(&result.chatId).await?;
        if let Some(timestamp) = result.userMessageTimestamp {
            let user = self.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant(&result.chatId, timestamp, 0).await
                .map_err(|error| error.to_string())?;
            if user.sender != "user" { return Err("Sequence receipt does not locate a persisted user message".to_string()); }
        }
        let mut lastAssistant = None;
        for locator in &result.assistants {
            let assistant = self.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant(
                &result.chatId, locator.messageTimestamp, locator.variantIndex).await.map_err(|error| error.to_string())?;
            if assistant.sender != "ai" { return Err("Sequence receipt does not locate a persisted assistant revision".to_string()); }
            lastAssistant = Some(assistant);
        }
        self.messageProcessingDelegate.finalizeSequenceAndNotify(&result.chatId, &result.status,
            result.error.as_deref(), hasSubmittedInput && result.userMessageTimestamp.is_some(), lastAssistant.as_ref(), notifyReply)
    }

    /// Resumes the specified conversation without changing the selected chat.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn resume(&mut self, chatId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let captured = operation.chatHistoryDelegate.requireChatExists(&chatId).await.map(|()| {
                (
                    operation.newEnhancedAiServiceForChat(&chatId),
                    MessageCoordinationDelegate::forBackgroundWork(
                        operation.chatHistoryDelegate.clone_for_core(),
                        operation.messageProcessingDelegate.clone_for_core(),
                    ),
                    operation.messageCoordinationDelegate.is_some(),
                )
            });
            let (service, mut delegate, coordinationAvailable) = captured?;
            let mut service = service.ok_or_else(|| format!(
                "resume EnhancedAIService is not initialized chatId={chatId}"
            ))?;
            service.resolveChatConfigurationForOptions(
                &operit_providers::chat::EnhancedAIService::SendMessageOptions {
                    chatId: Some(chatId.clone()),
                    ..operit_providers::chat::EnhancedAIService::SendMessageOptions::new()
                },
            ).await.map_err(|error| error.to_string())?;
            if !coordinationAvailable {
                return Err(format!("resume MessageCoordinationDelegate is not initialized chatId={chatId}"));
            }
            let runtimeChatHistory = delegate.chatHistoryDelegate.getRuntimeChatHistory(chatId.clone()).await;
            delegate
                .sendMessageInternal(
                    &mut service,
                    PromptFunctionType::CHAT,
                    false,
                    true,
                    true,
                    None,
                    Some(chatId.clone()),
                    String::new(),
                    None,
                    None,
                    None,
                    Vec::new(),
                    None,
                    true,
                    Some(runtimeChatHistory),
                    ChatTurnOptions::default(), None)
                .await?;
            Ok(())
        }
    }

    /// Captures the explicit route continuation before configuration or model waits.
    #[allow(non_snake_case)]
    fn resumeFromRouteContext(
        &mut self,
        chatId: String,
        resumeContext: CoreRouteResumeContext,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let operation = self.captureOperation();
        async move {

            AppLogger::v_with_level(
                "ChatServiceCore",
                &format!(
                    "route resume context chatId={} historyMessages={} participantId={} extensionOwner={}",
                    chatId,
                    resumeContext.runtimeChatHistory.len(),
                    resumeContext.participantId,
                    resumeContext.extensionOwner
                ),
                operit_util::AppLogger::VERBOSE_LEVEL_2,
            );
            let captured = async {
                let service = operation.newEnhancedAiServiceForChat(&chatId).ok_or_else(|| format!(
                    "route resume EnhancedAIService is not initialized chatId={chatId}"
                ))?;
                if operation.messageCoordinationDelegate.is_none() {
                    return Err(format!(
                        "route resume MessageCoordinationDelegate is not initialized chatId={chatId}"
                    ));
                }
                // Route continuation owns an explicit chat ID and must not change UI selection.
                operation.chatHistoryDelegate.requireChatExists(&chatId).await?;
                let delegate = MessageCoordinationDelegate::forBackgroundWork(
                    operation.chatHistoryDelegate.clone_for_core(),
                    operation.messageProcessingDelegate.clone_for_core(),
                );
                let executionLease = ChatModelBindingService::beginExecution(
                    &operation.chatHistoryDelegate.chatHistoryManager, &chatId,
                ).await?;
                Ok::<_, String>((service, delegate, executionLease))
            }.await;
                let (mut service, mut delegate, executionLease) = captured?;
                let mut api = ChatConfigurationApi::ready(&service.tool_handler).await;
                let support = service.provider_runtime_context.support();
                let configuration = api
                    .resolve(ChatConfigurationRequest {
                        purpose: ChatConfigurationPurpose::Execution,
                        chatId: Some(chatId.clone()),
                        chatExtension: None,
                        participantId: Some(resumeContext.participantId.clone()),
                        promptFunctionType: resumeContext.promptFunctionType.clone(),
                        defaultModelBinding: support
                            .modelBindingForChat(Some(&chatId), FunctionType::CHAT).await?,
                        defaultTtsConfigId: support.defaultTtsConfigId()?,
                    })
                    .await?;
                delegate
                    .sendRoutedContinuation(
                        &mut service,
                        chatId,
                        configuration,
                        executionLease,
                        resumeContext,
                    )
                    .await
        }
    }

    /// Checks execution ownership outside the runtime holder before changing the route.
    #[operit_route_macros::before_change_route]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn beforeChangeRoute(&mut self, chatId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        AppLogger::i(
            "ChatServiceCore",
            &format!("route change preparing chatId={chatId}"),
        );
        let manager = self.chatHistoryDelegate.chatHistoryManager.clone();
        async move {
            manager.beginChatExecution(&chatId).await
                .map_err(|error| error.to_string())?
                .release().map_err(|error| error.to_string())
        }
    }

    /// Returns the owned target-chat continuation after the route reaches this Core.
    #[operit_route_macros::after_change_route]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn afterChangeRoute(
        &mut self,
        chatId: String,
        resumeContext: CoreRouteResumeContext,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        AppLogger::i(
            "ChatServiceCore",
            &format!("route change reached target chatId={chatId}"),
        );
        self.resumeFromRouteContext(chatId, resumeContext)
    }

    /// Reserves the current generation under Holder and completes cancellation after releasing it.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn cancelMessage(&mut self, chatId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let processing = self.messageProcessingDelegate.clone_for_core();
        let mut history = self.chatHistoryDelegate.clone_for_core();
        let pending = self.messageProcessingDelegate.cancelMessage(chatId.clone(), move |turn, result| async move {
            let partial = result?;
            if let Some(message) = &partial {
                history.commitAssistantMessageSegment(chatId.clone(), message.clone(), None).await?;
                processing.recordCommittedAssistant(&chatId, turn, message, message.selectedVariantIndex);
            }
            Ok(partial)
        });
        async move { pending.await.map(|_| ()) }
    }

    /// Guides the active logical turn without cancelling its current model or tool round.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn steerMessage(
        &mut self,
        chatId: String,
        messageText: String,
        attachments: Vec<AttachmentInfo>,
        fromQueue: bool,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            operation.chatHistoryDelegate.requireChatExists(&chatId).await?;
            operation.messageProcessingDelegate.steerMessage(&chatId, &messageText, &attachments)?;
            if !fromQueue {
                operation.consumeDraftAttachments(&chatId, &attachments);
            }
            Ok(())
        }
    }

    /// Remove only the accepted draft's attachments, preserving later picks and other chats.
    fn consumeDraftAttachments(&self, chatId: &str, submitted: &[AttachmentInfo]) {
        if !submitted.is_empty() && self.chatHistoryDelegate.currentChatIdFlow.value().as_deref() == Some(chatId) {
            self.attachments.update(|pending| pending.retain(|attachment| !submitted.contains(attachment)));
        }
    }

    /// Queues a draft and consumes its unchanged composer attachments in the same Core call.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn enqueuePendingQueueMessage(
        &mut self,
        chatId: String,
        messageText: String,
        attachments: Vec<AttachmentInfo>,
    ) {
        self.consumeDraftAttachments(&chatId, &attachments);
        self.pendingQueueStateFlow().update(|queues| {
            let queue = queues.entry(chatId.clone()).or_insert_with(|| PendingChatQueueState::new(self.slot.clone()));
            if queue.messages.is_empty() { queue.slot = self.slot.clone(); }
            queue.messages.push(PendingQueueMessageItem {
                id: queue.nextMessageId,
                text: messageText.clone(),
                attachments: attachments.clone(),
            });
            queue.nextMessageId += 1;
            queue.isExpanded = true;
            if queue.delivery == QueueDelivery::Blocked { queue.delivery = QueueDelivery::Ready; }
        });
        // A turn can finish while a draft is on its way to the owning Core.
        if !self.messageProcessingDelegate.isChatProcessing(&chatId) {
            self.pendingQueueStore.schedule(&chatId);
        }
    }

    /// Deletes one queued message from a specific chat.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn deletePendingQueueMessage(&mut self, chatId: String, messageId: i64) {
        self.pendingQueueStateFlow().update(|queues| {
            if let Some(queue) = queues.get_mut(&chatId) {
                queue.messages.retain(|item| item.id != messageId);
            }
        });
    }

    /// Removes one queued message for editing or explicit user delivery.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn takePendingQueueMessage(
        &mut self,
        chatId: String,
        messageId: i64,
        suppressNextAutoDequeue: bool,
    ) -> Option<PendingQueueMessageItem> {
        let mut taken = None;
        self.pendingQueueStateFlow().update(|queues| {
            taken = queues.get_mut(&chatId).and_then(|queue| {
                let index = queue.messages.iter().position(|item| item.id == messageId)?;
                let item = queue.messages.remove(index);
                if suppressNextAutoDequeue && !queue.messages.is_empty() {
                    queue.delivery = QueueDelivery::ManualInterrupt;
                }
                Some(item)
            });
        });
        taken
    }

    /// Clears a manual-send suppression after that message is not delivered.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn clearPendingQueueAutoDequeueSuppression(&mut self, chatId: String) {
        self.pendingQueueStateFlow().update(|queues| {
            if let Some(queue) = queues.get_mut(&chatId) {
                if queue.delivery == QueueDelivery::ManualInterrupt { queue.delivery = QueueDelivery::Ready; }
            }
        });
        if !self.messageProcessingDelegate.isChatProcessing(&chatId) {
            self.pendingQueueStore.schedule(&chatId);
        }
    }

    /// Claims one automatic submission before releasing the runtime for asynchronous input hooks.
    fn takeNextPendingQueueMessageIfReady(&self, chatId: &str) -> Option<PendingQueueMessageItem> {
        if self.messageProcessingDelegate.isChatProcessing(chatId) { return None; }
        let mut taken = None;
        self.pendingQueueStateFlow().update(|queues| {
            taken = queues.get_mut(chatId).and_then(|queue| {
                if queue.slot != self.slot || queue.delivery != QueueDelivery::Ready || queue.messages.is_empty() {
                    return None;
                }
                queue.delivery = QueueDelivery::Submitting;
                Some(queue.messages.remove(0))
            });
        });
        taken
    }

    /// Submits the captured item through the normal hook and send pipeline for its original chat.
    fn submitPendingQueueMessage(&mut self, chatId: String) -> impl std::future::Future<Output = ()> + 'static {
        let item = self.takeNextPendingQueueMessageIfReady(&chatId);
        let mut operation = self.captureOperation();
        async move {

            use std::sync::atomic::{AtomicBool, Ordering};
            let options = ChatTurnOptions::default();
            let pending = match item {
                Some(item) => Some((item, operation.captureUserMessageStarter(Some(chatId.clone()), &options, None).await)),
                None => None,
            };
            let queues = operation.pendingQueueStore.clone();
            let processing = operation.messageProcessingDelegate.clone_for_core();
                let Some((item, starter)) = pending else { return; };
                let committed = Arc::new(AtomicBool::new(false));
                let submission = async {
                    let mut starter = starter?;
                    starter.delegate.messageProcessingDelegate.queuedInputCommitted = Some(committed.clone());
                    starter.start(PromptFunctionType::CHAT, None, item.text.clone(), None, None, None,
                        item.attachments.clone(), None, options, None).await
                }.await;
                let rejected = match submission {
                    Ok(ChatTurnSubmission::Pending(_)) => false,
                    Ok(ChatTurnSubmission::Handled(result)) => matches!(result.outcome, MessageSendOutcome::Blocked { .. }),
                    Err(error) => {
                        AppLogger::e("ChatPendingQueue", &format!("Submission failed for {chatId}: {error}"));
                        processing.toastEventFlow.set_value(Some(error));
                        // Opening the provider stream can fail after the user message is already in history.
                        !committed.load(Ordering::Acquire)
                    }
                };
                queues.stateFlow.update(|states| {
                    let Some(queue) = states.get_mut(&chatId) else { return; };
                    if rejected { queue.messages.insert(0, item.clone()); }
                    if queue.delivery == QueueDelivery::Submitting {
                        queue.delivery = if rejected { QueueDelivery::Blocked } else { QueueDelivery::Ready };
                    }
                });
                // A consumed input or a fast turn may already be idle when submission returns.
                if !rejected && !processing.isChatProcessing(&chatId) { queues.schedule(&chatId); }
        }
    }

    /// Inserts a rejected queued message back at the front of its chat queue.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn restorePendingQueueMessage(&mut self, chatId: String, message: PendingQueueMessageItem) {
        self.pendingQueueStateFlow().update(|queues| {
            let queue = queues.entry(chatId.clone()).or_insert_with(|| PendingChatQueueState::new(self.slot.clone()));
            if queue.messages.iter().any(|item| item.id == message.id) { return; }
            queue.nextMessageId = queue.nextMessageId.max(message.id + 1);
            queue.messages.insert(0, message.clone());
        });
    }

    /// Updates whether a chat's pending-message queue is expanded in the UI.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn setPendingQueueExpanded(&mut self, chatId: String, isExpanded: bool) {
        self.pendingQueueStateFlow().update(|queues| {
            let queue = queues.entry(chatId.clone()).or_insert_with(|| PendingChatQueueState::new(self.slot.clone()));
            queue.isExpanded = isExpanded;
        });
    }

    /// Splits markdown content into stable render events for the client.
    pub fn splitMarkdownContent(&self, content: String) -> impl std::future::Future<Output = Vec<MarkdownStreamEvent>> + 'static {
        let handler = self.runtimeToolHandler();
        async move {
            let mut events = MarkdownRenderEventStream::fromContent(content);
            for event in &mut events { handler.decorateToolDisplayEvent(event).await; }
            events
        }
    }

    /// Observes enabled transform handlers and their explicitly invalidated settings.
    pub fn messageTransformRevisionFlow(&self) -> StateFlow<i64> {
        let handler = self.runtimeToolHandler();
        ToolPkgMessageTransformBridge::revisionFlow(&handler)
    }

    /// Projects a client-owned display snapshot and releases the receiver before invoking presentation plugins.
    pub fn projectMessageForDisplay(
        &self, chatId: String, message: ChatMessage,
    ) -> impl std::future::Future<Output = Result<ChatMessage, String>> + 'static {
        let pending = self.projectMessagesForDisplay(chatId, vec![message]);
        async move { pending.await?.into_iter().next().ok_or_else(|| "Display projection returned no message".into()) }
    }

    /// Projects exact client snapshots with one depth lookup and one preparation per plugin.
    pub fn projectMessagesForDisplay(
        &self, chatId: String, mut messages: Vec<ChatMessage>,
    ) -> impl std::future::Future<Output = Result<Vec<ChatMessage>, String>> + 'static {
        for message in &mut messages { message.contentStream = None; }
        let handler = self.runtimeToolHandler();
        let manager = self.chatHistoryDelegate.chatHistoryManager.clone();
        async move {
            let depths = if !messages.is_empty() && ToolPkgMessageTransformBridge::hasDisplayHooks(&handler) { manager
            .loadChatMessageDepths(&chatId, &messages.iter().map(|message| message.timestamp).collect::<Vec<_>>()).await
            .map_err(|error| error.to_string()) } else { Ok(vec![0; messages.len()]) };
            ToolPkgMessageTransformBridge::transformDisplayBatch(&handler, &chatId, messages, depths?).await
        }
    }

    /// Observes committed XML render hook changes so existing message nodes can re-render.
    #[allow(non_snake_case)]
    pub fn xmlRenderRegistryRevisionFlow(&self) -> StateFlow<i64> {
        let handler = self.runtimeToolHandler();
        ToolPkgXmlRenderBridge::revisionFlow(&handler)
    }

    /// Releases the chat receiver before awaiting plugin XML rendering.
    #[allow(non_snake_case)]
    pub fn renderToolPkgXml(
        &self,
        tagName: String,
        xmlContent: String,
        chatId: Option<String>,
    ) -> impl std::future::Future<Output = serde_json::Value> + 'static {
        let handler = self.runtimeToolHandler();
        async move {
            ToolPkgXmlRenderBridge::renderRegisteredXml(&handler, tagName, xmlContent, chatId).await
        }
    }

    /// Creates a new chat and makes it available through chat history state.
    #[operit_route_macros::operit_core_route(binding = chatId, create_binding = "runtime.execute")]
    pub fn ensureRoutedChat(&mut self, chatId: String)
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let manager = self.chatHistoryDelegate.chatHistoryManager.clone();
        async move { manager.ensureRoutedChat(chatId).await.map_err(|error| error.to_string()) }
    }

    /// Captures shared history and token state before awaiting creation hooks.
    pub fn createNewChat(
        &mut self,
        setAsCurrentChat: bool,
        sourceChatId: Option<String>,
        parentChatId: Option<String>,
        workspaceId: Option<String>,
        input: Option<serde_json::Value>,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let captured = async {
                let service = operation.enhancedAiService.clone()
                    .ok_or_else(|| "Chat creation requires an initialized AI runtime".to_string())?;
                if setAsCurrentChat {
                    operation.initializeChatHistory().await?;
                }
                Ok::<_, String>((service, operation.chatHistoryDelegate.clone_for_core(),
                    operation.getTokenStatisticsDelegate().cloned()))
            }.await;
            let (service, mut history, mut statistics) = captured?;
            let chatId = history.createNewChat(
                &service,
                setAsCurrentChat,
                sourceChatId,
                parentChatId,
                workspaceId,
                input,
            ).await?;
            if let Some(statistics) = statistics.as_mut() {
                history.syncTokenStatisticsForCurrentChat(statistics);
            }
            Ok(chatId)
        }
    }

    /// Opens canonical history without requiring or synthesizing a plugin execution configuration.
    pub fn switchChat(&mut self, chatId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            async {
                operation.chatHistoryDelegate.openChatHistory(chatId, true).await?;
                operation.initialized = true;
            operation.historyInitialized.store(true, std::sync::atomic::Ordering::Release);
                operation.syncTokenStatisticsForCurrentChat();
                Ok(())
            }.await
        }
    }

    /// Opens canonical history without requiring or synthesizing a plugin execution configuration.
    pub fn switchChatLocal(&mut self, chatId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            async {
                operation.chatHistoryDelegate.openChatHistory(chatId, false).await?;
                operation.initialized = true;
            operation.historyInitialized.store(true, std::sync::atomic::Ordering::Release);
                operation.syncTokenStatisticsForCurrentChat();
                Ok(())
            }.await
        }
    }

    /// Returns the effective conversation model without modifying the global chat binding.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatModelBinding(&self, chatId: String) -> impl std::future::Future<Output = Result<FunctionModelBinding, String>> + 'static {
        let history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.requireChatExists(&chatId).await?;
            ChatModelBindingService::resolve(&history.chatHistoryManager, &chatId).await
        }
    }

    /// Saves the conversation's SQL selection; selecting the global pair resumes inheritance.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn setChatModelBinding(
        &self,
        chatId: String,
        binding: Option<FunctionModelBinding>,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let operation = self.captureOperation();
        async move {
            operation.chatHistoryDelegate.requireChatExists(&chatId).await?;
            let global = operation.functionalConfigManager()
                .getModelBindingForFunction(FunctionType::CHAT).await
                .map_err(|error| error.to_string())?;
            let binding = binding.filter(|binding| {
                binding.providerId != global.providerId || binding.modelId != global.modelId
            });
            ChatModelBindingService::write(
                &operation.chatHistoryDelegate.chatHistoryManager,
                &operation.modelConfigManager(),
                &chatId,
                binding,
            ).await
        }
    }

    /// Resolves and publishes only generic display identity, ordered participants and plugin-authored initialization data.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatConfiguration(
        &self,
        chatId: String,
    ) -> impl std::future::Future<Output = Result<ChatConfigurationDisplayResult, String>> + 'static {
        let operation = self.captureOperation();
        async move {
            let captured = operation.chatHistoryDelegate.requireChatExists(&chatId).await.and_then(|()| {
                let service = operation.enhancedAiService.clone()
                    .ok_or_else(|| "Chat display requires an initialized plugin runtime".to_string())?;
                Ok((service, operation.chatHistoryDelegate.clone_for_core()))
            });
            let (service, history) = captured?;
            let mut api=ChatConfigurationApi::ready(&service.tool_handler).await;
            let support=service.provider_runtime_context.support();
            let configuration=api.resolveDisplay(ChatConfigurationRequest {
                purpose: ChatConfigurationPurpose::Display,
                chatId: Some(chatId.clone()),
                chatExtension: None,
                participantId: None,
                promptFunctionType: PromptFunctionType::CHAT,
                defaultModelBinding: support.modelBindingForChat(Some(&chatId), FunctionType::CHAT).await?,
                defaultTtsConfigId: support.defaultTtsConfigId()?,
            }).await?;
            history
                .publishChatConfiguration(&chatId, configuration.clone());
            Ok(configuration)
        }
    }

    /// Resolves the message author using owned runtime handles without retaining Holder.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatConfigurationForMessage(
        &self,
        chatId: String,
        messageTimestamp: i64,
        variantIndex: i32,
    ) -> impl std::future::Future<Output = Result<ChatConfigurationResult, String>> + 'static {
        let operation = self.captureOperation();
        async move {
            let captured = operation.chatHistoryDelegate.requireChatExists(&chatId).await.and_then(|()| {
                let service = operation.enhancedAiService.clone().ok_or_else(|| {
                    "Message configuration requires an initialized AI runtime".to_string()
                })?;
                Ok((service, operation.chatHistoryDelegate.chatHistoryManager.clone()))
            });
            let (service, historyManager) = captured?;
            let mut api = ChatConfigurationApi::ready(&service.tool_handler).await;
            let target = operit_model::PluginExtensionTarget::PluginExtensionTarget::Message {
                chatId: chatId.clone(),
                messageTimestamp,
                variantIndex,
            };
            let extensions = historyManager.readPluginExtensions(&target).await.map_err(|error| error.to_string())?;
            let participantId = extensions.get(MODEL_CONFIGURATION_OWNER)
                .or_else(|| extensions.get(api.extensionOwner()))
                .and_then(|identity| identity.get("participantId"))
                .and_then(serde_json::Value::as_str)
                .filter(|id| !id.trim().is_empty())
                .map(str::to_string);
            let support = service.provider_runtime_context.support();
            api.resolve(ChatConfigurationRequest {
                purpose: ChatConfigurationPurpose::Execution,
                chatId: Some(chatId.clone()),
                chatExtension: None,
                participantId,
                promptFunctionType: PromptFunctionType::CHAT,
                defaultModelBinding: support
                    .modelBindingForChat(Some(&chatId), FunctionType::CHAT).await?,
                defaultTtsConfigId: support.defaultTtsConfigId()?,
            })
            .await
        }
    }

    /// Captures the exact participant and runtime before resolving its execution configuration.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatConfigurationForParticipant(
        &self,
        chatId: String,
        participantId: String,
    ) -> impl std::future::Future<Output = Result<ChatConfigurationResult, String>> + 'static {
        let operation = self.captureOperation();
        async move {
            let captured = async {
                operation.chatHistoryDelegate.requireChatExists(&chatId).await?;
                if participantId.trim().is_empty() {
                    return Err("Chat execution participant id is empty".to_string());
                }
                operation.enhancedAiService.clone()
                    .ok_or_else(|| "Chat configuration requires an initialized AI runtime".to_string())
            }.await;
            let service = captured?;
            let configuration = service
                .resolveChatConfigurationForOptions(
                    &operit_providers::chat::EnhancedAIService::SendMessageOptions {
                        chatId: Some(chatId),
                        executionParticipantId: Some(participantId.clone()),
                        ..operit_providers::chat::EnhancedAIService::SendMessageOptions::new()
                    },
                )
                .await
                .map_err(|error| error.to_string())?;
            if configuration.profile.id != participantId
                && configuration.extensionOwner != MODEL_CONFIGURATION_OWNER
            {
                return Err(
                    "Resolved profile does not match the requested execution participant".to_string(),
                );
            }
            Ok(configuration)
        }
    }

    /// Persists a real local history selection without requiring an execution configuration.
    pub fn syncCurrentChatIdToGlobal(&mut self) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            let chatId = history
                .currentChatIdFlow
                .value()
                .ok_or_else(|| "Global chat synchronization requires a selected chat".to_string())?;
            history.requireChatExists(&chatId).await?;
            history
                .chatHistoryManager
                .setCurrentChatId(chatId).await
                .map_err(|error| error.to_string())
        }
    }

    /// Captures shared cancellation and history state before awaiting conversation deletion.
    pub fn deleteChatHistory(&mut self, chatId: String)
        -> impl std::future::Future<Output = Result<bool, String>> + 'static {
        let service = self.enhancedAiService.clone()
            .ok_or_else(|| "Chat deletion requires an initialized runtime".to_string());
        let mut history = self.chatHistoryDelegate.clone_for_core();
        let mut processing = self.messageProcessingDelegate.clone_for_core();
        let mut statistics = self.getTokenStatisticsDelegate().cloned();
        let pendingQueues = self.pendingQueueStateFlow();
        async move {
            let service = service?;
            let ids = history.chatHistoryManager.chatDeletionIds(&chatId).await
                .map_err(|error| error.to_string())?;
            if ids.is_empty() {
                return Err(format!("Chat does not exist or its tree contains a locked conversation: {chatId}"));
            }
            let mut backups = Vec::new();
            for id in &ids {
                processing.cancelMessageForDestructiveMutation(id.clone()).await?;
                if let Some(chat) = history.chatHistoryManager.loadChatHistory(id.clone()).await
                    .map_err(|error| error.to_string())?
                {
                    if let Some(path) = history.primaryWorkspacePathForChat(&chat).await {
                        backups.push((id.clone(), path));
                    }
                }
            }
            history.deleteChatTree(&service, &ids).await?;
            pendingQueues.update(|queues| {
                for id in &ids { queues.remove(id); }
            });
            for (id, path) in backups {
                WorkspaceBackupManager::getInstance(service.tool_handler.getContext())
                    .deleteChatState(path, Some(id));
            }
            if let Some(statistics) = statistics.as_mut() {
                history.syncTokenStatisticsForCurrentChat(statistics);
            }
            Ok(true)
        }
    }

    /// Captures shared state to stop synchronized deletions without holding the chat runtime.
    pub(crate) fn applySynchronizedChatDeletion(&mut self, chatId: String)
        -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        let mut processing = self.messageProcessingDelegate.clone_for_core();
        let mut statistics = self.getTokenStatisticsDelegate().cloned();
        let pendingQueues = self.pendingQueueStateFlow();
        async move {
            history.prepareChatForDestructiveMutation(chatId.clone());
            processing.cancelMessageForDestructiveMutation(chatId.clone()).await?;
            pendingQueues.update(|queues| {
                queues.remove(&chatId);
            });
            history.clearDeletedChatState(chatId).await?;
            if let Some(statistics) = statistics.as_mut() {
                history.syncTokenStatisticsForCurrentChat(statistics);
            }
            Ok(())
        }
    }

    /// Deletes one message from an explicit chat by message timestamp.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn deleteMessage(&mut self, chatId: String, messageTimestamp: i64) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            async {
                history
                    .deleteMessageInChatByTimestamp(chatId, messageTimestamp).await;
            }.await
        }
    }

    /// Deletes multiple messages from an explicit chat by message timestamps.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn deleteMessages(&mut self, chatId: String, messageTimestamps: Vec<i64>) -> impl std::future::Future<Output = bool> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            async {
                history
                    .deleteMessagesInChatByTimestamps(chatId, messageTimestamps).await
            }.await
        }
    }

    /// Projects the displayed marker locally without requesting the remote history again.
    pub fn chatSwitchInstruction(&self, message: ChatMessage) -> Result<String, String> {
        ChatEnvironment::switchInstruction(&message)
    }

    /// Captures one edit and shared delegates before plugin transformation or context refresh waits.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn updateMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
        editedContent: String,
    ) -> impl std::future::Future<Output = bool> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let captured = async {
                let mut editedMessage = operation.chatHistoryDelegate
                    .chatMessagesSnapshotForChat(chatId.clone()).await
                    .into_iter()
                    .find(|message| message.timestamp == messageTimestamp)?;
                match editedMessage.sender.as_str() {
                    "ai" => match MessagePartCodec::parseAssistantMarkup(&editedContent) {
                        Ok(parts) => {
                            editedMessage.parts = parts;
                            editedMessage.contentStream = None;
                            editedMessage.pluginExtensions.remove(PRESENTATION_EXTENSION);
                        }
                        Err(error) => {
                            AppLogger::e(
                                "ChatServiceCore",
                                &format!("cannot update assistant message: invalid markup: {error}"),
                            );
                            return None;
                        }
                    },
                    "user" | "summary" => editedMessage.replace_with_markdown(editedContent),
                    "switch" => {
                        if let Err(error) = ChatEnvironment::editSwitch(&mut editedMessage, &editedContent) {
                            AppLogger::e("ChatServiceCore", &format!("cannot update switch: {error}"));
                            return None;
                        }
                    }
                    sender => {
                        AppLogger::e(
                            "ChatServiceCore",
                            &format!("cannot update message from unsupported sender: {sender}"),
                        );
                        return None;
                    }
                };
                let depth = operation.chatHistoryDelegate.chatHistoryManager
                    .loadChatMessageDepths(&chatId, &[messageTimestamp]).await
                    .expect("message depth query must succeed")[0];
                let transformHandler = operation.runtimeToolHandler();
                operation.chatHistoryDelegate.prepareChatForDestructiveMutation(chatId.clone());
                let history = operation.chatHistoryDelegate.clone_for_core();
                let service = operation.newEnhancedAiServiceForChat(&chatId);
                let coordinator = operation.messageCoordinationDelegate.as_ref().map(|delegate| {
                    let mut coordinator = delegate.clone_for_core();
                    coordinator.chatHistoryDelegate = history.clone_for_core();
                    coordinator.messageProcessingDelegate = operation.messageProcessingDelegate.clone_for_core();
                    coordinator
                });
                Some((editedMessage, depth, transformHandler, history, service, coordinator))
            }.await;
            let Some((editedMessage, depth, transformHandler, mut history, service, coordinator)) = captured else {
                return false;
            };
            let editedMessage = match ToolPkgMessageTransformBridge::transform(
                &transformHandler, &chatId, editedMessage, "before_persist", depth, true,
            ).await {
                Ok(message) => message,
                Err(error) => { AppLogger::e("ChatServiceCore", &error); return false; }
            };
            history.addMessageToChat(editedMessage, Some(chatId.clone())).await;
            if let (Some(mut service), Some(mut delegate)) = (service, coordinator) {
                delegate
                    .refreshStableContextWindow(
                        &mut service,
                        Some(chatId),
                        None,
                        Some(PromptFunctionType::CHAT),
                        None,
                        None)
                    .await;
            }
            true
        }
    }

    /// Deletes the selected message and every following message in an explicit chat.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn deleteMessagesFrom(&mut self, chatId: String, messageTimestamp: i64) -> impl std::future::Future<Output = bool> + 'static {
        let mut operation = self.captureOperation();
        async move {
            async {
                let deleted = operation
                    .chatHistoryDelegate
                    .deleteMessagesFromTimestamp(chatId.clone(), messageTimestamp).await;
                if deleted {
                    if let Some(delegate) = operation.getTokenStatisticsDelegate() {
                        delegate.clearContextBreakdown(Some(chatId));
                    }
                }
                deleted
            }.await
        }
    }

    /// Deletes one alternate response variant from a message timestamp.
    #[allow(non_snake_case)]
    pub fn deleteMessageVariant(&mut self, timestamp: i64, variantIndex: i32) -> impl std::future::Future<Output = ()> + 'static {
        let mut operation = self.captureOperation();
        async move {
            operation.chatHistoryDelegate
                .deleteMessageVariant(timestamp, variantIndex).await;
            if let Some(chatId) = operation.chatHistoryDelegate.currentChatIdFlow.value() {
                if let Some(delegate) = operation.getTokenStatisticsDelegate() {
                    delegate.clearContextBreakdown(Some(chatId));
                }
            }
        }
    }

    /// Selects the displayed response variant for one message timestamp.
    #[allow(non_snake_case)]
    pub fn selectMessageVariant(&mut self, timestamp: i64, selectedVariantIndex: i32) -> impl std::future::Future<Output = ()> + 'static {
        let mut operation = self.captureOperation();
        async move {
            operation.chatHistoryDelegate
                .selectMessageVariant(timestamp, selectedVariantIndex).await;
            if let Some(chatId) = operation.chatHistoryDelegate.currentChatIdFlow.value() {
                if let Some(delegate) = operation.getTokenStatisticsDelegate() {
                    delegate.clearContextBreakdown(Some(chatId));
                }
            }
        }
    }

    /// Captures the branch source and shared state before awaiting configuration hooks.
    pub fn createBranch(
        &mut self,
        upToMessageTimestamp: Option<i64>,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let captured = async {
                let service = operation.enhancedAiService.as_ref()
                    .ok_or_else(|| "Branch creation requires an initialized AI runtime".to_string())?;
                let branch = operation.chatHistoryDelegate.createBranch(service, upToMessageTimestamp);
                operation.initializeChatHistory().await?;
                Ok::<_, String>((branch, operation.chatHistoryDelegate.clone_for_core(),
                    operation.getTokenStatisticsDelegate().cloned(),
                    operation.messageProcessingDelegate.clone_for_core()))
            }.await;
            let (branch, history, mut statistics, mut processing) = captured?;
            let chatId = branch.await?;
            if let Some(statistics) = statistics.as_mut() {
                history.syncTokenStatisticsForCurrentChat(statistics);
            }
            processing.scrollToBottom();
            Ok(chatId)
        }
    }

    /// Captures the originating chat and shared delegates before any summary configuration or model wait.
    #[allow(non_snake_case)]
    pub fn insertSummary(&mut self, message: ChatMessage)
        -> impl std::future::Future<Output = bool> + 'static {
        let currentChatId = self.chatHistoryDelegate.currentChatIdFlow.value();
        let service = currentChatId.as_ref().and_then(|chatId| self.newEnhancedAiServiceForChat(chatId));
        let mut delegate = MessageCoordinationDelegate::forBackgroundWork(
            self.chatHistoryDelegate.clone_for_core(),
            self.messageProcessingDelegate.clone_for_core(),
        );
        async move { delegate.insertSummary(message, currentChatId, service).await }
    }

    /// Returns branch chats that were derived from the requested parent chat.
    pub fn getBranches(&self, parentChatId: String) -> impl std::future::Future<Output = Vec<operit_model::ChatHistory::ChatHistory>> + 'static {
        let history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.getBranches(parentChatId).await
        }
    }

    /// Captures manual compaction before releasing Holder for configuration, model and storage work.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn compactChat(&mut self, chatId: Option<String>) -> impl std::future::Future<Output = Result<bool, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let captured = async {
                let targetChatId = match chatId {
                    Some(id) if !id.trim().is_empty() => id,
                    _ => operation.chatHistoryDelegate.currentChatIdFlow.value().ok_or_else(|| "No chat is active".to_string())?,
                };
                let executionLease = ChatModelBindingService::beginExecution(
                    &operation.chatHistoryDelegate.chatHistoryManager, &targetChatId,
                ).await?;
                let service = operation.newEnhancedAiServiceForChat(&targetChatId);
                let coordinator = operation.messageCoordinationDelegate.as_ref()
                    .map(MessageCoordinationDelegate::clone_for_core);
                Ok::<_, String>((targetChatId, executionLease, service, coordinator))
            }.await;
            let (targetChatId, executionLease, service, coordinator) = captured?;
            let compacted = match (service, coordinator) {
                (Some(mut enhancedAiService), Some(mut delegate)) => delegate
                    .manuallySummarizeConversationForChat(
                        &mut enhancedAiService,
                        targetChatId,
                    )
                    .await,
                _ => Err("chat.summary.unavailable".to_string()),
            };
            executionLease.release().map_err(|error| error.to_string())?;
            compacted
        }
    }

    /// Updates whether a chat is locked against destructive changes.
    pub fn updateChatLocked(&mut self, chatId: String, locked: bool) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.updateChatLocked(chatId, locked).await;
        }
    }

    /// Updates whether a chat is pinned in chat history ordering.
    /// Updates native folder membership independently of plugin role bindings.
    pub fn updateChatGroups(&mut self, chatIds: Vec<String>, groupName: Option<String>) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.updateChatGroups(chatIds, groupName).await
        }
    }

    pub fn updateChatPinned(&mut self, chatId: String, pinned: bool) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.updateChatPinned(chatId, pinned).await;
        }
    }

    /// Promotes a child conversation to a root without changing its contents or bindings.
    pub fn promoteChatToRoot(&mut self, chatId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.promoteChatToRoot(chatId).await
        }
    }

    /// Reorders only real chat identifiers; all plugin grouping stays outside Core.
    pub fn updateChatOrder(
        &mut self,
        reorderedHistories: Vec<ChatHistoryListItem>,
        movedItem: ChatHistoryListItem,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history
                .updateChatOrder(reorderedHistories, movedItem).await
        }
    }

    /// Removes every message from the currently selected chat.
    pub fn clearCurrentChat(&mut self) -> impl std::future::Future<Output = ()> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let chatId = operation.chatHistoryDelegate.currentChatIdFlow.value();
            operation.chatHistoryDelegate.clearCurrentChat().await;
            if let Some(chatId) = chatId {
                if let Some(delegate) = operation.getTokenStatisticsDelegate() {
                    delegate.clearContextBreakdown(Some(chatId));
                }
            }
        }
    }

    /// Serializes all chat histories into a JSON archive string.
    #[allow(non_snake_case)]
    pub fn exportChatHistoriesToJson(&self) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history
                .chatHistoryManager
                .exportChatHistoriesToJson().await
                .map_err(|error| error.to_string())
        }
    }

    /// Imports chat histories from a JSON archive string.
    #[allow(non_snake_case)]
    pub fn importChatHistoriesFromJson(
        &mut self,
        jsonString: String,
    ) -> impl std::future::Future<Output = Result<ChatImportResult, String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            let result = history
                .chatHistoryManager
                .importChatHistoriesFromJson(jsonString).await
                .map_err(|error| error.to_string())?;
            Ok(result)
        }
    }

    /// Updates the stored title of a chat history.
    pub fn updateChatTitle(&mut self, chatId: String, title: String) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.updateChatTitle(chatId, title).await;
        }
    }

    /// Mounts a selected folder and propagates path validation and persistence errors.
    #[allow(non_snake_case)]
    pub fn bindChatToWorkspace(&mut self, chatId: String, workspace: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move { history.bindChatToFolderPath(chatId, workspace).await.map(|_| ()) }
    }

    /// Removes the selected folder from the chat's shared workspace.
    #[allow(non_snake_case)]
    pub fn unmountChatWorkspaceFolder(
        &mut self,
        chatId: String,
        folderName: String,
        folderPath: String,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history
                .unmountWorkspaceFolder(chatId, folderName, folderPath).await
        }
    }

    /// Looks up the selected workspace without requiring a bound conversation.
    async fn selectedWorkspace(&self, workspaceId: &str) -> Result<operit_model::Workspace::Workspace, String> {
        self.chatHistoryDelegate.chatHistoryManager.getWorkspace(workspaceId).await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Workspace does not exist: {workspaceId}"))
    }

    /// Adds a picker selection without replacing a different folder with the same name.
    pub fn mountWorkspaceFolder(
        &mut self,
        workspaceId: String,
        source: String,
    ) -> impl std::future::Future<Output = Result<operit_model::Workspace::Workspace, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let workspace = operation.selectedWorkspace(&workspaceId).await?;
            let folder = operation.chatHistoryDelegate.resolveWorkspaceFolder(source, None).await?;
            if workspace.folders.iter().any(|item| item.path == folder.path) {
                return Ok(workspace);
            }
            if workspace.folderByName(&folder.name).is_some() {
                return Err(format!("Workspace folder name is already mounted: {}", folder.name));
            }
            let updated = operation.chatHistoryDelegate.chatHistoryManager.addWorkspaceFolder(workspaceId, folder).await
                .map_err(|error| error.to_string())?;
            operation.chatHistoryDelegate.notifyWorkspaceFoldersChanged(&updated.id).await?;
            Ok(updated)
        }
    }

    /// Removes a workspace mount while retaining the underlying files.
    pub fn unmountWorkspaceFolder(
        &mut self,
        workspaceId: String,
        folderName: String,
        folderPath: String,
    ) -> impl std::future::Future<Output = Result<operit_model::Workspace::Workspace, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let workspace = operation.selectedWorkspace(&workspaceId).await?;
            operation.chatHistoryDelegate.detachWorkspaceFolder(workspace, folderName, folderPath).await
        }
    }

    /// Moves a chat to an existing workspace without changing mounted folders.
    #[allow(non_snake_case)]
    pub fn moveChatToWorkspace(
        &mut self,
        chatId: String,
        workspaceId: String,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            let workspaceId = workspaceId.trim().to_string();
            if workspaceId.is_empty() {
                return Err("workspace id is required".to_string());
            }
            history
                .chatHistoryManager
                .loadChatHistory(chatId.clone()).await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
            history
                .chatHistoryManager
                .getWorkspace(&workspaceId).await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("workspace does not exist: {workspaceId}"))?;
            history
                .chatHistoryManager
                .updateChatWorkspaceId(chatId.clone(), Some(workspaceId)).await
                .map_err(|error| error.to_string())?;
            history.notifyChatWorkspaceChanged(&chatId).await;
            Ok(())
        }
    }

    /// Creates the default workspace directory for a chat and returns its path.
    #[allow(non_snake_case)]
    pub fn createAndGetDefaultWorkspace(
        &mut self,
        chatId: String,
        projectType: Option<String>,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        WorkspaceUtils::createAndGetDefaultWorkspace(self.runtimeStorageHost(), chatId, projectType)
    }

    /// Registers one named workspace with a shared area and an identity-local project area.
    #[allow(non_snake_case)]
    pub fn createAndBindWorkspace(
        &mut self,
        chatId: String,
        name: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let storage = self.runtimeStorageHost();
        let filesystem = self.filesystem.clone();
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            let inventory = WorkspaceUtils::workspaceSyncStore(storage.clone()).inventory().await;
            let name = name.trim().to_owned();
            let manager = &history.chatHistoryManager;
            manager.loadChatHistory(chatId.clone()).await.map_err(|error| error.to_string())?
                .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
            if manager.listWorkspaces().await.map_err(|error| error.to_string())?
                .iter().any(|workspace| workspace.name.eq_ignore_ascii_case(&name)) {
                return Err(format!("Workspace already exists: {name}"));
            }
            for shared in [true, false] { Self::requireMissingWorkspaceDirectory(&filesystem, &name, shared)?; }
            let workspacePath = Self::createWorkspaceDirectory(&inventory, &filesystem, storage.clone(), &name, true).await?;
            let localPath = Self::createWorkspaceDirectory(&inventory, &filesystem, storage.clone(), &name, false).await?;
            let workspace = history
                .chatHistoryManager
                .createWorkspace(
                    name.clone(),
                    vec![
                        operit_model::Workspace::WorkspaceFolder { name: name.clone(), path: workspacePath.clone() },
                        operit_model::Workspace::WorkspaceFolder { name: format!("{name}（非共享）"), path: localPath },
                    ],
                ).await
                .map_err(|error| error.to_string())?;
            history
                .chatHistoryManager
                .updateChatWorkspaceId(chatId.clone(), Some(workspace.id)).await
                .map_err(|error| error.to_string())?;
            history.notifyChatWorkspaceChanged(&chatId).await;
            Ok(workspacePath)
        }
    }

    /// Restores only the missing internal area, always using the registered workspace name.
    pub fn createAndMountWorkspaceFolder(
        &mut self,
        chatId: String,
        shared: bool,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let storage = self.runtimeStorageHost();
        let filesystem = self.filesystem.clone();
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            let inventory = WorkspaceUtils::workspaceSyncStore(storage.clone()).inventory().await;
            let workspace = history.chatHistoryManager.getWorkspaceForChat(&chatId).await
                .map_err(|error| error.to_string())?.ok_or("No workspace is bound")?;
            if workspace.folders.iter().any(|folder| VfsPath::workspaceFolderSharing(&folder.path) == Some(shared)) {
                return Err("This workspace already has this internal folder type".into());
            }
            let alias = if shared { workspace.name.clone() } else { format!("{}（非共享）", workspace.name) };
            if workspace.folders.iter().any(|folder| folder.name == alias) {
                return Err(format!("Workspace folder name is already mounted: {alias}"));
            }
            let path = Self::workspaceDirectoryPath(&workspace.name, shared)?;
            let existing = filesystem.fileExists(&path)?;
            if existing.exists && !existing.isDirectory {
                return Err(format!("Internal workspace path is not a directory: {path}"));
            }
            if existing.exists {
                // Reattaching an explicitly requested existing internal area preserves its files.
                let claimed = history.chatHistoryManager.listWorkspaces().await.map_err(|error| error.to_string())?
                    .iter().any(|other| other.id != workspace.id && other.folders.iter().any(|folder| folder.path == path));
                if claimed { return Err("Internal folder belongs to another workspace".into()); }
            } else { Self::createWorkspaceDirectory(&inventory, &filesystem, storage.clone(), &workspace.name, shared).await?; }
            history.bindChatToNamedFolderPath(chatId, path, Some(alias)).await.map(|_| ())
        }
    }

    /// Offers only the internal storage scopes absent from the registered workspace.
    pub fn missingInternalWorkspaceFolders(&self, chatId: String) -> impl std::future::Future<Output = Result<Vec<bool>, String>> + 'static {
        let history = self.chatHistoryDelegate.clone_for_core();
        async move {
            let workspace = history.chatHistoryManager.getWorkspaceForChat(&chatId).await
                .map_err(|error| error.to_string())?.ok_or("No workspace is bound")?;
            Ok([true, false].into_iter().filter(|shared| !workspace.folders.iter()
                .any(|folder| VfsPath::workspaceFolderSharing(&folder.path) == Some(*shared))).collect())
        }
    }

    /// Derives the single named location in the selected internal storage scope.
    fn workspaceDirectoryPath(name: &str, shared: bool) -> Result<String, String> {
        let name = name.trim();
        VfsPath::workspacePath(name)?;
        if !operit_host_api::PortableFilePath::isPortableFileName(name) {
            return Err(format!("Invalid workspace directory name: {name}"));
        }
        Ok(if shared {
            VfsPath::workspacePath(name)?
        } else {
            format!("{}/{name}", operit_util::RuntimeStorageLayout::VFS_LOCAL_WORKSPACES_ROOT)
        })
    }

    /// Refuses a duplicate storage name before creating either workspace area.
    fn requireMissingWorkspaceDirectory(filesystem: &VisualFileSystem, name: &str, shared: bool) -> Result<String, String> {
        let path = Self::workspaceDirectoryPath(name, shared)?;
        if filesystem.fileExists(&path)?.exists {
            return Err(format!("Workspace folder already exists: {name}"));
        }
        Ok(path)
    }

    /// Creates a named internal directory after checking its storage namespace.
    async fn createWorkspaceDirectory(
        inventory: &operit_store::WorkspaceFileSyncStore::WorkspaceInventory,
        filesystem: &VisualFileSystem, storage: Arc<dyn operit_host_api::RuntimeStorageHost>,
        name: &str, shared: bool,
    ) -> Result<String, String> {
        let path = Self::requireMissingWorkspaceDirectory(filesystem, name, shared)?;
        if shared {
            return WorkspaceUtils::createTrackedWorkspace(inventory, storage, name.into(), Some("blank".into())).await;
        }
        filesystem.makeDirectory(&path, true)?;
        Ok(path)
    }

    /// Deletes a workspace's shared default area and bindings while preserving chats and mounted files.
    #[allow(non_snake_case)]
    pub fn deleteWorkspace(&mut self, workspaceId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let storage = self.runtimeStorageHost();
        let filesystem = self.filesystem.clone();
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            let inventory = WorkspaceUtils::workspaceSyncStore(storage.clone()).inventory().await;
            let manager = &history.chatHistoryManager;
            let workspace = manager
                .getWorkspace(&workspaceId).await
                .map_err(|error| error.to_string())?;
            let chats = manager
                .loadChatHistories().await
                .map_err(|error| error.to_string())?
                .into_iter()
                .filter(|chat| chat.workspaceId.as_deref() == Some(workspaceId.as_str()))
                .collect::<Vec<_>>();
            if let Some(workspace) = workspace {
                let others = manager
                    .listWorkspaces().await
                    .map_err(|error| error.to_string())?
                    .into_iter()
                    .filter(|other| other.id != workspaceId)
                    .collect::<Vec<_>>();
                WorkspaceUtils::deleteWorkspaceFiles(&inventory, storage.clone(), &filesystem, &workspace, &others).await?;
            } else if chats.is_empty() {
                return Err(format!("workspace does not exist: {workspaceId}"));
            }
            // Missing records still leave chat bindings to clear, but no known folder ownership.
            for chat in chats {
                manager
                    .updateChatWorkspaceId(chat.id.clone(), None).await
                    .map_err(|error| error.to_string())?;
                history
                    .notifyChatWorkspaceChanged(&chat.id).await;
            }
            manager
                .deleteWorkspace(workspaceId).await
                .map_err(|error| error.to_string())
        }
    }

    /// Returns the VFS path without a node qualification for filesystem operations.
    fn folderLocalPath(address: &str) -> &str {
        VfsPath::splitNodePath(address)
            .map(|(_, path)| path)
            .unwrap_or(address)
    }

    /// Clears workspace bindings from every chat without touching workspace files or records.
    async fn clearWorkspaceChatBindings(&self, workspaceId: &str) -> Result<(), String> {
        let manager = &self.chatHistoryDelegate.chatHistoryManager;
        let chats = manager
            .loadChatHistories().await
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|chat| chat.workspaceId.as_deref() == Some(workspaceId))
            .collect::<Vec<_>>();
        for chat in chats {
            manager
                .updateChatWorkspaceId(chat.id.clone(), None).await
                .map_err(|error| error.to_string())?;
            self.chatHistoryDelegate
                .notifyChatWorkspaceChanged(&chat.id).await;
        }
        Ok(())
    }

    /// Creates a named workspace rooted at a user-selected local folder and binds the chat.
    #[allow(non_snake_case)]
    pub fn createAndBindWorkspaceFromFolder(
        &mut self,
        chatId: String,
        name: String,
        source: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let operation = self.captureOperation();
        async move {
            let name = name.trim().to_owned();
            if name.is_empty() {
                return Err("Workspace name is required".to_string());
            }
            let manager = &operation.chatHistoryDelegate.chatHistoryManager;
            manager.loadChatHistory(chatId.clone()).await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
            if manager.listWorkspaces().await
                .map_err(|error| error.to_string())?
                .iter()
                .any(|workspace| workspace.name.eq_ignore_ascii_case(&name)) {
                return Err(format!("Workspace already exists: {name}"));
            }
            let folder = operation.chatHistoryDelegate.resolveWorkspaceFolder(source, None).await?;
            // Mirror built-in workspace creation: add the blank `.operit/config.json`
            // when absent, without overwriting a folder's existing project config.
            let localFolderPath = Self::folderLocalPath(&folder.path);
            let configPath = VfsPath::joinVfsPath(localFolderPath, ".operit/config.json")?;
            if !operation.filesystem.fileExists(&configPath)?.exists {
                let operitDir = VfsPath::joinVfsPath(localFolderPath, ".operit")?;
                if !operation.filesystem.fileExists(&operitDir)?.exists {
                    operation.filesystem.makeDirectory(&operitDir, true)?;
                }
                if let Ok(config) = WorkspaceUtils::blankProjectConfigJson() {
                    let _ = operation.filesystem.writeFile(&configPath, &config, false);
                }
            }
            let workspace = manager.createWorkspace(
                name.clone(),
                vec![operit_model::Workspace::WorkspaceFolder {
                    name,
                    path: folder.path.clone(),
                }],
            ).await.map_err(|error| error.to_string())?;
            manager
                .updateChatWorkspaceId(chatId.clone(), Some(workspace.id)).await
                .map_err(|error| error.to_string())?;
            operation.chatHistoryDelegate.notifyChatWorkspaceChanged(&chatId).await;
            Ok(folder.path)
        }
    }

    /// Clears workspace contents while preserving the `.operit` directory created with the workspace.
    #[allow(non_snake_case)]
    pub fn resetWorkspace(
        &mut self,
        workspaceId: String,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let operation = self.captureOperation();
        async move {
            let manager = &operation.chatHistoryDelegate.chatHistoryManager;
            let workspace = operation.selectedWorkspace(&workspaceId).await?;
            let others = manager.listWorkspaces().await
                .map_err(|error| error.to_string())?
                .into_iter()
                .filter(|other| other.id != workspaceId)
                .collect::<Vec<_>>();
            let overlaps = |left: &str, right: &str| {
                left == right
                    || left.starts_with(&format!("{right}/"))
                    || right.starts_with(&format!("{left}/"))
            };
            let mut visited = std::collections::BTreeSet::new();
            for folder in &workspace.folders {
                if !visited.insert(folder.path.clone()) {
                    continue;
                }
                if others.iter().any(|other| other.folders.iter()
                    .any(|candidate| overlaps(&folder.path, &candidate.path))) {
                    continue;
                }
                let localFolderPath = Self::folderLocalPath(&folder.path);
                for entry in operation.filesystem.listFiles(localFolderPath)? {
                    if entry.name == ".operit" {
                        continue;
                    }
                    let path = VfsPath::joinVfsPath(localFolderPath, &entry.name)?;
                    operation.filesystem.deleteFile(&path, entry.isDirectory)?;
                }
            }
            operation.chatHistoryDelegate.notifyWorkspaceFoldersChanged(&workspaceId).await
        }
    }

    /// Detaches every chat from a workspace while keeping its record, folders and files.
    #[allow(non_snake_case)]
    pub fn unbindWorkspace(
        &mut self,
        workspaceId: String,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let operation = self.captureOperation();
        async move {
            operation.chatHistoryDelegate.chatHistoryManager
                .getWorkspace(&workspaceId).await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("workspace does not exist: {workspaceId}"))?;
            operation.clearWorkspaceChatBindings(&workspaceId).await
        }
    }

    /// Removes the Operit workspace tag: detaches chats, deletes the workspace record
    /// and clears the generated `.operit` config from app-owned internal folders.
    #[allow(non_snake_case)]
    pub fn removeWorkspaceTag(
        &mut self,
        workspaceId: String,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let operation = self.captureOperation();
        async move {
            let manager = &operation.chatHistoryDelegate.chatHistoryManager;
            let workspace = manager.getWorkspace(&workspaceId).await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("workspace does not exist: {workspaceId}"))?;
            let others = manager.listWorkspaces().await
                .map_err(|error| error.to_string())?
                .into_iter()
                .filter(|other| other.id != workspaceId)
                .collect::<Vec<_>>();
            operation.clearWorkspaceChatBindings(&workspaceId).await?;
            manager.deleteWorkspace(workspaceId.clone()).await
                .map_err(|error| error.to_string())?;
            let blankConfig = WorkspaceUtils::blankProjectConfigJson()?;
            for folder in &workspace.folders {
                let localFolderPath = Self::folderLocalPath(&folder.path);
                if VfsPath::workspaceFolderSharing(localFolderPath) != Some(true) {
                    continue;
                }
                if others.iter().any(|other| other.folders.iter()
                    .any(|candidate| candidate.path == folder.path)) {
                    continue;
                }
                let configPath = VfsPath::joinVfsPath(localFolderPath, ".operit/config.json")?;
                if operation.filesystem.fileExists(&configPath)?.exists
                    && operation.filesystem.readFile(&configPath).ok().as_deref()
                        == Some(blankConfig.as_str())
                {
                    let _ = operation.filesystem.deleteFile(&configPath, false);
                    let operitDir = VfsPath::joinVfsPath(localFolderPath, ".operit")?;
                    if operation.filesystem.listFiles(&operitDir)
                        .map(|entries| entries.is_empty())
                        .unwrap_or(false) {
                        let _ = operation.filesystem.deleteFile(&operitDir, false);
                    }
                }
            }
            Ok(())
        }
    }

    /// Removes the workspace binding from a chat without deleting workspace files.
    #[allow(non_snake_case)]
    pub fn unbindChatFromWorkspace(&mut self, chatId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.unbindChatFromWorkspace(chatId).await
        }
    }

    /// Renames the workspace binding and chat title together.
    #[allow(non_snake_case)]
    pub fn renameWorkspaceAndChat(
        &mut self,
        chatId: String,
        newWorkspace: String,
        newTitle: String,
    ) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            let newWorkspace = VfsPath::normalizeWorkspaceBindingPath(&newWorkspace).expect(
                "ChatServiceCore.renameWorkspaceAndChat requires a workspace path that maps to VFS",
            );
            history
                .renameWorkspaceAndChat(chatId, newWorkspace, newTitle).await;
        }
    }

    /// Shows file changes that would be applied when rewinding before one message timestamp.
    /// Returns `None` when the snapshot for that message is no longer retained.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn previewWorkspaceChangesForMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
    ) -> impl std::future::Future<Output = Result<Option<Vec<WorkspaceFileChange>>, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            async {
                let Some((chatId, workspacePath)) =
                    operation.resolveWorkspaceRewindTarget(chatId, messageTimestamp).await?
                else {
                    return Ok(Some(Vec::new()));
                };
                Ok(WorkspaceBackupManager::getInstance(operation.runtimeToolHandler().getContext())
                    .previewChangesForMessage(workspacePath, messageTimestamp, Some(chatId)))
            }.await
        }
    }

    /// Restores the bound workspace to the snapshot before one message timestamp.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn rewindWorkspaceForMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
    ) -> impl std::future::Future<Output = Result<bool, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            async {
                Ok(!matches!(
                    operation.rewindWorkspaceForMessageTimestamp(chatId, messageTimestamp).await?,
                    WorkspaceRewindOutcome::Unavailable
                ))
            }.await
        }
    }

    /// Restores the bound workspace before one timestamp without crossing route again.
    #[allow(non_snake_case)]
    async fn rewindWorkspaceForMessageTimestamp(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
    ) -> Result<WorkspaceRewindOutcome, String> {
        let Some((chatId, workspacePath)) =
            self.resolveWorkspaceRewindTarget(chatId, messageTimestamp).await?
        else {
            return Ok(WorkspaceRewindOutcome::NoRestoreNeeded);
        };
        Ok(WorkspaceBackupManager::getInstance(self.runtimeToolHandler().getContext())
            .restoreWorkspaceForMessage(workspacePath, messageTimestamp, Some(chatId)))
    }

    /// Captures shared state so plugin cancellation can reenter Core after Holder is released.
    fn captureHistoryTruncate(
        &self, chatId: String, messageTimestamp: i64,
    ) -> impl std::future::Future<Output = Result<ChatMessage, String>> + 'static {
        let operation = self.captureOperation();
        async move {

            let target = operation.chatHistoryDelegate.chatHistoryManager
                .loadChatMessageVariant(&chatId, messageTimestamp, 0).await
                .map_err(|error| error.to_string())
                .and_then(|message| {
                    if message.sender != "user" {
                        return Err("History truncation requires an existing user message".to_string());
                    }
                    Ok(message)
                });
            let workspace = operation.resolveWorkspaceRewindTarget(chatId.clone(), messageTimestamp).await;
            let toolHandler = operation.runtimeToolHandler();
            let context = toolHandler.getContext();
            let mut history = operation.chatHistoryDelegate.clone_for_core();
            let mut processing = operation.messageProcessingDelegate.clone_for_core();
                let target = target?;
                let workspace = workspace?;
                crate::plugins::toolpkg::ToolPkgChatLifecycleHookBridge::ToolPkgChatLifecycleHookBridge::dispatchBeforeHistoryTruncate(&toolHandler, &chatId, messageTimestamp).await?;
                processing.cancelMessageForDestructiveMutation(chatId.clone()).await?;
                if let Some((workspaceChatId, workspacePath)) = workspace {
                    // An unavailable file snapshot must not block undo or edit-and-resend.
                    WorkspaceBackupManager::getInstance(context)
                        .restoreWorkspaceForMessage(workspacePath, messageTimestamp, Some(workspaceChatId));
                }
                history.truncateChatHistoryForChat(chatId, Some(messageTimestamp)).await?;
                Ok(target)
        }
    }

    /// Rolls back history after disposing prior work outside the chat runtime Holder lock.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn rollbackToMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
    ) -> impl std::future::Future<Output = Result<Option<String>, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let pending = operation.captureHistoryTruncate(chatId, messageTimestamp);
            let message = pending.await?;
            Ok(Some(stripXmlLikeTags(&message.displayText())))
        }
    }

    /// Rewinds and resends through captured native state without retaining Holder across plugin calls.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn rewindAndResendMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
        editedContent: String,
    ) -> impl std::future::Future<Output = Result<bool, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            let pending = operation.captureHistoryTruncate(chatId.clone(), messageTimestamp);
            let starter = operation.captureUserMessageStarter(Some(chatId), &ChatTurnOptions::default(), None).await;
            let starter = starter?;
            pending.await?;
            starter.start(PromptFunctionType::CHAT, None, editedContent,
                None, None, None, Vec::new(), None, ChatTurnOptions::default(), None).await?;
            Ok(true)
        }
    }

    /// Regenerates an explicit chat message with owned shared delegates outside Holder.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn regenerateSingleAiMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let captured = (|| {
            let service = self.newEnhancedAiServiceForChat(&chatId)
                .ok_or_else(|| "EnhancedAIService is not initialized".to_string())?;
            let mut delegate = self.messageCoordinationDelegate.as_ref()
                .ok_or_else(|| "MessageCoordinationDelegate is not initialized".to_string())?
                .clone_for_core();
            delegate.chatHistoryDelegate = self.chatHistoryDelegate.clone_for_core();
            delegate.messageProcessingDelegate = self.messageProcessingDelegate.clone_for_core();
            Ok::<_, String>((service, delegate))
        })();
        async move {
            let (mut service, mut delegate) = captured?;
            delegate.regenerateSingleAiMessage(&mut service, chatId, messageTimestamp).await?;
            delegate.chatHistoryDelegate.syncTokenStatisticsForCurrentChat(&mut delegate.tokenStatisticsDelegate);
            Ok(())
        }
    }

    #[allow(non_snake_case)]
    /// Resolves the workspace rewind boundary for one explicit message timestamp.
    async fn resolveWorkspaceRewindTarget(
        &self,
        chatId: String,
        messageTimestamp: i64,
    ) -> Result<Option<(String, String)>, String> {
        let manager = &self.chatHistoryDelegate.chatHistoryManager;
        manager.loadChatMessageVariant(&chatId, messageTimestamp, 0).await
            .map_err(|error| error.to_string())?;
        let chat = manager.loadChatHistory(chatId.clone()).await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
        Ok(self.chatHistoryDelegate.primaryWorkspacePathForChat(&chat).await
            .filter(|value| !value.trim().is_empty())
            .map(|workspacePath| (chatId, workspacePath)))
    }

    /// Clears the token counters associated with the current chat service.
    pub fn resetTokenStatistics(&mut self) -> impl std::future::Future<Output = ()> + 'static {
        let mut operation = self.captureOperation();
        async move {
            if let Err(error) = UsageStatisticsStore::new(operation.runtimeStorageHost(), operation.runtimeSqliteHost())
                .clearUsageStatistics(operit_model::ProviderQuota::UsageResetScope::LOCAL_ONLY).await
            {
                AppLogger::e(
                    "TokenStatistics",
                    &format!("failed to clear token ledger: {error}"),
                );
                return;
            }
            let service = operation.enhancedAiService.as_mut();
            if let Some(delegate) = operation.messageCoordinationDelegate.as_mut() {
                delegate
                    .tokenStatisticsDelegate
                    .resetTokenStatistics(service);
            }
        }
    }

    /// Recomputes cumulative token statistics for the current chat and service.
    pub fn updateCumulativeStatistics(&mut self) {
        let chatId = self.chatHistoryDelegate.currentChatIdFlow.value();
        let service = self.enhancedAiService.as_ref();
        if let Some(delegate) = self.messageCoordinationDelegate.as_mut() {
            delegate
                .tokenStatisticsDelegate
                .updateCumulativeStatistics(chatId, service);
        }
    }

    /// Prepares an attachment without retaining a borrow of the chat core or its holder.
    pub fn handleAttachment(&mut self, _filePath: String) -> impl std::future::Future<Output = ()> + 'static {
        let mut task = ChatAttachmentTask::new(self);
        Box::pin(async move { task.handleAttachment(_filePath).await })
    }

    /// Creates a VFS instance for chat workspace attachment reads.
    #[allow(non_snake_case)]
    fn vfsForWorkspace(&self) -> Result<VisualFileSystem, String> {
        self.runtimeToolHandler().getContext().vfs()
    }

    /// Requires a real chat before allocating any persistent attachment files.
    #[allow(non_snake_case)]
    async fn attachmentChatId(&self) -> Result<String, String> {
        let chatId = self.chatHistoryDelegate.currentChatIdFlow.value()
            .ok_or("File attachments require a selected chat")?;
        self.chatHistoryDelegate.requireChatExists(&chatId).await?;
        Ok(chatId)
    }

    /// Registers an attachment already committed to this chat's final attachment directory.
    pub fn attachUploadedFile(
        &mut self,
        attachment: AttachmentInfo,
        expectedChatId: Option<String>,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            if operation.chatHistoryDelegate.currentChatIdFlow.value() != expectedChatId {
                return Err("Chat changed while uploading the attachment".to_string());
            }
            super::AttachmentTransferManager::validateAttachmentFileName(&attachment.fileName)?;
            let chatId = operation.attachmentChatId().await?;
            if attachment.nodeId != localAttachmentNodeId(operation.runtimeStorageHost())
                || !attachment.content.is_empty()
            {
                return Err("Uploaded attachment does not belong to this runtime".to_string());
            }
            let stored = operation
                .filesystem
                .fileExists(&attachment.filePath)
                .map_err(|error| error.to_string())?;
            if !stored.exists || stored.isDirectory || stored.size != attachment.fileSize {
                return Err(
                    "Uploaded attachment is missing or has an unexpected byte length".to_string(),
                );
            }
            let attachmentStorage = operation.runtimeStorageHost();
            let attachmentSqlite = operation.runtimeSqliteHost();
            if !super::AttachmentTransferManager::isSelectedAttachment(
                &attachmentStorage,
                &attachmentSqlite,
                &attachment,
                &chatId,
            ).await? {
                return Err("Attachment must be imported into the current chat file directory before registration".into());
            }
            let resolved = operation.vfsForWorkspace()?.resolveResourcePath(None, &attachment.fileToolPath())?;
            if resolved != attachment.filePath {
                return Err("Attachment VFS locator does not match its stored file".into());
            }
            let mut added = false;
            operation.attachments.update(|attachments| {
                added = false;
                if !attachments.iter().any(|item| item.filePath == attachment.filePath) {
                    attachments.push(attachment.clone());
                    added = true;
                }
            });
            if added {
                operation.messageProcessingDelegate.showToast(format!("已添加附件: {}", attachment.fileName));
            }
            Ok(())
        }
    }

    /// Removes one attachment by its stored file path.
    pub fn removeAttachment(&mut self, _filePath: String) {
        self.attachments.update(|attachments| {
            attachments.retain(|attachment| attachment.filePath != _filePath);
        });
    }

    /// Removes every pending attachment from the chat input.
    pub fn clearAttachments(&mut self) {
        self.attachments.update(|attachments| attachments.clear());
    }

    /// Returns chat ids that currently have active streaming turns.
    pub fn activeStreamingChatIds(&self) -> Vec<String> {
        self.messageProcessingDelegate
            .activeStreamingChatIdsFlow()
            .value()
            .into_iter()
            .collect()
    }

    /// Returns the state flow of chat ids that currently have active streaming turns.
    pub fn activeStreamingChatIdsFlow(&self) -> StateFlow<std::collections::HashSet<String>> {
        self.messageProcessingDelegate.activeStreamingChatIdsFlow()
    }

    /// Reports this node's drawer activity without exposing error text or tool arguments.
    #[operit_route_macros::operit_core_route(target = targetNodeId, permission = "target:runtime.execute")]
    pub fn nodeChatActivityFlow(&self, targetNodeId: Option<String>) -> StateFlow<HashMap<String, String>> {
        let _ = targetNodeId;
        let approvals = crate::services::RuntimeHostInteractionService::pendingApprovalChatIdsFlow(
            &self.runtimeToolHandler().getContext().ownerInteractionScope,
        );
        combine2(&self.messageProcessingDelegate.executionStateByChatIdFlow(), &approvals, |states, pending| {
            let mut activity = HashMap::new();
            for (id, state) in states {
                if id == "__DEFAULT_CHAT__" { continue; }
                if state.isLoading {
                    activity.insert(id, "running".to_string());
                } else if matches!(state.inputProcessingState, InputProcessingState::Error { .. }) {
                    activity.insert(id, "failed".to_string());
                }
            }
            for id in pending {
                activity.insert(id, "approval".to_string());
            }
            activity
        })
    }

    /// Returns the state flow of processing states keyed by chat id.
    pub fn inputProcessingStateByChatIdFlow(
        &self,
    ) -> StateFlow<std::collections::HashMap<String, InputProcessingState>> {
        self.messageProcessingDelegate
            .inputProcessingStateByChatIdFlow()
    }

    /// Returns transient toast messages emitted by chat input actions.
    #[allow(non_snake_case)]
    pub fn toastEventFlow(&self) -> StateFlow<Option<String>> {
        self.messageProcessingDelegate.toastEventFlow()
    }

    /// Clears the current transient toast event after the UI has consumed it.
    #[allow(non_snake_case)]
    pub fn clearToastEvent(&mut self) {
        self.messageProcessingDelegate.clearToastEvent();
    }

    /// Returns the processing state for the currently selected chat.
    #[allow(non_snake_case)]
    pub fn currentChatInputProcessingState(&self) -> InputProcessingState {
        let Some(chatId) = self.chatHistoryDelegate.currentChatIdFlow().value() else {
            return InputProcessingState::Idle;
        };
        match self
            .messageProcessingDelegate
            .inputProcessingStateByChatIdFlow()
            .value()
            .get(&chatId)
            .cloned()
        {
            Some(state) => state,
            None => InputProcessingState::Idle,
        }
    }

    /// Returns whether the currently selected chat is actively streaming.
    #[allow(non_snake_case)]
    pub fn currentChatIsLoading(&self) -> bool {
        let Some(chatId) = self.chatHistoryDelegate.currentChatIdFlow().value() else {
            return false;
        };
        self.messageProcessingDelegate.isChatLoading(chatId)
    }

    /// Returns whether older messages exist beyond the current display window.
    #[allow(non_snake_case)]
    pub fn hasOlderDisplayHistory(&self) -> bool {
        self.chatHistoryDelegate.displayWindowStateFlow().value().hasOlderDisplayHistory
    }

    /// Returns whether newer messages exist beyond the current display window.
    #[allow(non_snake_case)]
    pub fn hasNewerDisplayHistory(&self) -> bool {
        self.chatHistoryDelegate.displayWindowStateFlow().value().hasNewerDisplayHistory
    }

    /// Returns whether the display-window loader is currently fetching messages.
    #[allow(non_snake_case)]
    pub fn isLoadingDisplayWindow(&self) -> bool {
        self.chatHistoryDelegate.displayWindowStateFlow().value().isLoadingDisplayWindow
    }

    /// Returns tool invocation counts for the current turn keyed by chat id.
    pub fn currentTurnToolInvocationCountByChatId(
        &self,
    ) -> &std::collections::HashMap<String, i32> {
        &self
            .messageProcessingDelegate
            .currentTurnToolInvocationCountByChatId
    }

    /// Returns the state flow of tool invocation counts keyed by chat id.
    pub fn currentTurnToolInvocationCountByChatIdFlow(
        &self,
    ) -> StateFlow<std::collections::HashMap<String, i32>> {
        self.messageProcessingDelegate
            .currentTurnToolInvocationCountByChatIdFlow()
    }

    /// Returns the in-memory messages for the current chat.
    pub fn chatHistory(&self) -> impl std::future::Future<Output = Vec<ChatMessage>> + 'static {
        let history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.currentChatMessagesSnapshot().await
        }
    }

    /// Returns the state flow of the currently selected chat id.
    #[allow(non_snake_case)]
    pub fn currentChatIdFlow(&mut self) -> impl std::future::Future<Output = Result<StateFlow<Option<String>>, String>> + 'static {
        let mut operation = self.captureOperation();
        async move {
            async {
                operation.initializeChatHistory().await?;
                Ok(operation.chatHistoryDelegate.currentChatIdFlow())
            }.await
        }
    }

    /// Returns a current snapshot of all persisted chat histories.
    pub fn chatHistories(&self) -> Vec<operit_model::ChatHistory::ChatHistory> {
        self.chatHistoryDelegate.chatHistoriesFlow().value()
    }

    /// Returns the state flow of all persisted chat histories.
    #[allow(non_snake_case)]
    pub fn chatHistoriesFlow(&self) -> StateFlow<Vec<operit_model::ChatHistory::ChatHistory>> {
        self.chatHistoryDelegate.chatHistoriesFlow()
    }

    /// Returns chat history list items prepared for grouped history UI.
    #[allow(non_snake_case)]
    pub fn chatHistoryListItemsFlow(&self) -> StateFlow<Vec<ChatHistoryListItem>> {
        self.chatHistoryDelegate.chatHistoryListItemsFlow()
    }

    /// Lists conversation metadata at the executor of the requesting chat.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn routedChatListFlow(&self, chatId: String) -> impl std::future::Future<Output = StateFlow<Vec<ChatHistoryListItem>>> + 'static {
        std::future::ready((|| {
            let _ = chatId;
            self.chatHistoryDelegate
                .chatHistoryListItemsFlow()
                .map(crate::services::core::EdgeChatProjection::compactEdgeHistories)
        })())
    }

    /// Creates a conversation from a real routed source without altering another device's current chat.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn createRoutedChat(
        &mut self,
        chatId: String,
        input: Option<serde_json::Value>,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        self.createNewChat(false, Some(chatId), None, None, input)
    }

    /// Returns messages from the Core selected by Binding for one explicit chat.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatMessagesFlow(&self, chatId: String) -> impl std::future::Future<Output = StateFlow<Vec<ChatMessage>>> + 'static {
        let operation = self.captureOperation();
        async move {
            async {
                let source = operation.localChatMessagesFlow(chatId.clone()).await;
                operation.chatHistoryDelegate.withSummaryPreview(chatId, source)
            }.await
        }
    }

    /// Watches one bounded display window, addressed by an optional history cursor.
    /// Paging uses the message index; it never transfers complete history or tool payloads.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatMessagesWindowFlow(&self, chatId: String, beforeTimestamp: Option<i64>, beforeTextOffset: Option<u32>, textBytes: u32, textLines: u32) -> impl std::future::Future<Output = StateFlow<operit_edge_contract::chat_display::ChatDisplayWindow>> + 'static {
        let operation = self.captureOperation();
        async move {
            let manager = operation.chatHistoryDelegate.chatHistoryManager.clone();
            let live = operation.localChatMessagesFlow(chatId.clone()).await;
            if let Some(timestamp) = beforeTimestamp {
                mapChatStorageFlow(&live, move |_| {
                    let manager = manager.clone();
                    let chatId = chatId.clone();
                    async move {
                        let mut page = match manager.loadChatMessagesDescUpTo(chatId, timestamp, 14).await {
                            Ok(page) => page,
                            Err(error) => return operit_edge_contract::chat_display::ChatDisplayWindow {
                                messages: Vec::new(), older: None, error: Some(error.to_string()),
                            },
                        };
                        page.reverse();
                        crate::services::core::EdgeChatProjection::chatMessageWindow(page, beforeTimestamp, beforeTextOffset, textBytes, textLines)
                    }
                }).await
            } else {
                live.map(move |messages| crate::services::core::EdgeChatProjection::chatMessageWindow(
                    messages, beforeTimestamp, beforeTextOffset, textBytes, textLines,
                ))
            }
        }
    }

    /// Authorizes image access before generic media processing. Display limits belong to callers.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatImagePreviewChunk(
        &self,
        chatId: String,
        imageId: String,
        offset: u32,
        width: u32,
        height: u32,
        format: String,
        chunkSize: u32,
    ) -> impl std::future::Future<Output = Result<CoreValue, String>> + 'static {
        let operation = self.captureOperation();
        async move {
            let messages = operation.localChatMessagesFlow(chatId).await.value();
            use crate::services::media::images::{self, PixelFormat, PreviewOptions};
            authorizeChatImage(&messages, &imageId)?;
            let pixel_format = match format.as_str() {
                "rgb565le" => PixelFormat::Rgb565Le,
                _ => return Err("Unsupported preview format".into()),
            };
            let chunk = images::preview_chunk(
                &imageId,
                PreviewOptions {
                    width,
                    height,
                    format: pixel_format,
                },
                offset as usize,
                chunkSize as usize,
            )?;
            Ok(CoreValue::Map(std::collections::BTreeMap::from([
                ("format".into(), CoreValue::String(format)),
                ("width".into(), CoreValue::Unsigned(chunk.width as u64)),
                ("height".into(), CoreValue::Unsigned(chunk.height as u64)),
                ("offset".into(), CoreValue::Unsigned(chunk.offset as u64)),
                ("bytes".into(), CoreValue::Bytes(chunk.bytes.into())),
            ])))
        }
    }

    /// Registers validated image input and projects its pool ID into chat markup.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn registerChatImage(
        &self,
        chatId: String,
        imageBytes: Vec<u8>,
        mimeType: String,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        async move {
            let _ = chatId;
            let id = crate::services::media::images::register(&imageBytes, &mimeType)?;
            Ok(MediaLinkBuilder::image(&id))
        }
    }

    /// Builds a routed diagnostic chat message flow with one embedded response stream.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn routeProbeChatMessagesFlow(
        &self,
        chatId: String,
        streamText: String,
    ) -> impl std::future::Future<Output = StateFlow<Vec<ChatMessage>>> + 'static {
        std::future::ready((|| {
            let streamKey = format!("route-probe:{chatId}");
            let streamId = format!("route-probe-stream:{chatId}");
            let source = Arc::new(CoreStreamSource::new({
                let streamKey = streamKey.clone();
                move |request| {
                    let (sender, receiver) = CoreEventStream::channel();
                    let streamKey = streamKey.clone();
                    let chunkOne = format!("{streamText} / chunk-one");
                    let chunkTwo = " / chunk-two".to_string();
                    let mut markdownStream = MarkdownRenderEventStream::new(streamKey.clone());
                    for event in markdownStream.beginSnapshot("") {
                        sender
                            .send(CoreEvent {
                                requestId: Some(request.requestId.clone()),
                                target: request.target.clone(),
                                propertyName: request.propertyName.clone(),
                                kind: CoreEventKind::Changed,
                                value: operit_link::toCoreValue(event)
                                    .expect("MarkdownStreamEvent must serialize"),
                            })
                            .expect("route probe stream receiver must be open");
                    }
                    for chunk in [chunkOne, chunkTwo] {
                        for event in markdownStream.pushChunk(&chunk) {
                            sender
                                .send(CoreEvent {
                                    requestId: Some(request.requestId.clone()),
                                    target: request.target.clone(),
                                    propertyName: request.propertyName.clone(),
                                    kind: CoreEventKind::Changed,
                                    value: operit_link::toCoreValue(event)
                                        .expect("MarkdownStreamEvent must serialize"),
                                })
                                .expect("route probe stream receiver must be open");
                        }
                    }
                    for event in markdownStream.finish() {
                        let kind = if event.isRootCompletion() {
                            CoreEventKind::Completed
                        } else {
                            CoreEventKind::Changed
                        };
                        sender
                            .send(CoreEvent {
                                requestId: Some(request.requestId.clone()),
                                target: request.target.clone(),
                                propertyName: request.propertyName.clone(),
                                kind,
                                value: operit_link::toCoreValue(event)
                                    .expect("MarkdownStreamEvent must serialize"),
                            })
                            .expect("route probe stream receiver must be open");
                    }
                    Ok(receiver)
                }
            }));
            let mut message = ChatMessage::new("ai".to_string());
            message.contentStream = Some(CoreStream::fromSourceWithId(streamId, source));
            let flow = mutableStateFlow(vec![message]).asStateFlow();
            flow
        })())
    }

    fn pluginPageManager(&self) -> operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager {
        let handler = self.runtimeToolHandler();
        ToolPkgBridgeRuntime::new(handler.clone(), handler.getContext()).package_manager()
    }

    /// Uses the existing package runtime; never exposes plugin management to Edge.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatAvailablePlugins(&self, chatId: String, offset: u32, category: Option<String>) -> impl std::future::Future<Output = ChatPluginPage> + 'static {
        let _ = chatId;
        let manager = self.pluginPageManager();
        async move {
            let mut plugins = Vec::new();
            for plugin in manager.getEnabledToolPkgContainerRuntimes() {
                if plugin.packageName.len() > 108 {
                    continue;
                }
                let matches = match category.as_deref() {
                    Some("exclusive") => pluginExclusive(&plugin.manifestExtensions),
                    Some("general") => !pluginExclusive(&plugin.manifestExtensions),
                    None => true, // Backwards-compatible existing Core readers.
                    _ => false,
                };
                if matches { plugins.push(plugin); }
            }
            ChatPluginPage {
                total: plugins.len().min(u32::MAX as usize) as u32,
                items: plugins.into_iter().skip(offset as usize).take(6).map(|plugin| ChatPluginItem {
                    available: plugin.dependencyIssues.is_empty() &&
                        manager.getRegisteredToolPkgMainScript(&plugin.packageName).is_some(),
                    id: plugin.packageName,
                    name: pluginDisplayText(&plugin.displayName.resolve(false), 42),
                }).collect(),
            }
        }
    }

    /// Bounded metadata only, under the same chat Binding as the list.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatPluginDetails(&self, chatId: String, packageName: String, toolOffset: u32) -> impl std::future::Future<Output = ChatPluginDetails> + 'static {
        let _ = chatId;
        let manager = self.pluginPageManager();
        async move {
            let plugin = manager.getEnabledToolPkgContainerRuntimes().into_iter()
                .find(|p| p.packageName == packageName && p.packageName.len() <= 108);
            let plugin = match plugin {
                Some(plugin) => plugin,
                _ => return ChatPluginDetails { error: "插件已关闭或不可用".into(), ..Default::default() },
            };
            let mut tools = manager.enabledSubpackageToolNames(&plugin).into_iter()
                .map(|name| pluginDisplayText(&name, 64)).collect::<Vec<_>>();
            tools.sort(); tools.dedup();
            let total = tools.len().min(u32::MAX as usize) as u32;
            let offset = toolOffset.min(total.saturating_sub(1) / 3 * 3);
            ChatPluginDetails {
                id: plugin.packageName,
                description: pluginDisplayText(&plugin.description.resolve(false), 192),
                tools: tools.into_iter().skip(offset as usize).take(3).collect(),
                toolOffset: offset, toolTotal: total, error: String::new(),
            }
        }
    }

    /// Runs only the plugin-owned diagnostic export in its existing main runtime.
    /// This is execution, not a read-only module-existence check or generic invoke API.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatPluginStatus(&self, chatId: String, packageName: String, testKind: Option<String>) -> impl std::future::Future<Output = ChatPluginTestResult> + 'static {
        let pending = self.runChatPluginTest(chatId, packageName, testKind);
        async move {
            // Expected diagnostic failures are bounded data, not a service exception
            // which could attach a large JS stack/source to a constrained Link frame.
            let result = pending.await;
            ChatPluginTestResult {
                success: result.is_ok(),
                message: result.err().unwrap_or_default().chars().take(80).collect(),
            }
        }
    }

    /// Runs a fixed plugin diagnostic outside the shared chat holder.
    fn runChatPluginTest(&self, chatId: String, packageName: String, testKind: Option<String>) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let manager = self.pluginPageManager();
        async move {
            let function = match testKind.as_deref().unwrap_or("connection") {
                "connection" => "test_connection",
                "tool" => "test_tool_call",
                _ => return Err("不支持的插件测试类型".into()),
            };
            let plugin = manager.getToolPkgContainerRuntimes().into_iter()
                .find(|plugin| plugin.packageName == packageName)
                .ok_or_else(|| "插件未在 Core 注册".to_string())?;
            if !manager.isPackageEnabled(&packageName).await { return Err("插件已关闭".into()); }
            if !plugin.dependencyIssues.is_empty() { return Err("插件依赖不可用".into()); }
            if manager.getRegisteredToolPkgMainScript(&packageName).is_none() {
                return Err("插件主模块不可用".into());
            }
            // Fixed export names and no user-supplied tool name/arguments. Existing
            // ToolPkg hook runtime and nested tool permission checks remain in force.
            let raw = manager.runToolPkgMainHook(
                &packageName, function,
                operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_CORE_COMMAND,
                Some("core_command"), None, None,
                serde_json::json!({"chatId":chatId,"diagnostic":true}),
                None, None, None,
            ).await.map_err(|error| format!("插件测试函数执行失败：{error}"))?
                .ok_or_else(|| "插件未提供测试结果".to_string())?;
            let value: serde_json::Value = serde_json::from_str(&raw)
                .map_err(|_| "插件测试结果格式错误".to_string())?;
            // Do not use the JS engine's reserved `success` result-envelope field
            // for a negative diagnostic: it promotes false to an execution exception.
            if value["passed"] != true {
                return Err(value["message"].as_str().unwrap_or("插件测试未通过").chars().take(80).collect());
            }
            Ok(())
        }
    }

    fn inputMenuBridge(&self) -> ToolPkgInputMenuToggleBridge {
        let handler = self.runtimeToolHandler();
        ToolPkgInputMenuToggleBridge::new(ToolPkgBridgeRuntime::new(
            handler.clone(),
            handler.getContext(),
        ))
    }

    /// Reads all composer behavior settings from the chat's execution Core.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatInputMenuSettings(
        &self,
        chatId: Option<String>,
    ) -> impl std::future::Future<Output = Result<ChatInputMenuSettings, String>> + 'static {
        let preferences = self.apiPreferences();
        let bridge = self.inputMenuBridge();
        let storage = self.runtimeStorageHost();
        async move {
            Ok(ChatInputMenuSettings {
                permissionMode: ToolPermissionSystem::withStorage(storage)
                    .getAiPermissionMode().await
                    .map_err(|e| e.to_string())?,
                disableStreamOutput: preferences
                    .disableStreamOutputFlow()
                    .first()
                    .map_err(|e| e.to_string())?,
                disableUserPreferenceDescription: preferences
                    .disableUserPreferenceDescriptionFlow()
                    .first()
                    .map_err(|e| e.to_string())?,
                pluginChangeVersion: bridge.changeVersion(),
                pluginToggles: bridge.createToggleDefinitionsForFlutter(
                    chatId,
                    Default::default(),
                    Some("main".into()),
                ),
            })
        }
    }

    /// Writes only the supplied fields, preserving concurrent changes to other settings.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn saveChatInputMenuSettings(
        &self,
        chatId: Option<String>,
        permissionMode: Option<AiPermissionMode>,
        disableStreamOutput: Option<bool>,
        disableUserPreferenceDescription: Option<bool>,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let operation = self.captureOperation();
        async move {
            async {
                let _ = chatId;
                let preferences = operation.apiPreferences();
                if let Some(value) = permissionMode {
                    ToolPermissionSystem::withStorage(operation.runtimeStorageHost())
                        .saveAiPermissionMode(value).await
                        .map_err(|e| e.to_string())?;
                }
                if let Some(value) = disableStreamOutput {
                    preferences
                        .saveDisableStreamOutput(value).await
                        .map_err(|e| e.to_string())?;
                }
                if let Some(value) = disableUserPreferenceDescription {
                    preferences
                        .saveDisableUserPreferenceDescription(value).await
                        .map_err(|e| e.to_string())?;
                }
                Ok(())
            }.await
        }
    }

    /// Invokes a composer toggle without introducing an asynchronous receiver borrow.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn triggerChatInputMenuToggle(
        &self,
        chatId: Option<String>,
        toggleId: String,
    ) -> impl std::future::Future<Output = bool> + 'static {
        std::future::ready((|| {
            self.inputMenuBridge()
                .triggerToggleForFlutter(toggleId, chatId, Some("main".into()))
        })())
    }

    /// Invalidates the selected chat's summary after each live or persisted window change.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatContextRevisionFlow(&self, chatId: String) -> impl std::future::Future<Output = StateFlow<i64>> + 'static {
        std::future::ready((|| {
            match self.getTokenStatisticsDelegate() {
                Some(stats) => stats.windowFlow(chatId).asStateFlow().map(|state| state.0),
                None => mutableStateFlow(0).asStateFlow(),
            }
        })())
    }

    /// Captures shared accounting handles and releases the receiver before cold prompt estimation.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatInputMenuSummary(
        &self,
        chatId: Option<String>,
    ) -> impl std::future::Future<Output = Result<ChatInputMenuSummary, String>> + 'static {
        let operation = self.captureOperation();
        async move {
            let binding = match &chatId {
                Some(id) => operation.chatModelBinding(id.clone()).await,
                None => operation.functionalConfigManager()
                    .getModelBindingForFunction(FunctionType::CHAT).await
                    .map_err(|error| error.to_string()),
            };
            let history = operation.chatHistoryDelegate.clone_for_core();
            let statistics = operation.getTokenStatisticsDelegate().cloned();
            let service = chatId.as_ref().and_then(|id| operation.newEnhancedAiServiceForChat(id));
            let models = operation.modelConfigManager();
            let binding = binding?;
            let config = models
                .getResolvedModelConfig(&binding.providerId, &binding.modelId).await
                .map_err(|e| e.to_string())?;
            let chat = match &chatId {
                Some(id) => history
                    .chatHistoryManager
                    .loadChatHistory(id.clone()).await
                    .map_err(|e| e.to_string())?,
                None => None,
            };
            let flow = chatId.as_ref().and_then(|id| statistics.as_ref().map(|stats| stats.windowFlow(id.clone())));
            let initial = flow.as_ref().map(|flow| flow.value()).unwrap_or_default();
            let (mut liveWindowSize, liveBreakdown) = initial.1.unwrap_or_default();
            let persistedWindowSize = chat.as_ref().map(|c| c.currentWindowSize).unwrap_or(0);
            let breakdown = if liveBreakdown.is_some() {
                liveBreakdown
            } else if let (Some(id), Some(chatRecord)) = (chatId.as_ref(), chat.as_ref()) {
                let hasContent = persistedWindowSize > 0
                    || history
                        .chatHistoryManager
                        .hasMessagesAfter(id.clone(), i64::MIN).await
                        .map_err(|error| error.to_string())?;
                if hasContent {
                    if let Some(mut service) = service {
                        match MessageCoordinationDelegate::calculateStableWindowWithBreakdownFromDelegates(
                            &history,
                            &mut service,
                            &chatRecord.id,
                            None,
                            PromptFunctionType::CHAT,
                            None,
                            None,
                        )
                        .await
                        {
                            Ok((windowSize, computedBreakdown)) => {
                                liveWindowSize = windowSize;
                                if let Some(flow) = &flow {
                                    // Navigation can restore counters within this revision.
                                    // Preserve any completed estimate or newer tool round or invalidation.
                                    flow.update(|state| {
                                        if state.0 == initial.0 && state.1.and_then(|snapshot| snapshot.1).is_none() {
                                            state.1 = Some((windowSize, computedBreakdown));
                                        }
                                    });
                                }
                                computedBreakdown
                            }
                            Err(error) => {
                                AppLogger::v_with_level(
                                    "ChatServiceCore",
                                    &format!("Cold context breakdown estimation skipped for {}: {}", id, error),
                                    operit_util::AppLogger::VERBOSE_LEVEL_2,
                                );
                                None
                            }
                        }
                    } else {
                        None
                    }
                } else {
                    None
                }
            } else {
                None
            };
            let (liveWindowSize, breakdown) = flow.as_ref().and_then(|flow| flow.value().1)
                .unwrap_or((liveWindowSize, breakdown));
            let summaryThresholdRatio = if config.summary.enableSummary {
                let ratio = config.summary.tokenThresholdRatio();
                (ratio.is_finite() && ratio > 0.0).then_some(ratio)
            } else {
                None
            };
            let (measuredInputTokens, cachedTokens) = match &chatId {
                Some(id) => history
                    .chatHistoryManager
                    .getChatCachedTokenTotals(id).await
                    .map_err(|e| e.to_string())?,
                None => (0, 0),
            };
            let (cachedInputTokenCount, cacheHitRate) = if measuredInputTokens > 0 {
                (
                    Some(cachedTokens),
                    Some((cachedTokens as f64 / measuredInputTokens as f64).clamp(0.0, 1.0)),
                )
            } else {
                (None, None)
            };
            Ok(ChatInputMenuSummary {
                currentWindowSize: if liveWindowSize > 0 { liveWindowSize } else { persistedWindowSize },
                inputTokenCount: chat.as_ref().map(|c| c.inputTokens).unwrap_or(0),
                outputTokenCount: chat.as_ref().map(|c| c.outputTokens).unwrap_or(0),
                cachedInputTokenCount,
                cacheHitRate,
                maxContextTokens: i64::from(config.context.maxContextTokens),
                breakdown,
                summaryThresholdRatio,
            })
        }
    }

    /// Responds to a tool permission request through the owning chat route.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn respondChatToolPermission(
        &self,
        chatId: String,
        requestId: String,
        result: String,
    ) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        std::future::ready(
        respondChatToolPermission(&self.runtimeToolHandler().getContext().ownerInteractionScope, chatId, requestId, result)
        )
    }

    /// Returns messages from this local Core for one explicit chat.
    #[allow(non_snake_case)]
    pub fn localChatMessagesFlow(&self, chatId: String) -> impl std::future::Future<Output = StateFlow<Vec<ChatMessage>>> + 'static {
        let operation = self.captureOperation();
        async move {
            let flow = operation.chatHistoryDelegate.chatMessageFlowForChat(chatId.clone()).await;
            // A background turn may have published its placeholder before anyone opened the window.
            // Register the window first so subsequent checkpoints and the terminal commit reach it.
            if let Some((timestamp, variant, stream)) =
                operation.messageProcessingDelegate.activeDisplayStream(chatId.clone())
            {
                operation.chatHistoryDelegate.updateOpenedChatMessage(&chatId, timestamp, |message| {
                    if message.completedAt == 0
                        && message.selectedVariantIndex == variant
                        && message.contentStream.is_none()
                    {
                        message.contentStream = Some(stream.clone());
                    }
                });
            }
            flow
        }
    }

    /// Returns runtime state from the Core selected by Binding for one explicit chat.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatStateFlow(&self, chatId: String) -> impl std::future::Future<Output = StateFlow<ChatState>> + 'static {
        let operation = self.captureOperation();
        async move {
            async {
                operation.localChatStateFlow(chatId).await
            }.await
        }
    }

    /// Returns runtime state from this local Core for one explicit chat.
    #[allow(non_snake_case)]
    pub fn localChatStateFlow(&self, chatId: String) -> impl std::future::Future<Output = StateFlow<ChatState>> + 'static {
        let operation = self.captureOperation();
        async move {
            let selectedChatId = chatId;
            let displayWindowStateFlow = operation
                .chatHistoryDelegate
                .displayWindowStateFlowForChat(selectedChatId.clone()).await;
            let executionStateFlow = operation
                .messageProcessingDelegate
                .executionStateByChatIdFlow()
                .map({
                    let selectedChatId = selectedChatId.clone();
                    move |states| {
                        states
                            .get(&selectedChatId)
                            .cloned()
                            .unwrap_or_else(ChatExecutionState::idle)
                    }
                });
            // Resolve the persisted directory when chat metadata changes, not for each token.
            let manager = operation.chatHistoryDelegate.chatHistoryManager.clone();
            let selected = selectedChatId.clone();
            let fileContextFlow = mapChatStorageFlow(&operation.chatHistoryDelegate.chatHistoriesFlow(), move |chats| {
                let manager = manager.clone();
                let selected = selected.clone();
                async move {
                    let Some(chat) = chats.into_iter().find(|chat| chat.id == selected) else {
                        return (false, String::new(), None, None);
                    };
                    let directory = match manager.fileDirectoryForChat(&selected).await {
                        Ok(directory) => Some(directory),
                        Err(error) => {
                            operit_host_api::logHostError("ChatFileDirectory", &error.to_string());
                            None
                        }
                    };
                    (true, chat.title, chat.workspacePrimaryPath, directory)
                }
            }).await;
            let pendingQueueStateFlow = operation.pendingQueueStateFlow().asStateFlow();
            let toolPermissionRequestsFlow = chatToolPermissionRequestsFlow(&operation.runtimeToolHandler().getContext().ownerInteractionScope, selectedChatId.clone());
            combine5(
                &executionStateFlow,
                &displayWindowStateFlow,
                &fileContextFlow,
                &pendingQueueStateFlow,
                &toolPermissionRequestsFlow,
                move |executionState,
                      displayWindowState,
                      (chatExists, currentChatTitle, currentWorkspacePath, currentFileDirectory),
                      pendingQueuesByChatId,
                      toolPermissionRequests| {
                    let pendingQueueState = pendingQueuesByChatId.get(&selectedChatId);
                    let pendingQueueMessages = pendingQueueState
                        .map(|state| state.messages.clone())
                        .unwrap_or_default();
                    let isPendingQueueExpanded = pendingQueueState
                        .map(|state| state.isExpanded)
                        .unwrap_or(true);
                    ChatState {
                        currentChatId: selectedChatId.clone(),
                        chatExists,
                        currentChatTitle,
                        currentWorkspacePath,
                        currentFileDirectory,
                        isLoading: executionState.isLoading,
                        inputProcessingState: executionState.inputProcessingState,
                        hasOlderDisplayHistory: displayWindowState.hasOlderDisplayHistory,
                        hasNewerDisplayHistory: displayWindowState.hasNewerDisplayHistory,
                        isLoadingDisplayWindow: displayWindowState.isLoadingDisplayWindow,
                        pendingQueueMessages,
                        isPendingQueueExpanded,
                        toolPermissionRequests,
                    }
                },
            )
        }
    }

    /// Returns whether the chat history selector should be visible.
    pub fn showChatHistorySelector(&self) -> bool {
        self.chatHistoryDelegate.showChatHistorySelector
    }

    /// Returns a snapshot of pending input attachments.
    pub fn attachments(&self) -> Vec<AttachmentInfo> {
        self.attachments.value()
    }

    /// Returns mutable access to chat history operations for host-side integrations.
    pub fn getChatHistoryDelegate(&mut self) -> &mut ChatHistoryDelegate {
        &mut self.chatHistoryDelegate
    }

    /// Returns mutable access to message processing state for host-side integrations.
    pub fn getMessageProcessingDelegate(&mut self) -> &mut MessageProcessingDelegate {
        &mut self.messageProcessingDelegate
    }

    /// Returns mutable access to message coordination state when enhanced AI is initialized.
    pub fn getMessageCoordinationDelegate(&mut self) -> Option<&mut MessageCoordinationDelegate> {
        self.messageCoordinationDelegate.as_mut()
    }

    /// Returns token statistics state owned by the coordination delegate.
    #[allow(non_snake_case)]
    pub fn getTokenStatisticsDelegate(&self) -> Option<&TokenStatisticsDelegate> {
        self.messageCoordinationDelegate
            .as_ref()
            .map(|delegate| &delegate.tokenStatisticsDelegate)
    }

    /// Returns the current context window size state flow.
    #[allow(non_snake_case)]
    pub fn currentWindowSizeFlow(&self) -> StateFlow<i64> {
        self.getTokenStatisticsDelegate()
            .expect("TokenStatisticsDelegate must be initialized")
            .currentWindowSizeFlow()
    }

    /// Returns the cumulative input token count state flow.
    #[allow(non_snake_case)]
    pub fn inputTokenCountFlow(&self) -> StateFlow<i64> {
        self.getTokenStatisticsDelegate()
            .expect("TokenStatisticsDelegate must be initialized")
            .cumulativeInputTokensFlow()
    }

    /// Returns the cumulative output token count state flow.
    #[allow(non_snake_case)]
    pub fn outputTokenCountFlow(&self) -> StateFlow<i64> {
        self.getTokenStatisticsDelegate()
            .expect("TokenStatisticsDelegate must be initialized")
            .cumulativeOutputTokensFlow()
    }

    /// Returns the enhanced AI service used by this chat core.
    pub fn getEnhancedAiService(&self) -> Option<&EnhancedAIService> {
        self.enhancedAiService.as_ref()
    }

    /// Returns whether this chat core has finished delegate initialization.
    pub fn isInitialized(&self) -> bool {
        self.historyInitialized.load(std::sync::atomic::Ordering::Acquire)
    }

    /// Registers a callback invoked when the enhanced AI service becomes ready.
    pub fn setOnEnhancedAiServiceReady(&mut self, callback: fn(&EnhancedAIService)) {
        self.onEnhancedAiServiceReady = Some(callback);
    }

    /// Registers an optional callback invoked when a chat turn completes.
    pub fn setAdditionalOnTurnComplete(
        &mut self,
        callback: Option<fn(Option<String>, i32, i32, i32)>,
    ) {
        self.additionalOnTurnComplete = callback;
    }

    /// Replaces the UI bridge used by this chat core.
    pub fn setUiBridge(&mut self, uiBridge: EmptyChatServiceUiBridge) {
        self.uiBridge = uiBridge;
    }

    /// Registers the speech handler used by message playback actions.
    pub fn setSpeakMessageHandler(&mut self, handler: fn(String, bool)) {
        self.messageProcessingDelegate
            .setSpeakMessageHandler(handler);
    }

    /// Reloads chat messages using the display-window strategy for the requested chat.
    pub fn reloadChatMessagesSmart(&mut self, chatId: String) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.reloadChatMessagesSmart(chatId).await;
        }
    }

    /// Loads older messages into the current chat display window.
    pub fn loadOlderMessagesForCurrentChat(&mut self) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.loadOlderMessagesForCurrentChat().await;
        }
    }

    /// Loads newer messages into the current chat display window.
    pub fn loadNewerMessagesForCurrentChat(&mut self) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.loadNewerMessagesForCurrentChat().await;
        }
    }

    /// Moves the current chat display window to the latest messages.
    pub fn showLatestMessagesForCurrentChat(&mut self) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history.showLatestMessagesForCurrentChat().await;
        }
    }

    /// Reveals one message inside the current chat display window.
    #[allow(non_snake_case)]
    pub fn revealMessageForCurrentChat(&mut self, targetTimestamp: i64) -> impl std::future::Future<Output = bool> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history
                .revealMessageForCurrentChat(targetTimestamp).await
        }
    }

    /// Searches a chat and returns lightweight message previews for navigation.
    #[allow(non_snake_case)]
    pub fn loadChatMessageLocatorPreviews(
        &self,
        chatId: String,
        query: String,
    ) -> impl std::future::Future<Output = Vec<ChatMessageLocatorPreview>> + 'static {
        let history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history
                .loadChatMessageLocatorPreviews(chatId, query).await
        }
    }

    /// Marks or unmarks one message as a favorite by message timestamp.
    #[allow(non_snake_case)]
    pub fn setMessageFavorite(&mut self, timestamp: i64, isFavorite: bool) -> impl std::future::Future<Output = ()> + 'static {
        let mut history = self.chatHistoryDelegate.clone_for_core();
        async move {
            history
                .setMessageFavorite(timestamp, isFavorite).await;
        }
    }
}

#[allow(non_snake_case)]
fn stripXmlLikeTags(text: &str) -> String {
    let mut value = text.to_string();
    for _ in 0..5 {
        let updated = removePairedXmlLikeTags(&value);
        if updated == value {
            break;
        }
        value = updated;
    }
    value = removeSelfClosingXmlLikeTags(&value);
    removeRemainingXmlLikeTags(&value).trim().to_string()
}

#[allow(non_snake_case)]
fn removePairedXmlLikeTags(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;

    while let Some(openRelativeStart) = text[cursor..].find('<') {
        let openStart = cursor + openRelativeStart;
        let Some(openEnd) = text[openStart..].find('>').map(|offset| openStart + offset) else {
            break;
        };

        if let Some(tagName) = parseOpeningXmlLikeTag(text, openStart, openEnd) {
            if let Some(closeEnd) = findClosingXmlLikeTagEnd(text, openEnd + 1, tagName) {
                result.push_str(&text[cursor..openStart]);
                cursor = closeEnd;
                continue;
            }
        }

        result.push_str(&text[cursor..openStart + 1]);
        cursor = openStart + 1;
    }

    result.push_str(&text[cursor..]);
    result
}

#[allow(non_snake_case)]
fn removeSelfClosingXmlLikeTags(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;

    while let Some(openRelativeStart) = text[cursor..].find('<') {
        let openStart = cursor + openRelativeStart;
        let Some(openEnd) = text[openStart..].find('>').map(|offset| openStart + offset) else {
            break;
        };

        if parseSelfClosingXmlLikeTag(text, openStart, openEnd) {
            result.push_str(&text[cursor..openStart]);
            cursor = openEnd + 1;
            continue;
        }

        result.push_str(&text[cursor..openStart + 1]);
        cursor = openStart + 1;
    }

    result.push_str(&text[cursor..]);
    result
}

#[allow(non_snake_case)]
fn removeRemainingXmlLikeTags(text: &str) -> String {
    let mut result = String::with_capacity(text.len());
    let mut cursor = 0;

    while let Some(openRelativeStart) = text[cursor..].find('<') {
        let openStart = cursor + openRelativeStart;
        let Some(openEnd) = text[openStart..].find('>').map(|offset| openStart + offset) else {
            break;
        };

        result.push_str(&text[cursor..openStart]);
        cursor = openEnd + 1;
    }

    result.push_str(&text[cursor..]);
    result
}

#[allow(non_snake_case)]
fn parseOpeningXmlLikeTag(text: &str, openStart: usize, openEnd: usize) -> Option<&str> {
    let body = text.get(openStart + 1..openEnd)?;
    if body.starts_with('/') || body.trim_end().ends_with('/') {
        return None;
    }
    parseXmlLikeTagName(body)
}

#[allow(non_snake_case)]
fn parseSelfClosingXmlLikeTag(text: &str, openStart: usize, openEnd: usize) -> bool {
    let Some(body) = text.get(openStart + 1..openEnd) else {
        return false;
    };
    if body.starts_with('/') || !body.trim_end().ends_with('/') {
        return false;
    }
    parseXmlLikeTagName(body).is_some()
}

#[allow(non_snake_case)]
fn parseXmlLikeTagName(body: &str) -> Option<&str> {
    let bytes = body.as_bytes();
    let first = *bytes.first()?;
    if !isXmlLikeTagNameStart(first) {
        return None;
    }

    let mut end = 1;
    while end < bytes.len() && isXmlLikeTagNameChar(bytes[end]) {
        end += 1;
    }

    if end < bytes.len() {
        let rest = &body[end..];
        if !rest
            .chars()
            .next()
            .is_some_and(|value| value.is_whitespace())
        {
            return None;
        }
    }

    Some(&body[..end])
}

#[allow(non_snake_case)]
fn findClosingXmlLikeTagEnd(text: &str, from: usize, tagName: &str) -> Option<usize> {
    let mut searchStart = 0;

    while let Some(relativeStart) = text[from + searchStart..].find("</") {
        let closeStart = from + searchStart + relativeStart;
        if let Some(closeEnd) = text[closeStart..]
            .find('>')
            .map(|offset| closeStart + offset)
        {
            let body = &text[closeStart + 2..closeEnd];
            if body.eq_ignore_ascii_case(tagName) {
                return Some(closeEnd + 1);
            }
        }
        searchStart += relativeStart + 2;
    }

    None
}

#[allow(non_snake_case)]
fn isXmlLikeTagNameStart(value: u8) -> bool {
    value.is_ascii_alphabetic()
}

#[allow(non_snake_case)]
fn isXmlLikeTagNameChar(value: u8) -> bool {
    value.is_ascii_alphanumeric() || matches!(value, b':' | b'_' | b'-')
}

/// Reads the identity of the node that actually imported the file, without creating one.
#[allow(non_snake_case)]
fn localAttachmentNodeId(storage: Arc<dyn operit_host_api::RuntimeStorageHost>) -> Option<String> {
    CoreNodeIdentityStore::new(storage).identity().ok().map(|identity| identity.nodeId)
}

#[allow(non_snake_case)]
fn resolveAttachmentPath(filePath: &str) -> Result<PathBuf, String> {
    if filePath.starts_with("file://") {
        let url = Url::parse(filePath).map_err(|_| format!("无法添加附件: {filePath}"))?;
        return fileUrlToPathBuf(&url).map_err(|_| format!("无法添加附件: {filePath}"));
    }
    Ok(PathBuf::from(filePath))
}

#[cfg(not(target_arch = "wasm32"))]
#[allow(non_snake_case)]
fn fileUrlToPathBuf(url: &Url) -> Result<PathBuf, ()> {
    url.to_file_path().map_err(|_| ())
}

#[cfg(target_arch = "wasm32")]
#[allow(non_snake_case)]
fn fileUrlToPathBuf(url: &Url) -> Result<PathBuf, ()> {
    if url.scheme() != "file" {
        return Err(());
    }
    Ok(PathBuf::from(url.path()))
}

#[allow(non_snake_case)]
pub(crate) fn getMimeTypeFromPath(path: &Path) -> &'static str {
    match path
        .extension()
        .and_then(|extension| extension.to_str())
        .map(|extension| extension.to_ascii_lowercase())
        .as_deref()
    {
        Some("jpg") | Some("jpeg") => "image/jpeg",
        Some("png") => "image/png",
        Some("gif") => "image/gif",
        Some("webp") => "image/webp",
        Some("heic") => "image/heic",
        Some("heif") => "image/heif",
        Some("txt") => "text/plain",
        Some("json") => "application/json",
        Some("xml") => "application/xml",
        Some("pdf") => "application/pdf",
        Some("doc") | Some("docx") => "application/msword",
        Some("xls") | Some("xlsx") => "application/vnd.ms-excel",
        Some("zip") => "application/zip",
        Some("mp3") => "audio/mpeg",
        Some("wav") => "audio/wav",
        Some("m4a") => "audio/mp4",
        Some("aac") => "audio/aac",
        Some("ogg") => "audio/ogg",
        Some("flac") => "audio/flac",
        Some("mp4") => "video/mp4",
        Some("mkv") => "video/x-matroska",
        Some("webm") => "video/webm",
        Some("3gp") => "video/3gpp",
        Some("avi") => "video/x-msvideo",
        Some("mov") => "video/quicktime",
        _ => "application/octet-stream",
    }
}

#[allow(non_snake_case)]
fn packageAttachmentPath(packageName: &str) -> String {
    format!("{PACKAGE_ATTACHMENT_PREFIX}{packageName}")
}

#[allow(non_snake_case)]
fn packageAttachmentDisplayName(packageName: &str) -> String {
    format!("包: {packageName}")
}

/// Builds the stored attachment path for a workspace mention.
#[allow(non_snake_case)]
fn workspaceMentionAttachmentPath(relativePath: &str) -> String {
    format!("{WORKSPACE_MENTION_ATTACHMENT_PREFIX}{relativePath}")
}

#[allow(non_snake_case)]
fn isPackageAttachmentError(packageName: &str, packageContent: &str) -> bool {
    if packageContent.trim().is_empty() {
        return true;
    }
    packageContent.starts_with("Package not found: ")
        || packageContent.starts_with("Failed to load package data for: ")
        || packageContent.starts_with("Missing required environment variables for package ")
        || packageContent.starts_with("ToolPkg container '")
        || packageContent.starts_with("MCP server '")
        || packageContent.starts_with("Cannot connect to MCP server")
        || packageContent.starts_with("Cannot get MCP server configuration")
        || packageContent == format!("Skill '{packageName}' is set to not show to AI")
}

#[allow(non_snake_case)]
fn toolFailureMessage(result: &ToolResult) -> String {
    let message = result.error.clone().unwrap_or_default();
    if !message.trim().is_empty() {
        return message;
    }
    result.result.toString()
}

/// Membership is checked on every request, independently of media-cache state.
fn authorizeChatImage(messages: &[ChatMessage], id: &str) -> Result<(), String> {
    use operit_providers::chat::llmprovider::MediaLinkParser::MediaLinkParser;
    if id.is_empty()
        || id.len() > 80
        || !messages.iter().any(|message| {
            MediaLinkParser::extract_image_link_ids(&message.displayText())
                .iter()
                .any(|candidate| candidate == id)
        })
    {
        return Err("Image is not referenced by this chat".into());
    }
    Ok(())
}

#[cfg(test)]
mod chat_deletion_tests {
    use super::*;
    use crate::services::core::MessageProcessingDelegate::ChatExecutionState;
    use operit_host_native_filesystem::PosixFileSystemHost;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_model::ChatEntity::ChatEntity;
    use operit_providers::chat::llmprovider::AIService::SharedAiResponseStream;
    use operit_store::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};
    use operit_store::RuntimeStorePaths::RuntimeStorePaths;
    use operit_store::db::AppDatabase::AppDatabase;
    use operit_store::sync::SqlChatSyncStore::SqlChatSyncStore;

    use operit_util::stream::HotStream::mutable_shared_stream;
    use crate::services::core::MessageProcessingDelegate::ChatRuntime;

    /// Runs preference notifications while retaining unrelated plugin tasks for inspection.
    #[derive(Default)]
    struct DeletionScheduler(std::sync::Mutex<Vec<operit_host_api::HostRuntimeAsyncTask>>);

    impl operit_host_api::HostRuntimeTaskSchedulerHost for DeletionScheduler {
        /// Supplies a deterministic clock.
        fn monotonicTimeMillis(&self) -> operit_host_api::HostResult<u64> { Ok(0) }
        /// Delivers committed preference notifications immediately.
        fn scheduleHostRuntimeTask(&self, _: &str, task: operit_host_api::HostRuntimeTask) -> operit_host_api::HostResult<()> {
            task(); Ok(())
        }
        /// Retains plugin tasks without starting a JavaScript runtime.
        fn scheduleHostRuntimeAsyncTask(&self, _: &str, task: operit_host_api::HostRuntimeAsyncTask) -> operit_host_api::HostResult<()> {
            self.0.lock().unwrap().push(task); Ok(())
        }
        /// Retains cooperative tasks under the same boundary.
        fn scheduleHostRuntimeCooperativeAsyncTask(&self, name: &str, task: operit_host_api::HostRuntimeAsyncTask) -> operit_host_api::HostResult<()> {
            self.scheduleHostRuntimeAsyncTask(name, task)
        }
        /// Rejects timers outside this lifecycle test.
        fn scheduleDelayedHostRuntimeTask(&self, _: &str, _: u64, _: operit_host_api::HostRuntimeTask) -> operit_host_api::HostResult<()> {
            panic!("chat deletion must not schedule timers")
        }
        /// Rejects timer futures outside this lifecycle test.
        fn waitForHostRuntimeDelay(&self, _: u64) -> operit_host_api::HostRuntimeTurnFuture {
            panic!("chat deletion must not wait for timers")
        }
    }

    /// Opens a background reply while it is waiting for a tool and no new checkpoint is arriving.
    async fn assert_late_observer_sees_live_reply(core: &mut ChatServiceCore, mut reply: ChatMessage) {
        let id = "live-chat";
        let source = reply.contentStream.as_ref().unwrap().localSource().unwrap();
        reply.parts = ChatMessage::new_with_markdown_timestamp("ai".into(), "thinking".into(), 456).parts;
        core.chatHistoryDelegate.addMessageToChat(reply.clone(), Some(id.into())).await;
        let flow = core.localChatMessagesFlow(id.into()).await;
        let observed = flow.value().pop().unwrap();
        assert_eq!(observed.displayText(), "thinking");
        let attached = observed.contentStream.expect("late observer must receive the active stream");
        assert!(Arc::ptr_eq(&attached.localSource().unwrap(), &source));
        reply.contentStream = None;
        reply.selectedVariantIndex = 1;
        core.chatHistoryDelegate.publishChatMessage(id, reply.clone());
        assert!(core.localChatMessagesFlow(id.into()).await.value().last().unwrap().contentStream.is_none());
        reply.selectedVariantIndex = 0;
        reply.completedAt = 789;
        core.chatHistoryDelegate.publishChatMessage(id, reply);
        assert!(core.localChatMessagesFlow(id.into()).await.value().last().unwrap().contentStream.is_none());
    }

    /// Exercises deletion cleanup and route handoff against the same process-wide native history manager.
    #[tokio::test]
    async fn chat_deletion_and_route_handoff_preserve_execution_ownership() {
        operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(DeletionScheduler::default()));
        let root = std::env::temp_dir().join(format!("operit-chat-deletion-{}", uuid::Uuid::new_v4()));
        let runtimeRoot = root.join("runtime");
        let workspaceRoot = root.join("workspaces");
        std::fs::create_dir_all(&runtimeRoot).unwrap();

        let host = Arc::new(NativeRuntimeStorageHost::new(runtimeRoot.clone(), workspaceRoot.clone()));
        setDefaultRuntimeStorageHost(host.clone());
        setDefaultRuntimeSqliteHost(host.clone());
        let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), RuntimeStorePaths::default()).await.unwrap();
        for (id, timestamp) in [("deleted-chat", 30), ("live-chat", 20), ("older-chat", 10)] {
            let mut chat = ChatEntity::new(id.into(), id.into(), timestamp);
            chat.pinned = id == "older-chat";
            chat.displayOrder = -timestamp * 100;
            database.chatDao().insertChat(chat).await.unwrap();
        }
        let filesystem = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host).unwrap();
        let mut core = ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, Arc::new(filesystem), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost()).await;
        core.chatHistoryDelegate.openChatHistory("deleted-chat".into(), true).await.unwrap();
        // The selected chat moved after it was opened. Its new group beats a closer timestamp.
        let mut moved = database.chatDao().getChatById("deleted-chat").await.unwrap().unwrap();
        moved.group = Some("project".into());
        let mut live = database.chatDao().getChatById("live-chat").await.unwrap().unwrap();
        live.group = moved.group.clone();
        moved.updatedAt = 11;
        database.chatDao().updateChats(vec![moved, live]).await.unwrap();
        let deletedFlow = core.chatHistoryDelegate.chatMessageFlowForChat("deleted-chat".into()).await;
        core.chatHistoryDelegate.chatMessageFlowsByChatId.load()["deleted-chat"].set_value(vec![
            ChatMessage::new_with_markdown_timestamp("ai".into(), "partial output".into(), 123)
        ]);
        let mut streams = Vec::new();
        let observer = core.messageProcessingDelegate.clone_for_core();
        let mut reply = ChatMessage::new_with_markdown_timestamp("ai".into(), String::new(), 456);
        for id in ["deleted-chat", "live-chat"] {
            let stream = SharedAiResponseStream::new();
            let mut runtime = ChatRuntime::new();
            runtime.activeTurnId = 7;
            runtime.responseStream = Some(stream.clone());
            if id == "live-chat" {
                let key = format!("chat-message-stream:{id}:456");
                let source = crate::services::core::MessageProcessingDelegate::coreResponseStreamSource(
                    stream.clone(), key.clone(), None,
                );
                reply.contentStream = Some(CoreStream::fromSourceWithId(key, source));
                runtime.activeStreamingAiMessage = Some(reply.clone());
            }
            crate::services::core::updateSnapshot(&core.messageProcessingDelegate.chatRuntimes, |turns| {
                turns.insert(id.into(), runtime.clone());
            });
            core.messageProcessingDelegate.setChatExecutionStateForTest(id.into(), ChatExecutionState {
                taskTitle: None,
                currentRound: 0,
                isLoading: true,
                inputProcessingState: InputProcessingState::Processing { message: "processing".into() },
            });
            core.pendingQueueStateFlow().update(|queues| { queues.insert(id.into(), PendingChatQueueState::new(ChatRuntimeSlot::MAIN)); });
            core.chatHistoryDelegate.chatConfigurationsFlow.update(|configs| {
                configs.insert(id.into(), operit_providers::runtime_support::ChatConfigurationDisplayResult {
                    contextKey: None, identity: None, participants: vec![], initialMessages: vec![], extensionOwner: MODEL_CONFIGURATION_OWNER.into(),
                });
            });
            streams.push(stream);
        }
        assert_eq!(core.activeStreamingChatIds().len(), 2);
        assert_late_observer_sees_live_reply(&mut core, reply).await;
        assert!(observer.isChatLoading("deleted-chat".into()));
        assert!(observer.isChatProcessing("deleted-chat"));
        assert!(SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(), &operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap()).await.unwrap().deleteChat("deleted-chat").await.unwrap());

        core.applySynchronizedChatDeletion("deleted-chat".into()).await.unwrap();
        core.applySynchronizedChatDeletion("deleted-chat".into()).await.unwrap();

        assert_eq!(core.activeStreamingChatIds(), vec!["live-chat".to_string()]);
        assert!(!observer.isChatLoading("deleted-chat".into()));
        assert!(!observer.isChatProcessing("deleted-chat"));
        assert!(observer.isChatLoading("live-chat".into()));
        let runtimes = core.messageProcessingDelegate.chatRuntimes.load();
        assert_eq!(runtimes["deleted-chat"].activeTurnId, 8);
        assert!(runtimes["deleted-chat"].responseStream.is_none());
        assert_eq!(runtimes["live-chat"].activeTurnId, 7);
        assert!(streams[1].try_emit(operit_model::AiResponseStream::AiResponseEvent::text("still live")));
        assert!(!streams[0].try_emit(operit_model::AiResponseStream::AiResponseEvent::text("must be closed")));
        assert!(deletedFlow.value().is_empty());
        assert_eq!(core.chatHistoryDelegate.currentChatIdFlow.value().as_deref(), Some("live-chat"));
        assert_eq!(core.chatHistoryDelegate.chatHistoryManager.currentChatIdFlow().unwrap().as_deref(), Some("live-chat"));
        assert!(!core.pendingQueueStateFlow().value().contains_key("deleted-chat"));
        assert!(core.pendingQueueStateFlow().value().contains_key("live-chat"));
        assert!(!core.chatHistoryDelegate.chatConfigurationsFlow.value().contains_key("deleted-chat"));
        assert!(!core.chatHistoryDelegate.chatConfigurationsFlow.value().contains_key("live-chat"));
        assert!(core.chatHistoryDelegate.chatHistoryManager.loadChatHistory("deleted-chat".into()).await.unwrap().is_none());
        drop(runtimes);

        // A summary occupies the chat after streaming resources have finished.
        core.messageProcessingDelegate.setChatExecutionStateForTest("live-chat".into(), ChatExecutionState {
            taskTitle: None,
            currentRound: 0,
            isLoading: false,
            inputProcessingState: InputProcessingState::Summarizing { message: "summarizing".into() },
        });
        assert!(!observer.isChatLoading("live-chat".into()));
        assert!(observer.isChatProcessing("live-chat"));
        assert!(observer.activeStreamingChatIdsFlow().value().is_empty());
        assert!(matches!(observer.inputProcessingStateByChatIdFlow().value()["live-chat"], InputProcessingState::Summarizing { .. }));
        core.messageProcessingDelegate.finishChatExecution("live-chat".into(), InputProcessingState::Completed);
        assert!(!observer.isChatProcessing("live-chat"));

        let runtimeCount = observer.chatRuntimes.load().len();
        assert!(!observer.isChatLoading("missing-chat".into()));
        assert!(!observer.isChatProcessing("missing-chat"));
        assert_eq!(observer.chatRuntimes.load().len(), runtimeCount);

        // A local selection follows deletion without changing the main selection.
        database.chatDao().insertChat(ChatEntity::new("local-next".into(), "Local successor".into(), 15)).await.unwrap();
        core.chatHistoryDelegate.openChatHistory("older-chat".into(), true).await.unwrap();
        let mut local = ChatHistoryDelegate::withManager(ChatSelectionMode::LOCAL_ONLY, operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap());
        local.openChatHistory("live-chat".into(), false).await.unwrap();
        assert!(SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(), &operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap()).await.unwrap().deleteChat("live-chat").await.unwrap());
        local.clearDeletedChatState("live-chat".into()).await.unwrap();
        core.applySynchronizedChatDeletion("live-chat".into()).await.unwrap();
        assert_eq!(local.currentChatIdFlow.value().as_deref(), Some("local-next"));
        assert_eq!(core.chatHistoryDelegate.currentChatIdFlow.value().as_deref(), Some("older-chat"));
        assert_eq!(core.chatHistoryDelegate.chatHistoryManager.currentChatIdFlow().unwrap().as_deref(), Some("older-chat"));

        assert!(SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(), &operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap()).await.unwrap().deleteChat("local-next").await.unwrap());
        local.clearDeletedChatState("local-next".into()).await.unwrap();
        core.applySynchronizedChatDeletion("local-next".into()).await.unwrap();
        assert_eq!(local.currentChatIdFlow.value().as_deref(), Some("older-chat"));
        assert_eq!(core.chatHistoryDelegate.currentChatIdFlow.value().as_deref(), Some("older-chat"));

        // Removing the final chat leaves an empty selection in both runtimes.
        assert!(SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(), &operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap()).await.unwrap().deleteChat("older-chat").await.unwrap());
        core.applySynchronizedChatDeletion("older-chat".into()).await.unwrap();
        local.clearDeletedChatState("older-chat".into()).await.unwrap();
        assert!(core.chatHistoryDelegate.currentChatIdFlow.value().is_none());
        assert!(core.chatHistoryDelegate.currentChatMessagesSnapshot().await.is_empty());
        assert!(core.chatHistoryDelegate.chatHistoryManager.currentChatIdFlow().unwrap().is_none());
        assert!(local.currentChatIdFlow.value().is_none());

        // Reuse the same native fixture: the production history manager is process-wide.
        // A completed source turn must hand its lease to the route lifecycle.
        for id in ["route-chat", "other-chat"] {
            database.chatDao().insertChat(ChatEntity::new(id.into(), "Route test".into(), 1)).await.unwrap();
        }
        let source = database.store().beginChatExecution("route-chat").await.unwrap();
        let other = database.store().beginChatExecution("other-chat").await.unwrap();
        let mut turn = ChatRuntime::new();
        turn.activeTurnId = 7;
        turn.executionLease = Some(source.clone());
        crate::services::core::updateSnapshot(&core.messageProcessingDelegate.chatRuntimes, |turns| {
                turns.insert("route-chat".into(), turn.clone());
            });

        // The lifecycle still rejects an unrelated attempt to switch an executing conversation.
        assert!(core.beforeChangeRoute("route-chat".into()).await.unwrap_err().contains("Conversation is executing"));
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("missing", 7));
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 6));
        crate::services::core::updateSnapshot(&core.messageProcessingDelegate.chatRuntimes, |turns| {
            turns.get_mut("route-chat").unwrap().isCancelling = true;
        });
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 7));
        assert!(database.store().beginChatExecution("route-chat").await.is_err());
        crate::services::core::updateSnapshot(&core.messageProcessingDelegate.chatRuntimes, |turns| {
            turns.get_mut("route-chat").unwrap().isCancelling = false;
        });

        assert!(core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 7));
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 7));
        // Source clones remain alive, as they do in the worker callback that awaits the route change.
        core.beforeChangeRoute("route-chat".into()).await.unwrap();
        assert!(database.store().beginChatExecution("other-chat").await.is_err());
        let resumed = database.store().beginChatExecution("route-chat").await.unwrap();
        crate::services::core::updateSnapshot(&core.messageProcessingDelegate.chatRuntimes, |turns| {
            let turn = turns.get_mut("route-chat").unwrap();
            turn.activeTurnId = 8;
            turn.executionLease = Some(resumed.clone());
        });
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 7));
        source.release().unwrap();
        assert!(database.store().beginChatExecution("route-chat").await.is_err(), "a late source callback must preserve the resumed generation");
        assert!(core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 8));

        // Switching must preserve the full history without requiring an AI runtime for a summary.
        for (sender, content, timestamp) in [
            ("user", "Continue on the other Core", 123),
            ("ai", "Switching Core", 124),
        ] {
            core.chatHistoryDelegate.addMessageToChat(
                ChatMessage::new_with_markdown_timestamp(sender.into(), content.into(), timestamp),
                Some("route-chat".into()),
            ).await;
        }
        let historyBefore = core.chatHistoryDelegate.getRuntimeChatHistory("route-chat".into()).await;
        assert_eq!(historyBefore.len(), 2);
        assert!(core.enhancedAiService.is_none());
        for _ in 0..2 {
            core.beforeChangeRoute("route-chat".into()).await.unwrap();
            let historyAfter = core.chatHistoryDelegate.getRuntimeChatHistory("route-chat".into()).await;
            assert_eq!(
                serde_json::to_value(&historyAfter).unwrap(),
                serde_json::to_value(&historyBefore).unwrap(),
                "route changes must not summarize or rewrite the conversation",
            );
            assert!(core.messageProcessingDelegate.summaryTaskForChat("route-chat").is_none());
        }
        let retry = database.store().beginChatExecution("route-chat").await.unwrap();
        retry.release().unwrap();
        other.release().unwrap();

        // Cancellation reserves its generation before polling and keeps ownership
        // through partial persistence, including a persistence failure.
        for failSettlement in [false, true] {
            let lease = database.store().beginChatExecution("route-chat").await.unwrap();
            let response = SharedAiResponseStream::new();
            let mut turn = ChatRuntime::new();
            turn.activeTurnId = 20;
            turn.executionLease = Some(lease);
            turn.responseStream = Some(response.clone());
            crate::services::core::updateSnapshot(&core.messageProcessingDelegate.chatRuntimes, |turns| {
                turns.insert("route-chat".into(), turn.clone());
            });
            core.messageProcessingDelegate.setChatExecutionStateForTest("route-chat".into(), ChatExecutionState {
                taskTitle: None,
                currentRound: 0,
                isLoading: true,
                inputProcessingState: InputProcessingState::Processing { message: "processing".into() },
            });
            core.messageProcessingDelegate.resetCurrentTurnToolInvocationCount("route-chat".into());
            core.messageProcessingDelegate.incrementCurrentTurnToolInvocationCount("route-chat".into());
            let mut processing = core.messageProcessingDelegate.clone_for_core();
            let cancellationDatabase = database.clone();
            let settled = Arc::new(std::sync::atomic::AtomicBool::new(false));
            let observedSettlement = settled.clone();
            let pending = core.messageProcessingDelegate.cancelMessage("route-chat".into(), move |_, result| async move {
                assert!(processing.isChatProcessing("route-chat"));
                // Dispatch another chat's hook before cancellation publishes its terminal state.
                assert_eq!(processing.currentTurnToolInvocationCountByChatIdFlow().value()["route-chat"], 1);
                processing.setChatExecutionStateForTest("observer-chat".into(), ChatExecutionState::idle());
                assert!(cancellationDatabase.store().beginChatExecution("route-chat").await.is_err());
                assert!(!response.try_emit(operit_model::AiResponseStream::AiResponseEvent::text("late output")));
                observedSettlement.store(true, std::sync::atomic::Ordering::SeqCst);
                if failSettlement { Err("partial persistence failed".into()) } else { result }
            });
            {
                let runtimes = core.messageProcessingDelegate.chatRuntimes.load();
                let runtime = runtimes.get("route-chat").unwrap();
                assert!(runtime.isCancelling);
                assert_eq!(runtime.activeTurnId, 21);
            }
            let duplicate = core.messageProcessingDelegate.cancelMessage("route-chat".into(), |_, _| async {
                panic!("duplicate cancellation must not settle the active receipt")
            });
            assert!(duplicate.await.unwrap().is_none());
            assert!(!settled.load(std::sync::atomic::Ordering::SeqCst));
            assert_eq!(pending.await.is_err(), failSettlement);
            assert!(settled.load(std::sync::atomic::Ordering::SeqCst));
            assert!(!core.messageProcessingDelegate.isChatProcessing("route-chat"));
            assert_eq!(core.messageProcessingDelegate.currentTurnToolInvocationCountByChatIdFlow().value()["route-chat"], 1);
            let next = database.store().beginChatExecution("route-chat").await.unwrap();
            next.release().unwrap();
        }

        // A stop in the summary window must still cancel the turn: streaming has
        // finished and no operation remains registered, but the turn is not idle.
        let lease = database.store().beginChatExecution("route-chat").await.unwrap();
        let mut turn = ChatRuntime::new();
        turn.activeTurnId = 30;
        turn.executionLease = Some(lease);
        let pendingSend = turn.cancellationToken.clone();
        crate::services::core::updateSnapshot(&core.messageProcessingDelegate.chatRuntimes, |turns| {
                turns.insert("route-chat".into(), turn.clone());
            });
        core.messageProcessingDelegate.setChatExecutionStateForTest("route-chat".into(), ChatExecutionState {
            taskTitle: None,
            currentRound: 0,
            isLoading: false,
            inputProcessingState: InputProcessingState::Summarizing { message: "summarizing".into() },
        });
        let settled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observedSettlement = settled.clone();
        let pending = core.messageProcessingDelegate.cancelMessage("route-chat".into(), move |_, result| async move {
            observedSettlement.store(true, std::sync::atomic::Ordering::SeqCst);
            result
        });
        {
            let runtimes = core.messageProcessingDelegate.chatRuntimes.load();
            let runtime = runtimes.get("route-chat").unwrap();
            assert!(runtime.isCancelling, "a summary-window stop must reserve cancellation");
            assert!(pendingSend.isCancelled(), "stopping between sends must close the turn's gate");
            assert_eq!(runtime.activeTurnId, 31);
        }
        pending.await.unwrap();
        assert!(settled.load(std::sync::atomic::Ordering::SeqCst));
        assert!(!core.messageProcessingDelegate.isChatProcessing("route-chat"));
        let next = database.store().beginChatExecution("route-chat").await.unwrap();
        next.release().unwrap();

        // Independent chat updates must not replace another chat's accounting snapshot.
        let mut first = core.messageProcessingDelegate.clone_for_core();
        let mut second = core.messageProcessingDelegate.clone_for_core();
        first.resetCurrentTurnToolInvocationCount("route-chat".into());
        second.resetCurrentTurnToolInvocationCount("observer-chat".into());
        std::thread::scope(|scope| {
            scope.spawn(|| {
                for _ in 0..1000 { first.incrementCurrentTurnToolInvocationCount("route-chat".into()); }
            });
            scope.spawn(|| {
                for _ in 0..1000 { second.incrementCurrentTurnToolInvocationCount("observer-chat".into()); }
            });
        });
        let counts = core.messageProcessingDelegate.currentTurnToolInvocationCountByChatIdFlow().value();
        assert_eq!(counts["route-chat"], 1000);
        assert_eq!(counts["observer-chat"], 1000);
    }
}

#[cfg(test)]
mod chat_input_menu_summary_tests {
    use super::*;
    use operit_host_native_filesystem::PosixFileSystemHost;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_model::ChatEntity::ChatEntity;
    use operit_store::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};
    use operit_store::RuntimeStorePaths::RuntimeStorePaths;
    use operit_store::db::AppDatabase::AppDatabase;

    /// Runs preference notifications inline and keeps background work out of the assertions.
    struct SummaryScheduler;
    impl operit_host_api::HostRuntimeTaskSchedulerHost for SummaryScheduler {
        fn monotonicTimeMillis(&self) -> operit_host_api::HostResult<u64> { Ok(0) }
        fn scheduleHostRuntimeTask(&self, _: &str, task: operit_host_api::HostRuntimeTask) -> operit_host_api::HostResult<()> {
            task(); Ok(())
        }
        fn scheduleHostRuntimeAsyncTask(&self, _: &str, _: operit_host_api::HostRuntimeAsyncTask) -> operit_host_api::HostResult<()> { Ok(()) }
        fn scheduleHostRuntimeCooperativeAsyncTask(&self, name: &str, task: operit_host_api::HostRuntimeAsyncTask) -> operit_host_api::HostResult<()> {
            self.scheduleHostRuntimeAsyncTask(name, task)
        }
        fn scheduleDelayedHostRuntimeTask(&self, _: &str, _: u64, _: operit_host_api::HostRuntimeTask) -> operit_host_api::HostResult<()> { Ok(()) }
        fn waitForHostRuntimeDelay(&self, _: u64) -> operit_host_api::HostRuntimeTurnFuture { Box::pin(async { Ok(()) }) }
    }

    #[tokio::test]
    async fn summary_prefers_live_window_estimate_and_falls_back_to_persisted_row() {
        operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(SummaryScheduler));
        let root = std::env::temp_dir().join(format!("operit-context-summary-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        setDefaultRuntimeStorageHost(host.clone());
        setDefaultRuntimeSqliteHost(host.clone());

        let models = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
        let providerId = models.createProvider(
            "summary-provider".into(),
            "OPENAI".into(),
            "https://example.invalid/v1".into(),
        ).await.unwrap();
        models.createProviderModel(&providerId, "summary-model".into()).await.unwrap();
        FunctionalConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost())
            .setModelForFunction(FunctionType::CHAT, providerId, "summary-model".into()).await
            .unwrap();

        let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), RuntimeStorePaths::default()).await.unwrap();
        let mut stale = ChatEntity::new("summary-stale".into(), "Stale row".into(), 1);
        stale.inputTokens = 111;
        stale.outputTokens = 22;
        stale.currentWindowSize = 1000;
        database.chatDao().insertChat(stale).await.unwrap();
        let mut stuck = ChatEntity::new("summary-stuck".into(), "Stuck at zero".into(), 1);
        stuck.inputTokens = 333;
        stuck.outputTokens = 44;
        stuck.currentWindowSize = 0;
        database.chatDao().insertChat(stuck).await.unwrap();

        let filesystem = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host).unwrap();
        let mut core = ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, Arc::new(filesystem), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost()).await;

        // Cold delegate cache (e.g. after restart): the persisted row is the only source.
        let summary = core.chatInputMenuSummary(Some("summary-stale".into())).await.unwrap();
        assert_eq!(summary.currentWindowSize, 1000);
        assert_eq!((summary.inputTokenCount, summary.outputTokenCount), (111, 22));
        assert!((summary.summaryThresholdRatio.unwrap() - 0.85).abs() < 1e-6);

        // Live breakdown cached in TokenStatisticsDelegate flows into ChatInputMenuSummary and is
        // cleared cleanly when clearContextBreakdown invalidates the chat's cache.
        let sampleBreakdown = ContextWindowBreakdown {
            systemPromptTokens: 1200,
            toolTokens: 2500,
            fileTokens: 300,
            toolResultTokens: 700,
            conversationTokens: 300,
        };
        core.getMessageCoordinationDelegate().unwrap().tokenStatisticsDelegate.setTokenCountsWithBreakdown(
            Some("summary-stale".into()), 111, 22, 5000, Some(sampleBreakdown),
        );
        let summary = core.chatInputMenuSummary(Some("summary-stale".into())).await.unwrap();
        assert_eq!(summary.currentWindowSize, 5000);
        assert_eq!(summary.breakdown, Some(sampleBreakdown));
        assert_eq!((summary.inputTokenCount, summary.outputTokenCount), (111, 22));

        core.getTokenStatisticsDelegate().unwrap().clearContextBreakdown(Some("summary-stale".into()));
        let summary = core.chatInputMenuSummary(Some("summary-stale".into())).await.unwrap();
        assert_eq!(summary.currentWindowSize, 1000);
        assert_eq!(summary.breakdown, None);

        // Tool-limit compaction constructs a fresh coordinator from the shared processing delegate.
        let mut worker = MessageCoordinationDelegate::forBackgroundWork(
            core.chatHistoryDelegate.clone_for_core(), core.messageProcessingDelegate.clone_for_core());
        worker.tokenStatisticsDelegate.setTokenCounts(Some("summary-stale".into()), 111, 22, 800);
        let summary = core.chatInputMenuSummary(Some("summary-stale".into())).await.unwrap();
        assert_eq!(summary.currentWindowSize, 800);

        // A row stuck at zero after failed completion estimates still shows the live estimate.
        core.getMessageCoordinationDelegate().unwrap().tokenStatisticsDelegate.setTokenCounts(
            Some("summary-stuck".into()), 333, 44, 7000,
        );
        let summary = core.chatInputMenuSummary(Some("summary-stuck".into())).await.unwrap();
        assert_eq!(summary.currentWindowSize, 7000);
        assert_eq!((summary.inputTokenCount, summary.outputTokenCount), (333, 44));

        // Estimates are per chat: another conversation keeps its own persisted value.
        let mut other = ChatEntity::new("summary-other".into(), "Other chat".into(), 1);
        other.currentWindowSize = 2000;
        database.chatDao().insertChat(other).await.unwrap();
        let summary = core.chatInputMenuSummary(Some("summary-other".into())).await.unwrap();
        assert_eq!(summary.currentWindowSize, 2000);
        assert_eq!((summary.cachedInputTokenCount, summary.cacheHitRate), (None, None));

        // Persisted message cached tokens determine per-chat cache hit totals cleanly.
        let mut cachedMsg1 = ChatMessage::new_with_markdown_timestamp("ai".into(), "r1".into(), 100);
        cachedMsg1.inputTokens = 1000;
        cachedMsg1.cachedInputTokens = 600;
        core.chatHistoryDelegate.addMessageToChat(cachedMsg1, Some("summary-stale".into())).await;
        let mut cachedMsg2 = ChatMessage::new_with_markdown_timestamp("ai".into(), "r2".into(), 101);
        cachedMsg2.inputTokens = 1000;
        cachedMsg2.cachedInputTokens = 1200;
        core.chatHistoryDelegate.addMessageToChat(cachedMsg2, Some("summary-stale".into())).await;
        let summary = core.chatInputMenuSummary(Some("summary-stale".into())).await.unwrap();
        assert_eq!(summary.cachedInputTokenCount, Some(1600));
        assert!((summary.cacheHitRate.unwrap() - 0.8).abs() < 1e-6);

        // No selected conversation keeps returning zeros instead of the active chat's estimate.
        let summary = core.chatInputMenuSummary(None).await.unwrap();
        assert_eq!(
            (
                summary.currentWindowSize,
                summary.inputTokenCount,
                summary.outputTokenCount,
                summary.cachedInputTokenCount,
                summary.cacheHitRate,
            ),
            (0, 0, 0, None, None)
        );
    }
}

#[cfg(test)]
mod image_access_tests {
    use super::*;
    #[test]
    fn image_access_is_scoped_to_the_current_transcript() {
        let messages = vec![ChatMessage::new_with_markdown(
            "user".into(),
            "<link type=\"image\" id=\"image-1\"></link>".into(),
        )];
        assert!(authorizeChatImage(&messages, "image-1").is_ok());
        assert!(authorizeChatImage(&[], "image-1").is_err());
        assert!(authorizeChatImage(&messages, "image-2").is_err());
        assert!(authorizeChatImage(&messages, "").is_err());
    }
}

#[cfg(test)]
mod edge_plugin_metadata_tests {
    use super::*;
    #[test]
    fn explicit_manifest_classification_and_utf8_projection() {
        let mut extensions = std::collections::BTreeMap::new();
        assert!(!pluginExclusive(&extensions));
        extensions.insert("esp32".into(), serde_json::json!({"exclusive":true}));
        assert!(!pluginExclusive(&extensions), "Core must not classify by board type");
        extensions.insert("edge".into(), serde_json::json!({"exclusive":true}));
        assert!(pluginExclusive(&extensions));
        extensions.insert("edge".into(), serde_json::json!({"exclusive":"true"}));
        assert!(!pluginExclusive(&extensions));
        assert_eq!(pluginDisplayText("中".repeat(100).as_str(), 191).len(), 189);
        assert_eq!(pluginDisplayText("a\u{1e}b\n", 42), "ab");
        let details = ChatPluginDetails { id:"a".repeat(108),description:"中".repeat(64),
            tools:vec!["a".repeat(64);3],toolTotal:999, ..Default::default() };
        assert!(serde_json::to_vec(&details).unwrap().len() < 768);
    }
}

#[cfg(test)]
pub(crate) mod pending_queue_attachment_tests {
    use super::*;
    use futures_util::FutureExt;
    use crate::services::core::MessageProcessingDelegate::ChatExecutionState;
    use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
    use operit_host_api::{
        HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
        HostRuntimeTurnFuture,
    };
    use operit_host_native_filesystem::PosixFileSystemHost;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_store::RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost};

    /// Delivers synchronous work immediately and retains background tasks so queue
    /// flow publication never needs a platform executor.
    #[derive(Default)]
    struct QueueTestScheduler(std::sync::Mutex<Vec<HostRuntimeAsyncTask>>);

    impl HostRuntimeTaskSchedulerHost for QueueTestScheduler {
        fn monotonicTimeMillis(&self) -> HostResult<u64> {
            Ok(0)
        }
        fn scheduleHostRuntimeTask(&self, _: &str, task: HostRuntimeTask) -> HostResult<()> {
            task();
            Ok(())
        }
        fn scheduleHostRuntimeAsyncTask(&self, _: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
            self.0.lock().unwrap().push(task);
            Ok(())
        }
        fn scheduleHostRuntimeCooperativeAsyncTask(&self, name: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
            self.scheduleHostRuntimeAsyncTask(name, task)
        }
        fn scheduleDelayedHostRuntimeTask(&self, _: &str, _: u64, task: HostRuntimeTask) -> HostResult<()> {
            task();
            Ok(())
        }
        fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture {
            Box::pin(async { Ok(()) })
        }
    }

    /// Builds a chat core whose queue store is empty and whose storage hosts are process-wide.
    pub(crate) async fn queueTestCore() -> ChatServiceCore {
        let root = std::env::temp_dir().join(format!("operit-queue-attach-{}", uuid::Uuid::new_v4()));
        let runtimeRoot = root.join("runtime");
        let workspaceRoot = root.join("workspaces");
        std::fs::create_dir_all(&runtimeRoot).unwrap();
        let host = Arc::new(NativeRuntimeStorageHost::new(runtimeRoot, workspaceRoot));
        setDefaultRuntimeStorageHost(host.clone());
        setDefaultRuntimeSqliteHost(host.clone());
        setDefaultHostRuntimeTaskSchedulerHost(Arc::new(QueueTestScheduler::default()));
        let filesystem = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host).unwrap();
        ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, Arc::new(filesystem), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost()).await
    }

    fn sampleAttachment() -> AttachmentInfo {
        AttachmentInfo::new(
            "/tmp/queued-image.png".into(),
            "queued-image.png".into(),
            "image/png".into(),
            42,
        )
    }

    /// A background completion must reach the original chat's submit hooks with no UI observer.
    #[tokio::test]
    async fn pending_queue_submits_after_switching_chats() {
        use crate::core::application::OperitApplication::OperitApplication;
        use operit_host_api::HostManager::HostManager;
        use operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost;
        let scheduler = Arc::new(QueueTestScheduler::default());
        let root = std::env::temp_dir().join(format!("operit-queue-switch-{}", uuid::Uuid::new_v4()));
        let storage = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()))
            .withRuntimeStorageHost(storage.clone())
            .withHostJavaScriptRuntimeHost(Arc::new(NativeHostJavaScriptRuntimeHost::new()))
            .withHostRuntimeTaskSchedulerHost(scheduler.clone());
        hosts.runtimeSqliteHost = Some(storage);
        let app = OperitApplication::newWithContext(hosts).await;
        ToolPkgChatInputHookBridge::register(app.toolPkgBridgeRuntime.clone());
        let readiness = app.packageManager().load_full().packageRegistryReadiness();
        assert!(readiness.claim_initial_load().unwrap());
        let mut holder = app.chatRuntimeHolder.lock().await;
        let core = holder.getCore(ChatRuntimeSlot::MAIN);
        let manager = core.chatHistoryDelegate.chatHistoryManager.clone();
        let draft = manager.newChatDraft("Original".into(), Default::default(), None, None).await.unwrap();
        let origin = manager.commitChatDraft(draft, None).await.unwrap().id;
        let selected = core.chatHistoryDelegate.currentChatIdFlow.clone();
        selected.set_value(Some(origin.clone()));
        let mut worker = core.messageProcessingDelegate.clone_for_core();
        worker.setChatExecutionStateForTest(origin.clone(), ChatExecutionState {
            isLoading: true, ..ChatExecutionState::idle()
        });
        core.enqueuePendingQueueMessage(origin.clone(), "queued".into(), vec![sampleAttachment()]);
        let queues = core.pendingQueueStateFlow();
        selected.set_value(Some("other-chat".into()));
        // Every publication advances the revision, even when a temporary change is reversed.
        let selection = selected.asStateFlow().versionedValue();
        let persistedSelection = manager.currentChatIdFlow().unwrap();
        drop(holder);
        worker.finishChatExecution(origin.clone(), InputProcessingState::Completed);
        let task = scheduler.0.try_lock().unwrap().pop().expect("completion schedules a send");
        let mut sending = task();
        assert!(futures_util::poll!(&mut sending).is_pending(), "submit must reach the input hook");
        assert!(app.chatRuntimeHolder.try_lock().is_ok());
        assert_eq!(queues.value()[&origin].delivery, QueueDelivery::Submitting);
        assert_eq!(selected.asStateFlow().versionedValue(), selection);
        readiness.fail("stop before model execution".into());
        sending.await;
        assert_eq!(selected.asStateFlow().versionedValue(), selection);
        assert_eq!(manager.currentChatIdFlow().unwrap(), persistedSelection);
        let original = &queues.value()[&origin];
        assert_eq!(original.delivery, QueueDelivery::Blocked);
        assert_eq!(original.messages.len(), 1);
        assert_eq!(original.messages[0].attachments, vec![sampleAttachment()]);
    }

    #[tokio::test]
    async fn enqueue_with_attachments_survives_until_the_chat_is_ready() {
        let mut core = queueTestCore().await;
        let chatId = "queue-chat".to_string();
        core.messageProcessingDelegate.setChatExecutionStateForTest(chatId.clone(), ChatExecutionState {
            taskTitle: None,
            currentRound: 0,
            isLoading: false,
            inputProcessingState: InputProcessingState::Summarizing { message: "compressing".into() },
        });
        core.enqueuePendingQueueMessage(chatId.clone(), "look at this".into(), vec![sampleAttachment()]);
        // A busy chat (here: compressing history) must not dequeue yet.
        assert!(core.takeNextPendingQueueMessageIfReady(&chatId).is_none());
        core.messageProcessingDelegate.finishChatExecution(chatId.clone(), InputProcessingState::Completed);
        let item = core.takeNextPendingQueueMessageIfReady(&chatId).expect("ready chat dequeues");
        assert_eq!(item.text, "look at this");
        assert_eq!(item.attachments, vec![sampleAttachment()]);
        assert!(core.takeNextPendingQueueMessageIfReady(&chatId).is_none());
    }

    #[tokio::test]
    async fn restore_round_trip_preserves_attachments() {
        let mut core = queueTestCore().await;
        let chatId = "queue-chat".to_string();
        core.enqueuePendingQueueMessage(chatId.clone(), "queued".into(), vec![sampleAttachment()]);
        let item = core.takePendingQueueMessage(chatId.clone(), 1, false).expect("dequeues");
        core.restorePendingQueueMessage(chatId.clone(), item.clone());
        let restored = core.takeNextPendingQueueMessageIfReady(&chatId).expect("re-dequeues");
        assert_eq!(restored, item);
        assert_eq!(restored.attachments, vec![sampleAttachment()]);
    }

    /// A detached attachment future owns its state and remains usable after the core is dropped.
    #[tokio::test]
    async fn attachment_future_does_not_borrow_the_core() {
        let mut core = queueTestCore().await;
        core.chatHistoryDelegate.currentChatIdFlow.set_value(None);
        let attachments = core.attachments.clone();
        let completion = core.handleAttachment("pasted_text:owned content".into());
        drop(core);

        assert!(completion.now_or_never().is_some());
        assert_eq!(attachments.value().len(), 1);
        assert_eq!(attachments.value()[0].content, "owned content");
    }

    /// Multiple delayed completions preserve both a concurrent removal and a newer composer pick.
    #[tokio::test]
    async fn attachment_completions_preserve_live_additions_and_removals() {
        let mut core = queueTestCore().await;
        core.chatHistoryDelegate.currentChatIdFlow.set_value(None);
        let removed = sampleAttachment();
        core.attachments.set_value(vec![removed.clone()]);
        let first = core.handleAttachment("pasted_text:first".into());
        let second = core.handleAttachment("pasted_text:second".into());

        core.removeAttachment(removed.filePath);
        let mut newer = sampleAttachment();
        newer.filePath = "/tmp/newer-pick.png".into();
        core.attachments.update(|attachments| attachments.push(newer.clone()));
        assert!(second.now_or_never().is_some());
        assert!(first.now_or_never().is_some());

        let attachments = core.attachments();
        assert_eq!(attachments.len(), 3);
        assert_eq!(attachments[0], newer);
        assert_eq!(attachments[1].content, "second");
        assert_eq!(attachments[2].content, "first");
        assert_ne!(attachments[1].filePath, attachments[2].filePath);
    }

    /// Clearing the composer during preparation must not resurrect its previous attachments.
    #[tokio::test]
    async fn attachment_completion_preserves_clear() {
        let mut core = queueTestCore().await;
        core.chatHistoryDelegate.currentChatIdFlow.set_value(None);
        core.attachments.set_value(vec![sampleAttachment()]);
        let completion = core.handleAttachment("pasted_text:after clear".into());
        core.clearAttachments();

        assert!(completion.now_or_never().is_some());
        let attachments = core.attachments();
        assert_eq!(attachments.len(), 1);
        assert_eq!(attachments[0].content, "after clear");
    }

    /// A completion belongs to the chat captured when the attachment request was created.
    #[tokio::test]
    async fn attachment_completion_rejects_a_changed_chat() {
        let mut core = queueTestCore().await;
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some("origin-chat".into()));
        let completion = core.handleAttachment("pasted_text:origin content".into());
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some("other-chat".into()));
        let selected = sampleAttachment();
        core.attachments.set_value(vec![selected.clone()]);

        assert!(completion.now_or_never().is_some());
        assert_eq!(core.attachments(), vec![selected]);
        assert_eq!(core.toastEventFlow().value().as_deref(), Some("Chat changed while preparing the attachment"));
    }

    /// A newer pick must survive while the accepted attachment moves into the queue.
    #[tokio::test]
    async fn enqueue_consumes_submitted_attachments_and_preserves_new_picks() {
        let mut core = queueTestCore().await;
        let chatId = "queue-chat".to_string();
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some(chatId.clone()));
        let submitted = sampleAttachment();
        let mut newer = sampleAttachment();
        newer.filePath = "/tmp/newer-image.png".into();
        core.attachments.set_value(vec![submitted.clone(), newer.clone()]);

        core.enqueuePendingQueueMessage(chatId.clone(), "queued".into(), vec![submitted.clone()]);

        assert_eq!(core.attachments(), vec![newer.clone()]);
        let item = core.takeNextPendingQueueMessageIfReady(&chatId).expect("dequeues");
        assert_eq!(item.attachments, vec![submitted]);
        // An upload finishing after enqueue also has no delayed Flutter clear to race with.
        let mut later = newer.clone();
        later.filePath = "/tmp/later-image.png".into();
        core.attachments.update(|attachments| attachments.push(later.clone()));
        assert_eq!(core.attachments(), vec![newer, later]);
    }

    /// A delayed enqueue for another chat must never consume the selected chat's composer.
    #[tokio::test]
    async fn enqueue_for_another_chat_does_not_clear_current_attachments() {
        let mut core = queueTestCore().await;
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some("selected-chat".into()));
        let attachment = sampleAttachment();
        core.attachments.set_value(vec![attachment.clone()]);

        core.enqueuePendingQueueMessage("previous-chat".into(), "queued".into(), vec![attachment.clone()]);

        assert_eq!(core.attachments(), vec![attachment.clone()]);
        let item = core.takeNextPendingQueueMessageIfReady("previous-chat").expect("dequeues");
        assert_eq!(item.attachments, vec![attachment]);
    }

    /// Matching host path/name/size is insufficient when the file's owning node changed.
    #[tokio::test]
    async fn enqueue_preserves_replaced_attachment_with_the_same_host_path() {
        let mut core = queueTestCore().await;
        let chatId = "queue-chat".to_string();
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some(chatId.clone()));
        let mut submitted = sampleAttachment();
        submitted.nodeId = Some("node-a".into());
        let mut replacement = submitted.clone();
        replacement.nodeId = Some("node-b".into());
        core.attachments.set_value(vec![replacement.clone()]);

        core.enqueuePendingQueueMessage(chatId, "queued".into(), vec![submitted]);

        assert_eq!(core.attachments(), vec![replacement]);
    }

    /// Queueing text alone must not consume an attachment selected after the captured draft.
    #[tokio::test]
    async fn enqueue_without_attachments_preserves_the_composer() {
        let mut core = queueTestCore().await;
        let chatId = "queue-chat".to_string();
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some(chatId.clone()));
        let attachment = sampleAttachment();
        core.attachments.set_value(vec![attachment.clone()]);

        core.enqueuePendingQueueMessage(chatId, "queued".into(), vec![]);

        assert_eq!(core.attachments(), vec![attachment]);
    }
}

#[cfg(test)]
mod identity_assembly_tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use operit_host_native_filesystem::PosixFileSystemHost;
    use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;

    /// Proves a second identity keeps its config, coordinator and copied delegates off the first identity's database.
    #[tokio::test]
    async fn explicit_chat_assembly_preserves_identity_across_delegate_clones() {
        operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(
            Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let root = std::env::temp_dir().join(format!("operit-chat-identities-{}", uuid::Uuid::new_v4()));
        let first = Arc::new(NativeRuntimeStorageHost::new(root.join("first"), root.join("first-workspaces")));
        let second = Arc::new(NativeRuntimeStorageHost::new(root.join("second"), root.join("second-workspaces")));
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(first.clone());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(first.clone());
        let paths = operit_store::RuntimeStorePaths::RuntimeStorePaths::default();
        let firstDb = operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(first, paths.clone()).await.unwrap();
        firstDb.chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new("first-chat".into(), "First".into(), 1)).await.unwrap();
        let secondDb = operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(second.clone(), paths).await.unwrap();
        secondDb.chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new("second-chat".into(), "Second".into(), 1)).await.unwrap();
        let filesystem = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), second.clone()).unwrap();
        let storage: Arc<dyn operit_host_api::RuntimeStorageHost> = second.clone();
        let historyManager = ChatHistoryDelegate::openManager(storage.clone(), second.clone()).await;
        let core = ChatServiceCore::newWithPendingQueueStore(ChatSelectionMode::FOLLOW_GLOBAL,
            ChatRuntimeSlot::MAIN, Arc::new(filesystem),
            Arc::new(PendingChatQueueStore::new()), storage.clone(), second, historyManager);
        let coordinator = core.messageCoordinationDelegate.as_ref().unwrap();
        for history in [&core.chatHistoryDelegate, &coordinator.chatHistoryDelegate] {
            assert!(history.chatHistoryManager.chatExists("second-chat".into()).await.unwrap());
            assert!(!history.chatHistoryManager.chatExists("first-chat".into()).await.unwrap());
        }
        for delegate in [core.messageProcessingDelegate.clone_for_core(), coordinator.messageProcessingDelegate.clone_for_core()] {
            assert!(Arc::ptr_eq(&delegate.modelConfigManager.storage, &storage));
        }
    }
}
