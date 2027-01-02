use crate::plugins::toolpkg::ToolPkgChatLifecycleHookBridge::{
    ToolPkgChatCreationChat, ToolPkgChatCreationDraft, ToolPkgChatCreationKind,
    ToolPkgChatLifecycleHookBridge,
};
use crate::plugins::toolpkg::ToolPkgChatMessageHookBridge::ToolPkgChatMessageHookBridge;
use crate::plugins::toolpkg::ToolPkgChatViewHookBridge::{
    ChatViewEvent, ChatViewHookParams, ToolPkgChatViewHookBridge,
};
use crate::plugins::toolpkg::ToolPkgInputMenuToggleBridge::ToolPkgInputMenuToggleBridge;
use crate::services::ProviderRuntimeSupportService::ChatConfigurationApi;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_model::ChatDisplayWindowState::ChatDisplayWindowState;
use operit_model::ChatHistory::ChatHistory;
use operit_model::ChatHistoryListItem::ChatHistoryListItem;
use operit_model::ChatMessage::ChatMessage;
use operit_model::ChatMessageLocatorPreview::ChatMessageLocatorPreview;
use operit_model::FunctionType::FunctionType;
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use operit_model::PromptFunctionType::PromptFunctionType;
use operit_providers::chat::EnhancedAIService::EnhancedAIService;
use operit_providers::runtime_support::{
    ChatConfigurationDisplayResult, ChatConfigurationPurpose, ChatConfigurationRequest,
};
use operit_store::PreferencesDataStore::{MutableStateFlow, StateFlow, mutableStateFlow};
use operit_store::SyncOperationStore::SyncClock;
use operit_store::repository::ChatHistoryManager::{anchoredMessageTimestamp, ChatHistoryManager};
use operit_model::AiResponseStream::SharedAiResponseStream;
use operit_vfs::VfsPath;
use operit_util::AppLogger::AppLogger;
use operit_util::ChainLogger::{self, MESSAGE_STORE_CHAIN};
use serde_json::Value;
use std::collections::BTreeMap;
use std::collections::{HashMap, HashSet};
use arc_swap::{ArcSwap, ArcSwapOption};
use std::sync::Arc;

use crate::services::core::snapshotEntry;

/// Number of persisted messages loaded per display-window query.
pub const DISPLAY_WINDOW_QUERY_BATCH_SIZE: usize = 20;
/// Retain one overlapping page while sliding through history.
const DISPLAY_WINDOW_CAPACITY: usize = DISPLAY_WINDOW_QUERY_BATCH_SIZE * 2;

/// Keeps the newest rows and reports whether older history was retired.
fn retainNewestDisplayRows(messages: &mut Vec<ChatMessage>) -> bool {
    let excess = messages.len().saturating_sub(DISPLAY_WINDOW_CAPACITY);
    messages.drain(..excess);
    excess != 0
}
#[derive(Clone, Debug, PartialEq)]
/// Defines whether chat selection follows global persisted state or stays local.
pub enum ChatSelectionMode {
    FOLLOW_GLOBAL,
    LOCAL_ONLY,
}

#[derive(Clone, Debug, PartialEq)]
/// Tracks paging state for the currently displayed chat window.
pub struct CurrentChatWindowController {
    pub hasOlderDisplayHistory: bool,
    pub hasNewerDisplayHistory: bool,
    pub isLoadingDisplayWindow: bool,
}

impl CurrentChatWindowController {
    /// Creates an empty display-window controller.
    pub fn new() -> Self {
        Self {
            hasOlderDisplayHistory: false,
            hasNewerDisplayHistory: false,
            isLoadingDisplayWindow: false,
        }
    }

    /// Resets all display-window paging flags.
    pub fn reset(&mut self) {
        self.hasOlderDisplayHistory = false;
        self.hasNewerDisplayHistory = false;
        self.isLoadingDisplayWindow = false;
    }
}

/// Ranks surviving conversations by sidebar relationship, then by activity distance.
fn chatAfterDeletion(
    deleted: &ChatHistoryListItem,
    histories: &[ChatHistoryListItem],
    related: &HashSet<String>,
) -> Option<String> {
    let timestamp = deleted.updatedAt.parse::<i64>().expect("Chat timestamps are epoch milliseconds");
    histories.iter().filter(|chat| chat.id != deleted.id).min_by_key(|chat| {
        let sameWorkspace = chat.workspaceId == deleted.workspaceId;
        let direct = chat.parentChatId.as_ref() == Some(&deleted.id)
            || deleted.parentChatId.as_ref() == Some(&chat.id);
        let sibling = deleted.parentChatId.is_some() && chat.parentChatId == deleted.parentChatId;
        let sameOwner = related.contains(&chat.id);
        let sameGroup = (sameWorkspace || sameOwner) && chat.group == deleted.group;
        let updated = chat.updatedAt.parse::<i64>().expect("Chat timestamps are epoch milliseconds");
        (!direct, !sibling, !sameOwner, !sameGroup, !sameWorkspace, timestamp.abs_diff(updated), std::cmp::Reverse(updated))
    }).map(|chat| chat.id.clone())
}

/// Builds a compact message summary for chat-flow diagnostics.
fn chat_message_trace_summary(message: &ChatMessage) -> String {
    format!(
        "sender={} timestamp={} parts={} displayChars={} streamSet={} completedAt={}",
        message.sender,
        message.timestamp,
        message.parts.len(),
        message.displayText().chars().count(),
        message.contentStream.is_some(),
        message.completedAt
    )
}

/// Counts messages that still carry live embedded streams.
fn chat_flow_stream_count(messages: &[ChatMessage]) -> usize {
    messages
        .iter()
        .filter(|message| message.contentStream.is_some())
        .count()
}

/// Builds one compact snapshot summary for a chat-flow window.
fn chat_flow_trace_summary(messages: &[ChatMessage]) -> String {
    let first = messages
        .first()
        .map(chat_message_trace_summary)
        .unwrap_or_else(|| "none".to_string());
    let last = messages
        .last()
        .map(chat_message_trace_summary)
        .unwrap_or_else(|| "none".to_string());
    format!(
        "count={} streamMessages={} first={} last={}",
        messages.len(),
        chat_flow_stream_count(messages),
        first,
        last
    )
}

/// Preserves unaffected live stream projections while applying a persistence snapshot.
fn preserveLiveMessageStreams(
    previous: &[ChatMessage],
    loaded: &mut [ChatMessage],
    invalidatedMessageTimestamp: Option<i64>,
) {
    let liveMessages = previous
        .iter()
        .filter(|message| {
            message.contentStream.is_some()
                && Some(message.timestamp) != invalidatedMessageTimestamp
        })
        .map(|message| (message.timestamp, message))
        .collect::<HashMap<_, _>>();
    for message in loaded {
        let Some(previousMessage) = liveMessages.get(&message.timestamp) else {
            continue;
        };
        if previousMessage.selectedVariantIndex != message.selectedVariantIndex
            || message.completedAt > 0
        {
            continue;
        }
        message.contentStream = previousMessage.contentStream.clone();
        message.parts = previousMessage.parts.clone();
        message.completedAt = previousMessage.completedAt;
        message.completedExecutionGeneration = previousMessage.completedExecutionGeneration;
    }
}

/// A display-only insertion. Never feed partial summaries back into the model or storage.
#[derive(Clone, PartialEq)]
struct SummaryPreview {
    before: Option<i64>,
    after: Option<i64>,
    message: ChatMessage,
}

impl SummaryPreview {
    /// Insert only while the source anchors are visible and the slot is still available.
    fn project(&self, messages: &mut Vec<ChatMessage>) {
        let index = match (self.before, self.after) {
            (Some(left), _) => messages.iter().position(|m| m.timestamp == left).map(|i| i + 1),
            (None, Some(right)) => messages.iter().position(|m| m.timestamp == right),
            _ => None,
        };
        let Some(index) = index else { return; };
        let left = index.checked_sub(1).and_then(|i| messages.get(i));
        let right = messages.get(index);
        if self.after.is_some() && right.map(|m| m.timestamp) != self.after { return; }
        if left.into_iter().chain(right).any(|m| m.sender == "summary") { return; }
        if let Some(timestamp) = anchoredMessageTimestamp(left.map(|m| m.timestamp), right.map(|m| m.timestamp)) {
            messages.insert(index, ChatMessage { timestamp, ..self.message.clone() });
        }
    }
}

/// Owns the preview until the persistence attempt completes, including cancellation.
pub(crate) struct SummaryPreviewGuard {
    pub stream: SharedAiResponseStream,
    chatId: String,
    owner: i64,
    previews: MutableStateFlow<HashMap<String, SummaryPreview>>,
}

impl Drop for SummaryPreviewGuard {
    fn drop(&mut self) {
        self.stream.close();
        self.previews.update(|active| {
            if active.get(&self.chatId).is_some_and(|p| p.message.timestamp == self.owner) {
                active.remove(&self.chatId);
            }
        });
    }
}

/// Coordinates chat history persistence, current-chat state, and display-window updates.
pub struct ChatHistoryDelegate {
    pub chatHistoryManager: ChatHistoryManager,
    pub selectionMode: ChatSelectionMode,
    pub chatMessageFlowsByChatId: Arc<ArcSwap<HashMap<String, MutableStateFlow<Vec<ChatMessage>>>>>,
    pub currentChatWindow: CurrentChatWindowController,
    pub displayWindowStateFlow: MutableStateFlow<ChatDisplayWindowState>,
    pub displayWindowStateFlowsByChatId:
        Arc<ArcSwap<HashMap<String, MutableStateFlow<ChatDisplayWindowState>>>>,
    pub hasOlderDisplayHistory: bool,
    pub hasNewerDisplayHistory: bool,
    pub isLoadingDisplayWindow: bool,
    pub showChatHistorySelector: bool,
    pub chatHistoriesFlow: StateFlow<Vec<ChatHistory>>,
    pub chatHistoryListItemsFlow: StateFlow<Vec<ChatHistoryListItem>>,
    pub currentChatIdFlow: MutableStateFlow<Option<String>>,
    // Sync can remove the selected row before this runtime receives the deletion.
    selectedChatMetadata: Arc<ArcSwapOption<ChatHistoryListItem>>,
    pub chatConfigurationsFlow: MutableStateFlow<HashMap<String, ChatConfigurationDisplayResult>>,
    summaryPreviews: MutableStateFlow<HashMap<String, SummaryPreview>>,
    pub isInitialized: bool,
    sharedInitialized: Arc<std::sync::atomic::AtomicBool>,
    sharedAllowAddMessage: Arc<std::sync::atomic::AtomicBool>,
    pub allowAddMessage: bool,
    pub beforeDestructiveHistoryMutation: Option<Arc<dyn Fn(String) + Send + Sync>>,
    pub afterDestructiveHistoryMutation: Option<fn(String)>,
    pub pendingPersistChatOrderJob: Option<String>,
    /// This runtime's tool handler; scopes plugin hook dispatch to the owning application.
    pub toolPkgHandler: Option<operit_tools::tools::AIToolHandler::AIToolHandler>,
}

impl ChatHistoryDelegate {
    /// Opens model configuration through the same owner as chat history.
    pub fn modelConfigManager(&self) -> crate::data::preferences::ModelConfigManager::ModelConfigManager {
        crate::data::preferences::ModelConfigManager::ModelConfigManager::withStorage(self.chatHistoryManager.storageHost())
    }

    /// Creates history and all derived state against the owning runtime's hosts.
    pub async fn withStorage(
        selectionMode: ChatSelectionMode,
        storageHost: Arc<dyn operit_host_api::RuntimeStorageHost>,
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
    ) -> Self {
        let manager = Self::openManager(storageHost, sqliteHost).await;
        Self::withManager(selectionMode, manager)
    }

    /// Opens the shared history manager before constructing runtime slots.
    pub(crate) async fn openManager(
        storageHost: Arc<dyn operit_host_api::RuntimeStorageHost>,
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
    ) -> ChatHistoryManager {
        // Keep the database migration state out of every enclosing chat and application future.
        Box::pin(ChatHistoryManager::getInstanceWithStorage(
            storageHost, sqliteHost,
            operit_store::RuntimeStorePaths::RuntimeStorePaths::default(),
        )).await.expect("Chat history requires the owning runtime storage")
    }

    /// Creates a chat history delegate around one already opened manager.
    pub fn withManager(
        selectionMode: ChatSelectionMode,
        chatHistoryManager: ChatHistoryManager,
    ) -> Self {
        let chatHistoriesFlow = chatHistoryManager
            .chatHistoriesFlow()
            .expect("ChatHistoryManager.chatHistoriesFlow must succeed");
        let selectedChatMetadata = Arc::new(ArcSwapOption::<ChatHistoryListItem>::empty());
        let selected = selectedChatMetadata.clone();
        let chatHistoryListItemsFlow = chatHistoriesFlow.map(move |histories| {
            let items = histories.iter().map(ChatHistoryListItem::fromChatHistory).collect::<Vec<_>>();
            let previous = selected.load();
            if let Some(current) = previous.as_ref() {
                if let Some(item) = items.iter().find(|item| item.id == current.id && *item != current.as_ref()) {
                    selected.compare_and_swap(&previous, Some(Arc::new(item.clone())));
                }
            }
            items
        });
        let chatMessageFlowsByChatId = Arc::new(ArcSwap::from_pointee(HashMap::new()));
        let displayWindowStateFlow = mutableStateFlow(ChatDisplayWindowState::default());
        let displayWindowStateFlowsByChatId = Arc::new(ArcSwap::from_pointee(HashMap::new()));
        let currentChatIdFlow = mutableStateFlow(None);
        let mut delegate = Self {
            chatHistoryManager,
            selectionMode,
            chatMessageFlowsByChatId,
            currentChatWindow: CurrentChatWindowController::new(),
            displayWindowStateFlow,
            displayWindowStateFlowsByChatId,
            hasOlderDisplayHistory: false,
            hasNewerDisplayHistory: false,
            isLoadingDisplayWindow: false,
            showChatHistorySelector: false,
            chatHistoriesFlow,
            chatHistoryListItemsFlow,
            currentChatIdFlow,
            selectedChatMetadata,
            chatConfigurationsFlow: mutableStateFlow(HashMap::new()),
            summaryPreviews: mutableStateFlow(HashMap::new()),
            isInitialized: false,
            sharedInitialized: Arc::new(std::sync::atomic::AtomicBool::new(false)),
            sharedAllowAddMessage: Arc::new(std::sync::atomic::AtomicBool::new(true)),
            allowAddMessage: true,
            beforeDestructiveHistoryMutation: None,
            afterDestructiveHistoryMutation: None,
            pendingPersistChatOrderJob: None,
            toolPkgHandler: None,
        };

        delegate
    }

