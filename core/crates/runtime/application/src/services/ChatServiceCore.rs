use crate::plugins::toolpkg::ToolPkgMessageTransformBridge::ToolPkgMessageTransformBridge;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use crate::core::chat::AIMessageManager::AIMessageManager;
use crate::core::chat::ChatEnvironment;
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
use std::sync::{Arc, Mutex};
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
    wasBlocked: bool,
    suppressNextAutoDequeue: bool,
}

impl PendingChatQueueState {
    /// Creates the initial queue state for a chat.
    fn new() -> Self {
        Self {
            messages: Vec::new(),
            isExpanded: true,
            nextMessageId: 1,
            wasBlocked: false,
            suppressNextAutoDequeue: false,
        }
    }
}

/// Shares pending-message queues between every chat surface in one runtime.
#[derive(Clone)]
pub(crate) struct PendingChatQueueStore {
    stateFlow: MutableStateFlow<HashMap<String, PendingChatQueueState>>,
}

impl PendingChatQueueStore {
    /// Creates an empty queue store shared by chat runtime slots.
    pub(crate) fn new() -> Self {
        Self {
            stateFlow: MutableStateFlow::new(HashMap::new()),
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
    pub enhancedAiService: Option<EnhancedAIService>,
    pub messageProcessingDelegate: MessageProcessingDelegate,
    pub chatHistoryDelegate: ChatHistoryDelegate,
    pub messageCoordinationDelegate: Option<MessageCoordinationDelegate>,
    pub initialized: bool,
    pub onEnhancedAiServiceReady: Option<fn(&EnhancedAIService)>,
    pub additionalOnTurnComplete: Option<fn(Option<String>, i32, i32, i32)>,
    pub uiBridge: EmptyChatServiceUiBridge,
    pub attachments: Vec<AttachmentInfo>,
    pendingQueueStore: Arc<PendingChatQueueStore>,
    chatEnhancedAiServicesByChatId: Arc<Mutex<HashMap<String, EnhancedAIService>>>,
}

/// Owns one send's dependencies while every runtime slot remains available to navigation and routing.
struct ChatUserMessageStarter {
    chatId: String,
    runtime: Option<operit_plugin_sdk::js_sdk::chat::ChatRuntime>,
    service: Option<EnhancedAIService>,
    coordinationAvailable: bool,
    delegate: MessageCoordinationDelegate,
    pendingQueueStore: Arc<PendingChatQueueStore>,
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
            self.delegate.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant(&hookChatId, reply.timestamp, reply.selectedVariantIndex)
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
        if self.service.is_some() && self.coordinationAvailable {
            self.pendingQueueStore.stateFlow().update(|queues| {
                if let Some(queue) = queues.get_mut(&hookChatId) {
                    if !queue.messages.is_empty() { queue.wasBlocked = true; }
                }
            });
        }
        let mut service = self.service.ok_or_else(|| "Chat AI runtime is not initialized".to_string())?;
        if !self.coordinationAvailable { return Err("Chat coordination runtime is not initialized".to_string()); }
        self.delegate.sendUserMessage(&mut service, promptFunctionType, participantId,
            Some(hookChatId), messageText, proxySenderNameOverride, chatProviderIdOverride,
            chatModelIdOverride, attachments, replyToMessage, turnOptions, admittedLease).await
    }
}

impl ChatServiceCore {
    /// Creates a chat service core bound to the selected runtime's storage hosts.
    pub fn new(
        selectionMode: ChatSelectionMode,
        filesystem: Arc<VisualFileSystem>,
        storageHost: Arc<dyn operit_host_api::RuntimeStorageHost>,
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
    ) -> Self {
        let chatInputRuntime = Some(match selectionMode {
            ChatSelectionMode::FOLLOW_GLOBAL => operit_plugin_sdk::js_sdk::chat::ChatRuntime::Main,
            ChatSelectionMode::LOCAL_ONLY => operit_plugin_sdk::js_sdk::chat::ChatRuntime::Floating,
        });
        Self::newWithPendingQueueStore(
            selectionMode,
            chatInputRuntime,
            filesystem,
            Arc::new(PendingChatQueueStore::new()),
            storageHost,
            sqliteHost,
        )
    }

    /// Creates a chat service core backed by a queue store shared with sibling runtime slots.
    pub(crate) fn newWithPendingQueueStore(
        selectionMode: ChatSelectionMode,
        chatInputRuntime: Option<operit_plugin_sdk::js_sdk::chat::ChatRuntime>,
        filesystem: Arc<VisualFileSystem>,
        pendingQueueStore: Arc<PendingChatQueueStore>,
        storageHost: Arc<dyn operit_host_api::RuntimeStorageHost>,
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
    ) -> Self {
        let mut core = Self {
            filesystem,
            storageHost: storageHost.clone(),
            sqliteHost: sqliteHost.clone(),
            selectionMode: selectionMode.clone(),
            chatInputRuntime,
            enhancedAiService: None,
            messageProcessingDelegate: MessageProcessingDelegate::new(
                FunctionalConfigManager::withStorage(storageHost.clone()),
                ModelConfigManager::withStorage(storageHost.clone()),
            ),
            chatHistoryDelegate: ChatHistoryDelegate::withStorage(selectionMode, storageHost, sqliteHost),
            messageCoordinationDelegate: None,
            initialized: false,
            onEnhancedAiServiceReady: None,
            additionalOnTurnComplete: None,
            uiBridge: EmptyChatServiceUiBridge,
            attachments: Vec::new(),
            pendingQueueStore,
            chatEnhancedAiServicesByChatId: Arc::new(Mutex::new(HashMap::new())),
        };
        core.initializeDelegates();
        core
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
            super::LocalLlmService::executeLocalLlm(context, modelBinding, requestJson, settingsJson).await
        }
    }

    /// Opens the configured gateway on its owning device using ordinary route permissions.
    #[operit_route_macros::operit_core_route(binding = bindingKey, permission = "target:runtime.execute")]
    pub fn openLocalGatewayResponse(&self, bindingKey: String, requestJson: String)
        -> Result<operit_link::CoreStream<serde_json::Value>, String> {
        super::LocalGatewayService::response(self.runtimeToolHandler().getContext(), bindingKey, requestJson)
    }