    #[allow(non_snake_case)]
    /// Clones the delegate while reusing live state-flow handles for core services.
    pub fn clone_for_core(&self) -> Self {
        let display = self.displayWindowStateFlow.value();
        Self {
            chatHistoryManager: self.chatHistoryManager.clone(),
            selectionMode: self.selectionMode.clone(),
            chatMessageFlowsByChatId: self.chatMessageFlowsByChatId.clone(),
            currentChatWindow: self.currentChatWindow.clone(),
            displayWindowStateFlow: self.displayWindowStateFlow.clone(),
            displayWindowStateFlowsByChatId: self.displayWindowStateFlowsByChatId.clone(),
            hasOlderDisplayHistory: display.hasOlderDisplayHistory,
            hasNewerDisplayHistory: display.hasNewerDisplayHistory,
            isLoadingDisplayWindow: display.isLoadingDisplayWindow,
            showChatHistorySelector: self.showChatHistorySelector,
            chatHistoriesFlow: self.chatHistoriesFlow.clone(),
            chatHistoryListItemsFlow: self.chatHistoryListItemsFlow.clone(),
            currentChatIdFlow: self.currentChatIdFlow.clone(),
            selectedChatMetadata: self.selectedChatMetadata.clone(),
            chatConfigurationsFlow: self.chatConfigurationsFlow.clone(),
            summaryPreviews: self.summaryPreviews.clone(),
            isInitialized: self.sharedInitialized.load(std::sync::atomic::Ordering::Acquire),
            sharedInitialized: self.sharedInitialized.clone(),
            sharedAllowAddMessage: self.sharedAllowAddMessage.clone(),
            allowAddMessage: self.sharedAllowAddMessage.load(std::sync::atomic::Ordering::Acquire),
            beforeDestructiveHistoryMutation: self.beforeDestructiveHistoryMutation.clone(),
            afterDestructiveHistoryMutation: self.afterDestructiveHistoryMutation,
            pendingPersistChatOrderJob: self.pendingPersistChatOrderJob.clone(),
            toolPkgHandler: self.toolPkgHandler.clone(),
        }
    }

    /// Dispatches message persistence hooks through this runtime's own bridge state.
    ///
    /// `toolPkgHandler` is bound when the owning core receives its runtime dependencies;
    /// unbound delegates (freshly constructed, pre-assembly) dispatch nothing.
    fn dispatchMessagePersisted(&self, chatId: &str, message: &ChatMessage) {
        if let Some(handler) = &self.toolPkgHandler {
            ToolPkgChatMessageHookBridge::dispatchMessagePersisted(handler, chatId, message);
        }
    }

    /// Returns the mutable message flow for one chat, creating its indexed display window once.
    async fn mutableChatMessageFlowForChat(&self, chatId: String) -> MutableStateFlow<Vec<ChatMessage>> {
        if let Some(flow) = self
            .chatMessageFlowsByChatId
            .load()
            .get(&chatId)
            .cloned()
        {
            return flow;
        }
        let messages =
            self.collectNewestDisplayPages(chatId.clone(), None).await.expect("Chat history must load");
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "flow.create chatId={} {}",
                chatId,
                chat_flow_trace_summary(&messages)
            ),
        );
        let flow = mutableStateFlow(messages);
        let flow = snapshotEntry(&self.chatMessageFlowsByChatId, chatId, || flow);
        flow
    }

    /// Returns the independently addressable message-window flow for one chat id.
    pub async fn chatMessageFlowForChat(&self, chatId: String) -> StateFlow<Vec<ChatMessage>> {
        self.mutableChatMessageFlowForChat(chatId).await.asStateFlow()
    }

    /// Only the display stream sees previews. Chunks travel through the row's own stream.
    pub(crate) fn withSummaryPreview(&self, chatId: String, source: StateFlow<Vec<ChatMessage>>) -> StateFlow<Vec<ChatMessage>> {
        operit_store::PreferencesDataStore::combine2(&source, &self.summaryPreviews.asStateFlow(), move |mut messages, previews| {
            if let Some(preview) = previews.get(&chatId) { preview.project(&mut messages); }
            messages
        })
    }

    /// Shares the same live response transport as normal chat Markdown.
    pub(crate) fn beginSummaryPreview(&self, chatId: String, before: Option<i64>, after: Option<i64>) -> SummaryPreviewGuard {
        let mut message = ChatMessage::new("summary".into());
        let owner = message.timestamp;
        let stream = SharedAiResponseStream::new();
        let key = format!("chat-summary-stream:{chatId}:{owner}");
        let source = super::MessageProcessingDelegate::coreResponseStreamSource(stream.clone(), key.clone(), None);
        message.contentStream = Some(operit_link::CoreStream::fromSourceWithId(key, source));
        let preview = SummaryPreview { before, after, message };
        self.summaryPreviews.update(|active| { active.insert(chatId.clone(), preview.clone()); });
        SummaryPreviewGuard { stream, chatId, owner, previews: self.summaryPreviews.clone() }
    }

    /// Returns the current chat message snapshot from its shared in-memory flow.
    pub async fn currentChatMessagesSnapshot(&self) -> Vec<ChatMessage> {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            return Vec::new();
        };
        self.mutableChatMessageFlowForChat(chatId).await.value()
    }

    /// Returns the message snapshot for one explicit chat id.
    #[allow(non_snake_case)]
    pub async fn chatMessagesSnapshotForChat(&self, chatId: String) -> Vec<ChatMessage> {
        self.mutableChatMessageFlowForChat(chatId).await.value()
    }

    /// Reads the newest page for a background caller without creating or moving a display window.
    pub async fn latestChatMessagesSnapshot(&self, chatId: &str) -> Result<Vec<ChatMessage>, String> {
        let mut messages = self.collectNewestDisplayPages(chatId.to_owned(), None).await?;
        if let Some(previous) = self.openedChatMessageFlowSnapshot(chatId) {
            preserveLiveMessageStreams(&previous, &mut messages, None);
        }
        Ok(messages)
    }

    /// Looks up paging metadata for an already observed chat without loading history.
    fn openedDisplayWindowState(&self, chatId: &str) -> Option<MutableStateFlow<ChatDisplayWindowState>> {
        self
            .displayWindowStateFlowsByChatId
            .load()
            .get(chatId)
            .cloned()
    }

    /// Returns the independently addressable display-window flow for one chat id.
    pub async fn displayWindowStateFlowForChat(
        &self,
        chatId: String,
    ) -> StateFlow<ChatDisplayWindowState> {
        if let Some(flow) = self.openedDisplayWindowState(&chatId)
        {
            return flow.asStateFlow();
        }
        let messages =
            self.collectNewestDisplayPages(chatId.clone(), None).await.expect("Chat history must load");
        let hasOlder = if let Some(message) = messages.first() {
                self.chatHistoryManager
                    .hasMessagesBefore(chatId.clone(), message.timestamp).await
                    .expect("ChatHistoryManager.hasMessagesBefore must succeed")
            } else { false };
        let hasNewer = if let Some(message) = messages.last() {
                self.chatHistoryManager
                    .hasMessagesAfter(chatId.clone(), message.timestamp).await
                    .expect("ChatHistoryManager.hasMessagesAfter must succeed")
            } else { false };
        let flow = mutableStateFlow(ChatDisplayWindowState {
            hasOlderDisplayHistory: hasOlder,
            hasNewerDisplayHistory: hasNewer,
            isLoadingDisplayWindow: false,
        });
        let flow = snapshotEntry(&self.displayWindowStateFlowsByChatId, chatId, || flow);
        flow.asStateFlow()
    }

    #[allow(non_snake_case)]
    /// Returns the flow for persisted chat metadata.
    pub fn chatHistoriesFlow(&self) -> StateFlow<Vec<ChatHistory>> {
        self.chatHistoriesFlow.clone()
    }

    #[allow(non_snake_case)]
    /// Returns the flow for chat list rows derived from persisted metadata.
    pub fn chatHistoryListItemsFlow(&self) -> StateFlow<Vec<ChatHistoryListItem>> {
        self.chatHistoryListItemsFlow.clone()
    }

    #[allow(non_snake_case)]
    /// Returns the flow for the selected chat id.
    pub fn currentChatIdFlow(&self) -> StateFlow<Option<String>> {
        self.currentChatIdFlow.asStateFlow()
    }

    #[allow(non_snake_case)]
    /// Returns the flow for display-window paging state.
    pub fn displayWindowStateFlow(&self) -> StateFlow<ChatDisplayWindowState> {
        self.displayWindowStateFlow.asStateFlow()
    }

    #[allow(non_snake_case)]
    fn currentDisplayWindowState(&self) -> ChatDisplayWindowState {
        ChatDisplayWindowState {
            hasOlderDisplayHistory: self.hasOlderDisplayHistory,
            hasNewerDisplayHistory: self.hasNewerDisplayHistory,
            isLoadingDisplayWindow: self.isLoadingDisplayWindow,
        }
    }

    #[allow(non_snake_case)]
    fn emitDisplayWindowState(&mut self) {
        let state = self.currentDisplayWindowState();
        self.displayWindowStateFlow.set_value(state.clone());
        if let Some(chatId) = self.currentChatIdFlow.value() {
            if let Some(flow) = self
                .displayWindowStateFlowsByChatId
                .load()
                .get(&chatId)
                .cloned()
            {
                flow.set_value(state);
            }
        }
    }

    /// Reads one already opened chat-flow snapshot without materializing a new flow.
    fn openedChatMessageFlowSnapshot(&self, chatId: &str) -> Option<Vec<ChatMessage>> {
        self.chatMessageFlowsByChatId
            .load()
            .get(chatId)
            .cloned()
            .map(|flow| flow.value())
    }

    /// Publishes one message replacement to an already opened chat-scoped flow.
    pub fn publishChatMessage(&self, chatId: &str, message: ChatMessage) {
        let messageSummary = chat_message_trace_summary(&message);
        let flow = self
            .chatMessageFlowsByChatId
            .load()
            .get(chatId)
            .cloned();
        let Some(flow) = flow else {
            AppLogger::trace(
                "ChatFlowTrace",
                &format!(
                    "publish.skipped_no_flow chatId={} {}",
                    chatId, messageSummary
                ),
            );
            return;
        };
        let beforeMessages = flow.value();
        let beforeSummary = chat_flow_trace_summary(&beforeMessages);
        let mut messages = beforeMessages;
        let action = if let Some(index) = messages
            .iter()
            .position(|existing| existing.timestamp == message.timestamp)
        {
            messages[index] = message;
            "replace"
        } else {
            let current = self.currentChatIdFlow.value().as_deref() == Some(chatId);
            let scoped = self.openedDisplayWindowState(chatId);
            let state = if current {
                self.displayWindowStateFlow.value()
            } else {
                scoped.as_ref().map(|flow| flow.value()).unwrap_or_default()
            };
            // An off-window update must not splice a distant row into a history page.
            if (state.hasNewerDisplayHistory && messages.last().is_some_and(|m| m.timestamp < message.timestamp))
                || (state.hasOlderDisplayHistory && messages.first().is_some_and(|m| m.timestamp > message.timestamp))
            {
                return;
            }
            let index = messages.partition_point(|m| m.timestamp < message.timestamp);
            messages.insert(index, message);
            if retainNewestDisplayRows(&mut messages) && !state.hasOlderDisplayHistory {
                if current {
                    self.displayWindowStateFlow.update(|state| state.hasOlderDisplayHistory = true);
                }
                if let Some(scoped) = scoped {
                    scoped.update(|state| state.hasOlderDisplayHistory = true);
                }
            }
            "insert"
        };
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "publish chatId={} action={} count={} streamMessages={} {}",
                chatId,
                action,
                messages.len(),
                chat_flow_stream_count(&messages),
                messageSummary
            ),
        );
        flow.set_value(messages);
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "publish.done chatId={} action={} before={} after={}",
                chatId,
                action,
                beforeSummary,
                chat_flow_trace_summary(&flow.value())
            ),
        );
    }

    /// Returns a storage-safe copy of a chat message without a live stream handle.
    fn persistentChatMessage(mut message: ChatMessage) -> ChatMessage {
        message.contentStream = None;
        message
    }

    /// Mutates an open message atomically with respect to concurrent checkpoints and final commits.
    pub fn updateOpenedChatMessage<F>(&self, chatId: &str, timestamp: i64, mut update: F)
    where
        F: FnMut(&mut ChatMessage),
    {
        let flow = self
            .chatMessageFlowsByChatId
            .load()
            .get(chatId)
            .cloned();
        let Some(flow) = flow else {
            return;
        };
        flow.update(|messages| {
            if let Some(message) = messages.iter_mut().find(|message| message.timestamp == timestamp) {
                update(message);
            }
        });
    }

    /// Removes one message from an already opened chat-scoped flow.
    pub fn removeChatMessage(&self, chatId: &str, timestamp: i64) {
        self.retainChatFlowMessages(chatId, |message| message.timestamp != timestamp);
    }

    /// Removes every opened chat-scoped message at or after one timestamp.
    pub fn removeChatMessagesFrom(&self, chatId: &str, timestamp: i64) {
        self.retainChatFlowMessages(chatId, |message| message.timestamp < timestamp);
    }

    /// Applies one in-memory filter to an already opened chat-scoped flow.
    fn retainChatFlowMessages<F>(&self, chatId: &str, retain: F)
    where
        F: FnMut(&ChatMessage) -> bool,
    {
        let flow = self
            .chatMessageFlowsByChatId
            .load()
            .get(chatId)
            .cloned();
        let Some(flow) = flow else {
            return;
        };
        let mut retain = retain;
        let beforeMessages = flow.value();
        let beforeSummary = chat_flow_trace_summary(&beforeMessages);
        let mut messages = beforeMessages;
        messages.retain(|message| retain(message));
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "retain chatId={} before={} after={}",
                chatId,
                beforeSummary,
                chat_flow_trace_summary(&messages)
            ),
        );
        flow.set_value(messages);
    }

    /// Clears one chat-scoped flow after the chat itself is deleted.
    pub fn clearChatFlow(&self, chatId: &str) {
        let flow = self
            .chatMessageFlowsByChatId
            .load()
            .get(chatId)
            .cloned();
        if let Some(flow) = flow {
            let beforeMessages = flow.value();
            AppLogger::trace(
                "ChatFlowTrace",
                &format!(
                    "clear chatId={} before={}",
                    chatId,
                    chat_flow_trace_summary(&beforeMessages)
                ),
            );
            flow.set_value(Vec::new());
            AppLogger::trace(
                "ChatFlowTrace",
                &format!("clear.done chatId={} after=count=0", chatId),
            );
        }
    }

    #[allow(non_snake_case)]
    async fn dispatchChatViewEvent(&self, event: ChatViewEvent, chatId: &str) {
        if let Some(handler) = &self.toolPkgHandler {
            ToolPkgChatViewHookBridge::dispatchRegisteredChatViewEvent(
                handler,
                event,
                self.buildChatViewHookParams(chatId).await,
            );
        }
    }

    #[allow(non_snake_case)]
    /// Builds the main chat surface event using the shared chat runtime identifier.
    async fn buildChatViewHookParams(&self, chatId: &str) -> ChatViewHookParams {
        let histories = self.chatHistoriesFlow.value();
        let chat = histories.iter().find(|chat| chat.id == chatId);
        let workspacePath = match chat {
            Some(chat) => self.primaryWorkspacePathForChat(chat).await,
            None => None,
        };
        let title = chat.map(|chat| chat.title.clone());
        ChatViewHookParams {
            viewId: format!("chat:{chatId}"),
            chatId: chatId.to_string(),
            workspacePath,
            workspaceEnv: serde_json::json!({}),
            runtime: "main".to_string(),
            title,
        }
    }

    #[allow(non_snake_case)]
    /// Registers a hook invoked before destructive history mutations.
    pub fn setBeforeDestructiveHistoryMutation(&mut self, handler: impl Fn(String) + Send + Sync + 'static) {
        self.beforeDestructiveHistoryMutation = Some(Arc::new(handler));
    }

    #[allow(non_snake_case)]
    /// Registers a hook invoked after destructive history mutations.
    pub fn setAfterDestructiveHistoryMutation(&mut self, handler: fn(String)) {
        self.afterDestructiveHistoryMutation = Some(handler);
    }

    #[allow(non_snake_case)]
    /// Invokes the pre-mutation hook for a chat id.
    pub fn prepareChatForDestructiveMutation(&self, chatId: String) {
        if let Some(handler) = self.beforeDestructiveHistoryMutation.as_ref() {
            handler(chatId);
        }
    }

    #[allow(non_snake_case)]
    /// Invokes the post-mutation hook for a chat id.
    pub fn finishDestructiveHistoryMutation(&self, chatId: String) {
        if let Some(handler) = self.afterDestructiveHistoryMutation {
            handler(chatId);
        }
    }

    #[allow(non_snake_case)]
    /// Clears active chat messages and resets display-window state in memory.
    pub fn clearCurrentChatHistoryInMemory(&mut self) {
        if let Some(chatId) = self.currentChatIdFlow.value() {
            let beforeSummary = self
                .openedChatMessageFlowSnapshot(&chatId)
                .map(|messages| chat_flow_trace_summary(&messages))
                .unwrap_or_else(|| "none".to_string());
            AppLogger::trace(
                "ChatFlowTrace",
                &format!("clear_current chatId={} snapshot={}", chatId, beforeSummary),
            );
            self.clearChatFlow(&chatId);
        }
        self.currentChatWindow.reset();
        self.hasOlderDisplayHistory = false;
        self.hasNewerDisplayHistory = false;
        self.isLoadingDisplayWindow = false;
        self.emitDisplayWindowState();
        AppLogger::v_with_level(
            "ChatFlowTrace",
            "clear_current.done",
            operit_util::AppLogger::VERBOSE_LEVEL_5,
        );
    }

    #[allow(non_snake_case)]
    /// Replaces active chat messages in memory and optionally updates paging flags.
    pub async fn setCurrentChatMessagesInMemory(
        &mut self,
        mut messages: Vec<ChatMessage>,
        mut hasOlderPersistedHistory: Option<bool>,
        hasNewerPersistedHistory: Option<bool>,
    ) {
        if retainNewestDisplayRows(&mut messages) {
            hasOlderPersistedHistory = Some(true);
        }
        if let Some(chatId) = self.currentChatIdFlow.value() {
            let flow = self.mutableChatMessageFlowForChat(chatId.clone()).await;
            let beforeMessages = flow.value();
            let beforeSummary = chat_flow_trace_summary(&beforeMessages);
            let incomingSummary = chat_flow_trace_summary(&messages);
            AppLogger::trace(
                "ChatFlowTrace",
                &format!(
                    "set_current chatId={} before={} incoming={} hasOlder={} hasNewer={}",
                    chatId,
                    beforeSummary,
                    incomingSummary,
                    hasOlderPersistedHistory.unwrap_or(false),
                    hasNewerPersistedHistory.unwrap_or(false)
                ),
            );
            flow.set_value(messages);
            AppLogger::trace(
                "ChatFlowTrace",
                &format!(
                    "set_current.done chatId={} after={}",
                    chatId,
                    chat_flow_trace_summary(&flow.value())
                ),
            );
        }
        if let Some(value) = hasOlderPersistedHistory {
            self.currentChatWindow.hasOlderDisplayHistory = value;
            self.hasOlderDisplayHistory = value;
        }
        if let Some(value) = hasNewerPersistedHistory {
            self.currentChatWindow.hasNewerDisplayHistory = value;
            self.hasNewerDisplayHistory = value;
        }
        self.emitDisplayWindowState();
    }

    #[allow(non_snake_case)]
    /// Refreshes active chat display flags while preserving existing paging metadata.
    pub async fn refreshCurrentChatDisplayFlags(&mut self, _chatId: String, messages: Vec<ChatMessage>) {
        self.setCurrentChatMessagesInMemory(messages, None, None).await;
    }

    #[allow(non_snake_case)]
    /// Returns the fixed query limit used by one display-window load.
    pub fn displayWindowQueryLimit(&self) -> i32 {
        DISPLAY_WINDOW_QUERY_BATCH_SIZE as i32
    }

    #[allow(non_snake_case)]
    /// Loads the newest display window without hydrating the entire conversation.
    async fn collectNewestDisplayPages(
        &self,
        chatId: String,
        endTimestampInclusive: Option<i64>,
    ) -> Result<Vec<ChatMessage>, String> {
        let mut messages = match endTimestampInclusive {
            Some(endTimestamp) => self
                .chatHistoryManager
                .loadChatMessagesDescUpTo(
                    chatId,
                    endTimestamp,
                    DISPLAY_WINDOW_QUERY_BATCH_SIZE as i32,
                ).await,
            None => self
                .chatHistoryManager
                .loadChatMessagesDesc(chatId, DISPLAY_WINDOW_QUERY_BATCH_SIZE as i32, None).await,
        }
        .map_err(|error| error.to_string())?;
        messages.reverse();
        Ok(messages)
    }

    #[allow(non_snake_case)]
    /// Loads one older display window directly from the message index.
    pub async fn collectOlderDisplayPagesBefore(
        &self,
        chatId: String,
        _pageCount: i32,
        beforeTimestampExclusive: i64,
    ) -> Vec<ChatMessage> {
        self.chatHistoryManager
            .loadOlderChatMessages(
                chatId,
                beforeTimestampExclusive,
                DISPLAY_WINDOW_QUERY_BATCH_SIZE as i32,
            ).await
            .expect("ChatHistoryManager.loadOlderChatMessages must succeed")
    }

    #[allow(non_snake_case)]
    /// Loads one newer display window directly from the message index.
    pub async fn collectNewerDisplayPagesAfter(
        &self,
        chatId: String,
        _pageCount: i32,
        afterTimestampExclusive: i64,
    ) -> Vec<ChatMessage> {
        self.chatHistoryManager
            .loadChatMessagesAscAfter(
                chatId,
                afterTimestampExclusive,
                DISPLAY_WINDOW_QUERY_BATCH_SIZE as i32,
            ).await
            .expect("ChatHistoryManager.loadChatMessagesAscAfter must succeed")
    }

    #[allow(non_snake_case)]
    /// Loads and applies the newest indexed display window for the active chat.
    pub async fn loadLatestCurrentChatDisplayWindow(&mut self) -> Vec<ChatMessage> {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            self.clearCurrentChatHistoryInMemory();
            return Vec::new();
        };
        let previousMessages = self
            .openedChatMessageFlowSnapshot(&chatId)
            .unwrap_or_default();
        let currentSummary = chat_flow_trace_summary(&previousMessages);
        let mut messages =
            self.collectNewestDisplayPages(chatId.clone(), None).await.expect("Chat history must load");
        preserveLiveMessageStreams(&previousMessages, &mut messages, None);
        let loadedSummary = chat_flow_trace_summary(&messages);
        let hasOlder = if let Some(message) = messages.first() {
                self.chatHistoryManager
                    .hasMessagesBefore(chatId.clone(), message.timestamp).await
                    .expect("ChatHistoryManager.hasMessagesBefore must succeed")
            } else { false };
        let hasNewer = if let Some(message) = messages.last() {
                self.chatHistoryManager
                    .hasMessagesAfter(chatId.clone(), message.timestamp).await
                    .expect("ChatHistoryManager.hasMessagesAfter must succeed")
            } else { false };
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "load_latest chatId={} current={} loaded={} hasOlder={} hasNewer={}",
                chatId, currentSummary, loadedSummary, hasOlder, hasNewer
            ),
        );
        self.setCurrentChatMessagesInMemory(messages.clone(), Some(hasOlder), Some(hasNewer)).await;
        messages
    }

    #[allow(non_snake_case)]
    /// Reloads the current indexed display window for the supplied chat id.
    pub async fn reloadCurrentChatDisplayHistory(&mut self, chatId: String) -> Vec<ChatMessage> {
        self.reloadCurrentChatDisplayHistoryWithInvalidatedRevision(chatId, None).await
    }

    /// Reloads persisted revisions without retaining a mutated message's obsolete stream projection.
    async fn reloadCurrentChatDisplayHistoryWithInvalidatedRevision(
        &mut self,
        chatId: String,
        invalidatedMessageTimestamp: Option<i64>,
    ) -> Vec<ChatMessage> {
        let previousMessages = self
            .openedChatMessageFlowSnapshot(&chatId)
            .unwrap_or_default();
        let currentSummary = chat_flow_trace_summary(&previousMessages);
        let displayEndTimestamp = previousMessages
            .last()
            .filter(|_| self.displayWindowStateFlow.value().hasNewerDisplayHistory)
            .map(|message| message.timestamp);
        let mut messages = self.collectNewestDisplayPages(chatId.clone(), displayEndTimestamp).await
            .expect("Chat history must load");
        preserveLiveMessageStreams(
            &previousMessages,
            &mut messages,
            invalidatedMessageTimestamp,
        );
        let loadedSummary = chat_flow_trace_summary(&messages);
        let hasOlder = if let Some(message) = messages.first() {
                self.chatHistoryManager
                    .hasMessagesBefore(chatId.clone(), message.timestamp).await
                    .expect("ChatHistoryManager.hasMessagesBefore must succeed")
            } else { false };
        let hasNewer = if let Some(message) = messages.last() {
                self.chatHistoryManager
                    .hasMessagesAfter(chatId.clone(), message.timestamp).await
                    .expect("ChatHistoryManager.hasMessagesAfter must succeed")
            } else { false };
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "reload_display chatId={} current={} loaded={} hasOlder={} hasNewer={}",
                chatId, currentSummary, loadedSummary, hasOlder, hasNewer
            ),
        );
        self.applyCurrentChatDisplayWindowWithFlags(chatId, messages, hasOlder, hasNewer).await
    }

    #[allow(non_snake_case)]
    /// Applies a display window together with its persisted boundary flags.
    async fn applyCurrentChatDisplayWindowWithFlags(
        &mut self,
        _chatId: String,
        messages: Vec<ChatMessage>,
        hasOlder: bool,
        hasNewer: bool,
    ) -> Vec<ChatMessage> {
        self.setCurrentChatMessagesInMemory(messages.clone(), Some(hasOlder), Some(hasNewer)).await;
        messages
    }

    #[allow(non_snake_case)]
    /// Runs a destructive history mutation with before and after hooks.
    pub async fn runDestructiveHistoryMutation<F>(&mut self, chatId: String, mutation: F) -> bool
    where
        F: for<'a> FnOnce(&'a mut Self, String) -> futures_util::future::BoxFuture<'a, bool> + Send,
    {
        self.prepareChatForDestructiveMutation(chatId.clone());
        let changed = mutation(self, chatId.clone()).await;
        if changed {
            self.finishDestructiveHistoryMutation(chatId);
        }
        changed
    }

    #[allow(non_snake_case)]
    /// Runs a destructive history mutation for the currently selected chat.
    pub async fn runCurrentChatDestructiveHistoryMutation<F>(
        &mut self,
        _staleMessage: String,
        mutation: F,
    ) -> bool
    where
        F: for<'a> FnOnce(&'a mut Self, String) -> futures_util::future::BoxFuture<'a, bool> + Send,
    {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            return false;
        };
        self.runDestructiveHistoryMutation(chatId, mutation).await
    }

    #[allow(non_snake_case)]
    /// Loads the latest summary and its visible successors without hydrating compacted history.
    pub async fn getRuntimeChatHistory(&self, chatId: String) -> Vec<ChatMessage> {
        self.chatHistoryManager
            .loadRuntimeChatMessages(chatId).await
            .expect("ChatHistoryManager.loadRuntimeChatMessages must succeed")
            .into_iter()
            .filter(|message| message.displayMode != operit_model::ChatMessageDisplayMode::ChatMessageDisplayMode::HIDDEN_PLACEHOLDER)
            .collect()
    }

    /// Loads visible context through a historical message while retaining its summary checkpoint.
    #[allow(non_snake_case)]
    pub async fn getRuntimeChatHistoryUpTo(
        &self,
        chatId: String,
        upToTimestampInclusive: i64,
    ) -> Vec<ChatMessage> {
        self.chatHistoryManager
            .loadRuntimeChatMessagesUpTo(chatId, upToTimestampInclusive).await
            .expect("ChatHistoryManager.loadRuntimeChatMessagesUpTo must succeed")
            .into_iter()
            .filter(|message| message.displayMode != operit_model::ChatMessageDisplayMode::ChatMessageDisplayMode::HIDDEN_PLACEHOLDER)
            .collect()
    }

    #[allow(non_snake_case)]
    /// Loads visible messages after the latest summary within the insertion target range.
    pub async fn loadMessagesForSummaryInsertion(
        &self,
        chatId: String,
        beforeTimestampExclusive: Option<i64>,
        upToTimestampInclusive: Option<i64>,
    ) -> Vec<ChatMessage> {
        self.chatHistoryManager
            .loadMessagesAfterLatestSummaryInRange(
                chatId,
                beforeTimestampExclusive,
                upToTimestampInclusive,
            ).await
            .expect("ChatHistoryManager.loadMessagesAfterLatestSummaryInRange must succeed")
            .into_iter()
            .filter(|message| {
                message.displayMode
                    != operit_model::ChatMessageDisplayMode::ChatMessageDisplayMode::HIDDEN_PLACEHOLDER
            })
            .collect()
    }

    #[allow(non_snake_case)]
    /// Loads compact locator previews for messages matching a query.
    pub async fn loadChatMessageLocatorPreviews(
        &self,
        chatId: String,
        query: String,
    ) -> Vec<ChatMessageLocatorPreview> {
        self.chatHistoryManager
            .loadChatMessageLocatorPreviews(chatId, query).await
            .expect("load chat message locator previews")
    }

    #[allow(non_snake_case)]
    /// Returns whether a chat contains at least one user-authored message.
    pub async fn hasUserMessage(&self, chatId: String) -> bool {
        self.chatHistoryManager
            .hasUserMessage(chatId).await
            .expect("ChatHistoryManager.hasUserMessage must succeed")
    }

    #[allow(non_snake_case)]
    /// Reveals the target message inside the active chat display window.
    pub async fn revealMessageForCurrentChat(&mut self, targetTimestamp: i64) -> bool {
        if self
            .currentChatMessagesSnapshot().await
            .iter()
            .any(|message| message.timestamp == targetTimestamp)
        {
            return true;
        }

        let Some(chatId) = self.currentChatIdFlow.value() else {
            return false;
        };
        if self.displayWindowStateFlow.value().isLoadingDisplayWindow {
            return false;
        }

        if self.chatHistoryManager.loadChatMessageIndexPosition(&chatId, targetTimestamp).await
            .expect("ChatHistoryManager.loadChatMessageIndexPosition must succeed").is_none() {
            return false;
        }

        self.isLoadingDisplayWindow = true;
        self.currentChatWindow.isLoadingDisplayWindow = true;
        self.emitDisplayWindowState();

        let mut revealedMessages = self
            .chatHistoryManager
            .loadChatMessagesDescUpTo(chatId.clone(), targetTimestamp, (DISPLAY_WINDOW_QUERY_BATCH_SIZE / 2) as i32).await
            .expect("ChatHistoryManager.loadChatMessagesDescUpTo must succeed");
        if revealedMessages.first().map(|message| message.timestamp) != Some(targetTimestamp) {
            self.isLoadingDisplayWindow = false;
            self.currentChatWindow.isLoadingDisplayWindow = false;
            self.emitDisplayWindowState();
            return false;
        }
        revealedMessages.reverse();
        revealedMessages.extend(self.chatHistoryManager.loadChatMessagesAscAfter(
            chatId.clone(), targetTimestamp, (DISPLAY_WINDOW_QUERY_BATCH_SIZE / 2) as i32,
        ).await.expect("ChatHistoryManager.loadChatMessagesAscAfter must succeed"));
        let startTimestamp = revealedMessages.first().expect("target window contains its target").timestamp;
        let endTimestamp = revealedMessages.last().expect("target window contains its target").timestamp;
        let previousMessages = self
            .openedChatMessageFlowSnapshot(&chatId)
            .unwrap_or_default();
        preserveLiveMessageStreams(&previousMessages, &mut revealedMessages, None);
        let hasOlder = self
            .chatHistoryManager
            .hasMessagesBefore(chatId.clone(), startTimestamp).await
            .expect("ChatHistoryManager.hasMessagesBefore must succeed");
        let hasNewer = self
            .chatHistoryManager
            .hasMessagesAfter(chatId.clone(), endTimestamp).await
            .expect("ChatHistoryManager.hasMessagesAfter must succeed");
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "reveal_locator chatId={} target={} loaded={} hasOlder={} hasNewer={}",
                chatId,
                targetTimestamp,
                chat_flow_trace_summary(&revealedMessages),
                hasOlder,
                hasNewer
            ),
        );
        self.isLoadingDisplayWindow = false;
        self.currentChatWindow.isLoadingDisplayWindow = false;
        self.applyCurrentChatDisplayWindowWithFlags(chatId, revealedMessages, hasOlder, hasNewer).await;
        self.currentChatMessagesSnapshot().await
            .iter()
            .any(|message| message.timestamp == targetTimestamp)
    }

    #[allow(non_snake_case)]
    /// Loads one older indexed batch into the active display window.
    pub async fn loadOlderMessagesForCurrentChat(&mut self) -> bool {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            return false;
        };
        let currentMessages = self.currentChatMessagesSnapshot().await;
        let Some(first) = currentMessages.first() else {
            return false;
        };
        let olderMessages = self.collectOlderDisplayPagesBefore(
            chatId.clone(),
            self.displayWindowQueryLimit(),
            first.timestamp,
        ).await;
        if olderMessages.is_empty() {
            return false;
        }
        let mut messages = olderMessages;
        messages.extend(currentMessages);
        messages.truncate(DISPLAY_WINDOW_CAPACITY);
        let hasOlder = self
            .chatHistoryManager
            .hasMessagesBefore(chatId.clone(), messages[0].timestamp).await
            .expect("ChatHistoryManager.hasMessagesBefore must succeed");
        let hasNewer = self
            .chatHistoryManager
            .hasMessagesAfter(
                chatId.clone(),
                messages
                    .last()
                    .expect("merged display window must contain messages")
                    .timestamp,
            ).await
            .expect("ChatHistoryManager.hasMessagesAfter must succeed");
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "load_older chatId={} merged={}",
                chatId,
                chat_flow_trace_summary(&messages)
            ),
        );
        self.applyCurrentChatDisplayWindowWithFlags(chatId, messages, hasOlder, hasNewer).await;
        true
    }

    #[allow(non_snake_case)]
    /// Loads one newer indexed batch into the active display window.
    pub async fn loadNewerMessagesForCurrentChat(&mut self) -> bool {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            return false;
        };
        let currentMessages = self.currentChatMessagesSnapshot().await;
        let Some(last) = currentMessages.last() else {
            return false;
        };
        let newerMessages = self.collectNewerDisplayPagesAfter(
            chatId.clone(),
            self.displayWindowQueryLimit(),
            last.timestamp,
        ).await;
        if newerMessages.is_empty() {
            return false;
        }
        let mut messages = currentMessages;
        messages.extend(newerMessages);
        retainNewestDisplayRows(&mut messages);
        let hasOlder = self
            .chatHistoryManager
            .hasMessagesBefore(chatId.clone(), messages[0].timestamp).await
            .expect("ChatHistoryManager.hasMessagesBefore must succeed");
        let hasNewer = self
            .chatHistoryManager
            .hasMessagesAfter(
                chatId.clone(),
                messages
                    .last()
                    .expect("merged display window must contain messages")
                    .timestamp,
            ).await
            .expect("ChatHistoryManager.hasMessagesAfter must succeed");
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "load_newer chatId={} merged={}",
                chatId,
                chat_flow_trace_summary(&messages)
            ),
        );
        self.applyCurrentChatDisplayWindowWithFlags(chatId, messages, hasOlder, hasNewer).await;
        true
    }

    #[allow(non_snake_case)]
    /// Shows the latest messages for the active chat.
    pub async fn showLatestMessagesForCurrentChat(&mut self) -> bool {
        !self.loadLatestCurrentChatDisplayWindow().await.is_empty()
    }

    /// Restores the persisted history selection without requiring a plugin execution binding or AI runtime.
    pub async fn initialize(&mut self) -> Result<(), String> {
        if self.sharedInitialized.load(std::sync::atomic::Ordering::Acquire) {
            self.isInitialized = true;
            return Ok(());
        }
        if self.selectionMode == ChatSelectionMode::FOLLOW_GLOBAL {
            let selected = self
                .chatHistoryManager
                .currentChatIdFlow()
                .map_err(|error| error.to_string())?;
            if let Some(chatId) = selected {
                let exists = self.chatHistoryManager.chatExists(chatId.clone()).await
                    .map_err(|error| error.to_string())?;
                if exists {
                    self.openChatHistory(chatId, false).await?;
                } else {
                    self.chatHistoryManager.clearCurrentChatId().await
                        .map_err(|error| error.to_string())?;
                }
            }
        }
        self.isInitialized = true;
        self.sharedInitialized.store(true, std::sync::atomic::Ordering::Release);
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Opens a chat only after its newest display window has been loaded successfully.
    async fn openChatRecord(
        &mut self,
        chatId: String,
        syncToGlobal: bool,
        resetConfiguration: bool,
    ) -> Result<(), String> {
        let selected = self.chatHistoryManager.loadChatHistoriesByIds(std::slice::from_ref(&chatId)).await
            .map_err(|error| error.to_string())?.pop()
            .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
        let previousMessages = self
            .openedChatMessageFlowSnapshot(&chatId)
            .unwrap_or_default();
        let currentSummary = chat_flow_trace_summary(&previousMessages);
        let mut messages = self.collectNewestDisplayPages(chatId.clone(), None).await?;
        preserveLiveMessageStreams(&previousMessages, &mut messages, None);
        let loadedSummary = chat_flow_trace_summary(&messages);
        let hasOlder = if let Some(message) = messages.first() {
            self.chatHistoryManager
                    .hasMessagesBefore(chatId.clone(), message.timestamp).await.map_err(|error| error.to_string())?
        } else { false };

        if syncToGlobal && self.selectionMode == ChatSelectionMode::FOLLOW_GLOBAL {
            self.chatHistoryManager
                .setCurrentChatId(chatId.clone()).await
                .map_err(|error| error.to_string())?;
        }
        if resetConfiguration {
            self.chatConfigurationsFlow.update(|configurations| {
                configurations.remove(&chatId);
            });
        }
        if let Some(previousChatId) = self.currentChatIdFlow.value().filter(|previous| previous != &chatId) {
            self.dispatchChatViewEvent(ChatViewEvent::ViewClosed, &previousChatId).await;
        }
        self.allowAddMessage = false;
        self.sharedAllowAddMessage.store(false, std::sync::atomic::Ordering::Release);
        self.currentChatWindow.reset();
        self.currentChatWindow.hasOlderDisplayHistory = hasOlder;
        self.hasOlderDisplayHistory = hasOlder;
        self.hasNewerDisplayHistory = false;
        self.isLoadingDisplayWindow = false;
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "load_chat.start chatId={} current={} loaded={} allowAddMessage=false",
                chatId, currentSummary, loadedSummary
            ),
        );
        self.selectedChatMetadata.store(Some(Arc::new(ChatHistoryListItem::fromChatHistory(&selected))));
        self.currentChatIdFlow.set_value(Some(chatId.clone()));
        self.setCurrentChatMessagesInMemory(messages, Some(hasOlder), Some(false)).await;
        self.emitDisplayWindowState();
        self.allowAddMessage = true;
        self.sharedAllowAddMessage.store(true, std::sync::atomic::Ordering::Release);
        self.isInitialized = true;
        self.sharedInitialized.store(true, std::sync::atomic::Ordering::Release);
        self.dispatchChatViewEvent(ChatViewEvent::ViewOpened, &chatId).await;
        AppLogger::trace(
            "ChatFlowTrace",
            &format!("load_chat.done chatId={} hasOlder={}", chatId, hasOlder),
        );
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Reloads the active display window for a chat.
    pub async fn reloadChatMessagesSmart(&mut self, chatId: String) {
        self.reloadCurrentChatDisplayHistory(chatId).await;
    }

    /// Replaces cached message windows after a full restore, including unchanged chat IDs.
    pub(crate) async fn reloadRestoredChats(&mut self) -> Result<(), String> {
        let current = self.currentChatIdFlow.value();
        let opened = self.chatMessageFlowsByChatId.load_full();
        self.chatConfigurationsFlow.set_value(HashMap::new());
        for (id, flow) in opened.iter() {
            if current.as_ref() != Some(id) {
                flow.set_value(self.collectNewestDisplayPages(id.clone(), None).await?);
            }
        }
        if let Some(id) = current {
            if self.chatHistoryManager.chatExists(id.clone()).await.map_err(|e| e.to_string())? {
                self.clearCurrentChatHistoryInMemory();
                self.openChatHistory(id, false).await?;
            } else {
                self.clearDeletedChatState(id).await?;
            }
        }
        Ok(())
    }

    /// Refreshes one opened chat flow from the persisted database snapshot.
    pub async fn refreshChatMessagesFromPersistence(&mut self, chatId: String) {
        let currentChatId = self.currentChatIdFlow.value();
        if currentChatId.as_ref() == Some(&chatId) {
            self.reloadCurrentChatDisplayHistory(chatId).await;
            return;
        }
        let flow = self
            .chatMessageFlowsByChatId
            .load()
            .get(&chatId)
            .cloned();
        let Some(flow) = flow else {
            return;
        };
        let beforeSummary = chat_flow_trace_summary(&flow.value());
        let previousMessages = flow.value();
        let mut messages =
            self.collectNewestDisplayPages(chatId.clone(), None).await.expect("Chat history must load");
        preserveLiveMessageStreams(&previousMessages, &mut messages, None);
        let loadedSummary = chat_flow_trace_summary(&messages);
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "sync_refresh chatId={} before={} loaded={}",
                chatId, beforeSummary, loadedSummary
            ),
        );
        flow.set_value(messages);
    }

    /// Publishes only a successfully validated display descriptor, never an execution identity, to UI state.
    pub fn publishChatConfiguration(
        &self,
        chatId: &str,
        configuration: ChatConfigurationDisplayResult,
    ) {
        self.chatConfigurationsFlow.update(|configurations| {
            configurations.insert(chatId.to_string(), configuration.clone());
        });
    }

    /// Creates a fresh chat identity through the awaited lifecycle hooks.
    pub async fn createNewChat(
        &mut self,
        service: &EnhancedAIService,
        setAsCurrentChat: bool,
        sourceChatId: Option<String>,
        parentChatId: Option<String>,
        workspaceId: Option<String>,
        input: Option<Value>,
    ) -> Result<String, String> {
        self.createChatDraft(
            service,
            ToolPkgChatCreationKind::New,
            setAsCurrentChat,
            sourceChatId,
            parentChatId,
            workspaceId,
            None,
            input,
        )
        .await
    }

    /// Resolves a complete unpersisted draft, commits all initial rows atomically, and only then opens it.
    async fn createChatDraft(
        &mut self,
        service: &EnhancedAIService,
        creationKind: ToolPkgChatCreationKind,
        setAsCurrentChat: bool,
        sourceChatId: Option<String>,
        parentChatId: Option<String>,
        workspaceId: Option<String>,
        sourceMessageTimestamp: Option<i64>,
        input: Option<Value>,
    ) -> Result<String, String> {
        let source = match &sourceChatId {
            Some(id) => Some(
                self.chatHistoryManager
                    .loadChatHistory(id.clone()).await
                    .map_err(|error| error.to_string())?
                    .ok_or_else(|| format!("Source chat does not exist: {id}"))?,
            ),
            None => None,
        };
        if let Some(timestamp) = sourceMessageTimestamp {
            let sourceId = sourceChatId
                .as_ref()
                .ok_or_else(|| "Branch timestamp requires an explicit source chat".to_string())?;
            self.chatHistoryManager
                .loadChatMessageVariant(sourceId, timestamp, 0).await
                .map_err(|error| error.to_string())?;
        }
        let isBranch = matches!(creationKind, ToolPkgChatCreationKind::Branch);
        if isBranch && source.is_none() {
            return Err("Branch creation requires a source chat".to_string());
        }
        let inheritedWorkspaceId = source
            .as_ref()
            .and_then(|chat| chat.workspaceId.clone());
        let requestedWorkspaceId = workspaceId.map(|id| id.trim().to_string());
        if requestedWorkspaceId.as_deref() == Some("") {
            return Err("workspace id must not be blank".to_string());
        }
        let workspaceId = match (requestedWorkspaceId, inheritedWorkspaceId) {
            (Some(requested), Some(inherited)) if requested != inherited => {
                return Err(format!(
                    "source chat workspace does not match requested workspace: {inherited} != {requested}"
                ));
            }
            (Some(requested), _) => Some(requested),
            (None, inherited) => inherited,
        };
        let parentChatId = parentChatId.or_else(|| {
            if isBranch {
                sourceChatId.clone()
            } else {
                None
            }
        });
        if let Some(id) = &parentChatId {
            self.chatHistoryManager
                .loadChatHistory(id.clone()).await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("Parent chat does not exist: {id}"))?;
        }
        let title = if isBranch {
            source
                .as_ref()
                .ok_or_else(|| "Branch source is missing".to_string())?
                .title
                .clone()
        } else {
            "New Chat".to_string()
        };
        let mut draft = self
            .chatHistoryManager
            .newChatDraft(title, BTreeMap::new(), workspaceId, parentChatId.clone()).await
            .map_err(|error| error.to_string())?;
        let mut api = ChatConfigurationApi::ready(&service.tool_handler).await;
        let hooks = ToolPkgChatLifecycleHookBridge::snapshot(&service.tool_handler).await?;
        let replacePlainDrafts = sourceChatId.is_none() && input.is_none();
        let hookDraft = ToolPkgChatCreationDraft {
            creationKind,
            chat: ToolPkgChatCreationChat {
                id: draft.id.clone(),
                title: draft.title.clone(),
                workspaceId: draft.workspaceId.clone(),
                parentChatId: draft.parentChatId.clone(),
            },
            sourceChatId: sourceChatId.clone(),
            sourceMessageTimestamp,
            input: input
                .map(|value| match value {
                    Value::Object(object) => Ok(object),
                    _ => Err("Chat creation input must be a JSON object".to_string()),
                })
                .transpose()?,
        };
        let sourceExtensions = match &sourceChatId {
            Some(id) => self
                .chatHistoryManager
                .readPluginExtensions(&PluginExtensionTarget::Chat { chatId: id.clone() }).await
                .map_err(|error| error.to_string())?,
            None => BTreeMap::new(),
        };
        draft.pluginExtensions = ToolPkgChatLifecycleHookBridge::dispatchBeforeCreate(
            &hooks,
            &hookDraft,
            &sourceExtensions,
        )
        .await?;
        let support = service.provider_runtime_context.support();
        let request = ChatConfigurationRequest {
            purpose: ChatConfigurationPurpose::Display,
            chatId: Some(draft.id.clone()),
            chatExtension: None,
            participantId: None,
            promptFunctionType: PromptFunctionType::CHAT,
            defaultModelBinding: support
                .modelBindingForFunction(FunctionType::CHAT).await?,
            defaultTtsConfigId: support.defaultTtsConfigId()?,
        };
        let ownerExtension = draft
            .pluginExtensions
            .get(api.extensionOwner())
            .map(|value| {
                value.as_object().cloned().ok_or_else(|| {
                    "Draft configuration owner extension must be a JSON object".to_string()
                })
            })
            .transpose()?;
        let configuration = api.resolveDraft(request.clone(), ownerExtension).await?;
        let currentChatId = self.currentChatIdFlow.value();
        let obsoleteDraftIds = if !isBranch && setAsCurrentChat && parentChatId.is_none()
            && (replacePlainDrafts || sourceChatId.is_some() && sourceChatId == currentChatId)
        {
            self.chatHistoryManager.emptyChatDraftIds(draft.workspaceId.as_deref()).await
                .map_err(|error| error.to_string())?
                .into_iter()
                .filter(|id| replacePlainDrafts || Some(id) == sourceChatId.as_ref())
                .collect::<Vec<_>>()
        } else {
            Vec::new()
        };
        if isBranch {
            let source = source
                .as_ref()
                .ok_or_else(|| "Branch source is missing".to_string())?;
            draft.inputTokens = source.inputTokens;
            draft.outputTokens = source.outputTokens;
            draft.currentWindowSize = source.currentWindowSize;
        } else {
            for initial in &configuration.initialMessages {
                let mut opening =
                    ChatMessage::new_with_markdown("ai".to_string(), initial.content.clone());
                opening.roleName = initial.displayName.clone();
                if let Some(participantId) = &initial.participantId {
                    let participant = configuration.participants.iter().find(|participant| &participant.id == participantId)
                        .ok_or_else(|| "Initial message author is not a current chat participant".to_string())?;
                    opening.pluginExtensions.insert("host.chat.identity".into(), serde_json::json!({
                        "title": participant.name, "avatarUri": participant.avatarUri,
                    }));
                    opening.pluginExtensions.insert(configuration.extensionOwner.clone(), serde_json::json!({ "participantId": participant.id }));
                }
                draft.messages.push(opening);
            }
        }
        draft.group = source.as_ref().and_then(|chat| chat.group.clone());
        let initialMessages = draft.messages.clone();
        let cloneSource = if isBranch {
            Some((
                sourceChatId
                    .as_deref()
                    .ok_or_else(|| "Branch source is missing".to_string())?,
                sourceMessageTimestamp,
            ))
        } else {
            None
        };
        let committed = self
            .chatHistoryManager
            .commitChatDraft(draft, cloneSource).await
            .map_err(|error| error.to_string())?;
        api.commitDraft(&committed.id).await?;
        self.chatHistoryManager
            .deletePluginExtension(
                api.extensionOwner(),
                &PluginExtensionTarget::Chat {
                    chatId: committed.id.clone(),
                },
            ).await
            .map_err(|error| error.to_string())?;
        self.publishChatConfiguration(&committed.id, configuration);
        for message in initialMessages {
            self.dispatchMessagePersisted(&committed.id, &message);
        }
        if setAsCurrentChat {
            self.openChatRecord(
                committed.id.clone(),
                self.selectionMode == ChatSelectionMode::FOLLOW_GLOBAL,
                false,
            ).await?;
        }
        for obsoleteId in obsoleteDraftIds {
            // A draft that acquired children during creation is no longer disposable.
            let ids = self.chatHistoryManager.chatDeletionIds(&obsoleteId).await
                .map_err(|error| error.to_string())?;
            if ids.len() == 1 {
                self.deleteChatTree(service, &ids).await?;
            }
        }
        Ok(committed.id)
    }

    /// Opens a real history and marks its execution descriptor unresolved without inventing a configuration.
    pub async fn openChatHistory(&mut self, chatId: String, syncToGlobal: bool) -> Result<(), String> {
        self.openChatRecord(chatId, syncToGlobal, true).await
    }

    /// Requires an actual Core chat record before any configuration or history operation.
    pub async fn requireChatExists(&self, chatId: &str) -> Result<(), String> {
        if chatId.trim().is_empty() {
            return Err("Chat id is empty".to_string());
        }
        if !self
            .chatHistoryManager
            .chatExists(chatId.to_string()).await
            .map_err(|error| error.to_string())?
        {
            return Err(format!("Chat does not exist: {chatId}"));
        }
        Ok(())
    }

    /// Captures the selected source before returning an owned branch-creation future.
    pub fn createBranch(
        &mut self,
        service: &EnhancedAIService,
        upToMessageTimestamp: Option<i64>,
    ) -> impl std::future::Future<Output = Result<String, String>> + 'static {
        let sourceChatId = self.currentChatIdFlow.value()
            .ok_or_else(|| "Branch creation requires a selected chat".to_string());
        let service = service.clone();
        let mut history = self.clone_for_core();
        async move {
            let sourceChatId = sourceChatId?;
            history.createChatDraft(
                &service,
                ToolPkgChatCreationKind::Branch,
                true,
                Some(sourceChatId.clone()),
                Some(sourceChatId),
                None,
                upToMessageTimestamp,
                None,
            ).await
        }
    }

    /// Restores the live selection's token flows without discarding a computed context window.
    pub(crate) fn syncTokenStatisticsForCurrentChat(
        &self,
        statistics: &mut crate::services::core::TokenStatisticsDelegate::TokenStatisticsDelegate,
    ) {
        let chatId = self.currentChatIdFlow.value();
        statistics.setActiveChatId(chatId.clone());
        if let Some(chatId) = chatId {
            if let Some(chat) = self.chatHistoriesFlow().value().into_iter()
                .find(|chat| chat.id == chatId)
            {
                statistics.restoreTokenCountsForNavigation(
                    chat.id, chat.inputTokens, chat.outputTokens, chat.currentWindowSize,
                );
            }
        }
    }

    #[allow(non_snake_case)]
    /// Loads branches whose parent is the supplied chat id.
    pub async fn getBranches(&self, parentChatId: String) -> Vec<ChatHistory> {
        self.chatHistoryManager
            .getBranches(parentChatId).await
            .expect("ChatHistoryManager.getBranches must succeed")
    }

    #[allow(non_snake_case)]
    /// Updates the locked state for a chat and emits metadata changes.
    pub async fn updateChatLocked(&mut self, chatId: String, locked: bool) {
        self.chatHistoryManager
            .updateChatLocked(chatId, locked).await
            .expect("ChatHistoryManager.updateChatLocked must succeed");
    }

    #[allow(non_snake_case)]
    /// Updates the pinned state for a chat and emits metadata changes.
    pub async fn updateChatPinned(&mut self, chatId: String, pinned: bool) {
        self.chatHistoryManager
            .updateChatPinned(chatId, pinned).await
            .expect("ChatHistoryManager.updateChatPinned must succeed");
    }

    #[allow(non_snake_case)]
    /// Clears the parent relationship through the shared history repository.
    pub async fn promoteChatToRoot(&mut self, chatId: String) -> Result<(), String> {
        self.chatHistoryManager
            .promoteChatToRoot(chatId).await
            .map_err(|error| error.to_string())
    }

    /// Releases every owner binding before committing the exact preflighted subtree.
    pub(crate) async fn deleteChatTree(
        &mut self,
        service: &EnhancedAIService,
        ids: &[String],
    ) -> Result<(), String> {
        let api = ChatConfigurationApi::ready(&service.tool_handler).await;
        let mut related = HashSet::new();
        for id in ids {
            self.prepareChatForDestructiveMutation(id.clone());
            let peers = api.deleteConfiguration(id).await?;
            if self.currentChatIdFlow.value().as_ref() == Some(id) {
                related = peers;
            }
        }
        if !self.chatHistoryManager.deleteChatTree(ids).await.map_err(|error| error.to_string())? {
            return Err("Conversation tree changed or is locked".into());
        }
        self.finishChatDeletion(ids, related).await
    }

    /// Reconciles a deletion already committed by synchronization or restore.
    pub(crate) async fn clearDeletedChatState(&mut self, chatId: String) -> Result<(), String> {
        self.finishChatDeletion(&[chatId], HashSet::new()).await
    }

    /// Clears the committed chats together and selects a survivor only once.
    async fn finishChatDeletion(&mut self, ids: &[String], related: HashSet<String>) -> Result<(), String> {
        if self.chatHistoryManager.currentChatIdFlow().map_err(|error| error.to_string())?
            .is_some_and(|id| ids.contains(&id))
        {
            self.chatHistoryManager.clearCurrentChatId().await
                .map_err(|error| error.to_string())?;
        }
        let deleted = if self.currentChatIdFlow.value().is_some_and(|id| ids.contains(&id)) {
            let selected = self.selectedChatMetadata.swap(None);
            self.currentChatIdFlow.set_value(None);
            self.clearCurrentChatHistoryInMemory();
            selected
        } else {
            None
        };
        self.chatConfigurationsFlow.update(|configurations| {
            for id in ids { configurations.remove(id); }
        });
        for id in ids {
            self.clearChatFlow(id);
            self.finishDestructiveHistoryMutation(id.clone());
        }
        if let Some(deleted) = deleted {
            if let Some(next) = chatAfterDeletion(&deleted, &self.chatHistoryListItemsFlow.value(), &related) {
                self.openChatHistory(next, true).await?;
            }
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Deletes a message from an explicit chat by timestamp with mutation hooks.
    pub async fn deleteMessageInChatByTimestamp(&mut self, chatId: String, timestamp: i64) -> bool {
        self.runDestructiveHistoryMutation(chatId, |delegate, chatId| Box::pin(async move {
            delegate.chatHistoryManager.deleteMessage(chatId.clone(), timestamp).await
                .expect("ChatHistoryManager.deleteMessage must remove message");
            delegate.removeChatMessage(&chatId, timestamp);
            true
        })).await
    }

    #[allow(non_snake_case)]
    /// Deletes multiple messages from an explicit chat by timestamp with mutation hooks.
    pub async fn deleteMessagesInChatByTimestamps(
        &mut self,
        chatId: String,
        timestamps: Vec<i64>,
    ) -> bool {
        if timestamps.is_empty() {
            return false;
        }
        self.runDestructiveHistoryMutation(chatId.clone(), |delegate, chatId| Box::pin(async move {
            for timestamp in timestamps {
                delegate
                    .chatHistoryManager
                    .deleteMessage(chatId.clone(), timestamp).await
                    .expect("ChatHistoryManager.deleteMessage must remove message");
                delegate.removeChatMessage(&chatId, timestamp);
            }
            true
        })).await
    }

    #[allow(non_snake_case)]
    /// Updates the favorite marker on the active chat message with the timestamp.
    pub async fn setMessageFavorite(&mut self, timestamp: i64, isFavorite: bool) {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            return;
        };
        self.chatHistoryManager
            .setMessageFavorite(chatId.clone(), timestamp, isFavorite).await
            .expect("ChatHistoryManager.setMessageFavorite must update the message");
        self.updateOpenedChatMessage(&chatId, timestamp, |message| {
            message.isFavorite = isFavorite;
        });
    }

    #[allow(non_snake_case)]
    /// Deletes one message revision and reloads its persisted display, matching Kotlin.
    pub async fn deleteMessageVariant(&mut self, timestamp: i64, variantIndex: i32) {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            return;
        };
        self.prepareChatForDestructiveMutation(chatId.clone());
        self.chatHistoryManager
            .deleteMessageVariant(chatId.clone(), timestamp, variantIndex).await
            .expect("ChatHistoryManager.deleteMessageVariant must remove the requested variant");
        self.reloadCurrentChatDisplayHistoryWithInvalidatedRevision(chatId, Some(timestamp)).await;
    }

    #[allow(non_snake_case)]
    /// Deletes all messages from an explicit chat starting at one timestamp.
    pub async fn deleteMessagesFromTimestamp(&mut self, chatId: String, timestamp: i64) -> bool {
        self.runDestructiveHistoryMutation(chatId.clone(), |delegate, chatId| Box::pin(async move {
            delegate
                .chatHistoryManager
                .deleteMessagesFrom(chatId.clone(), timestamp).await
                .expect("ChatHistoryManager.deleteMessagesFrom must remove messages");
            delegate.removeChatMessagesFrom(&chatId, timestamp);
            true
        })).await
    }

    #[allow(non_snake_case)]
    /// Selects the active variant for a message by timestamp.
    pub async fn selectMessageVariant(&mut self, timestamp: i64, selectedVariantIndex: i32) {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            return;
        };
        self.prepareChatForDestructiveMutation(chatId.clone());
        self.chatHistoryManager
            .selectMessageVariant(chatId.clone(), timestamp, selectedVariantIndex).await
            .expect("ChatHistoryManager.selectMessageVariant must select the requested variant");
        self.reloadCurrentChatDisplayHistoryWithInvalidatedRevision(chatId, Some(timestamp)).await;
    }

    #[allow(non_snake_case)]
    /// Adds a variant to a message and refreshes the active display.
    pub async fn addMessageVariant(
        &mut self,
        timestamp: i64,
        message: ChatMessage,
        chatIdOverride: Option<String>,
    ) -> i32 {
        let chatId = chatIdOverride
            .or_else(|| self.currentChatIdFlow.value())
            .expect("No active chat");
        self.prepareChatForDestructiveMutation(chatId.clone());
        let selectedVariantIndex = self
            .chatHistoryManager
            .addMessageVariant(chatId.clone(), timestamp, message).await
            .expect("ChatHistoryManager.addMessageVariant must succeed");
        let persistedVariant = self
            .chatHistoryManager
            .loadChatMessageVariant(&chatId, timestamp, selectedVariantIndex).await
            .expect("The newly persisted exact variant must be readable");
        self.dispatchMessagePersisted(&chatId, &persistedVariant);
        if self.currentChatIdFlow.value().as_ref() == Some(&chatId) {
            self.reloadCurrentChatDisplayHistoryWithInvalidatedRevision(
                chatId.clone(),
                Some(timestamp),
            ).await;
        }
        ChainLogger::verbose(
            MESSAGE_STORE_CHAIN,
            "message.store.variant",
            &[
                ("chatId", chatId.clone()),
                ("timestamp", timestamp.to_string()),
                ("selectedVariantIndex", selectedVariantIndex.to_string()),
            ],
        );
        selectedVariantIndex
    }

    #[allow(non_snake_case)]
    /// Clears messages from the current chat.
    pub async fn clearCurrentChat(&mut self) -> bool {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            return false;
        };
        self.prepareChatForDestructiveMutation(chatId.clone());
        self.chatHistoryManager
            .clearChatMessages(chatId.clone()).await
            .expect("ChatHistoryManager.clearChatMessages must succeed");
        self.clearCurrentChatHistoryInMemory();
        self.finishDestructiveHistoryMutation(chatId);
        true
    }

    #[allow(non_snake_case)]
    /// Persists token metrics for the current or supplied chat.
    pub async fn saveCurrentChat(
        &mut self,
        inputTokens: i64,
        outputTokens: i64,
        actualContextWindowSize: i64,
        chatIdOverride: Option<String>,
    ) {
        let chatId = chatIdOverride.or_else(|| self.currentChatIdFlow.value());
        if let Some(chatId) = chatId {
            let shouldSave = !self.currentChatMessagesSnapshot().await.is_empty()
                || inputTokens != 0
                || outputTokens != 0
                || actualContextWindowSize != 0;
            if shouldSave {
                self.chatHistoryManager
                    .updateChatTokenCounts(
                        chatId.clone(),
                        inputTokens,
                        outputTokens,
                        actualContextWindowSize,
                    ).await
                    .expect("ChatHistoryManager.updateChatTokenCounts must succeed");
                ChainLogger::verbose(
                    MESSAGE_STORE_CHAIN,
                    "chat.store.metrics",
                    &[
                        ("chatId", chatId.clone()),
                        ("inputTokens", inputTokens.to_string()),
                        ("outputTokens", outputTokens.to_string()),
                        (
                            "actualContextWindowSize",
                            actualContextWindowSize.to_string(),
                        ),
                    ],
                );
            }
        }
    }

    /// Synchronizes plugin view state and menu definitions after a workspace mutation.
    #[allow(non_snake_case)]
    pub async fn notifyChatWorkspaceChanged(&self, chatId: &str) {
        if self.currentChatIdFlow.value().as_deref() == Some(chatId) {
            self.dispatchChatViewEvent(ChatViewEvent::ViewUpdated, chatId).await;
        }
        if let Some(handler) = &self.toolPkgHandler {
            ToolPkgInputMenuToggleBridge::invalidateToggleDefinitions(handler);
        }
    }

    #[allow(non_snake_case)]
    /// Binds a chat to a workspace.
    pub async fn bindChatToWorkspace(&mut self, chatId: String, workspace: String) {
        self.bindChatToFolderPath(chatId, workspace).await
            .expect("ChatHistoryDelegate.bindChatToFolderPath must succeed");
    }

    /// Mounts a VFS folder onto the chat's workspace, creating the workspace when needed.
    pub async fn bindChatToFolderPath(
        &mut self,
        chatId: String,
        folderPath: String,
    ) -> Result<operit_model::Workspace::Workspace, String> {
        self.bindChatToNamedFolderPath(chatId, folderPath, None).await
    }

    /// Mounts an internally created folder with a display name independent of its storage ID.
    pub async fn bindChatToNamedFolderPath(
        &mut self,
        chatId: String,
        folderPath: String,
        name: Option<String>,
    ) -> Result<operit_model::Workspace::Workspace, String> {
        let folder = self.resolveWorkspaceFolder(folderPath, name).await?;
        let workspace = match self.chatHistoryManager.getWorkspaceForChat(&chatId).await
            .map_err(|error| error.to_string())?
        {
            Some(existing) => self.chatHistoryManager.addWorkspaceFolder(existing.id, folder).await
                .map_err(|error| error.to_string())?,
            None => {
                let created = self.chatHistoryManager.createWorkspace(folder.name.clone(), vec![folder]).await
                    .map_err(|error| error.to_string())?;
                self.chatHistoryManager.updateChatWorkspaceId(chatId.clone(), Some(created.id.clone())).await
                    .map_err(|error| error.to_string())?;
                created
            }
        };
        self.notifyChatWorkspaceChanged(&chatId).await;
        Ok(workspace)
    }

    /// Registers a host selection and resolves its canonical workspace address.
    pub(crate) async fn resolveWorkspaceFolder(
        &self,
        folderPath: String,
        name: Option<String>,
    ) -> Result<operit_model::Workspace::WorkspaceFolder, String> {
        let selection = folderPath.trim();
        let source = if let Some(json) =
            selection.strip_prefix(operit_vfs::MountRegistry::MOUNT_SOURCE_PREFIX)
        {
            Some(
                serde_json::from_str::<operit_vfs::MountRegistry::MountSource>(json)
                    .map_err(|e| format!("Invalid workspace mount source: {e}"))?,
            )
        } else if selection.starts_with("content://") {
            // Keep compatibility with callers that submit a raw authorized tree URI.
            Some(operit_vfs::MountRegistry::MountSource {
                namespace: "/virtual/android/documents".into(),
                backend: "android_documents".into(),
                root: selection.into(),
                name: "Documents".into(),
            })
        } else {
            None
        };
        let (folderPath, mountedName) = match source {
            Some(source) => {
                let host = self.chatHistoryManager.storageHost();
                let mount = operit_vfs::MountRegistry::MountRegistry::withStorage(host)
                    .register(
                        &source.namespace,
                        &source.backend,
                        &source.root,
                        &source.name,
                    )?;
                (mount.vfsPath(), Some(mount.name))
            }
            None => (folderPath, None),
        };
        let (nodeId, path) = match operit_vfs::VfsPath::splitNodePath(&folderPath) {
            Some((owner, path)) => (owner.to_owned(), VfsPath::normalizeVfsPath(path)?),
            None => (
                operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(self.chatHistoryManager.storageHost()).initialize().await?.nodeId,
                VfsPath::normalizeWorkspaceBindingPath(&folderPath)?,
            ),
        };
        let folderName = match name.or(mountedName) {
            Some(name) => name,
            None => operit_model::Workspace::Workspace::folderNameFromPath(&path)?,
        };
        let folderPath = VfsPath::workspaceBindingAddress(&VfsPath::nodePath(&nodeId, &path))?;
        Ok(operit_model::Workspace::WorkspaceFolder { name: folderName, path: folderPath })
    }

    /// Resolves the same workspace and summary preferences for every trigger.
    pub(crate) async fn summaryOptionsForChat(
        &self,
        chat: &ChatHistory,
        promptFunctionType: PromptFunctionType,
    ) -> Result<operit_providers::chat::EnhancedAIService::SummaryConversationOptions, String> {
        use crate::data::preferences::UserPreferencesManager::UserPreferencesManager;
        let preferences = UserPreferencesManager::withStorage(self.chatHistoryManager.storageHost());
        Ok(operit_providers::chat::EnhancedAIService::SummaryConversationOptions {
            workspacePath: self.primaryWorkspacePathForChat(chat).await,
            workspaceFolders: self.workspaceFolderPathsForChat(chat).await,
            promptFunctionType,
            summaryPrompt: preferences.summaryPrompt().await.map_err(|error| error.to_string())?,
        })
    }

    /// Returns the primary folder path for a chat history row.
    pub async fn primaryWorkspacePathForChat(&self, chat: &ChatHistory) -> Option<String> {
        let workspaceId = chat.workspaceId.as_ref()?;
        self.chatHistoryManager
            .getWorkspace(workspaceId).await
            .ok()
            .flatten()
            .map(|workspace| {
                workspace.primaryFolder().path.clone()
            })
    }

    /// Returns every mounted folder path for a chat.
    pub async fn workspaceFolderPathsForChat(&self, chat: &ChatHistory) -> Vec<String> {
        let Some(workspaceId) = chat.workspaceId.as_ref() else {
            return Vec::new();
        };
        self.chatHistoryManager
            .getWorkspace(workspaceId).await
            .ok()
            .flatten()
            .map(|workspace| workspace.folderPaths())
            .unwrap_or_default()
    }

    #[allow(non_snake_case)]
    /// Removes the workspace binding from a chat.
    pub async fn unbindChatFromWorkspace(&mut self, chatId: String) -> Result<(), String> {
        self.chatHistoryManager
            .loadChatHistory(chatId.clone()).await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
        self.chatHistoryManager
            .updateChatWorkspaceId(chatId.clone(), None).await
            .map_err(|error| error.to_string())?;
        self.notifyChatWorkspaceChanged(&chatId).await;
        Ok(())
    }

    /// Removes one mounted folder and refreshes every chat that shares its workspace.
    pub async fn unmountWorkspaceFolder(
        &mut self,
        chatId: String,
        folderName: String,
        folderPath: String,
    ) -> Result<(), String> {
        let workspace = self
            .chatHistoryManager
            .getWorkspaceForChat(&chatId).await
            .map_err(|error| error.to_string())?
            .ok_or_else(|| "Chat has no workspace".to_string())?;
        self.detachWorkspaceFolder(workspace, folderName, folderPath).await.map(|_| ())
    }

    /// Detaches only the exact mount selected before confirmation.
    pub(crate) async fn detachWorkspaceFolder(
        &mut self,
        workspace: operit_model::Workspace::Workspace,
        folderName: String,
        folderPath: String,
    ) -> Result<operit_model::Workspace::Workspace, String> {
        let folder = workspace
            .folderByName(&folderName)
            .ok_or_else(|| format!("workspace folder not found: {folderName}"))?;
        if folder.path != folderPath {
            return Err("The workspace folder has changed".to_string());
        }
        let workspace = self
            .chatHistoryManager
            .removeWorkspaceFolder(workspace.id, folderName).await
            .map_err(|error| error.to_string())?;
        self.notifyWorkspaceFoldersChanged(&workspace.id).await?;
        Ok(workspace)
    }

    /// Refreshes each conversation sharing the edited workspace.
    pub(crate) async fn notifyWorkspaceFoldersChanged(&self, workspaceId: &str) -> Result<(), String> {
        let chats = self
            .chatHistoryManager
            .loadChatHistories().await
            .map_err(|error| error.to_string())?;
        for chat in chats
            .iter()
            .filter(|chat| chat.workspaceId.as_deref() == Some(workspaceId))
        {
            self.notifyChatWorkspaceChanged(&chat.id).await;
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Updates a chat title and emits metadata changes.
    pub async fn updateChatTitle(&mut self, chatId: String, title: String) {
        self.chatHistoryManager
            .updateChatTitle(chatId.clone(), title.clone()).await
            .expect("ChatHistoryManager.updateChatTitle must succeed");
        if self.currentChatIdFlow.value().as_ref() == Some(&chatId) {
            self.dispatchChatViewEvent(ChatViewEvent::ViewUpdated, &chatId).await;
        }
    }

    #[allow(non_snake_case)]
    /// Updates both workspace binding and title for a chat.
    pub async fn renameWorkspaceAndChat(
        &mut self,
        chatId: String,
        newWorkspace: String,
        newTitle: String,
    ) {
        self.bindChatToWorkspace(chatId.clone(), newWorkspace).await;
        self.updateChatTitle(chatId, newTitle).await;
    }

    /// Commits once and returns the canonical selected record for runtime-wide publication.
    pub async fn commitPreparedAssistantMessageSnapshot(&mut self, chatId: &str, message: ChatMessage) -> Result<(bool, ChatMessage), String> {
        let timestamp = message.timestamp;
        self.requireChatExists(chatId).await?;
        if self.chatHistoryManager.loadChatMessageIndexPosition(chatId, timestamp).await.map_err(|error| error.to_string())?.is_some() {
            let existing = self.chatHistoryManager.loadChatMessageVariant(chatId, timestamp, 0).await.map_err(|error| error.to_string())?;
            if existing.sender != "ai" || existing.displayText() != message.displayText() {
                return Err("Prepared message timestamp conflicts with an existing message".into());
            }
            // Preserve any revision the user selected after the original delivery.
            let selected = self.chatHistoryManager.loadChatMessagesDescUpTo(chatId.into(), timestamp, 1).await
                .map_err(|error| error.to_string())?.into_iter().find(|message| message.timestamp == timestamp)
                .ok_or("Prepared message disappeared during recovery")?;
            return Ok((true, selected));
        }
        let message = self.chatHistoryManager.addMessage(chatId.into(), message).await.map_err(|error| error.to_string())?;
        self.dispatchMessagePersisted(chatId, &message);
        Ok((false, message))
    }

    /// Persists and publishes a message using the same captured chat identity throughout.
    pub async fn addMessageToChat(&mut self, message: ChatMessage, chatIdOverride: Option<String>) {
        let Some(targetChatId) = chatIdOverride.or_else(|| self.currentChatIdFlow.value()) else {
            return;
        };
        let messageSender = message.sender.clone();
        let messageTimestamp = message.timestamp;
        let messageChars = ChainLogger::lenField(&message.displayText());
        let isCurrentChat = self.currentChatIdFlow.value().as_ref() == Some(&targetChatId);
        let currentSummary = self
            .openedChatMessageFlowSnapshot(&targetChatId)
            .map(|messages| chat_flow_trace_summary(&messages))
            .unwrap_or_else(|| "none".to_string());
        AppLogger::trace_detail(
            "ChatFlowTrace",
            &format!(
                "add.start chatId={} current={} sender={} timestamp={} chars={} currentChat={}",
                targetChatId,
                currentSummary,
                messageSender,
                messageTimestamp,
                messageChars,
                isCurrentChat
            ),
        );
        if message.isVariantPreview {
            if isCurrentChat {
                self.publishChatMessage(&targetChatId, message);
                ChainLogger::verbose_with_level(
                    MESSAGE_STORE_CHAIN,
                    "message.store.preview.memory",
                    &[
                        ("chatId", targetChatId.clone()),
                        ("sender", messageSender),
                        ("timestamp", messageTimestamp.to_string()),
                        ("messageChars", messageChars),
                    ],
                    operit_util::AppLogger::VERBOSE_LEVEL_6,
                );
            }
            return;
        }

        if isCurrentChat && !self.sharedAllowAddMessage.load(std::sync::atomic::Ordering::Acquire) {
            let persistedMessage = Self::persistentChatMessage(message.clone());
            self.chatHistoryManager
                .updateMessage(targetChatId.clone(), persistedMessage.clone()).await
                .expect("ChatHistoryManager.updateMessage must succeed");
            self.dispatchMessagePersisted(&targetChatId, &persistedMessage);
            self.publishChatMessage(&targetChatId, message);
            ChainLogger::verbose_with_level(
                MESSAGE_STORE_CHAIN,
                "message.store.hidden.update",
                &[
                    ("chatId", targetChatId.clone()),
                    ("sender", messageSender),
                    ("timestamp", messageTimestamp.to_string()),
                    ("messageChars", messageChars),
                ],
                operit_util::AppLogger::VERBOSE_LEVEL_6,
            );
            AppLogger::trace_detail(
                "ChatFlowTrace",
                &format!(
                    "add.hidden_update.done chatId={} current={}",
                    targetChatId,
                    self.openedChatMessageFlowSnapshot(&targetChatId)
                        .map(|messages| chat_flow_trace_summary(&messages))
                        .unwrap_or_else(|| "none".to_string())
                ),
            );
            return;
        }

        if !isCurrentChat {
            let persistedMessage = Self::persistentChatMessage(message.clone());
            self.chatHistoryManager
                .updateMessage(targetChatId.clone(), persistedMessage.clone()).await
                .expect("ChatHistoryManager.updateMessage must succeed");
            self.dispatchMessagePersisted(&targetChatId, &persistedMessage);
            self.publishChatMessage(&targetChatId, message);
            ChainLogger::verbose_with_level(
                MESSAGE_STORE_CHAIN,
                "message.store.background.update",
                &[
                    ("chatId", targetChatId.clone()),
                    ("sender", messageSender),
                    ("timestamp", messageTimestamp.to_string()),
                    ("messageChars", messageChars),
                ],
                operit_util::AppLogger::VERBOSE_LEVEL_6,
            );
            AppLogger::trace_detail(
                "ChatFlowTrace",
                &format!(
                    "add.background.done chatId={} current={}",
                    targetChatId,
                    self.openedChatMessageFlowSnapshot(&targetChatId)
                        .map(|messages| chat_flow_trace_summary(&messages))
                        .unwrap_or_else(|| "none".to_string())
                ),
            );
            return;
        }

        let didUpdateVisibleMessage = self
            .chatMessagesSnapshotForChat(targetChatId.clone()).await
            .iter()
            .any(|existing| existing.timestamp == message.timestamp);
        let isVisibleNewMessage =
            !didUpdateVisibleMessage && !self.displayWindowStateFlow.value().hasNewerDisplayHistory;

        if didUpdateVisibleMessage {
            let persistedMessage = Self::persistentChatMessage(message.clone());
            self.chatHistoryManager
                .updateMessage(targetChatId.clone(), persistedMessage.clone()).await
                .expect("ChatHistoryManager.updateMessage must succeed");
            self.dispatchMessagePersisted(&targetChatId, &persistedMessage);
            ChainLogger::verbose_with_level(
                MESSAGE_STORE_CHAIN,
                "message.store.visible.update",
                &[
                    ("chatId", targetChatId.clone()),
                    ("sender", messageSender),
                    ("timestamp", messageTimestamp.to_string()),
                    ("messageChars", messageChars),
                ],
                operit_util::AppLogger::VERBOSE_LEVEL_6,
            );
            AppLogger::trace_detail(
                "ChatFlowTrace",
                &format!(
                    "add.visible_update chatId={} current={}",
                    targetChatId,
                    self.openedChatMessageFlowSnapshot(&targetChatId)
                        .map(|messages| chat_flow_trace_summary(&messages))
                        .unwrap_or_else(|| "none".to_string())
                ),
            );
        } else if isVisibleNewMessage {
            let persistedMessage = Self::persistentChatMessage(message.clone());
            self.chatHistoryManager
                .addMessage(targetChatId.clone(), persistedMessage.clone()).await
                .expect("ChatHistoryManager.addMessage must succeed");
            self.dispatchMessagePersisted(&targetChatId, &persistedMessage);
            ChainLogger::verbose(
                MESSAGE_STORE_CHAIN,
                "message.store.visible.insert",
                &[
                    ("chatId", targetChatId.clone()),
                    ("sender", messageSender),
                    ("timestamp", messageTimestamp.to_string()),
                    ("messageChars", messageChars),
                ],
            );
            AppLogger::trace(
                "ChatFlowTrace",
                &format!(
                    "add.visible_insert chatId={} current={}",
                    targetChatId,
                    self.openedChatMessageFlowSnapshot(&targetChatId)
                        .map(|messages| chat_flow_trace_summary(&messages))
                        .unwrap_or_else(|| "none".to_string())
                ),
            );
        } else {
            let persistedMessage = Self::persistentChatMessage(message.clone());
            self.chatHistoryManager
                .updateMessage(targetChatId.clone(), persistedMessage.clone()).await
                .expect("ChatHistoryManager.updateMessage must succeed");
            self.dispatchMessagePersisted(&targetChatId, &persistedMessage);
            ChainLogger::verbose_with_level(
                MESSAGE_STORE_CHAIN,
                "message.store.window.update",
                &[
                    ("chatId", targetChatId.clone()),
                    ("sender", messageSender),
                    ("timestamp", messageTimestamp.to_string()),
                    ("messageChars", messageChars),
                ],
                operit_util::AppLogger::VERBOSE_LEVEL_6,
            );
            AppLogger::trace_detail(
                "ChatFlowTrace",
                &format!(
                    "add.window_update chatId={} current={}",
                    targetChatId,
                    self.openedChatMessageFlowSnapshot(&targetChatId)
                        .map(|messages| chat_flow_trace_summary(&messages))
                        .unwrap_or_else(|| "none".to_string())
                ),
            );
        }
        self.publishChatMessage(&targetChatId, message);
        if isVisibleNewMessage {
            self.hasOlderDisplayHistory = self.displayWindowStateFlow.value().hasOlderDisplayHistory;
            self.currentChatWindow.hasOlderDisplayHistory = self.hasOlderDisplayHistory;
        }
    }

    /// Publishes the stored switch at its reserved position without issuing a second user receipt.
    pub(crate) async fn commitSwitch(&self, chatId: &str, marker: ChatMessage) -> Result<ChatMessage, String> {
        self.requireChatExists(chatId).await?;
        let committed = self.chatHistoryManager.addMessage(chatId.to_string(), marker).await
            .map_err(|error| error.to_string())?;
        self.dispatchMessagePersisted(chatId, &committed);
        self.publishChatMessage(chatId, committed.clone());
        Ok(committed)
    }

    /// Persists one original user row, propagates storage errors, and returns its exact canonical committed identity.
    pub(crate) async fn commitUserMessage(
        &mut self,
        chatId: &str,
        message: ChatMessage,
    ) -> Result<ChatMessage, String> {
        self.requireChatExists(chatId).await?;
        if message.sender != "user" || message.isVariantPreview || message.selectedVariantIndex != 0
        {
            return Err(
                "User submission must create an ordinary base user-message record".to_string(),
            );
        }
        let persisted = Self::persistentChatMessage(message);
        self.chatHistoryManager
            .updateMessage(chatId.to_string(), persisted.clone()).await
            .map_err(|error| error.to_string())?;
        let committed = self
            .chatHistoryManager
            .loadChatMessageVariant(chatId, persisted.timestamp, 0).await
            .map_err(|error| error.to_string())?;
        self.dispatchMessagePersisted(chatId, &committed);
        self.publishChatMessage(chatId, committed.clone());
        Ok(committed)
    }

    /// Commits one assistant segment atomically and publishes its in-memory state.
    #[allow(non_snake_case)]
    pub async fn commitAssistantMessageSegment(
        &mut self,
        chatId: String,
        message: ChatMessage,
        currentWindowSize: Option<i64>,
    ) -> Result<SyncClock, String> {
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "commit_assistant.start chatId={} windowSizeSet={} {}",
                chatId,
                currentWindowSize.is_some(),
                chat_message_trace_summary(&message)
            ),
        );
        let clock = self
            .chatHistoryManager
            .commitAssistantMessageSegment(chatId.clone(), message.clone(), currentWindowSize).await
            .map_err(|error| error.to_string())?;
        let mut persistedMessage = self
            .chatHistoryManager
            .loadChatMessageVariant(&chatId, message.timestamp, 0).await
            .map_err(|error| error.to_string())?;
        persistedMessage.contentStream = message.contentStream.clone();
        self.dispatchMessagePersisted(&chatId, &persistedMessage);
        self.publishChatMessage(&chatId, persistedMessage.clone());
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "commit_assistant.done chatId={} clockEntries={} current={}",
                chatId,
                clock.sequences.len(),
                self.openedChatMessageFlowSnapshot(&chatId)
                    .map(|messages| chat_flow_trace_summary(&messages))
                    .unwrap_or_else(|| "none".to_string())
            ),
        );
        AppLogger::trace(
            "ChatFlowTrace",
            &format!(
                "commit_assistant.persisted chatId={} {}",
                chatId,
                chat_message_trace_summary(&message)
            ),
        );
        Ok(clock)
    }

    #[allow(non_snake_case)]


    #[allow(non_snake_case)]
    /// Removes messages from an explicit chat starting at an optional timestamp.
    pub async fn truncateChatHistoryForChat(
        &mut self,
        chatId: String,
        timestampOfFirstDeletedMessage: Option<i64>,
    ) -> Result<(), String> {
        self.prepareChatForDestructiveMutation(chatId.clone());
        match timestampOfFirstDeletedMessage {
            Some(timestamp) => {
                self.chatHistoryManager
                    .deleteMessagesFrom(chatId.clone(), timestamp).await
                    .map_err(|error| error.to_string())?;
                self.removeChatMessagesFrom(&chatId, timestamp);
            }
            None => {
                self.chatHistoryManager
                    .clearChatMessages(chatId.clone()).await
                    .map_err(|error| error.to_string())?;
                self.clearChatFlow(&chatId);
            }
        }
        self.finishDestructiveHistoryMutation(chatId);
        Ok(())
    }

    /// Restores native conversation folders independently of role-card plugins.
    pub async fn updateChatGroups(
        &mut self,
        chatIds: Vec<String>,
        groupName: Option<String>,
    ) -> Result<(), String> {
        self.chatHistoryManager
            .updateChatGroups(chatIds, groupName).await
            .map_err(|error| error.to_string())
    }

    /// A plain reorder repeats the original item. Only explicit placement changes
    /// on the moved row may alter native ancestry, workspace or group.
    pub async fn updateChatOrder(
        &mut self,
        reorderedHistories: Vec<ChatHistoryListItem>,
        movedItem: ChatHistoryListItem,
    ) -> Result<(), String> {
        let original = reorderedHistories.iter().find(|item| item.id == movedItem.id)
            .ok_or_else(|| "Moved chat is absent from the reordered canonical chat IDs".to_string())?;
        let changed = original.parentChatId != movedItem.parentChatId
            || original.workspaceId != movedItem.workspaceId || original.group != movedItem.group;
        let ids = reorderedHistories.into_iter().map(|item| item.id).collect();
        let rebound = self.chatHistoryManager
            .updateChatOrderWithMove(ids, changed.then_some(&movedItem)).await
            .map_err(|error| error.to_string())?;
        for id in rebound {
            self.notifyChatWorkspaceChanged(&id).await;
        }
        Ok(())
    }

    #[allow(non_snake_case)]
    /// Inserts a persisted summary message between neighboring message timestamps.
    pub async fn addSummaryMessage(
        &mut self,
        summaryMessage: ChatMessage,
        beforeTimestamp: Option<i64>,
        afterTimestamp: Option<i64>,
        chatId: String,
        expectedHistory: Option<&[ChatMessage]>,
    ) -> Result<Option<ChatMessage>, String> {
        let persistedSummaryMessage = self
            .chatHistoryManager
            .addSummaryMessageBetweenSliceNeighbors(
                chatId.clone(),
                summaryMessage,
                beforeTimestamp,
                afterTimestamp,
                expectedHistory,
            ).await
            .map_err(|error| error.to_string())?;
        if let Some(summary) = &persistedSummaryMessage {
            self.dispatchMessagePersisted(&chatId, summary);
            self.refreshChatMessagesFromPersistence(chatId).await;
        }
        Ok(persistedSummaryMessage)
    }

    #[allow(non_snake_case)]
    /// Toggles the chat history selector visibility.
    pub fn toggleChatHistorySelector(&mut self) {
        self.showChatHistorySelector = !self.showChatHistorySelector;
    }

    #[allow(non_snake_case)]
    /// Sets the chat history selector visibility.
    pub fn showChatHistorySelector(&mut self, show: bool) {
        self.showChatHistorySelector = show;
    }

    #[allow(non_snake_case)]
    /// Returns memory entries associated with the active chat context.
    pub fn getMemory(&self, _includePlanInfo: bool) -> Vec<(String, String)> {
        Vec::new()
    }

    #[allow(non_snake_case)]
    /// Returns the enhanced AI service identifier associated with this delegate.
    pub fn getEnhancedAiService(&self) -> Option<String> {
        None
    }

    #[allow(non_snake_case)]
    /// Returns the current chat's input and output token counts.
    pub fn getCurrentTokenCounts(&self) -> (i64, i64) {
        let Some(chatId) = self.currentChatIdFlow.value() else {
            return (0, 0);
        };
        self.chatHistoriesFlow
            .value()
            .iter()
            .find(|chat| chat.id == chatId)
            .map(|chat| (chat.inputTokens, chat.outputTokens))
            .unwrap_or((0, 0))
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_link::{CoreEventStream, CoreStream, CoreStreamSource};
    use operit_model::MessagePart::MessagePart;
    use operit_util::MarkdownRenderStream::MarkdownStreamEvent;
    use std::sync::Arc;

    /// Verifies each sidebar scope and absolute time distance across unrelated workspaces.
    #[test]
    fn chat_deletion_prefers_related_chats_then_nearest_activity() {
        use operit_model::ChatEntity::ChatEntity;
        let item = |id: &str, time, workspace: &str, group: &str, parent: Option<&str>| {
            let mut chat = ChatEntity::new(id.into(), id.into(), time);
            chat.workspaceId = Some(workspace.into());
            chat.group = Some(group.into());
            chat.parentChatId = parent.map(str::to_owned);
            ChatHistoryListItem::fromChatHistory(&chat.toChatHistory(Vec::new()))
        };
        let deleted = item("active", 100, "project", "notes", Some("parent"));
        let candidates = [
            item("parent", 10, "project", "notes", None),
            item("sibling", 20, "project", "notes", Some("parent")),
            item("group", 30, "project", "notes", None),
            item("workspace", 90, "project", "other", None),
            item("earlier", 99, "another", "other", None),
            item("later", 103, "elsewhere", "notes", None),
            item("latest", 500, "another", "notes", None),
        ];
        let unrelated = HashSet::new();
        for index in 0..candidates.len() {
            let selected = chatAfterDeletion(&deleted, &candidates[index..], &unrelated);
            assert_eq!(selected.as_deref(), Some(candidates[index].id.as_str()));
        }
        let related = HashSet::from(["later".into(), "latest".into()]);
        assert_eq!(chatAfterDeletion(&deleted, &candidates[2..], &related).as_deref(), Some("later"));
        assert_eq!(chatAfterDeletion(&deleted, std::slice::from_ref(&deleted), &unrelated), None);
    }

    /// Verifies that a persistence refresh keeps the active stream projection intact.
    #[test]
    fn persistence_refresh_preserves_live_message_stream() {
        let source = Arc::new(CoreStreamSource::new(|_request| {
            let (_sender, receiver) = CoreEventStream::channel();
            Ok(receiver)
        }));
        let mut previous = ChatMessage::new_with_markdown_timestamp(
            "ai".to_string(),
            "live content".to_string(),
            123,
        );
        previous.contentStream = Some(CoreStream::<MarkdownStreamEvent>::fromSourceWithId(
            "live-stream".to_string(),
            source,
        ));
        let mut loaded =
            ChatMessage::new_with_markdown_timestamp("ai".to_string(), String::new(), 123);
        loaded.parts = vec![MessagePart::markdown(
            "part-0".to_string(),
            0,
            String::new(),
        )];

        preserveLiveMessageStreams(&[previous.clone()], std::slice::from_mut(&mut loaded), None);

        assert_eq!(loaded.contentStream, previous.contentStream);
        assert_eq!(loaded.parts, previous.parts);
    }

    /// A completed stored role reply must retire a stale stream retained by another delegate clone.
    #[test]
    fn persistence_refresh_keeps_completed_reply_instead_of_reviving_stale_stream() {
        let source = Arc::new(CoreStreamSource::new(|_request| {
            let (_sender, receiver) = CoreEventStream::channel();
            Ok(receiver)
        }));
        let mut previous = ChatMessage::new_with_markdown_timestamp(
            "ai".to_string(), "partial role reply".to_string(), 123,
        );
        previous.contentStream = Some(CoreStream::<MarkdownStreamEvent>::fromSourceWithId(
            "stale-role-stream".to_string(), source,
        ));
        let mut loaded = ChatMessage::new_with_markdown_timestamp(
            "ai".to_string(), "completed role reply".to_string(), 123,
        );
        loaded.completedAt = 456;
        let completed = loaded.clone();

        preserveLiveMessageStreams(&[previous], std::slice::from_mut(&mut loaded), None);

        assert_eq!(loaded, completed);
        assert!(loaded.contentStream.is_none());
    }

    /// Keeps the reloaded survivor's parts even when its index matches the deleted live revision.
    #[test]
    fn revision_deletion_does_not_preserve_obsolete_live_parts() {
        let source = Arc::new(CoreStreamSource::new(|_request| {
            let (_sender, receiver) = CoreEventStream::channel();
            Ok(receiver)
        }));
        let mut deleted = ChatMessage::new_with_markdown_timestamp(
            "ai".to_string(),
            "deleted live revision".to_string(),
            123,
        );
        deleted.selectedVariantIndex = 1;
        deleted.contentStream = Some(CoreStream::<MarkdownStreamEvent>::fromSourceWithId(
            "deleted-stream".to_string(),
            source.clone(),
        ));
        let mut other = ChatMessage::new_with_markdown_timestamp(
            "ai".to_string(),
            "unrelated live output".to_string(),
            456,
        );
        other.contentStream = Some(CoreStream::<MarkdownStreamEvent>::fromSourceWithId(
            "other-stream".to_string(),
            source,
        ));
        let mut survivor = ChatMessage::new_with_markdown_timestamp(
            "ai".to_string(),
            "surviving revision".to_string(),
            123,
        );
        survivor.selectedVariantIndex = 1;
        let mut loaded = vec![
            survivor.clone(),
            ChatMessage::new_with_markdown_timestamp("ai".to_string(), String::new(), 456),
        ];

        preserveLiveMessageStreams(&[deleted, other.clone()], &mut loaded, Some(123));

        assert_eq!(loaded[0].parts, survivor.parts);
        assert!(loaded[0].contentStream.is_none());
        assert_eq!(loaded[1].parts, other.parts);
        assert_eq!(loaded[1].contentStream, other.contentStream);
    }
}