    /// Fetches gateway models from the same device that owns its inference requests.
    #[operit_route_macros::operit_core_route(binding = bindingKey, permission = "target:runtime.execute")]
    pub fn listLocalGatewayModels(&self, bindingKey: String)
        -> impl std::future::Future<Output = Result<Vec<operit_model::ModelConfigData::AvailableProviderModel>, String>> + 'static {
        let context = self.runtimeToolHandler().getContext();
        let models = ModelConfigManager::withStorage(self.storageHost.clone());
        async move {
            super::LocalGatewayService::requireOwner(&context, &bindingKey)?;
            models.availableProviderModelsLocal(&bindingKey).await.map_err(|error| error.to_string())
        }
    }

    /// Clones the plugin execution host before releasing the borrowed chat core.
    #[operit_route_macros::operit_core_internal]
    pub fn toolPkgRouteHost(&self) -> AIToolHandler {
        self.runtimeToolHandler()
    }

    /// Executes a decorated plugin method through the ordinary Binding route catalog.
    #[operit_route_macros::operit_core_route(binding = bindingKey, permission = "target:runtime.execute")]
    #[operit_route_macros::operit_core_internal]
    pub async fn callToolPkgRoute(&self, bindingKey: String, packageName: String, methodName: String, arguments: Vec<serde_json::Value>) -> Result<serde_json::Value, String> {
        operit_tools::tools::packTool::ToolPkgRouteRuntime::invoke(self.runtimeToolHandler(), packageName, serde_json::json!({ "op": "call", "bindingKey": bindingKey, "methodName": methodName, "arguments": arguments })).await
    }

    /// Returns a captured Core stream for a decorated plugin async generator.
    #[operit_route_macros::operit_core_route(binding = bindingKey)]
    #[operit_route_macros::operit_core_internal]
    pub fn watchToolPkgRoute(&self, bindingKey: String, packageName: String, methodName: String, arguments: Vec<serde_json::Value>) -> Result<operit_link::CoreStream<serde_json::Value>, String> {
        operit_tools::tools::packTool::ToolPkgRouteRuntime::requireSpacePackage(
            &self.runtimeToolHandler(),
            &packageName,
        )?;
        Ok(operit_tools::tools::packTool::ToolPkgRouteRuntime::stream(self.runtimeToolHandler(), packageName, bindingKey, methodName, arguments))
    }

    /// Consumes a typed ReverseStream in the decorated plugin's owning runtime.
    #[operit_route_macros::operit_core_route(binding = bindingKey, permission = "target:runtime.execute")]
    #[operit_route_macros::operit_core_internal]
    pub async fn pushToolPkgRoute(&self, bindingKey: String, packageName: String, methodName: String, arguments: Vec<serde_json::Value>, inputIndex: usize, input: operit_util::stream::ReverseStream::ReverseStream<serde_json::Value>) -> Result<(), String> {
        operit_tools::tools::packTool::ToolPkgRouteRuntime::consume(
            self.runtimeToolHandler(), packageName,
            serde_json::json!({ "op":"pushOpen", "bindingKey":bindingKey, "methodName":methodName, "arguments":arguments, "inputIndex":inputIndex }), input,
        ).await
    }

    /// Returns the persistent AI service instance owned by one chat id.
    fn newEnhancedAiServiceForChat(&self, chatId: &str) -> Option<EnhancedAIService> {
        let baseService = self.enhancedAiService.as_ref()?;
        let mut services = self
            .chatEnhancedAiServicesByChatId
            .lock()
            .expect("chat enhanced AI service mutex poisoned");
        Some(
            services
                .entry(chatId.to_string())
                .or_insert_with(|| {
                    EnhancedAIService::new(
                        baseService.tool_handler.clone(),
                        baseService.provider_runtime_context.clone(),
                    )
                })
                .clone(),
        )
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
        std::future::ready(self.initializeChatHistory())
    }

    /// Initializes history once after success and leaves storage failures retryable.
    fn initializeChatHistory(&mut self) -> Result<(), String> {
        if self.initialized {
            return Ok(());
        }
        self.chatHistoryDelegate.initialize()?;
        self.initialized = true;
        self.syncTokenStatisticsForCurrentChat();
        Ok(())
    }

    #[allow(non_snake_case)]
    fn syncTokenStatisticsForCurrentChat(&mut self) {
        let chatId = self.chatHistoryDelegate.currentChatIdFlow.value();
        if let Some(delegate) = self.messageCoordinationDelegate.as_mut() {
            delegate
                .tokenStatisticsDelegate
                .setActiveChatId(chatId.clone());
            if let Some(chatId) = chatId {
                if let Some(chat) = self
                    .chatHistoryDelegate
                    .chatHistoriesFlow()
                    .value()
                    .into_iter()
                    .find(|chat| chat.id == chatId)
                {
                    // Navigation restores counters without invalidating a computed context.
                    let (windowSize, breakdown) = delegate.tokenStatisticsDelegate
                        .windowFlow(chat.id.clone()).value().1.unwrap_or((chat.currentWindowSize, None));
                    delegate.tokenStatisticsDelegate.setTokenCountsWithBreakdown(
                        Some(chat.id),
                        chat.inputTokens,
                        chat.outputTokens,
                        windowSize,
                        breakdown,
                    );
                }
            }
        }
    }

    /// Resolves the explicit or actually selected input conversation without manufacturing an empty target id.
    fn inputChatId(&self, chatIdOverride: Option<String>) -> Result<String, String> {
        let id = match chatIdOverride {
            Some(id) => id,
            None => self.chatHistoryDelegate.currentChatIdFlow.value()
                .ok_or_else(|| "Chat input has no selected conversation".to_string())?,
        };
        self.chatHistoryDelegate.requireChatExists(&id)?;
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
        let context = self.inputChatId(chatIdOverride).map(|chatId|
            self.buildChatInputHookContext(&chatId, &messageText, selectionStart, selectionEnd,
                attachmentCount, None, None, CHAT_INPUT_EVENT_INPUT_CHANGED));
        let handler = self.toolPkgHandlerForPluginHooks();
        async move {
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
    pub(crate) fn prepareChatInputSubmit(
        &self, chatId: String, text: String, attachments: Vec<AttachmentInfo>, replyToMessageTimestamp: Option<i64>,
    ) -> Result<ChatInputHookContext, String> {
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        if let Some(timestamp) = replyToMessageTimestamp {
            self.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant(&chatId, timestamp, 0)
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
        let context = self.inputChatId(chatIdOverride).and_then(|chatId| {
            let mut context = self.prepareChatInputSubmit(chatId, messageText, attachments, replyToMessageTimestamp)?;
            context.selectionStart = selectionStart;
            context.selectionEnd = selectionEnd;
            Ok(context)
        });
        let handler = self.toolPkgHandlerForPluginHooks();
        async move {
            let handler = handler?;
            let decision = ToolPkgChatInputHookBridge::dispatchRegisteredChatInputHooks(&handler, context?).await?;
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
        let starter = self.captureUserMessageStarter(chatIdOverride, &turnOptions, None);
        async move {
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
        let starter = self.captureUserMessageStarter(chatIdOverride, &turnOptions, admittedLease.as_ref());
        async move {
            starter?.start(promptFunctionType, participantId, messageText,
                proxySenderNameOverride, chatProviderIdOverride, chatModelIdOverride,
                attachments, replyToMessage, turnOptions, admittedLease).await
        }
    }

    /// Captures only shared chat state and the originating selection before any plugin or model wait.
    fn captureUserMessageStarter(
        &mut self, chatIdOverride: Option<String>, turnOptions: &ChatTurnOptions,
        admittedLease: Option<&operit_store::ChatExecutionLease::ChatExecutionLease>,
    ) -> Result<ChatUserMessageStarter, String> {
        if admittedLease.is_some() != turnOptions.deferSequenceCompletion
            || turnOptions.deferSequenceCompletion != turnOptions.nativeExecutionId.is_some() {
            return Err("Native sequence execution requires its admitted lease and exact execution identity".to_string());
        }
        if chatIdOverride.is_none() { self.initializeChatHistory()?; }
        let chatId = self.inputChatId(chatIdOverride)?;
        let service = self.newEnhancedAiServiceForChat(&chatId);
        let delegate = MessageCoordinationDelegate::forBackgroundWork(
            self.chatHistoryDelegate.clone_for_core(), self.messageProcessingDelegate.clone_for_core());
        Ok(ChatUserMessageStarter {
            chatId, runtime: self.chatInputRuntime.clone(), service, delegate,
            coordinationAvailable: self.messageCoordinationDelegate.is_some(),
            pendingQueueStore: self.pendingQueueStore.clone(),
        })
    }

    /// Commits complete original input exactly once without requesting any participant, configuration, or model.
    pub(crate) fn recordOnlySequenceInput(
        &mut self, chatId: &str, text: &str, attachments: &[AttachmentInfo], replyTimestamp: Option<i64>,
        lease: &operit_store::ChatExecutionLease::ChatExecutionLease,
    ) -> Result<MessageSendResultData, String> {
        self.chatHistoryDelegate.requireChatExists(chatId)?;
        let reply = replyTimestamp.map(|timestamp| self.chatHistoryDelegate.chatHistoryManager
            .loadChatMessageVariant(chatId, timestamp, 0).map_err(|error| error.to_string())).transpose()?;
        let content = AIMessageManager::buildRecordedUserMessageContent(text, attachments, reply.as_ref(), localAttachmentNodeId(self.runtimeStorageHost()).as_deref())?;
        let mut message = ChatMessage::new("user".to_string());
        message.roleName = "user".to_string();
        message.parts = vec![operit_model::MessagePart::MessagePart::markdown("part-0".to_string(), 0, content)];
        lease.protectRevision(message.timestamp, 0).map_err(|error| error.to_string())?;
        let committed = self.chatHistoryDelegate.commitUserMessage(chatId, message)?;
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

    /// Validates every aggregate locator against canonical records before publishing one sequence-level completion.
    pub(crate) fn finishNativeChatSequence(
        &mut self, result: &operit_tools::runtime_support::ChatSequenceFinishResultData, notifyReply: bool, hasSubmittedInput: bool,
    ) -> Result<(), String> {
        self.chatHistoryDelegate.requireChatExists(&result.chatId)?;
        if let Some(timestamp) = result.userMessageTimestamp {
            let user = self.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant(&result.chatId, timestamp, 0)
                .map_err(|error| error.to_string())?;
            if user.sender != "user" { return Err("Sequence receipt does not locate a persisted user message".to_string()); }
        }
        let mut lastAssistant = None;
        for locator in &result.assistants {
            let assistant = self.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant(
                &result.chatId, locator.messageTimestamp, locator.variantIndex).map_err(|error| error.to_string())?;
            if assistant.sender != "ai" { return Err("Sequence receipt does not locate a persisted assistant revision".to_string()); }
            lastAssistant = Some(assistant);
        }
        self.messageProcessingDelegate.finalizeSequenceAndNotify(&result.chatId, &result.status,
            result.error.as_deref(), hasSubmittedInput && result.userMessageTimestamp.is_some(), lastAssistant.as_ref(), notifyReply)
    }

    /// Resumes an AI round on the CoreNode that already owns the chat Binding.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn resume(&mut self, chatId: String) -> Result<(), String> {
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        let Some(mut service) = self.newEnhancedAiServiceForChat(&chatId) else {
            return Err(format!(
                "resume EnhancedAIService is not initialized chatId={chatId}"
            ));
        };
        let configuration = service.resolveChatConfigurationForOptions(
            &operit_providers::chat::EnhancedAIService::SendMessageOptions {
                chatId: Some(chatId.clone()),
                ..operit_providers::chat::EnhancedAIService::SendMessageOptions::new()
            },
        ).await.map_err(|error| error.to_string())?;
        self.chatHistoryDelegate.openChatHistory(chatId.clone(), false)?;
        let Some(delegate) = self.messageCoordinationDelegate.as_mut() else {
            return Err(format!("resume MessageCoordinationDelegate is not initialized chatId={chatId}"));
        };
        delegate.chatHistoryDelegate = self.chatHistoryDelegate.clone_for_core();
        delegate.messageProcessingDelegate = self.messageProcessingDelegate.clone_for_core();
        let runtimeChatHistory = self
            .chatHistoryDelegate
            .getRuntimeChatHistory(chatId.clone());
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
        self.chatHistoryDelegate = delegate.chatHistoryDelegate.clone_for_core();
        self.messageProcessingDelegate = delegate.messageProcessingDelegate.clone_for_core();
        Ok(())
    }

    /// Resumes a route continuation using the context transported with the route change.
    #[allow(non_snake_case)]
    async fn resumeFromRouteContext(
        &mut self,
        chatId: String,
        resumeContext: CoreRouteResumeContext,
    ) -> Result<(), String> {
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
        let Some(mut service) = self.newEnhancedAiServiceForChat(&chatId) else {
            return Err(format!(
                "route resume EnhancedAIService is not initialized chatId={chatId}"
            ));
        };
        let Some(delegate) = self.messageCoordinationDelegate.as_mut() else {
            return Err(format!(
                "route resume MessageCoordinationDelegate is not initialized chatId={chatId}"
            ));
        };
        // Route continuation owns an explicit chat ID and must not change UI selection.
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        delegate.chatHistoryDelegate = self.chatHistoryDelegate.clone_for_core();
        delegate.messageProcessingDelegate = self.messageProcessingDelegate.clone_for_core();
        let executionLease = ChatModelBindingService::beginExecution(
            &self.chatHistoryDelegate.chatHistoryManager, &chatId,
        )?;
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
                    .modelBindingForChat(Some(&chatId), FunctionType::CHAT)?,
                defaultTtsConfigId: support.defaultTtsConfigId()?,
            })
            .await?;
        delegate
            .sendRoutedContinuation(
                &mut service,
                chatId.clone(),
                configuration,
                executionLease,
                resumeContext,
            )
            .await?;
        self.chatHistoryDelegate = delegate.chatHistoryDelegate.clone_for_core();
        self.messageProcessingDelegate = delegate.messageProcessingDelegate.clone_for_core();
        Ok(())
    }

    /// Checks execution ownership before the Binding moves, preserving the current context.
    #[operit_route_macros::before_change_route]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn beforeChangeRoute(&mut self, chatId: String) -> Result<(), String> {
        AppLogger::i(
            "ChatServiceCore",
            &format!("route change preparing chatId={chatId}"),
        );
        let executionLease = self
            .chatHistoryDelegate
            .chatHistoryManager
            .beginChatExecution(&chatId)
            .map_err(|error| error.to_string())?;
        executionLease
            .release()
            .map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Resumes the target chat after the route change reaches the selected Core.
    #[operit_route_macros::after_change_route]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn afterChangeRoute(
        &mut self,
        chatId: String,
        resumeContext: CoreRouteResumeContext,
    ) -> Result<(), String> {
        AppLogger::i(
            "ChatServiceCore",
            &format!("route change reached target chatId={chatId}"),
        );
        self.resumeFromRouteContext(chatId, resumeContext).await
    }

    /// Reserves the current generation under Holder and completes cancellation after releasing it.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn cancelMessage(&mut self, chatId: String) -> impl std::future::Future<Output = Result<(), String>> + 'static {
        let turn = self.messageProcessingDelegate.readCurrentTurnCancellationSnapshot(chatId.clone());
        let processing = self.messageProcessingDelegate.clone_for_core();
        let mut history = self.chatHistoryDelegate.clone_for_core();
        let pending = self.messageProcessingDelegate.cancelMessage(chatId.clone(), move |result| {
            let partialMessage = match result {
                Ok(message) => message,
                Err(error) => {
                    processing.failTurnReceipt(&chatId, error.clone());
                    return Err(error);
                }
            };
            if let (Some(turn), Some(partial)) = (turn, &partialMessage) {
                if turn.turnOptions.persistTurn {
                    if let Err(error) = history.commitAssistantMessageSegment(chatId.clone(), partial.clone(), None) {
                        processing.failTurnReceipt(&chatId, error.clone());
                        return Err(error);
                    }
                }
            }
            processing.completeCancelledTurnReceipt(&chatId, partialMessage.as_ref());
            Ok(partialMessage)
        });
        async move { pending.await.map(|_| ()) }
    }

    /// Guides the active logical turn without cancelling its current model or tool round.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn steerMessage(&mut self, chatId: String, messageText: String) -> Result<(), String> {
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        self.messageProcessingDelegate.steerMessage(chatId, messageText)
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
        let mut queueStateByChatId = self.pendingQueueStateFlow().value();
        let queueState = queueStateByChatId
            .entry(chatId.clone())
            .or_insert_with(PendingChatQueueState::new);
        let messageId = queueState.nextMessageId;
        queueState.nextMessageId += 1;
        // The caller may have added/replaced attachments or switched chats while this call
        // was in transit. Only this chat's exact submitted records belong to the queue.
        if self.chatHistoryDelegate.currentChatIdFlow.value().as_deref() == Some(chatId.as_str()) {
            self.attachments.retain(|attachment| !attachments.contains(attachment));
        }
        queueState.messages.push(PendingQueueMessageItem {
            id: messageId,
            text: messageText,
            attachments,
        });
        queueState.isExpanded = true;
        queueState.wasBlocked = true;
        self.pendingQueueStateFlow().set_value(queueStateByChatId);
    }

    /// Deletes one queued message from a specific chat.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn deletePendingQueueMessage(&mut self, chatId: String, messageId: i64) {
        let mut queueStateByChatId = self.pendingQueueStateFlow().value();
        let Some(queueState) = queueStateByChatId.get_mut(&chatId) else {
            return;
        };
        queueState.messages.retain(|item| item.id != messageId);
        self.pendingQueueStateFlow().set_value(queueStateByChatId);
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
        let shouldSuppressAutoDequeue = suppressNextAutoDequeue && self.messageProcessingDelegate.isChatProcessing(&chatId);
        let mut queueStateByChatId = self.pendingQueueStateFlow().value();
        let queueState = queueStateByChatId.get_mut(&chatId)?;
        let messageIndex = queueState
            .messages
            .iter()
            .position(|item| item.id == messageId)?;
        let message = queueState.messages.remove(messageIndex);
        if shouldSuppressAutoDequeue && !queueState.messages.is_empty() {
            queueState.suppressNextAutoDequeue = true;
        }
        self.pendingQueueStateFlow().set_value(queueStateByChatId);
        Some(message)
    }

    /// Clears a manual-send suppression after that message is not delivered.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn clearPendingQueueAutoDequeueSuppression(&mut self, chatId: String) {
        let mut queueStateByChatId = self.pendingQueueStateFlow().value();
        let Some(queueState) = queueStateByChatId.get_mut(&chatId) else {
            return;
        };
        if !queueState.suppressNextAutoDequeue {
            return;
        }
        queueState.suppressNextAutoDequeue = false;
        self.pendingQueueStateFlow().set_value(queueStateByChatId);
    }

    /// Atomically removes the next queued message after a chat becomes ready.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn takeNextPendingQueueMessageIfReady(
        &mut self,
        chatId: String,
    ) -> Option<PendingQueueMessageItem> {
        if self.messageProcessingDelegate.isChatProcessing(&chatId) {
            return None;
        }
        let mut queueStateByChatId = self.pendingQueueStateFlow().value();
        let queueState = queueStateByChatId.get_mut(&chatId)?;
        if !queueState.wasBlocked {
            return None;
        }
        queueState.wasBlocked = false;
        if queueState.suppressNextAutoDequeue {
            queueState.suppressNextAutoDequeue = false;
            self.pendingQueueStateFlow().set_value(queueStateByChatId);
            return None;
        }
        let Some(message) = queueState.messages.first().cloned() else {
            self.pendingQueueStateFlow().set_value(queueStateByChatId);
            return None;
        };
        queueState.messages.remove(0);
        self.pendingQueueStateFlow().set_value(queueStateByChatId);
        Some(message)
    }

    /// Inserts a rejected queued message back at the front of its chat queue.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn restorePendingQueueMessage(&mut self, chatId: String, message: PendingQueueMessageItem) {
        let mut queueStateByChatId = self.pendingQueueStateFlow().value();
        let queueState = queueStateByChatId
            .entry(chatId)
            .or_insert_with(PendingChatQueueState::new);
        if queueState.messages.iter().any(|item| item.id == message.id) {
            return;
        }
        queueState.nextMessageId = queueState.nextMessageId.max(message.id + 1);
        queueState.messages.insert(0, message);
        self.pendingQueueStateFlow().set_value(queueStateByChatId);
    }

    /// Updates whether a chat's pending-message queue is expanded in the UI.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn setPendingQueueExpanded(&mut self, chatId: String, isExpanded: bool) {
        let mut queueStateByChatId = self.pendingQueueStateFlow().value();
        let queueState = queueStateByChatId
            .entry(chatId)
            .or_insert_with(PendingChatQueueState::new);
        queueState.isExpanded = isExpanded;
        self.pendingQueueStateFlow().set_value(queueStateByChatId);
    }

    /// Splits markdown content into stable render events for the client.
    pub fn splitMarkdownContent(&self, content: String) -> Vec<MarkdownStreamEvent> {
        let mut events = MarkdownRenderEventStream::fromContent(content);
        let handler = self.runtimeToolHandler();
        for event in &mut events { handler.decorateToolDisplayEvent(event); }
        events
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
        let depths = if !messages.is_empty() && ToolPkgMessageTransformBridge::hasDisplayHooks(&handler) { self.chatHistoryDelegate.chatHistoryManager
            .loadChatMessageDepths(&chatId, &messages.iter().map(|message| message.timestamp).collect::<Vec<_>>())
            .map_err(|error| error.to_string()) } else { Ok(vec![0; messages.len()]) };
        async move {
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
    pub async fn ensureRoutedChat(&mut self, chatId: String) -> Result<(), String> {
        self.chatHistoryDelegate
            .chatHistoryManager
            .ensureRoutedChat(chatId)
            .map_err(|error| error.to_string())
    }

    /// Creates an unpublished draft from an explicit source and opaque plugin input.
    pub async fn createNewChat(
        &mut self,
        setAsCurrentChat: bool,
        sourceChatId: Option<String>,
        parentChatId: Option<String>,
        workspaceId: Option<String>,
        input: Option<serde_json::Value>,
    ) -> Result<String, String> {
        let service = self
            .enhancedAiService
            .as_ref()
            .ok_or_else(|| "Chat creation requires an initialized AI runtime".to_string())?
            .clone();
        let chatId = self
            .chatHistoryDelegate
            .createNewChat(
                &service,
                setAsCurrentChat,
                sourceChatId,
                parentChatId,
                workspaceId,
                input,
            )
            .await?;
        if setAsCurrentChat {
            self.initialized = true;
        }
        self.syncTokenStatisticsForCurrentChat();
        Ok(chatId)
    }

    /// Opens canonical history without requiring or synthesizing a plugin execution configuration.
    pub async fn switchChat(&mut self, chatId: String) -> Result<(), String> {
        self.chatHistoryDelegate.openChatHistory(chatId, true)?;
        self.initialized = true;
        self.syncTokenStatisticsForCurrentChat();
        Ok(())
    }

    /// Opens canonical history without requiring or synthesizing a plugin execution configuration.
    pub async fn switchChatLocal(&mut self, chatId: String) -> Result<(), String> {
        self.chatHistoryDelegate.openChatHistory(chatId, false)?;
        self.initialized = true;
        self.syncTokenStatisticsForCurrentChat();
        Ok(())
    }

    /// Returns the effective conversation model without modifying the global chat binding.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatModelBinding(&self, chatId: String) -> Result<FunctionModelBinding, String> {
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        ChatModelBindingService::resolve(&self.chatHistoryDelegate.chatHistoryManager, &chatId)
    }

    /// Saves the conversation's SQL selection; selecting the global pair resumes inheritance.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn setChatModelBinding(
        &self,
        chatId: String,
        binding: Option<FunctionModelBinding>,
    ) -> Result<(), String> {
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        let global = self.functionalConfigManager()
            .getModelBindingForFunction(FunctionType::CHAT)
            .map_err(|error| error.to_string())?;
        let binding = binding.filter(|binding| {
            binding.providerId != global.providerId || binding.modelId != global.modelId
        });
        ChatModelBindingService::write(
            &self.chatHistoryDelegate.chatHistoryManager,
            &self.modelConfigManager(),
            &chatId,
            binding,
        )
    }

    /// Resolves and publishes only generic display identity, ordered participants and plugin-authored initialization data.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatConfiguration(
        &self,
        chatId: String,
    ) -> impl std::future::Future<Output = Result<ChatConfigurationDisplayResult, String>> + 'static {
        let captured = self.chatHistoryDelegate.requireChatExists(&chatId).and_then(|()| {
            let service = self.enhancedAiService.clone()
                .ok_or_else(|| "Chat display requires an initialized plugin runtime".to_string())?;
            Ok((service, self.chatHistoryDelegate.clone_for_core()))
        });
        async move {
            let (service, history) = captured?;
            let mut api=ChatConfigurationApi::ready(&service.tool_handler).await;
            let support=service.provider_runtime_context.support();
            let configuration=api.resolveDisplay(ChatConfigurationRequest {
                purpose: ChatConfigurationPurpose::Display,
                chatId: Some(chatId.clone()),
                chatExtension: None,
                participantId: None,
                promptFunctionType: PromptFunctionType::CHAT,
                defaultModelBinding: support.modelBindingForChat(Some(&chatId), FunctionType::CHAT)?,
                defaultTtsConfigId: support.defaultTtsConfigId()?,
            }).await?;
            history
                .publishChatConfiguration(&chatId, configuration.clone());
            Ok(configuration)
        }
    }

    /// Resolves the message author through the current chat configuration for model and voice playback.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn chatConfigurationForMessage(
        &self,
        chatId: String,
        messageTimestamp: i64,
        variantIndex: i32,
    ) -> Result<ChatConfigurationResult, String> {
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        let service = self.enhancedAiService.as_ref().ok_or_else(|| {
            "Message configuration requires an initialized AI runtime".to_string()
        })?;
        let mut api = ChatConfigurationApi::ready(&service.tool_handler).await;
        let target = operit_model::PluginExtensionTarget::PluginExtensionTarget::Message {
            chatId: chatId.clone(),
            messageTimestamp,
            variantIndex,
        };
        let extensions = self.chatHistoryDelegate.chatHistoryManager.readPluginExtensions(&target).map_err(|error| error.to_string())?;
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
                .modelBindingForChat(Some(&chatId), FunctionType::CHAT)?,
            defaultTtsConfigId: support.defaultTtsConfigId()?,
        })
        .await
    }

    /// Resolves the exact execution participant without matching display names or changing the active binding.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn chatConfigurationForParticipant(
        &self,
        chatId: String,
        participantId: String,
    ) -> Result<ChatConfigurationResult, String> {
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        if participantId.trim().is_empty() {
            return Err("Chat execution participant id is empty".to_string());
        }
        let service = self
            .enhancedAiService
            .as_ref()
            .ok_or_else(|| "Chat configuration requires an initialized AI runtime".to_string())?;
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

    /// Persists a real local history selection without requiring an execution configuration.
    pub fn syncCurrentChatIdToGlobal(&mut self) -> Result<(), String> {
        let chatId = self
            .chatHistoryDelegate
            .currentChatIdFlow
            .value()
            .ok_or_else(|| "Global chat synchronization requires a selected chat".to_string())?;
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        self.chatHistoryDelegate
            .chatHistoryManager
            .setCurrentChatId(chatId)
            .map_err(|error| error.to_string())
    }

    /// Deletes a conversation through its configuration owner and history lifecycle.
    pub async fn deleteChatHistory(&mut self, chatId: String) -> Result<bool, String> {
        let service = self
            .enhancedAiService
            .as_ref()
            .ok_or("Chat deletion requires an initialized runtime")?;
        if !self.chatHistoryDelegate.chatHistoryManager
            .canDeleteChatHistory(chatId.clone())
            .map_err(|error| error.to_string())?
        {
            return Err(format!("Chat is locked or does not exist: {chatId}"));
        }
        self.messageProcessingDelegate
            .cancelMessageForDestructiveMutation(chatId.clone())
            .await?;
        let backupChatId = chatId.clone();
        let backupWorkspacePath = self
            .chatHistoryDelegate
            .chatHistoryManager
            .loadChatHistory(chatId.clone())
            .map_err(|error| error.to_string())?
            .and_then(|chat| self.chatHistoryDelegate.primaryWorkspacePathForChat(&chat));
        let deleted = self
            .chatHistoryDelegate
            .deleteChatHistory(service, chatId.clone())
            .await?;
        self.pendingQueueStateFlow().update(|queues| {
            queues.remove(&chatId);
        });
        if deleted {
            if let Some(workspacePath) = backupWorkspacePath {
                WorkspaceBackupManager::getInstance(self.runtimeToolHandler().getContext())
                    .deleteChatState(workspacePath, Some(backupChatId));
            }
        }
        self.syncTokenStatisticsForCurrentChat();
        Ok(deleted)
    }

    /// Stops deleted conversations without saving partial output or repeating plugin-owned deletion.
    pub(crate) async fn applySynchronizedChatDeletion(&mut self, chatId: String) -> Result<(), String> {
        self.chatHistoryDelegate.prepareChatForDestructiveMutation(chatId.clone());
        self.messageProcessingDelegate
            .cancelMessageForDestructiveMutation(chatId.clone())
            .await?;
        self.pendingQueueStateFlow().update(|queues| {
            queues.remove(&chatId);
        });
        self.chatHistoryDelegate.clearDeletedChatState(chatId)?;
        self.syncTokenStatisticsForCurrentChat();
        Ok(())
    }

    /// Deletes one message from an explicit chat by message timestamp.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn deleteMessage(&mut self, chatId: String, messageTimestamp: i64) {
        self.chatHistoryDelegate
            .deleteMessageInChatByTimestamp(chatId, messageTimestamp);
    }

    /// Deletes multiple messages from an explicit chat by message timestamps.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn deleteMessages(&mut self, chatId: String, messageTimestamps: Vec<i64>) -> bool {
        self.chatHistoryDelegate
            .deleteMessagesInChatByTimestamps(chatId, messageTimestamps)
    }

    /// Projects the displayed marker locally without requesting the remote history again.
    pub fn chatSwitchInstruction(&self, message: ChatMessage) -> Result<String, String> {
        ChatEnvironment::switchInstruction(&message)
    }

    /// Replaces the content of one message and refreshes the stable context window.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn updateMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
        editedContent: String,
    ) -> bool {
        let currentMessages = self
            .chatHistoryDelegate
            .chatMessagesSnapshotForChat(chatId.clone());
        let Some(mut editedMessage) = currentMessages
            .into_iter()
            .find(|message| message.timestamp == messageTimestamp)
        else {
            return false;
        };
        match editedMessage.sender.as_str() {
            "ai" => match MessagePartCodec::parseAssistantMarkup(&editedContent) {
                Ok(parts) => editedMessage.parts = parts,
                Err(error) => {
                    AppLogger::e(
                        "ChatServiceCore",
                        &format!("cannot update assistant message: invalid markup: {error}"),
                    );
                    return false;
                }
            },
            "user" | "summary" => editedMessage.replace_with_markdown(editedContent),
            "switch" => {
                if let Err(error) = ChatEnvironment::editSwitch(&mut editedMessage, &editedContent) {
                    AppLogger::e("ChatServiceCore", &format!("cannot update switch: {error}"));
                    return false;
                }
            }
            sender => {
                AppLogger::e(
                    "ChatServiceCore",
                    &format!("cannot update message from unsupported sender: {sender}"),
                );
                return false;
            }
        };
        let depth = self.chatHistoryDelegate.chatHistoryManager
            .loadChatMessageDepths(&chatId, &[messageTimestamp])
            .expect("message depth query must succeed")[0];
        let transformHandler = self.runtimeToolHandler();
        self.chatHistoryDelegate.prepareChatForDestructiveMutation(chatId.clone());
        let editedMessage = match ToolPkgMessageTransformBridge::transform(
            &transformHandler, &chatId, editedMessage, "before_persist", depth, true,
        ).await {
            Ok(message) => message,
            Err(error) => { AppLogger::e("ChatServiceCore", &error); return false; }
        };
        self.chatHistoryDelegate
            .addMessageToChat(editedMessage, Some(chatId.clone()));
        if let Some(mut service) = self.newEnhancedAiServiceForChat(&chatId) {
            if let Some(delegate) = self.messageCoordinationDelegate.as_mut() {
                delegate.chatHistoryDelegate = self.chatHistoryDelegate.clone_for_core();
                delegate
                    .refreshStableContextWindow(
                        &mut service,
                        Some(chatId.clone()),
                        None,
                        Some(PromptFunctionType::CHAT),
                        None,
                        None)
                    .await;
                self.chatHistoryDelegate = delegate.chatHistoryDelegate.clone_for_core();
            }
        }
        true
    }

    /// Deletes the selected message and every following message in an explicit chat.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn deleteMessagesFrom(&mut self, chatId: String, messageTimestamp: i64) -> bool {
        let deleted = self
            .chatHistoryDelegate
            .deleteMessagesFromTimestamp(chatId.clone(), messageTimestamp);
        if deleted {
            if let Some(delegate) = self.getTokenStatisticsDelegate() {
                delegate.clearContextBreakdown(Some(chatId));
            }
        }
        deleted
    }

    /// Deletes one alternate response variant from a message timestamp.
    #[allow(non_snake_case)]
    pub fn deleteMessageVariant(&mut self, timestamp: i64, variantIndex: i32) {
        self.chatHistoryDelegate
            .deleteMessageVariant(timestamp, variantIndex);
        if let Some(chatId) = self.chatHistoryDelegate.currentChatIdFlow.value() {
            if let Some(delegate) = self.getTokenStatisticsDelegate() {
                delegate.clearContextBreakdown(Some(chatId));
            }
        }
    }

    /// Selects the displayed response variant for one message timestamp.
    #[allow(non_snake_case)]
    pub fn selectMessageVariant(&mut self, timestamp: i64, selectedVariantIndex: i32) {
        self.chatHistoryDelegate
            .selectMessageVariant(timestamp, selectedVariantIndex);
        if let Some(chatId) = self.chatHistoryDelegate.currentChatIdFlow.value() {
            if let Some(delegate) = self.getTokenStatisticsDelegate() {
                delegate.clearContextBreakdown(Some(chatId));
            }
        }
    }

    /// Creates and resolves a branch with its source's persisted opaque binding before selecting it.
    pub async fn createBranch(
        &mut self,
        upToMessageTimestamp: Option<i64>,
    ) -> Result<String, String> {
        let service = self
            .enhancedAiService
            .as_ref()
            .cloned()
            .ok_or_else(|| "Branch creation requires an initialized AI runtime".to_string())?;
        let chatId = self
            .chatHistoryDelegate
            .createBranch(&service, upToMessageTimestamp)
            .await?;
        self.initialized = true;
        self.syncTokenStatisticsForCurrentChat();
        self.messageProcessingDelegate.scrollToBottom();
        Ok(chatId)
    }

    /// Generates and inserts a summary message around the selected user or AI message.
    #[allow(non_snake_case)]
    pub async fn insertSummary(&mut self, message: ChatMessage) -> bool {
        if message.sender != "user" && message.sender != "ai" {
            return self.summaryInsertionFailed(None, "chat.summary.position".to_string());
        }
        let Some(currentChatId) = self.chatHistoryDelegate.currentChatIdFlow.value() else {
            return self.summaryInsertionFailed(None, "chat.summary.unavailable".to_string());
        };
        let Some(mut enhancedAiService) = self.newEnhancedAiServiceForChat(&currentChatId) else {
            return self.summaryInsertionFailed(Some(currentChatId), "chat.summary.unavailable".to_string());
        };
        self.messageProcessingDelegate
            .setInputProcessingStateForChat(
                currentChatId.clone(),
                InputProcessingState::Summarizing {
                    message: String::new(),
                },
            );
        let beforeTimestamp = if message.sender == "ai" {
            Some(message.timestamp)
        } else {
            None
        };
        let afterTimestamp = if message.sender == "user" {
            Some(message.timestamp)
        } else {
            None
        };
        let messagesToSummarize = self
            .chatHistoryDelegate
            .loadMessagesForSummaryInsertion(currentChatId.clone(), afterTimestamp, beforeTimestamp)
            .into_iter()
            .filter(|message| matches!(message.sender.as_str(), "user" | "ai" | "switch"))
            .collect::<Vec<_>>();
        if messagesToSummarize.is_empty() {
            return self.summaryInsertionFailed(Some(currentChatId), "chat.summary.position".to_string());
        }
        let configuration = match enhancedAiService.resolveChatConfigurationForOptions(
            &operit_providers::chat::EnhancedAIService::SendMessageOptions {
                chatId: Some(currentChatId.clone()),
                ..operit_providers::chat::EnhancedAIService::SendMessageOptions::new()
            },
        ).await {
            Ok(configuration) => configuration,
            Err(error) => {
                return self.summaryInsertionFailed(Some(currentChatId), error.to_string());
            }
        };
        // Generation must not persist a summary boundary before valid content exists.
        let chat = match self.chatHistoryDelegate.chatHistoryManager.loadChatHistory(currentChatId.clone()) {
            Ok(Some(chat)) => chat,
            Ok(None) => return self.summaryInsertionFailed(Some(currentChatId), "chat.summary.unavailable".into()),
            Err(error) => return self.summaryInsertionFailed(Some(currentChatId), error.to_string()),
        };
        let summaryOptions = match self.chatHistoryDelegate.summaryOptionsForChat(&chat, PromptFunctionType::CHAT) {
            Ok(options) => options,
            Err(error) => return self.summaryInsertionFailed(Some(currentChatId), error),
        };
        let summaryToast = self.messageProcessingDelegate.toastEventFlow.clone();
        let preview = self.chatHistoryDelegate.beginSummaryPreview(currentChatId.clone(), beforeTimestamp, afterTimestamp);
        let summaryMessage = match AIMessageManager::summarizeMemory(
            &mut enhancedAiService,
            messagesToSummarize,
            false,
            currentChatId.clone(),
            &configuration,
            summaryOptions,
            Some(preview.stream.clone()),
            None,
            std::sync::Arc::new(move |error| {
                AppLogger::w("ChatSummary", &format!("Summary retry: {error}"));
                summaryToast.set_value(Some("chat.summary.retry".into()));
            }),
        )
        .await
        .map_err(MessageCoordinationDelegate::summaryErrorMessage)
        .and_then(|summary| summary.ok_or_else(|| "No valid conversation summary was generated".to_string()))
        {
            Ok(summaryMessage) => summaryMessage,
            Err(error) => {
                AppLogger::e("ChatSummary", &format!("Summary insertion failed for {currentChatId}: {error}"));
                return self.summaryInsertionFailed(Some(currentChatId), error);
            }
        };

        match self.chatHistoryDelegate.addSummaryMessage(
            summaryMessage,
            beforeTimestamp,
            afterTimestamp,
            currentChatId.clone(),
            None,
        ) {
            Ok(Some(_)) => {},
            Ok(None) => return self.summaryInsertionFailed(Some(currentChatId), "chat.summary.position".to_string()),
            Err(error) => return self.summaryInsertionFailed(Some(currentChatId), error),
        }
        drop(preview);
        if let Some(delegate) = self.messageCoordinationDelegate.as_mut() {
            delegate.chatHistoryDelegate = self.chatHistoryDelegate.clone_for_core();
            delegate.messageProcessingDelegate = self.messageProcessingDelegate.clone_for_core();
            let _ = delegate
                .refreshStableContextWindow(
                    &mut enhancedAiService,
                    Some(currentChatId.clone()),
                    None,
                    None,
                    None,
                    None,
                )
                .await;
            self.chatHistoryDelegate = delegate.chatHistoryDelegate.clone_for_core();
            self.messageProcessingDelegate = delegate.messageProcessingDelegate.clone_for_core();
        }
        self.messageProcessingDelegate
            .setInputProcessingStateForChat(currentChatId, InputProcessingState::Idle);
        true
    }

    /// Reports manual-summary failures through the application's notice surface.
    #[allow(non_snake_case)]
    fn summaryInsertionFailed(&mut self, chatId: Option<String>, reason: String) -> bool {
        if let Some(chatId) = chatId {
            self.messageProcessingDelegate
                .setInputProcessingStateForChat(chatId, InputProcessingState::Idle);
        }
        AppLogger::e("ChatSummary", &format!("Summary insertion failed: {reason}"));
        self.messageProcessingDelegate.showToast(
            if reason.starts_with("chat.summary.") || reason.starts_with("chat.context.limit:") {
                reason
            } else {
                "chat.summary.failed".into()
            },
        );
        false
    }

    /// Returns branch chats that were derived from the requested parent chat.
    pub fn getBranches(&self, parentChatId: String) -> Vec<operit_model::ChatHistory::ChatHistory> {
        self.chatHistoryDelegate.getBranches(parentChatId)
    }

    /// Captures manual compaction before releasing Holder for configuration, model and storage work.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn compactChat(&mut self, chatId: Option<String>)
        -> impl std::future::Future<Output = Result<bool, String>> + 'static {
        let captured = (|| {
            let targetChatId = match chatId {
                Some(id) if !id.trim().is_empty() => id,
                _ => self.chatHistoryDelegate.currentChatIdFlow.value().ok_or_else(|| "No chat is active".to_string())?,
            };
            let executionLease = ChatModelBindingService::beginExecution(
                &self.chatHistoryDelegate.chatHistoryManager, &targetChatId,
            )?;
            let service = self.newEnhancedAiServiceForChat(&targetChatId);
            let coordinator = self.messageCoordinationDelegate.as_ref()
                .map(MessageCoordinationDelegate::clone_for_core);
            Ok::<_, String>((targetChatId, executionLease, service, coordinator))
        })();
        async move {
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
    pub fn updateChatLocked(&mut self, chatId: String, locked: bool) {
        self.chatHistoryDelegate.updateChatLocked(chatId, locked);
    }

    /// Updates whether a chat is pinned in chat history ordering.
    /// Updates native folder membership independently of plugin role bindings.
    pub fn updateChatGroups(&mut self, chatIds: Vec<String>, groupName: Option<String>) -> Result<(), String> {
        self.chatHistoryDelegate.updateChatGroups(chatIds, groupName)
    }

    pub fn updateChatPinned(&mut self, chatId: String, pinned: bool) {
        self.chatHistoryDelegate.updateChatPinned(chatId, pinned);
    }

    /// Promotes a child conversation to a root without changing its contents or bindings.
    pub fn promoteChatToRoot(&mut self, chatId: String) -> Result<(), String> {
        self.chatHistoryDelegate.promoteChatToRoot(chatId)
    }

    /// Reorders only real chat identifiers; all plugin grouping stays outside Core.
    pub fn updateChatOrder(
        &mut self,
        reorderedHistories: Vec<ChatHistoryListItem>,
        movedItem: ChatHistoryListItem,
    ) -> Result<(), String> {
        self.chatHistoryDelegate
            .updateChatOrder(reorderedHistories, movedItem)
    }

    /// Removes every message from the currently selected chat.
    pub fn clearCurrentChat(&mut self) {
        let chatId = self.chatHistoryDelegate.currentChatIdFlow.value();
        self.chatHistoryDelegate.clearCurrentChat();
        if let Some(chatId) = chatId {
            if let Some(delegate) = self.getTokenStatisticsDelegate() {
                delegate.clearContextBreakdown(Some(chatId));
            }
        }
    }

    /// Serializes all chat histories into a JSON archive string.
    #[allow(non_snake_case)]
    pub fn exportChatHistoriesToJson(&self) -> Result<String, String> {
        self.chatHistoryDelegate
            .chatHistoryManager
            .exportChatHistoriesToJson()
            .map_err(|error| error.to_string())
    }

    /// Imports chat histories from a JSON archive string.
    #[allow(non_snake_case)]
    pub fn importChatHistoriesFromJson(
        &mut self,
        jsonString: String,
    ) -> Result<ChatImportResult, String> {
        let result = self
            .chatHistoryDelegate
            .chatHistoryManager
            .importChatHistoriesFromJson(jsonString)
            .map_err(|error| error.to_string())?;
        Ok(result)
    }

    /// Updates the stored title of a chat history.
    pub fn updateChatTitle(&mut self, chatId: String, title: String) {
        self.chatHistoryDelegate.updateChatTitle(chatId, title);
    }

    /// Mounts a selected folder and propagates path validation and persistence errors.
    #[allow(non_snake_case)]
    pub fn bindChatToWorkspace(&mut self, chatId: String, workspace: String) -> Result<(), String> {
        self.chatHistoryDelegate
            .bindChatToFolderPath(chatId, workspace)
            .map(|_| ())
    }

    /// Removes the selected folder from the chat's shared workspace.
    #[allow(non_snake_case)]
    pub fn unmountChatWorkspaceFolder(
        &mut self,
        chatId: String,
        folderName: String,
        folderPath: String,
    ) -> Result<(), String> {
        self.chatHistoryDelegate
            .unmountWorkspaceFolder(chatId, folderName, folderPath)
    }

    /// Moves a chat to an existing workspace without changing mounted folders.
    #[allow(non_snake_case)]
    pub fn moveChatToWorkspace(
        &mut self,
        chatId: String,
        workspaceId: String,
    ) -> Result<(), String> {
        let workspaceId = workspaceId.trim().to_string();
        if workspaceId.is_empty() {
            return Err("workspace id is required".to_string());
        }
        self.chatHistoryDelegate
            .chatHistoryManager
            .loadChatHistory(chatId.clone())
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
        self.chatHistoryDelegate
            .chatHistoryManager
            .getWorkspace(&workspaceId)
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("workspace does not exist: {workspaceId}"))?;
        self.chatHistoryDelegate
            .chatHistoryManager
            .updateChatWorkspaceId(chatId.clone(), Some(workspaceId))
            .map_err(|error| error.to_string())?;
        self.chatHistoryDelegate.notifyChatWorkspaceChanged(&chatId);
        Ok(())
    }

    /// Creates the default workspace directory for a chat and returns its path.
    #[allow(non_snake_case)]
    pub fn createAndGetDefaultWorkspace(
        &mut self,
        chatId: String,
        projectType: Option<String>,
    ) -> String {
        WorkspaceUtils::createAndGetDefaultWorkspace(self.runtimeStorageHost(), chatId, projectType)
            .expect("WorkspaceUtils.createAndGetDefaultWorkspace must succeed")
    }

    /// Registers one named workspace with a shared area and an identity-local project area.
    #[allow(non_snake_case)]
    pub fn createAndBindWorkspace(
        &mut self,
        chatId: String,
        name: String,
    ) -> Result<String, String> {
        let name = name.trim().to_owned();
        let manager = &self.chatHistoryDelegate.chatHistoryManager;
        manager.loadChatHistory(chatId.clone()).map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
        if manager.listWorkspaces().map_err(|error| error.to_string())?
            .iter().any(|workspace| workspace.name.eq_ignore_ascii_case(&name)) {
            return Err(format!("Workspace already exists: {name}"));
        }
        for shared in [true, false] { self.requireMissingWorkspaceDirectory(&name, shared)?; }
        let workspacePath = self.createWorkspaceDirectory(&name, true)?;
        let localPath = self.createWorkspaceDirectory(&name, false)?;
        let workspace = self
            .chatHistoryDelegate
            .chatHistoryManager
            .createWorkspace(
                name.clone(),
                vec![
                    operit_model::Workspace::WorkspaceFolder { name: name.clone(), path: workspacePath.clone() },
                    operit_model::Workspace::WorkspaceFolder { name: format!("{name}（非共享）"), path: localPath },
                ],
            )
            .map_err(|error| error.to_string())?;
        self.chatHistoryDelegate
            .chatHistoryManager
            .updateChatWorkspaceId(chatId.clone(), Some(workspace.id))
            .map_err(|error| error.to_string())?;
        self.chatHistoryDelegate.notifyChatWorkspaceChanged(&chatId);
        Ok(workspacePath)
    }

    /// Restores only the missing internal area, always using the registered workspace name.
    pub fn createAndMountWorkspaceFolder(
        &mut self,
        chatId: String,
        shared: bool,
    ) -> Result<(), String> {
        let workspace = self.chatHistoryDelegate.chatHistoryManager.getWorkspaceForChat(&chatId)
            .map_err(|error| error.to_string())?.ok_or("No workspace is bound")?;
        if !self.missingInternalWorkspaceFolders(chatId.clone())?.contains(&shared) {
            return Err("This workspace already has this internal folder type".into());
        }
        let alias = if shared { workspace.name.clone() } else { format!("{}（非共享）", workspace.name) };
        if workspace.folders.iter().any(|folder| folder.name == alias) {
            return Err(format!("Workspace folder name is already mounted: {alias}"));
        }
        let path = self.workspaceDirectoryPath(&workspace.name, shared)?;
        let existing = self.filesystem.fileExists(&path)?;
        if existing.exists && !existing.isDirectory {
            return Err(format!("Internal workspace path is not a directory: {path}"));
        }
        if existing.exists {
            // Reattaching an explicitly requested existing internal area preserves its files.
            let claimed = self.chatHistoryDelegate.chatHistoryManager.listWorkspaces().map_err(|error| error.to_string())?
                .iter().any(|other| other.id != workspace.id && other.folders.iter().any(|folder| folder.path == path));
            if claimed { return Err("Internal folder belongs to another workspace".into()); }
        } else { self.createWorkspaceDirectory(&workspace.name, shared)?; }
        self.chatHistoryDelegate.bindChatToNamedFolderPath(chatId, path, Some(alias)).map(|_| ())
    }

    /// Offers only the internal storage scopes absent from the registered workspace.
    pub fn missingInternalWorkspaceFolders(&self, chatId: String) -> Result<Vec<bool>, String> {
        let workspace = self.chatHistoryDelegate.chatHistoryManager.getWorkspaceForChat(&chatId)
            .map_err(|error| error.to_string())?.ok_or("No workspace is bound")?;
        Ok([true, false].into_iter().filter(|shared| !workspace.folders.iter()
            .any(|folder| VfsPath::workspaceFolderSharing(&folder.path) == Some(*shared))).collect())
    }

    /// Derives the single named location in the selected internal storage scope.
    fn workspaceDirectoryPath(&self, name: &str, shared: bool) -> Result<String, String> {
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
    fn requireMissingWorkspaceDirectory(&self, name: &str, shared: bool) -> Result<String, String> {
        let path = self.workspaceDirectoryPath(name, shared)?;
        if self.filesystem.fileExists(&path)?.exists {
            return Err(format!("Workspace folder already exists: {name}"));
        }
        Ok(path)
    }

    /// Creates a named internal directory after checking its storage namespace.
    fn createWorkspaceDirectory(&self, name: &str, shared: bool) -> Result<String, String> {
        let path = self.requireMissingWorkspaceDirectory(name, shared)?;
        let storage = self.runtimeStorageHost();
        if shared {
            return WorkspaceUtils::createAndGetDefaultWorkspace(storage, name.into(), Some("blank".into()));
        }
        self.filesystem.makeDirectory(&path, true)?;
        Ok(path)
    }

    /// Deletes a workspace's shared default area and bindings while preserving chats and mounted files.
    #[allow(non_snake_case)]
    pub fn deleteWorkspace(&mut self, workspaceId: String) -> Result<(), String> {
        let manager = &self.chatHistoryDelegate.chatHistoryManager;
        let workspace = manager
            .getWorkspace(&workspaceId)
            .map_err(|error| error.to_string())?;
        let chats = manager
            .loadChatHistories()
            .map_err(|error| error.to_string())?
            .into_iter()
            .filter(|chat| chat.workspaceId.as_deref() == Some(workspaceId.as_str()))
            .collect::<Vec<_>>();
        if let Some(workspace) = workspace {
            let others = manager
                .listWorkspaces()
                .map_err(|error| error.to_string())?
                .into_iter()
                .filter(|other| other.id != workspaceId)
                .collect::<Vec<_>>();
            WorkspaceUtils::deleteWorkspaceFiles(self.runtimeStorageHost(), &self.filesystem, &workspace, &others)?;
        } else if chats.is_empty() {
            return Err(format!("workspace does not exist: {workspaceId}"));
        }
        // Missing records still leave chat bindings to clear, but no known folder ownership.
        for chat in chats {
            manager
                .updateChatWorkspaceId(chat.id.clone(), None)
                .map_err(|error| error.to_string())?;
            self.chatHistoryDelegate
                .notifyChatWorkspaceChanged(&chat.id);
        }
        manager
            .deleteWorkspace(workspaceId)
            .map_err(|error| error.to_string())
    }

    /// Removes the workspace binding from a chat without deleting workspace files.
    #[allow(non_snake_case)]
    pub fn unbindChatFromWorkspace(&mut self, chatId: String) -> Result<(), String> {
        self.chatHistoryDelegate.unbindChatFromWorkspace(chatId)
    }

    /// Renames the workspace binding and chat title together.
    #[allow(non_snake_case)]
    pub fn renameWorkspaceAndChat(
        &mut self,
        chatId: String,
        newWorkspace: String,
        newTitle: String,
    ) {
        let newWorkspace = VfsPath::normalizeWorkspaceBindingPath(&newWorkspace).expect(
            "ChatServiceCore.renameWorkspaceAndChat requires a workspace path that maps to VFS",
        );
        self.chatHistoryDelegate
            .renameWorkspaceAndChat(chatId, newWorkspace, newTitle);
    }

    /// Shows file changes that would be applied when rewinding before one message timestamp.
    /// Returns `None` when the snapshot for that message is no longer retained.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn previewWorkspaceChangesForMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
    ) -> Result<Option<Vec<WorkspaceFileChange>>, String> {
        let Some((chatId, workspacePath)) =
            self.resolveWorkspaceRewindTarget(chatId, messageTimestamp)?
        else {
            return Ok(Some(Vec::new()));
        };
        Ok(WorkspaceBackupManager::getInstance(self.runtimeToolHandler().getContext())
            .previewChangesForMessage(workspacePath, messageTimestamp, Some(chatId)))
    }

    /// Restores the bound workspace to the snapshot before one message timestamp.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn rewindWorkspaceForMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
    ) -> Result<bool, String> {
        Ok(!matches!(
            self.rewindWorkspaceForMessageTimestamp(chatId, messageTimestamp)?,
            WorkspaceRewindOutcome::Unavailable
        ))
    }

    /// Restores the bound workspace before one timestamp without crossing route again.
    #[allow(non_snake_case)]
    fn rewindWorkspaceForMessageTimestamp(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
    ) -> Result<WorkspaceRewindOutcome, String> {
        let Some((chatId, workspacePath)) =
            self.resolveWorkspaceRewindTarget(chatId, messageTimestamp)?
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
        let target = self.chatHistoryDelegate.chatHistoryManager
            .loadChatMessageVariant(&chatId, messageTimestamp, 0)
            .map_err(|error| error.to_string())
            .and_then(|message| {
                if message.sender != "user" {
                    return Err("History truncation requires an existing user message".to_string());
                }
                Ok(message)
            });
        let workspace = self.resolveWorkspaceRewindTarget(chatId.clone(), messageTimestamp);
        let toolHandler = self.runtimeToolHandler();
        let context = toolHandler.getContext();
        let mut history = self.chatHistoryDelegate.clone_for_core();
        let mut processing = self.messageProcessingDelegate.clone_for_core();
        async move {
            let target = target?;
            let workspace = workspace?;
            crate::plugins::toolpkg::ToolPkgChatLifecycleHookBridge::ToolPkgChatLifecycleHookBridge::dispatchBeforeHistoryTruncate(&toolHandler, &chatId, messageTimestamp).await?;
            processing.cancelMessageForDestructiveMutation(chatId.clone()).await?;
            if let Some((workspaceChatId, workspacePath)) = workspace {
                if matches!(WorkspaceBackupManager::getInstance(context)
                    .restoreWorkspaceForMessage(workspacePath, messageTimestamp, Some(workspaceChatId)),
                    WorkspaceRewindOutcome::Unavailable) {
                    return Err("Workspace history snapshot is unavailable".to_string());
                }
            }
            history.truncateChatHistoryForChat(chatId, Some(messageTimestamp));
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
        let pending = self.captureHistoryTruncate(chatId, messageTimestamp);
        async move {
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
        let pending = self.captureHistoryTruncate(chatId.clone(), messageTimestamp);
        let starter = self.captureUserMessageStarter(Some(chatId), &ChatTurnOptions::default(), None);
        async move {
            let starter = starter?;
            pending.await?;
            starter.start(PromptFunctionType::CHAT, None, editedContent,
                None, None, None, Vec::new(), None, ChatTurnOptions::default(), None).await?;
            Ok(true)
        }
    }

    /// Regenerates one AI message in place while preserving the surrounding chat history.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn regenerateSingleAiMessage(
        &mut self,
        chatId: String,
        messageTimestamp: i64,
    ) -> Result<(), String> {
        let Some(mut service) = self.newEnhancedAiServiceForChat(&chatId) else {
            return Err("EnhancedAIService is not initialized".to_string());
        };
        let Some(delegate) = self.messageCoordinationDelegate.as_mut() else {
            return Err("MessageCoordinationDelegate is not initialized".to_string());
        };
        delegate.chatHistoryDelegate = self.chatHistoryDelegate.clone_for_core();
        delegate.messageProcessingDelegate = self.messageProcessingDelegate.clone_for_core();
        delegate
            .regenerateSingleAiMessage(&mut service, chatId, messageTimestamp)
            .await?;
        self.chatHistoryDelegate = delegate.chatHistoryDelegate.clone_for_core();
        self.messageProcessingDelegate = delegate.messageProcessingDelegate.clone_for_core();
        self.syncTokenStatisticsForCurrentChat();
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Resolves the workspace rewind boundary for one explicit message timestamp.
    fn resolveWorkspaceRewindTarget(
        &self,
        chatId: String,
        messageTimestamp: i64,
    ) -> Result<Option<(String, String)>, String> {
        let manager = &self.chatHistoryDelegate.chatHistoryManager;
        manager.loadChatMessageVariant(&chatId, messageTimestamp, 0)
            .map_err(|error| error.to_string())?;
        let chat = manager.loadChatHistory(chatId.clone())
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
        Ok(self.chatHistoryDelegate.primaryWorkspacePathForChat(&chat)
            .filter(|value| !value.trim().is_empty())
            .map(|workspacePath| (chatId, workspacePath)))
    }

    /// Clears the token counters associated with the current chat service.
    pub fn resetTokenStatistics(&mut self) {
        if let Err(error) = UsageStatisticsStore::new(self.runtimeStorageHost(), self.runtimeSqliteHost())
            .clearUsageStatistics(operit_model::ProviderQuota::UsageResetScope::LOCAL_ONLY)
        {
            AppLogger::e(
                "TokenStatistics",
                &format!("failed to clear token ledger: {error}"),
            );
            return;
        }
        let service = self.enhancedAiService.as_mut();
        if let Some(delegate) = self.messageCoordinationDelegate.as_mut() {
            delegate
                .tokenStatisticsDelegate
                .resetTokenStatistics(service);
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

    /// Adds a file, pasted text, pasted image, package, screen capture, notification capture, or location capture as an attachment.
    pub async fn handleAttachment(&mut self, _filePath: String) {
        if let Some(content) = _filePath.strip_prefix(PASTED_TEXT_ATTACHMENT_PREFIX) {
            self.attachPastedText(content.to_string());
            return;
        }
        if let Some(payloadJson) = _filePath.strip_prefix(PASTED_IMAGE_ATTACHMENT_PREFIX) {
            self.attachPastedImage(payloadJson).await;
            return;
        }

        let filePath = _filePath.trim();
        if filePath.is_empty() {
            self.messageProcessingDelegate
                .showToast("无法添加空附件路径".to_string());
            return;
        }

        if filePath == "screen_capture" {
            self.captureScreenContent().await;
            return;
        }
        if filePath == "notifications_capture" {
            self.captureNotifications(10).await;
            return;
        }
        if filePath == "location_capture" {
            self.captureLocation(true).await;
            return;
        }
        if let Some(packageName) = filePath.strip_prefix(PACKAGE_ATTACHMENT_PREFIX) {
            self.attachPackageInternal(packageName.trim()).await;
            return;
        }
        if let Some(relativePath) = filePath.strip_prefix(WORKSPACE_MENTION_ATTACHMENT_PREFIX) {
            match self.attachWorkspaceMentionInternal(relativePath).await {
                Ok(fileName) => {
                    self.messageProcessingDelegate
                        .showToast(format!("已添加工作区引用: {fileName}"));
                }
                Err(message) => {
                    self.messageProcessingDelegate.showToast(message);
                }
            }
            return;
        }

        match self.createAttachmentInfo(filePath) {
            Ok(attachmentInfo) => {
                let currentPath = attachmentInfo.filePath.clone();
                if !self
                    .attachments
                    .iter()
                    .any(|attachment| attachment.filePath == currentPath)
                {
                    let fileName = attachmentInfo.fileName.clone();
                    self.attachments.push(attachmentInfo);
                    self.messageProcessingDelegate
                        .showToast(format!("已添加附件: {fileName}"));
                }
            }
            Err(message) => {
                self.messageProcessingDelegate.showToast(message);
            }
        }
    }

    /// Adds the supplied pasted text as an in-memory plain-text attachment.
    #[allow(non_snake_case)]
    fn attachPastedText(&mut self, content: String) {
        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: format!(
                "pasted_text_{}_{}",
                currentTimeMillis(),
                self.attachments.len()
            ),
            fileName: "pasted_text.txt".to_string(),
            mimeType: "text/plain".to_string(),
            fileSize: content.len() as i64,
            content,
        };
        self.attachments.push(attachmentInfo);
        self.messageProcessingDelegate
            .showToast("已添加粘贴文本附件".to_string());
    }

    /// Adds the supplied pasted image as a persisted chat-attachment file.
    #[allow(non_snake_case)]
    async fn attachPastedImage(&mut self, payloadJson: &str) {
        let payload: PastedImageAttachmentPayload = match serde_json::from_str(payloadJson) {
            Ok(value) => value,
            Err(error) => {
                self.messageProcessingDelegate
                    .showToast(format!("添加粘贴图片失败: {error}"));
                return;
            }
        };
        let fileName = payload.file_name.trim().replace('"', "'");
        if fileName.is_empty() {
            self.messageProcessingDelegate
                .showToast("添加粘贴图片失败: 文件名为空".to_string());
            return;
        }
        let mimeType = payload.mime_type.trim().to_ascii_lowercase();
        if !mimeType.starts_with("image/") {
            self.messageProcessingDelegate
                .showToast(format!("添加粘贴图片失败: 不支持的类型 {mimeType}"));
            return;
        }
        let decoded = match STANDARD.decode(payload.base64_content.trim().as_bytes()) {
            Ok(bytes) if !bytes.is_empty() => bytes,
            Ok(_) => {
                self.messageProcessingDelegate
                    .showToast("添加粘贴图片失败: 图片内容为空".to_string());
                return;
            }
            Err(error) => {
                self.messageProcessingDelegate
                    .showToast(format!("添加粘贴图片失败: {error}"));
                return;
            }
        };
        let fileSize = decoded.len() as i64;
        if payload.file_size > 0 && payload.file_size != fileSize {
            self.messageProcessingDelegate
                .showToast("添加粘贴图片失败: 图片大小不一致".to_string());
            return;
        }
        let chatId = match self.attachmentChatId() {
            Ok(value) => value,
            Err(message) => {
                self.messageProcessingDelegate.showToast(message);
                return;
            }
        };
        let result = async {
            let context = self.enhancedAiService.as_ref()
                .ok_or("Chat runtime is not ready for file attachments")?.tool_handler.getContext();
            super::AttachmentTransferManager::AttachmentTransferManager::getInstance(&context)?
                .importBytesAttachment(chatId, fileName, &decoded).await
        }.await;
        let mut attachmentInfo = match result {
            Ok(value) => value,
            Err(message) => {
                self.messageProcessingDelegate.showToast(message);
                return;
            }
        };
        if !attachmentInfo.fileName.ends_with(operit_store::FileSyncPolicy::REFERENCE_SUFFIX) {
            attachmentInfo.mimeType = mimeType;
        }
        self.attachments.push(attachmentInfo);
        self.messageProcessingDelegate
            .showToast("已添加粘贴图片附件".to_string());
    }

    /// Captures and recognizes screen text through the configured system host.
    #[allow(non_snake_case)]
    async fn captureScreenContent(&mut self) {
        let mut toolHandler = self.runtimeToolHandler();
        let result = toolHandler
            .executeTool(AITool {
                name: "capture_screenshot".to_string(),
                parameters: Vec::new(),
            })
            .await;
        if !result.success {
            self.messageProcessingDelegate
                .showToast(format!("添加屏幕内容失败: {}", toolFailureMessage(&result)));
            return;
        }

        let screenshotPath = result.result.toString().trim().to_string();
        if screenshotPath.is_empty() {
            self.messageProcessingDelegate
                .showToast("添加屏幕内容失败: 截图失败".to_string());
            return;
        }

        let screenshotBytes = match self.filesystem.readFileBytes(&screenshotPath) {
            Ok(bytes) => bytes,
            Err(error) => {
                self.messageProcessingDelegate
                    .showToast(format!("添加屏幕内容失败: {}", error.to_string()));
                return;
            }
        };
        let positionInfo = match image::load_from_memory(&screenshotBytes) {
            Ok(image) if image.width() > 0 && image.height() > 0 => {
                let width = image.width();
                let height = image.height();
                format!("【位置】full_screen; image_px={}x{}", width, height)
            }
            _ => "【位置】full_screen".to_string(),
        };

        let ocrText =
            OCRUtils::recognizeText(&toolHandler.getContext(), &screenshotPath, OCRQuality::HIGH).await;
        let ocrText = ocrText.trim().to_string();
        if ocrText.is_empty() {
            self.messageProcessingDelegate
                .showToast("添加屏幕内容失败: 未识别到屏幕文字".to_string());
            return;
        }

        let captureId = format!("screen_ocr_{}", currentTimeMillis());
        let content = format!("屏幕内容{positionInfo}\n\n{ocrText}\n\n{OCR_INLINE_INSTRUCTION}");
        self.attachments.push(AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: captureId,
            fileName: "screen_content.txt".to_string(),
            mimeType: "text/plain".to_string(),
            fileSize: content.len() as i64,
            content,
        });
        self.messageProcessingDelegate
            .showToast("已添加屏幕内容".to_string());

        if let Err(error) = self.filesystem.deleteFile(&screenshotPath, false) {
            AppLogger::w(
                "ChatServiceCore",
                &format!("cannot remove captured screenshot: {}", error.to_string()),
            );
        }
    }

    #[allow(non_snake_case)]
    async fn captureNotifications(&mut self, limit: i32) {
        let mut toolHandler = self.runtimeToolHandler();
        let result = toolHandler
            .executeTool(AITool {
                name: "get_notifications".to_string(),
                parameters: vec![
                    ToolParameter {
                        name: "limit".to_string(),
                        value: limit.to_string(),
                    },
                    ToolParameter {
                        name: "include_ongoing".to_string(),
                        value: "true".to_string(),
                    },
                ],
            })
            .await;
        if !result.success {
            self.messageProcessingDelegate
                .showToast(format!("添加当前通知失败: {}", toolFailureMessage(&result)));
            return;
        }

        let content = result.result.toString();
        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: format!("notifications_{}", currentTimeMillis()),
            fileName: "notifications.json".to_string(),
            mimeType: "application/json".to_string(),
            fileSize: content.len() as i64,
            content,
        };
        self.attachments.push(attachmentInfo);
        self.messageProcessingDelegate
            .showToast("已添加当前通知".to_string());
    }

    /// Attaches current coordinates without requesting an implicit reverse-geocoding service.
    #[allow(non_snake_case)]
    async fn captureLocation(&mut self, highAccuracy: bool) {
        let mut toolHandler = self.runtimeToolHandler();
        let result = toolHandler
            .executeTool(AITool {
                name: "get_device_location".to_string(),
                parameters: vec![
                    ToolParameter {
                        name: "high_accuracy".to_string(),
                        value: highAccuracy.to_string(),
                    },
                    ToolParameter {
                        name: "timeout".to_string(),
                        value: "10".to_string(),
                    },
                    ToolParameter {
                        name: "include_address".to_string(),
                        value: "false".to_string(),
                    },
                ],
            })
            .await;
        if !result.success {
            self.messageProcessingDelegate
                .showToast(format!("添加当前位置失败: {}", toolFailureMessage(&result)));
            return;
        }

        let content = result.result.toString();
        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: format!("location_{}", currentTimeMillis()),
            fileName: "location.json".to_string(),
            mimeType: "application/json".to_string(),
            fileSize: content.len() as i64,
            content,
        };
        self.attachments.push(attachmentInfo);
        self.messageProcessingDelegate
            .showToast("已添加当前位置".to_string());
    }

    #[allow(non_snake_case)]
    async fn attachPackageInternal(&mut self, packageName: &str) {
        if packageName.is_empty() {
            self.messageProcessingDelegate
                .showToast(format!("添加包失败: {packageName}"));
            return;
        }

        let toolHandler = self.runtimeToolHandler();
        let packageManager = toolHandler.getOrCreatePackageManager();
        if RuntimePackageManager::prepareMcpPackage(&packageManager, packageName).await.is_err() {
            self.messageProcessingDelegate.showToast(format!("添加包失败: {packageName}"));
            return;
        }
        let isStandardPackage;
        let isSkillPackage;
        let isMcpPackage;
        {
            let packageManagerGuard = packageManager
                .lock()
                .expect("package manager mutex poisoned");
            isStandardPackage = packageManagerGuard
                .getAvailablePackages()
                .contains_key(packageName)
                && !packageManagerGuard.isToolPkgContainer(packageName);
            isMcpPackage = packageManagerGuard
                .getAvailableServerPackages()
                .contains_key(packageName);
        }
        isSkillPackage =
            SkillRepository::getInstance(&toolHandler.getContext(), toolHandler.runtimeSupport())
                .getAiVisibleSkillPackages()
                .contains_key(packageName);

        if !isStandardPackage && !isSkillPackage && !isMcpPackage {
            self.messageProcessingDelegate
                .showToast(format!("添加包失败: {packageName}"));
            return;
        }

        if isStandardPackage {
            let enabled = packageManager.lock().expect("package manager mutex poisoned")
                .enablePackage(packageName);
            enabled.await;
        }
        {
            let mut packageManagerGuard = packageManager
                .lock()
                .expect("package manager mutex poisoned");
            let packageContent = packageManagerGuard.usePackage(packageName);
            if isPackageAttachmentError(packageName, &packageContent) {
                self.messageProcessingDelegate
                    .showToast(format!("添加包失败: {packageName}"));
                return;
            }

            let attachmentInfo = AttachmentInfo {
                vfsPath: None,
                nodeId: None,
                filePath: packageAttachmentPath(packageName),
                fileName: packageAttachmentDisplayName(packageName),
                mimeType: "text/plain".to_string(),
                fileSize: packageContent.len() as i64,
                content: packageContent,
            };
            self.attachments
                .retain(|attachment| attachment.filePath != attachmentInfo.filePath);
            self.attachments.push(attachmentInfo);
        }

        self.messageProcessingDelegate
            .showToast(format!("已添加包: {packageName}"));
    }

    /// Adds a workspace mention as an in-memory plain-text attachment.
    #[allow(non_snake_case)]
    async fn attachWorkspaceMentionInternal(&mut self, relativePath: &str) -> Result<String, String> {
        let normalizedRelativePath = VfsPath::normalizeRelativePath(relativePath)?;
        if normalizedRelativePath.is_empty() {
            return Err("无法添加工作区引用: 路径为空".to_string());
        }
        let chatId = self.attachmentChatId()?;
        let handler = self.runtimeToolHandler();
        let service = super::WorkspaceService::WorkspaceService::new(&handler.getContext(), handler.clone());
        let (mimeType, content) = service.workspaceMentionContent(&chatId, &normalizedRelativePath).await?;
        let attachmentInfo = AttachmentInfo {
            vfsPath: None,
            nodeId: None,
            filePath: workspaceMentionAttachmentPath(&normalizedRelativePath),
            fileName: normalizedRelativePath.clone(),
            mimeType,
            fileSize: content.len() as i64,
            content,
        };
        self.attachments
            .retain(|attachment| attachment.filePath != attachmentInfo.filePath);
        self.attachments.push(attachmentInfo);
        Ok(normalizedRelativePath)
    }

    /// Creates a VFS instance for chat workspace attachment reads.
    #[allow(non_snake_case)]
    fn vfsForWorkspace(&self) -> Result<VisualFileSystem, String> {
        self.runtimeToolHandler().getContext().vfs()
    }

    /// Requires a real chat before allocating any persistent attachment files.
    #[allow(non_snake_case)]
    fn attachmentChatId(&self) -> Result<String, String> {
        let chatId = self.chatHistoryDelegate.currentChatIdFlow.value()
            .ok_or("File attachments require a selected chat")?;
        self.chatHistoryDelegate.requireChatExists(&chatId)?;
        Ok(chatId)
    }

    /// Copies a selected file into its chat-owned attachment directory.
    #[allow(non_snake_case)]
    fn createAttachmentInfo(&self, filePath: &str) -> Result<AttachmentInfo, String> {
        let chatId = self.attachmentChatId()?;
        let source = resolveAttachmentPath(filePath)?.to_string_lossy().into_owned();
        let context = self.enhancedAiService.as_ref().ok_or("Chat runtime is not ready for file attachments")?.tool_handler.getContext();
        super::AttachmentTransferManager::AttachmentTransferManager::getInstance(&context)?.importNativeAttachment(chatId, source)
    }

    /// Registers an attachment already committed to this chat's final attachment directory.
    pub fn attachUploadedFile(
        &mut self,
        attachment: AttachmentInfo,
        expectedChatId: Option<String>,
    ) -> Result<(), String> {
        if self.chatHistoryDelegate.currentChatIdFlow.value() != expectedChatId {
            return Err("Chat changed while uploading the attachment".to_string());
        }
        super::AttachmentTransferManager::validateAttachmentFileName(&attachment.fileName)?;
        let chatId = self.attachmentChatId()?;
        if attachment.nodeId != localAttachmentNodeId(self.runtimeStorageHost())
            || !attachment.content.is_empty()
        {
            return Err("Uploaded attachment does not belong to this runtime".to_string());
        }
        let stored = self
            .filesystem
            .fileExists(&attachment.filePath)
            .map_err(|error| error.to_string())?;
        if !stored.exists || stored.isDirectory || stored.size != attachment.fileSize {
            return Err(
                "Uploaded attachment is missing or has an unexpected byte length".to_string(),
            );
        }
        let attachmentStorage = self.runtimeStorageHost();
        let attachmentSqlite = self.runtimeSqliteHost();
        if !super::AttachmentTransferManager::isSelectedAttachment(
            &attachmentStorage,
            &attachmentSqlite,
            &attachment,
            &chatId,
        )? {
            return Err("Attachment must be imported into the current chat file directory before registration".into());
        }
        let resolved = self.vfsForWorkspace()?.resolveResourcePath(None, &attachment.fileToolPath())?;
        if resolved != attachment.filePath {
            return Err("Attachment VFS locator does not match its stored file".into());
        }
        if !self
            .attachments
            .iter()
            .any(|item| item.filePath == attachment.filePath)
        {
            let message = format!("已添加附件: {}", attachment.fileName);
            self.attachments.push(attachment);
            self.messageProcessingDelegate.showToast(message);
        }
        Ok(())
    }

    /// Removes one attachment by its stored file path.
    pub fn removeAttachment(&mut self, _filePath: String) {
        self.attachments
            .retain(|attachment| attachment.filePath != _filePath);
    }

    /// Removes every pending attachment from the chat input.
    pub fn clearAttachments(&mut self) {
        self.attachments.clear();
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
        self.chatHistoryDelegate.hasOlderDisplayHistory
    }

    /// Returns whether newer messages exist beyond the current display window.
    #[allow(non_snake_case)]
    pub fn hasNewerDisplayHistory(&self) -> bool {
        self.chatHistoryDelegate.hasNewerDisplayHistory
    }

    /// Returns whether the display-window loader is currently fetching messages.
    #[allow(non_snake_case)]
    pub fn isLoadingDisplayWindow(&self) -> bool {
        self.chatHistoryDelegate.isLoadingDisplayWindow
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
    pub fn chatHistory(&self) -> Vec<ChatMessage> {
        self.chatHistoryDelegate.currentChatMessagesSnapshot()
    }

    /// Returns the state flow of the currently selected chat id.
    #[allow(non_snake_case)]
    pub async fn currentChatIdFlow(&mut self) -> Result<StateFlow<Option<String>>, String> {
        self.initializeChatConfiguration().await?;
        Ok(self.chatHistoryDelegate.currentChatIdFlow())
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
    pub async fn routedChatListFlow(&self, chatId: String) -> StateFlow<Vec<ChatHistoryListItem>> {
        let _ = chatId;
        self.chatHistoryDelegate
            .chatHistoryListItemsFlow()
            .map(crate::services::core::EdgeChatProjection::compactEdgeHistories)
    }

    /// Creates a conversation from a real routed source without altering another device's current chat.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn createRoutedChat(
        &mut self,
        chatId: String,
        input: Option<serde_json::Value>,
    ) -> Result<String, String> {
        self.createNewChat(false, Some(chatId), None, None, input).await
    }

    /// Returns messages from the Core selected by Binding for one explicit chat.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn chatMessagesFlow(&self, chatId: String) -> StateFlow<Vec<ChatMessage>> {
        let source = self.localChatMessagesFlow(chatId.clone());
        self.chatHistoryDelegate.withSummaryPreview(chatId, source)
    }

    /// Watches one bounded display window, addressed by an optional history cursor.
    /// Paging uses the message index; it never transfers complete history or tool payloads.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn chatMessagesWindowFlow(&self, chatId: String, beforeTimestamp: Option<i64>, beforeTextOffset: Option<u32>, textBytes: u32, textLines: u32) -> StateFlow<operit_edge_contract::chat_display::ChatDisplayWindow> {
        let manager = self.chatHistoryDelegate.chatHistoryManager.clone();
        self.localChatMessagesFlow(chatId.clone()).map(move |live| {
            let messages = if let Some(timestamp) = beforeTimestamp {
                let mut page = match manager.loadChatMessagesDescUpTo(chatId.clone(), timestamp, 14) {
                    Ok(page) => page,
                    Err(error) => return operit_edge_contract::chat_display::ChatDisplayWindow { messages:Vec::new(), older:None, error:Some(error.to_string()) },
                };
                page.reverse(); page
            } else { live };
            crate::services::core::EdgeChatProjection::chatMessageWindow(messages, beforeTimestamp, beforeTextOffset, textBytes, textLines)
        })
    }

    /// Authorizes image access before generic media processing. Display limits belong to callers.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn chatImagePreviewChunk(
        &self,
        chatId: String,
        imageId: String,
        offset: u32,
        width: u32,
        height: u32,
        format: String,
        chunkSize: u32,
    ) -> Result<CoreValue, String> {
        use crate::services::media::images::{self, PixelFormat, PreviewOptions};
        let messages = self.localChatMessagesFlow(chatId).value();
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

    /// Registers validated image input and projects its pool ID into chat markup.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn registerChatImage(
        &self,
        chatId: String,
        imageBytes: Vec<u8>,
        mimeType: String,
    ) -> Result<String, String> {
        let _ = chatId;
        let id = crate::services::media::images::register(&imageBytes, &mimeType)?;
        Ok(MediaLinkBuilder::image(&id))
    }

    /// Builds a routed diagnostic chat message flow with one embedded response stream.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn routeProbeChatMessagesFlow(
        &self,
        chatId: String,
        streamText: String,
    ) -> StateFlow<Vec<ChatMessage>> {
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
    }

    fn pluginPageManager(&self) -> operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager {
        let handler = self.runtimeToolHandler();
        ToolPkgBridgeRuntime::new(handler.clone(), handler.getContext()).package_manager()
    }

    /// Uses the existing package runtime; never exposes plugin management to Edge.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatAvailablePlugins(&self, chatId: String, offset: u32, category: Option<String>) -> ChatPluginPage {
        let _ = chatId;
        let manager = self.pluginPageManager();
        let plugins = manager.getToolPkgContainerRuntimes().into_iter()
            .filter(|plugin| manager.isPackageEnabled(&plugin.packageName) && plugin.packageName.len() <= 108)
            .filter(|plugin| match category.as_deref() {
                Some("exclusive") => pluginExclusive(&plugin.manifestExtensions),
                Some("general") => !pluginExclusive(&plugin.manifestExtensions),
                None => true, // Backwards-compatible existing Core readers.
                _ => false,
            })
            .collect::<Vec<_>>();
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

    /// Bounded metadata only, under the same chat Binding as the list.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatPluginDetails(&self, chatId: String, packageName: String, toolOffset: u32) -> ChatPluginDetails {
        let _ = chatId;
        let manager = self.pluginPageManager();
        let Some(plugin) = manager.getToolPkgContainerRuntimes().into_iter()
            .find(|p| p.packageName == packageName && p.packageName.len() <= 108 && manager.isPackageEnabled(&p.packageName)) else {
            return ChatPluginDetails { error: "插件已关闭或不可用".into(), ..Default::default() };
        };
        let mut tools = Vec::new();
        for sub in &plugin.subpackages {
            if !manager.isPackageEnabled(&sub.packageName) { continue; }
            if let Some(package) = manager.getEffectivePackageTools(&sub.packageName) {
                tools.extend(package.tools.into_iter().map(|tool| pluginDisplayText(&tool.name, 64)));
            }
        }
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

    /// Runs only the plugin-owned diagnostic export in its existing main runtime.
    /// This is execution, not a read-only module-existence check or generic invoke API.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn chatPluginStatus(&self, chatId: String, packageName: String, testKind: Option<String>) -> ChatPluginTestResult {
        // Expected diagnostic failures are bounded data, not a service exception
        // which could attach a large JS stack/source to a constrained Link frame.
        let result = self.runChatPluginTest(chatId, packageName, testKind).await;
        ChatPluginTestResult {
            success: result.is_ok(),
            message: result.err().unwrap_or_default().chars().take(80).collect(),
        }
    }

    async fn runChatPluginTest(&self, chatId: String, packageName: String, testKind: Option<String>) -> Result<(), String> {
        let function = match testKind.as_deref().unwrap_or("connection") {
            "connection" => "test_connection",
            "tool" => "test_tool_call",
            _ => return Err("不支持的插件测试类型".into()),
        };
        let manager = self.pluginPageManager();
        let plugin = manager.getToolPkgContainerRuntimes().into_iter()
            .find(|plugin| plugin.packageName == packageName)
            .ok_or_else(|| "插件未在 Core 注册".to_string())?;
        if !manager.isPackageEnabled(&packageName) { return Err("插件已关闭".into()); }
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

    fn inputMenuBridge(&self) -> ToolPkgInputMenuToggleBridge {
        let handler = self.runtimeToolHandler();
        ToolPkgInputMenuToggleBridge::new(ToolPkgBridgeRuntime::new(
            handler.clone(),
            handler.getContext(),
        ))
    }

    /// Reads all composer behavior settings from the chat's execution Core.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn chatInputMenuSettings(
        &self,
        chatId: Option<String>,
    ) -> Result<ChatInputMenuSettings, String> {
        let preferences = self.apiPreferences();
        let bridge = self.inputMenuBridge();
        Ok(ChatInputMenuSettings {
            permissionMode: ToolPermissionSystem::withStorage(self.runtimeStorageHost())
                .getAiPermissionMode()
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

    /// Writes only the supplied fields, preserving concurrent changes to other settings.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn saveChatInputMenuSettings(
        &self,
        chatId: Option<String>,
        permissionMode: Option<AiPermissionMode>,
        disableStreamOutput: Option<bool>,
        disableUserPreferenceDescription: Option<bool>,
    ) -> Result<(), String> {
        let _ = chatId;
        let preferences = self.apiPreferences();
        if let Some(value) = permissionMode {
            ToolPermissionSystem::withStorage(self.runtimeStorageHost())
                .saveAiPermissionMode(value)
                .map_err(|e| e.to_string())?;
        }
        if let Some(value) = disableStreamOutput {
            preferences
                .saveDisableStreamOutput(value)
                .map_err(|e| e.to_string())?;
        }
        if let Some(value) = disableUserPreferenceDescription {
            preferences
                .saveDisableUserPreferenceDescription(value)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn triggerChatInputMenuToggle(
        &self,
        chatId: Option<String>,
        toggleId: String,
    ) -> bool {
        self.inputMenuBridge()
            .triggerToggleForFlutter(toggleId, chatId, Some("main".into()))
    }

    /// Invalidates the selected chat's summary after each live or persisted window change.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn chatContextRevisionFlow(&self, chatId: String) -> StateFlow<i64> {
        match self.getTokenStatisticsDelegate() {
            Some(stats) => stats.windowFlow(chatId).asStateFlow().map(|state| state.0),
            None => mutableStateFlow(0).asStateFlow(),
        }
    }

    /// Captures shared accounting handles and releases the receiver before cold prompt estimation.
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub fn chatInputMenuSummary(
        &self,
        chatId: Option<String>,
    ) -> impl std::future::Future<Output = Result<ChatInputMenuSummary, String>> + 'static {
        let binding = match &chatId {
            Some(id) => self.chatModelBinding(id.clone()),
            None => self.functionalConfigManager()
                .getModelBindingForFunction(FunctionType::CHAT)
                .map_err(|error| error.to_string()),
        };
        let history = self.chatHistoryDelegate.clone_for_core();
        let statistics = self.getTokenStatisticsDelegate().cloned();
        let service = chatId.as_ref().and_then(|id| self.newEnhancedAiServiceForChat(id));
        let models = self.modelConfigManager();
        async move {
            let binding = binding?;
            let config = models
                .getResolvedModelConfig(&binding.providerId, &binding.modelId)
                .map_err(|e| e.to_string())?;
            let chat = match &chatId {
                Some(id) => history
                    .chatHistoryManager
                    .loadChatHistory(id.clone())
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
                        .hasMessagesAfter(id.clone(), i64::MIN)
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
                                    // A cold read must never overwrite a newer tool round or invalidation.
                                    flow.compare_and_set(initial, (initial.0, Some((windowSize, computedBreakdown))));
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
                    .getChatCachedTokenTotals(id)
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
    pub async fn respondChatToolPermission(
        &self,
        chatId: String,
        requestId: String,
        result: String,
    ) -> Result<(), String> {
        respondChatToolPermission(&self.runtimeToolHandler().getContext().ownerInteractionScope, chatId, requestId, result)
    }

    /// Returns messages from this local Core for one explicit chat.
    #[allow(non_snake_case)]
    pub fn localChatMessagesFlow(&self, chatId: String) -> StateFlow<Vec<ChatMessage>> {
        let flow = self.chatHistoryDelegate.chatMessageFlowForChat(chatId.clone());
        // A background turn may have published its placeholder before anyone opened the window.
        // Register the window first so subsequent checkpoints and the terminal commit reach it.
        if let Some((timestamp, variant, stream)) =
            self.messageProcessingDelegate.activeDisplayStream(chatId.clone())
        {
            self.chatHistoryDelegate.updateOpenedChatMessage(&chatId, timestamp, |message| {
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

    /// Returns runtime state from the Core selected by Binding for one explicit chat.
    #[allow(non_snake_case)]
    #[operit_route_macros::operit_core_route(binding = chatId)]
    pub async fn chatStateFlow(&self, chatId: String) -> StateFlow<ChatState> {
        self.localChatStateFlow(chatId)
    }

    /// Returns runtime state from this local Core for one explicit chat.
    #[allow(non_snake_case)]
    pub fn localChatStateFlow(&self, chatId: String) -> StateFlow<ChatState> {
        let selectedChatId = chatId;
        let displayWindowStateFlow = self
            .chatHistoryDelegate
            .displayWindowStateFlowForChat(selectedChatId.clone());
        let executionStateFlow = self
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
        let fileContextFlow = self.chatHistoryDelegate.chatHistoriesFlow().map({
            let manager = self.chatHistoryDelegate.chatHistoryManager.clone();
            let selectedChatId = selectedChatId.clone();
            move |chats| {
                let chat = chats.iter().find(|chat| chat.id == selectedChatId);
                let directory = chat.and_then(|_| match manager.fileDirectoryForChat(&selectedChatId) {
                    Ok(directory) => Some(directory),
                    Err(error) => {
                        operit_host_api::logHostError("ChatFileDirectory", &error.to_string());
                        None
                    }
                });
                (
                    chat.map(|chat| chat.title.clone()).unwrap_or_default(),
                    chat.and_then(|chat| chat.workspacePrimaryPath.clone()),
                    directory,
                )
            }
        });
        let pendingQueueStateFlow = self.pendingQueueStateFlow().asStateFlow();
        let toolPermissionRequestsFlow = chatToolPermissionRequestsFlow(&self.runtimeToolHandler().getContext().ownerInteractionScope, selectedChatId.clone());
        combine5(
            &executionStateFlow,
            &displayWindowStateFlow,
            &fileContextFlow,
            &pendingQueueStateFlow,
            &toolPermissionRequestsFlow,
            move |executionState,
                  displayWindowState,
                  (currentChatTitle, currentWorkspacePath, currentFileDirectory),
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

    /// Returns whether the chat history selector should be visible.
    pub fn showChatHistorySelector(&self) -> bool {
        self.chatHistoryDelegate.showChatHistorySelector
    }

    /// Returns a snapshot of pending input attachments.
    pub fn attachments(&self) -> Vec<AttachmentInfo> {
        self.attachments.clone()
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
        self.initialized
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
    pub fn reloadChatMessagesSmart(&mut self, chatId: String) {
        self.chatHistoryDelegate.reloadChatMessagesSmart(chatId);
    }

    /// Loads older messages into the current chat display window.
    pub fn loadOlderMessagesForCurrentChat(&mut self) {
        self.chatHistoryDelegate.loadOlderMessagesForCurrentChat();
    }

    /// Loads newer messages into the current chat display window.
    pub fn loadNewerMessagesForCurrentChat(&mut self) {
        self.chatHistoryDelegate.loadNewerMessagesForCurrentChat();
    }

    /// Moves the current chat display window to the latest messages.
    pub fn showLatestMessagesForCurrentChat(&mut self) {
        self.chatHistoryDelegate.showLatestMessagesForCurrentChat();
    }

    /// Reveals one message inside the current chat display window.
    #[allow(non_snake_case)]
    pub fn revealMessageForCurrentChat(&mut self, targetTimestamp: i64) -> bool {
        self.chatHistoryDelegate
            .revealMessageForCurrentChat(targetTimestamp)
    }

    /// Searches a chat and returns lightweight message previews for navigation.
    #[allow(non_snake_case)]
    pub fn loadChatMessageLocatorPreviews(
        &self,
        chatId: String,
        query: String,
    ) -> Vec<ChatMessageLocatorPreview> {
        self.chatHistoryDelegate
            .loadChatMessageLocatorPreviews(chatId, query)
    }

    /// Marks or unmarks one message as a favorite by message timestamp.
    #[allow(non_snake_case)]
    pub fn setMessageFavorite(&mut self, timestamp: i64, isFavorite: bool) {
        self.chatHistoryDelegate
            .setMessageFavorite(timestamp, isFavorite);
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
    struct DeletionScheduler(Mutex<Vec<operit_host_api::HostRuntimeAsyncTask>>);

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
    fn assert_late_observer_sees_live_reply(core: &mut ChatServiceCore, mut reply: ChatMessage) {
        let id = "live-chat";
        let source = reply.contentStream.as_ref().unwrap().localSource().unwrap();
        reply.parts = ChatMessage::new_with_markdown_timestamp("ai".into(), "thinking".into(), 456).parts;
        core.chatHistoryDelegate.addMessageToChat(reply.clone(), Some(id.into()));
        let flow = core.localChatMessagesFlow(id.into());
        let observed = flow.value().pop().unwrap();
        assert_eq!(observed.displayText(), "thinking");
        let attached = observed.contentStream.expect("late observer must receive the active stream");
        assert!(Arc::ptr_eq(&attached.localSource().unwrap(), &source));
        reply.contentStream = None;
        reply.selectedVariantIndex = 1;
        core.chatHistoryDelegate.publishChatMessage(id, reply.clone());
        assert!(core.localChatMessagesFlow(id.into()).value().last().unwrap().contentStream.is_none());
        reply.selectedVariantIndex = 0;
        reply.completedAt = 789;
        core.chatHistoryDelegate.publishChatMessage(id, reply);
        assert!(core.localChatMessagesFlow(id.into()).value().last().unwrap().contentStream.is_none());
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
        let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), RuntimeStorePaths::default()).unwrap();
        for (id, timestamp) in [("deleted-chat", 30), ("live-chat", 20), ("older-chat", 10)] {
            let mut chat = ChatEntity::new(id.into(), id.into(), timestamp);
            chat.pinned = id == "older-chat";
            chat.displayOrder = -timestamp * 100;
            database.chatDao().insertChat(chat).unwrap();
        }
        let filesystem = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host).unwrap();
        let mut core = ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, Arc::new(filesystem), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost());
        core.chatHistoryDelegate.openChatHistory("deleted-chat".into(), true).unwrap();
        let deletedFlow = core.chatHistoryDelegate.chatMessageFlowForChat("deleted-chat".into());
        core.chatHistoryDelegate.chatMessageFlowsByChatId.lock().unwrap()["deleted-chat"].set_value(vec![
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
            core.messageProcessingDelegate.chatRuntimes.lock().unwrap().insert(id.into(), runtime);
            core.messageProcessingDelegate.setChatExecutionStateForTest(id.into(), ChatExecutionState {
                taskTitle: None,
                currentRound: 0,
                isLoading: true,
                inputProcessingState: InputProcessingState::Processing { message: "processing".into() },
            });
            core.pendingQueueStateFlow().update(|queues| { queues.insert(id.into(), PendingChatQueueState::new()); });
            core.chatHistoryDelegate.chatConfigurationsFlow.update(|configs| {
                configs.insert(id.into(), operit_providers::runtime_support::ChatConfigurationDisplayResult {
                    contextKey: None, identity: None, participants: vec![], initialMessages: vec![], extensionOwner: MODEL_CONFIGURATION_OWNER.into(),
                });
            });
            streams.push(stream);
        }
        assert_eq!(core.activeStreamingChatIds().len(), 2);
        assert_late_observer_sees_live_reply(&mut core, reply);
        assert!(observer.isChatLoading("deleted-chat".into()));
        assert!(observer.isChatProcessing("deleted-chat"));
        assert!(SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(), &operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).unwrap()).unwrap().deleteChat("deleted-chat").unwrap());

        core.applySynchronizedChatDeletion("deleted-chat".into()).await.unwrap();
        core.applySynchronizedChatDeletion("deleted-chat".into()).await.unwrap();

        assert_eq!(core.activeStreamingChatIds(), vec!["live-chat".to_string()]);
        assert!(!observer.isChatLoading("deleted-chat".into()));
        assert!(!observer.isChatProcessing("deleted-chat"));
        assert!(observer.isChatLoading("live-chat".into()));
        let runtimes = core.messageProcessingDelegate.chatRuntimes.lock().unwrap();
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
        assert!(core.chatHistoryDelegate.chatHistoryManager.loadChatHistory("deleted-chat".into()).unwrap().is_none());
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

        let runtimeCount = observer.chatRuntimes.lock().unwrap().len();
        assert!(!observer.isChatLoading("missing-chat".into()));
        assert!(!observer.isChatProcessing("missing-chat"));
        assert_eq!(observer.chatRuntimes.lock().unwrap().len(), runtimeCount);

        // A local selection follows deletion without changing the main selection.
        database.chatDao().insertChat(ChatEntity::new("local-next".into(), "Local successor".into(), 15)).unwrap();
        core.chatHistoryDelegate.openChatHistory("older-chat".into(), true).unwrap();
        let mut local = ChatHistoryDelegate::withManager(ChatSelectionMode::LOCAL_ONLY, operit_store::repository::ChatHistoryManager::ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).unwrap());
        local.openChatHistory("live-chat".into(), false).unwrap();
        assert!(SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(), &operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).unwrap()).unwrap().deleteChat("live-chat").unwrap());
        local.clearDeletedChatState("live-chat".into()).unwrap();
        core.applySynchronizedChatDeletion("live-chat".into()).await.unwrap();
        assert_eq!(local.currentChatIdFlow.value().as_deref(), Some("local-next"));
        assert_eq!(core.chatHistoryDelegate.currentChatIdFlow.value().as_deref(), Some("older-chat"));
        assert_eq!(core.chatHistoryDelegate.chatHistoryManager.currentChatIdFlow().unwrap().as_deref(), Some("older-chat"));

        assert!(SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(), &operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).unwrap()).unwrap().deleteChat("local-next").unwrap());
        local.clearDeletedChatState("local-next".into()).unwrap();
        core.applySynchronizedChatDeletion("local-next".into()).await.unwrap();
        assert_eq!(local.currentChatIdFlow.value().as_deref(), Some("older-chat"));
        assert_eq!(core.chatHistoryDelegate.currentChatIdFlow.value().as_deref(), Some("older-chat"));

        // Removing the final chat leaves an empty selection in both runtimes.
        assert!(SqlChatSyncStore::newWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default(), &operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).unwrap()).unwrap().deleteChat("older-chat").unwrap());
        core.applySynchronizedChatDeletion("older-chat".into()).await.unwrap();
        local.clearDeletedChatState("older-chat".into()).unwrap();
        assert!(core.chatHistoryDelegate.currentChatIdFlow.value().is_none());
        assert!(core.chatHistoryDelegate.currentChatMessagesSnapshot().is_empty());
        assert!(core.chatHistoryDelegate.chatHistoryManager.currentChatIdFlow().unwrap().is_none());
        assert!(local.currentChatIdFlow.value().is_none());

        // Reuse the same native fixture: the production history manager is process-wide.
        // A completed source turn must hand its lease to the route lifecycle.
        for id in ["route-chat", "other-chat"] {
            database.chatDao().insertChat(ChatEntity::new(id.into(), "Route test".into(), 1)).unwrap();
        }
        let source = database.store().beginChatExecution("route-chat").unwrap();
        let other = database.store().beginChatExecution("other-chat").unwrap();
        let mut turn = ChatRuntime::new();
        turn.activeTurnId = 7;
        turn.executionLease = Some(source.clone());
        core.messageProcessingDelegate.chatRuntimes.lock().unwrap().insert("route-chat".into(), turn);

        // The lifecycle still rejects an unrelated attempt to switch an executing conversation.
        assert!(core.beforeChangeRoute("route-chat".into()).await.unwrap_err().contains("Conversation is executing"));
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("missing", 7));
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 6));
        core.messageProcessingDelegate.chatRuntimes.lock().unwrap().get_mut("route-chat").unwrap().isCancelling = true;
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 7));
        assert!(database.store().beginChatExecution("route-chat").is_err());
        core.messageProcessingDelegate.chatRuntimes.lock().unwrap().get_mut("route-chat").unwrap().isCancelling = false;

        assert!(core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 7));
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 7));
        // Source clones remain alive, as they do in the worker callback that awaits the route change.
        core.beforeChangeRoute("route-chat".into()).await.unwrap();
        assert!(database.store().beginChatExecution("other-chat").is_err());
        let resumed = database.store().beginChatExecution("route-chat").unwrap();
        {
            let mut turns = core.messageProcessingDelegate.chatRuntimes.lock().unwrap();
            let turn = turns.get_mut("route-chat").unwrap();
            turn.activeTurnId = 8;
            turn.executionLease = Some(resumed.clone());
        }
        assert!(!core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 7));
        source.release().unwrap();
        assert!(database.store().beginChatExecution("route-chat").is_err(), "a late source callback must preserve the resumed generation");
        assert!(core.messageProcessingDelegate.releaseExecutionForRoute("route-chat", 8));

        // Switching must preserve the full history without requiring an AI runtime for a summary.
        for (sender, content, timestamp) in [
            ("user", "Continue on the other Core", 123),
            ("ai", "Switching Core", 124),
        ] {
            core.chatHistoryDelegate.addMessageToChat(
                ChatMessage::new_with_markdown_timestamp(sender.into(), content.into(), timestamp),
                Some("route-chat".into()),
            );
        }
        let historyBefore = core.chatHistoryDelegate.getRuntimeChatHistory("route-chat".into());
        assert_eq!(historyBefore.len(), 2);
        assert!(core.enhancedAiService.is_none());
        for _ in 0..2 {
            core.beforeChangeRoute("route-chat".into()).await.unwrap();
            let historyAfter = core.chatHistoryDelegate.getRuntimeChatHistory("route-chat".into());
            assert_eq!(
                serde_json::to_value(&historyAfter).unwrap(),
                serde_json::to_value(&historyBefore).unwrap(),
                "route changes must not summarize or rewrite the conversation",
            );
            assert!(core.messageProcessingDelegate.summaryTaskForChat("route-chat").is_none());
        }
        let retry = database.store().beginChatExecution("route-chat").unwrap();
        retry.release().unwrap();
        other.release().unwrap();

        // Cancellation reserves its generation before polling and keeps ownership
        // through partial persistence, including a persistence failure.
        for failSettlement in [false, true] {
            let lease = database.store().beginChatExecution("route-chat").unwrap();
            let response = SharedAiResponseStream::new();
            let mut turn = ChatRuntime::new();
            turn.activeTurnId = 20;
            turn.executionLease = Some(lease);
            turn.responseStream = Some(response.clone());
            core.messageProcessingDelegate.chatRuntimes.lock().unwrap().insert("route-chat".into(), turn);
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
            let pending = core.messageProcessingDelegate.cancelMessage("route-chat".into(), move |result| {
                assert!(processing.isChatProcessing("route-chat"));
                // Dispatch another chat's hook before cancellation publishes its terminal state.
                assert_eq!(processing.currentTurnToolInvocationCountByChatIdFlow().value()["route-chat"], 1);
                processing.setChatExecutionStateForTest("observer-chat".into(), ChatExecutionState::idle());
                assert!(cancellationDatabase.store().beginChatExecution("route-chat").is_err());
                assert!(!response.try_emit(operit_model::AiResponseStream::AiResponseEvent::text("late output")));
                observedSettlement.store(true, std::sync::atomic::Ordering::SeqCst);
                if failSettlement { Err("partial persistence failed".into()) } else { result }
            });
            {
                let runtimes = core.messageProcessingDelegate.chatRuntimes.lock().unwrap();
                let runtime = runtimes.get("route-chat").unwrap();
                assert!(runtime.isCancelling);
                assert_eq!(runtime.activeTurnId, 21);
            }
            let duplicate = core.messageProcessingDelegate.cancelMessage("route-chat".into(), |_| {
                panic!("duplicate cancellation must not settle the active receipt")
            });
            assert!(duplicate.await.unwrap().is_none());
            assert!(!settled.load(std::sync::atomic::Ordering::SeqCst));
            assert_eq!(pending.await.is_err(), failSettlement);
            assert!(settled.load(std::sync::atomic::Ordering::SeqCst));
            assert!(!core.messageProcessingDelegate.isChatProcessing("route-chat"));
            assert_eq!(core.messageProcessingDelegate.currentTurnToolInvocationCountByChatIdFlow().value()["route-chat"], 1);
            let next = database.store().beginChatExecution("route-chat").unwrap();
            next.release().unwrap();
        }

        // A stop in the summary window must still cancel the turn: streaming has
        // finished and no operation remains registered, but the turn is not idle.
        let lease = database.store().beginChatExecution("route-chat").unwrap();
        let mut turn = ChatRuntime::new();
        turn.activeTurnId = 30;
        turn.executionLease = Some(lease);
        let pendingSend = turn.cancellationToken.clone();
        core.messageProcessingDelegate.chatRuntimes.lock().unwrap().insert("route-chat".into(), turn);
        core.messageProcessingDelegate.setChatExecutionStateForTest("route-chat".into(), ChatExecutionState {
            taskTitle: None,
            currentRound: 0,
            isLoading: false,
            inputProcessingState: InputProcessingState::Summarizing { message: "summarizing".into() },
        });
        let settled = Arc::new(std::sync::atomic::AtomicBool::new(false));
        let observedSettlement = settled.clone();
        let pending = core.messageProcessingDelegate.cancelMessage("route-chat".into(), move |result| {
            observedSettlement.store(true, std::sync::atomic::Ordering::SeqCst);
            result
        });
        {
            let runtimes = core.messageProcessingDelegate.chatRuntimes.lock().unwrap();
            let runtime = runtimes.get("route-chat").unwrap();
            assert!(runtime.isCancelling, "a summary-window stop must reserve cancellation");
            assert!(pendingSend.isCancelled(), "stopping between sends must close the turn's gate");
            assert_eq!(runtime.activeTurnId, 31);
        }
        pending.await.unwrap();
        assert!(settled.load(std::sync::atomic::Ordering::SeqCst));
        assert!(!core.messageProcessingDelegate.isChatProcessing("route-chat"));
        let next = database.store().beginChatExecution("route-chat").unwrap();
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
        ).unwrap();
        models.createProviderModel(&providerId, "summary-model".into()).unwrap();
        FunctionalConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost())
            .setModelForFunction(FunctionType::CHAT, providerId, "summary-model".into())
            .unwrap();

        let database = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), RuntimeStorePaths::default()).unwrap();
        let mut stale = ChatEntity::new("summary-stale".into(), "Stale row".into(), 1);
        stale.inputTokens = 111;
        stale.outputTokens = 22;
        stale.currentWindowSize = 1000;
        database.chatDao().insertChat(stale).unwrap();
        let mut stuck = ChatEntity::new("summary-stuck".into(), "Stuck at zero".into(), 1);
        stuck.inputTokens = 333;
        stuck.outputTokens = 44;
        stuck.currentWindowSize = 0;
        database.chatDao().insertChat(stuck).unwrap();

        let filesystem = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host).unwrap();
        let mut core = ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, Arc::new(filesystem), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost());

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
        database.chatDao().insertChat(other).unwrap();
        let summary = core.chatInputMenuSummary(Some("summary-other".into())).await.unwrap();
        assert_eq!(summary.currentWindowSize, 2000);
        assert_eq!((summary.cachedInputTokenCount, summary.cacheHitRate), (None, None));

        // Persisted message cached tokens determine per-chat cache hit totals cleanly.
        let mut cachedMsg1 = ChatMessage::new_with_markdown_timestamp("ai".into(), "r1".into(), 100);
        cachedMsg1.inputTokens = 1000;
        cachedMsg1.cachedInputTokens = 600;
        core.chatHistoryDelegate.addMessageToChat(cachedMsg1, Some("summary-stale".into()));
        let mut cachedMsg2 = ChatMessage::new_with_markdown_timestamp("ai".into(), "r2".into(), 101);
        cachedMsg2.inputTokens = 1000;
        cachedMsg2.cachedInputTokens = 1200;
        core.chatHistoryDelegate.addMessageToChat(cachedMsg2, Some("summary-stale".into()));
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
mod pending_queue_attachment_tests {
    use super::*;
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
    fn queueTestCore() -> ChatServiceCore {
        let root = std::env::temp_dir().join(format!("operit-queue-attach-{}", uuid::Uuid::new_v4()));
        let runtimeRoot = root.join("runtime");
        let workspaceRoot = root.join("workspaces");
        std::fs::create_dir_all(&runtimeRoot).unwrap();
        let host = Arc::new(NativeRuntimeStorageHost::new(runtimeRoot, workspaceRoot));
        setDefaultRuntimeStorageHost(host.clone());
        setDefaultRuntimeSqliteHost(host.clone());
        setDefaultHostRuntimeTaskSchedulerHost(Arc::new(QueueTestScheduler::default()));
        let filesystem = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), host).unwrap();
        ChatServiceCore::new(ChatSelectionMode::FOLLOW_GLOBAL, Arc::new(filesystem), operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost())
    }

    fn sampleAttachment() -> AttachmentInfo {
        AttachmentInfo::new(
            "/tmp/queued-image.png".into(),
            "queued-image.png".into(),
            "image/png".into(),
            42,
        )
    }

    #[test]
    fn enqueue_with_attachments_survives_until_the_chat_is_ready() {
        let mut core = queueTestCore();
        let chatId = "queue-chat".to_string();
        core.messageProcessingDelegate.setChatExecutionStateForTest(chatId.clone(), ChatExecutionState {
            taskTitle: None,
            currentRound: 0,
            isLoading: false,
            inputProcessingState: InputProcessingState::Summarizing { message: "compressing".into() },
        });
        core.enqueuePendingQueueMessage(chatId.clone(), "look at this".into(), vec![sampleAttachment()]);
        // A busy chat (here: compressing history) must not dequeue yet.
        assert!(core.takeNextPendingQueueMessageIfReady(chatId.clone()).is_none());
        core.messageProcessingDelegate.finishChatExecution(chatId.clone(), InputProcessingState::Completed);
        let item = core.takeNextPendingQueueMessageIfReady(chatId.clone()).expect("ready chat dequeues");
        assert_eq!(item.text, "look at this");
        assert_eq!(item.attachments, vec![sampleAttachment()]);
        assert!(core.takeNextPendingQueueMessageIfReady(chatId).is_none());
    }

    #[test]
    fn restore_round_trip_preserves_attachments() {
        let mut core = queueTestCore();
        let chatId = "queue-chat".to_string();
        core.enqueuePendingQueueMessage(chatId.clone(), "queued".into(), vec![sampleAttachment()]);
        let item = core.takeNextPendingQueueMessageIfReady(chatId.clone()).expect("dequeues");
        core.restorePendingQueueMessage(chatId.clone(), item.clone());
        // Restoring re-inserts the item but leaves the queue disarmed so a rejected
        // message cannot auto-fire again; the next submit re-arms it (see sendUserMessage).
        core.pendingQueueStateFlow().update(|queues| {
            if let Some(queue) = queues.get_mut(&chatId) { queue.wasBlocked = true; }
        });
        let restored = core.takeNextPendingQueueMessageIfReady(chatId).expect("re-dequeues");
        assert_eq!(restored, item);
        assert_eq!(restored.attachments, vec![sampleAttachment()]);
    }

    /// A newer pick must survive while the accepted attachment moves into the queue.
    #[test]
    fn enqueue_consumes_submitted_attachments_and_preserves_new_picks() {
        let mut core = queueTestCore();
        let chatId = "queue-chat".to_string();
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some(chatId.clone()));
        let submitted = sampleAttachment();
        let mut newer = sampleAttachment();
        newer.filePath = "/tmp/newer-image.png".into();
        core.attachments = vec![submitted.clone(), newer.clone()];

        core.enqueuePendingQueueMessage(chatId.clone(), "queued".into(), vec![submitted.clone()]);

        assert_eq!(core.attachments(), vec![newer.clone()]);
        let item = core.takeNextPendingQueueMessageIfReady(chatId).expect("dequeues");
        assert_eq!(item.attachments, vec![submitted]);
        // An upload finishing after enqueue also has no delayed Flutter clear to race with.
        let mut later = newer.clone();
        later.filePath = "/tmp/later-image.png".into();
        core.attachments.push(later.clone());
        assert_eq!(core.attachments(), vec![newer, later]);
    }

    /// A delayed enqueue for another chat must never consume the selected chat's composer.
    #[test]
    fn enqueue_for_another_chat_does_not_clear_current_attachments() {
        let mut core = queueTestCore();
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some("selected-chat".into()));
        let attachment = sampleAttachment();
        core.attachments = vec![attachment.clone()];

        core.enqueuePendingQueueMessage("previous-chat".into(), "queued".into(), vec![attachment.clone()]);

        assert_eq!(core.attachments(), vec![attachment.clone()]);
        let item = core.takeNextPendingQueueMessageIfReady("previous-chat".into()).expect("dequeues");
        assert_eq!(item.attachments, vec![attachment]);
    }

    /// Matching host path/name/size is insufficient when the file's owning node changed.
    #[test]
    fn enqueue_preserves_replaced_attachment_with_the_same_host_path() {
        let mut core = queueTestCore();
        let chatId = "queue-chat".to_string();
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some(chatId.clone()));
        let mut submitted = sampleAttachment();
        submitted.nodeId = Some("node-a".into());
        let mut replacement = submitted.clone();
        replacement.nodeId = Some("node-b".into());
        core.attachments = vec![replacement.clone()];

        core.enqueuePendingQueueMessage(chatId, "queued".into(), vec![submitted]);

        assert_eq!(core.attachments(), vec![replacement]);
    }

    /// Queueing text alone must not consume an attachment selected after the captured draft.
    #[test]
    fn enqueue_without_attachments_preserves_the_composer() {
        let mut core = queueTestCore();
        let chatId = "queue-chat".to_string();
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some(chatId.clone()));
        let attachment = sampleAttachment();
        core.attachments = vec![attachment.clone()];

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
    #[test]
    fn explicit_chat_assembly_preserves_identity_across_delegate_clones() {
        operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(
            Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let root = std::env::temp_dir().join(format!("operit-chat-identities-{}", uuid::Uuid::new_v4()));
        let first = Arc::new(NativeRuntimeStorageHost::new(root.join("first"), root.join("first-workspaces")));
        let second = Arc::new(NativeRuntimeStorageHost::new(root.join("second"), root.join("second-workspaces")));
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(first.clone());
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(first.clone());
        let paths = operit_store::RuntimeStorePaths::RuntimeStorePaths::default();
        let firstDb = operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(first, paths.clone()).unwrap();
        firstDb.chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new("first-chat".into(), "First".into(), 1)).unwrap();
        let secondDb = operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(second.clone(), paths).unwrap();
        secondDb.chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new("second-chat".into(), "Second".into(), 1)).unwrap();
        let filesystem = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), second.clone()).unwrap();
        let storage: Arc<dyn operit_host_api::RuntimeStorageHost> = second.clone();
        let core = ChatServiceCore::newWithPendingQueueStore(ChatSelectionMode::FOLLOW_GLOBAL,
            Some(operit_plugin_sdk::js_sdk::chat::ChatRuntime::Main), Arc::new(filesystem),
            Arc::new(PendingChatQueueStore::new()), storage.clone(), second);
        let coordinator = core.messageCoordinationDelegate.as_ref().unwrap();
        for history in [&core.chatHistoryDelegate, &coordinator.chatHistoryDelegate] {
            assert!(history.chatHistoryManager.chatExists("second-chat".into()).unwrap());
            assert!(!history.chatHistoryManager.chatExists("first-chat".into()).unwrap());
        }
        for delegate in [core.messageProcessingDelegate.clone_for_core(), coordinator.messageProcessingDelegate.clone_for_core()] {
            assert!(Arc::ptr_eq(&delegate.modelConfigManager.storage, &storage));
        }
    }
}
