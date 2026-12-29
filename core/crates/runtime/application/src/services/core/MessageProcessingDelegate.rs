use crate::plugins::toolpkg::ToolPkgMessageTransformBridge::ToolPkgMessageTransformBridge;
use crate::plugins::toolpkg::NativeTextTransform::{CompiledTextTransformProgram, NativeTextTransformStream};
use operit_store::ChatExecutionLease::ChatExecutionLease;
use crate::plugins::toolpkg::ToolPkgChatResponseHookBridge::{ToolPkgChatResponseHookBridge, PRESENTATION_EXTENSION};
use std::collections::{HashMap, HashSet};

use std::sync::Arc;
use arc_swap::ArcSwap;
use crate::services::core::updateSnapshot;
use std::sync::atomic::{AtomicBool, Ordering};
use futures_util::future::{AbortHandle, BoxFuture, Shared};

use crate::core::chat::AIMessageManager::{
    logMessageTiming, messageTimingNow, AIMessageManager, BuildUserMessageContentRequest,
    SendMessageRequest as AIMessageSendRequest,
};
use crate::core::chat::ChatEnvironment;
use crate::data::preferences::ApiPreferences::ApiPreferences;
use crate::data::preferences::FunctionalConfigManager::FunctionalConfigManager;
use crate::data::preferences::ModelConfigManager::ModelConfigManager;
use crate::services::core::ChatHistoryDelegate::ChatHistoryDelegate;
use crate::services::MossScheduleService::{self as moss_tasks, Foreground};
use operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID;
use crate::services::core::TokenStatisticsDelegate::TokenStatisticsDelegate;
use crate::services::core::MessageCoordinationDelegate::{MessageCoordinationDelegate, SummaryContinuationRequest};
use crate::services::RuntimeHostInteractionService::{
    publishOwnerAppNotificationScoped, RuntimeHostInteractionAppNotificationPayload,
};
use crate::ui::features::chat::webview::workspace::WorkspaceBackupManager::{
    WorkspaceBackupManager, WorkspaceToolHookDropGuard, WorkspaceToolHookRegistration,
};
use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_link::{
    CoreEvent, CoreEventKind, CoreEventStream, CoreLinkError, CoreRequestId, CoreStream,
    CoreStreamSource, CoreValue, CoreWatchRequest,
};
use operit_model::AttachmentInfo::AttachmentInfo;
use operit_model::ChatHistory::ChatHistory;
use operit_model::ChatMessage::ChatMessage;
use operit_model::ChatMessageDisplayMode::ChatMessageDisplayMode;
use operit_model::ChatMessageTimestampAllocator::ChatMessageTimestampAllocator;
use operit_model::ChatTurnOptions::{ChatTurnContinuation, ChatTurnOptions};
use operit_model::FunctionType::FunctionType;
use operit_model::InputProcessingState::InputProcessingState;
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::PromptFunctionType::PromptFunctionType;
use operit_model::PromptTurn::PromptTurn;
use operit_providers::chat::llmprovider::AIService::{ProviderNotice, SharedAiResponseStream};
use operit_providers::chat::EnhancedAIService::{
    ChatGuidanceInbox, EnhancedAIService, MessageCancellationToken, SendMessageCallbacks,
};
use operit_providers::chat::TurnTokenUsage::{TurnTokenSnapshot, TurnTokenUsage};
use operit_providers::runtime_support::ChatConfigurationResult;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_plugin_sdk::js_sdk::results::{ChatCommittedMessage, JsOptional, MessageSendOutcome, MessageSendResultData, MessageSendStatus};
use tokio::sync::{mpsc, Mutex as AsyncMutex};
use operit_store::PreferencesDataStore::{mutableStateFlow, MutableStateFlow, StateFlow};
use operit_tools::runtime_support::CoreRouteResumeContext;
use operit_tools::tools::ToolProgressBus::ToolProgressBus;
use operit_model::AiResponseStream::{AiResponseEvent, AiResponseState};
use operit_util::stream::Stream::Stream;
use operit_util::AppLogger::AppLogger;
use operit_util::ChainLogger::{self, MESSAGE_STORE_CHAIN, RECEIVE_CHAIN, SEND_CHAIN};
use operit_util::MarkdownRenderStream::{MarkdownRenderEventStream, MarkdownStreamEvent};

#[path = "MossTaskFollowUp.rs"]
mod moss_task_follow_up;

/// Maximum text length used when preparing automatic speech previews.
pub const AUTO_READ_PREVIEW_MAX: usize = 48;

/// Creates a stable Core stream source for one physical AI response segment.
pub fn coreResponseStreamSource(
    stream: SharedAiResponseStream,
    streamKey: String,
    toolHandler: Option<operit_tools::tools::AIToolHandler::AIToolHandler>,
) -> Arc<CoreStreamSource> {
    coreResponseStreamSourceWithProgram(stream, streamKey, toolHandler, Arc::new(CompiledTextTransformProgram::default()), false)
}

/// Shares prepared rules while constructing independent incremental state for every observer.
fn coreResponseStreamSourceWithProgram(
    stream: SharedAiResponseStream,
    streamKey: String,
    toolHandler: Option<operit_tools::tools::AIToolHandler::AIToolHandler>,
    program: Arc<CompiledTextTransformProgram>,
    answersOnly: bool,
) -> Arc<CoreStreamSource> {
    Arc::new(CoreStreamSource::new(move |request| {
        openCoreResponseStream(stream.clone(), streamKey.clone(), request, toolHandler.clone(), program.clone(), answersOnly)
    }))
}

/// Opens one physical AI response segment as Markdown Core events.
fn openCoreResponseStream(
    stream: SharedAiResponseStream,
    streamKey: String,
    request: CoreWatchRequest,
    toolHandler: Option<operit_tools::tools::AIToolHandler::AIToolHandler>,
    program: Arc<CompiledTextTransformProgram>,
    answersOnly: bool,
) -> Result<CoreEventStream, CoreLinkError> {
    let (sender, receiver) = CoreEventStream::channel();
    AppLogger::trace(
        "CoreStreamTrace",
        &format!(
            "response.open requestId={} target={} property={} streamKey={}",
            request.requestId.0,
            request.target.clone(),
            request.propertyName,
            streamKey,
        ),
    );
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask(
            "core-runtime-text-markdown",
            Box::new(move || {
                Box::pin(collectCoreResponseStream(stream, streamKey, request, sender, toolHandler, program, answersOnly))
            }),
        )
        .map_err(|error| CoreLinkError::internal(error.to_string()))?;
    Ok(receiver)
}

/// Owns incremental Markdown syntax per canonical text part, without an XML interpretation pass.
#[derive(Default)]
struct MessageMarkdownProjection {
    state: AiResponseState,
    streams: HashMap<String, (MarkdownRenderEventStream, usize)>,
    finished: HashSet<String>,
}

impl MessageMarkdownProjection {
    /// Applies semantic updates and emits only the affected part's incremental Markdown events.
    fn push(&mut self, event: &AiResponseEvent) -> Result<Vec<MarkdownStreamEvent>, String> {
        if matches!(event, AiResponseEvent::TextDelta { kind: MessagePartKind::ToolCall, .. }) { return Ok(Vec::new()); }
        self.state.apply(event)?;
        let mut output = Vec::new();
        match event {
            AiResponseEvent::Restore(_) => {
                let rendered = std::mem::take(&mut self.streams);
                self.finished.clear();
                for part in self.state.parts().to_vec() {
                    if part.content.is_empty() && rendered.contains_key(&part.partId) {
                        output.extend(self.delta(&part.partId, ""));
                    } else { output.extend(self.part(&part)?); }
                }
            }
            AiResponseEvent::Part(part) => output.extend(self.part(part)?),
            AiResponseEvent::TextDelta { partId, kind, text } if matches!(kind, MessagePartKind::Markdown | MessagePartKind::Thinking) => {
                output.extend(self.delta(partId, text));
            }
            AiResponseEvent::RoundCommitted => {
                output.extend(self.finish());
            }
            _ => {}
        }
        Ok(output)
    }

    /// Sends received text bytes straight to the part renderer without cloning its accumulated body.
    fn delta(&mut self, id: &str, text: &str) -> Vec<MarkdownStreamEvent> {
        let mut output = Vec::new();
        let (stream, accepted) = self.streams.entry(id.into()).or_insert_with(|| {
            let mut stream = MarkdownRenderEventStream::new(id.into());
            output.extend(stream.beginSnapshot(""));
            (stream, 0)
        });
        output.extend(stream.pushChunk(text));
        *accepted += text.len();
        output
    }

    /// Flushes buffered Markdown at either a round boundary or stream termination.
    fn finish(&mut self) -> Vec<MarkdownStreamEvent> {
        let mut output = Vec::new();
        for (id, (stream, _)) in &mut self.streams {
            if self.finished.insert(id.clone()) { output.extend(stream.finish()); }
        }
        output
    }

    /// Feeds new text bytes once; snapshots may replace a part only at an explicit restore boundary.
    fn part(&mut self, part: &MessagePart) -> Result<Vec<MarkdownStreamEvent>, String> {
        if !matches!(part.kind, MessagePartKind::Markdown | MessagePartKind::Thinking) { return Ok(Vec::new()); }
        if part.content.is_empty() && !self.streams.contains_key(&part.partId) { return Ok(Vec::new()); }
        let accepted = self.streams.get(&part.partId).map(|(_, accepted)| *accepted).unwrap_or(0);
        let delta = part.content.get(accepted..).ok_or("Text changed outside a restore boundary")?;
        Ok(self.delta(&part.partId, delta))
    }
}

/// Filter before both semantic transport and incremental Markdown rendering.
/// Checkpoints remain paired so a provider retry can still retract partial text.
fn mossAnswerEvent(event: &AiResponseEvent) -> bool {
    match event {
        AiResponseEvent::Part(part) => part.kind == MessagePartKind::Markdown,
        AiResponseEvent::Text { kind, .. } | AiResponseEvent::TextDelta { kind, .. } =>
            *kind == MessagePartKind::Markdown,
        AiResponseEvent::Timing { .. } => false,
        AiResponseEvent::Checkpoint(_) | AiResponseEvent::Restore(_) | AiResponseEvent::RoundCommitted => true,
    }
}

/// Publishes semantic events directly; display transformations operate only on typed text parts.
async fn collectCoreResponseStream(
    stream: SharedAiResponseStream, streamKey: String, request: CoreWatchRequest,
    sender: tokio::sync::mpsc::UnboundedSender<CoreEvent>, toolHandler: Option<AIToolHandler>,
    program: Arc<CompiledTextTransformProgram>,
    answersOnly: bool,
) {
    let mut markdown = MessageMarkdownProjection::default();
    let mut renderError = None;
    let mut publish = |event: AiResponseEvent| {
        if answersOnly && !mossAnswerEvent(&event) { return; }
        let mut transport = MarkdownStreamEvent::reset(streamKey.clone(), None);
        transport.eventType = "messageEvent".into();
        transport.value = Some(serde_json::to_string(&event).expect("message event serializes"));
        sendCoreTextEvent(&sender, &request.requestId, request.target.clone(), &request.propertyName,
            CoreEventKind::Changed, operit_link::toCoreValue(transport).expect("message transport serializes"));
        match markdown.push(&event) {
            Ok(events) => for event in events {
                sendCoreTextEvent(&sender, &request.requestId, request.target.clone(), &request.propertyName,
                    CoreEventKind::Changed, operit_link::toCoreValue(event).expect("Markdown event serializes"));
            },
            Err(error) => renderError = Some(error),
        }
    };
    let mut state = AiResponseState::default();
    let mut transforms = HashMap::<String, (NativeTextTransformStream, usize)>::new();
    let mut checkpoints = HashMap::new();
    let mut error = None;
    let mut collect = |event: AiResponseEvent| {
        if error.is_some() { return; }
        if let Err(failure) = state.apply(&event) { error = Some(failure); return; }
        match event {
            AiResponseEvent::Checkpoint(id) => {
                checkpoints.insert(id.clone(), transforms.clone());
                publish(AiResponseEvent::Checkpoint(id));
            }
            AiResponseEvent::Restore(id) => match checkpoints.get(&id) {
                Some(saved) => { transforms = saved.clone(); publish(AiResponseEvent::Restore(id)); }
                None => error = Some(format!("Display checkpoint is missing: {id}")),
            },
            AiResponseEvent::Text { .. } | AiResponseEvent::TextDelta { .. } | AiResponseEvent::Part(_) => {
                let part = match &event {
                    AiResponseEvent::Part(part) => state.parts().iter().find(|entry| entry.partId == part.partId).expect("applied part exists"),
                    AiResponseEvent::TextDelta { partId, .. } => state.parts().iter().find(|entry| entry.partId == *partId).expect("applied text part exists"),
                    _ => state.parts().last().expect("applied text exists"),
                };
                if matches!(part.kind, MessagePartKind::Markdown | MessagePartKind::Thinking) && !program.is_empty() {
                    let scope = if part.kind == MessagePartKind::Thinking { "thinking" } else { "markdown" };
                    let (transform, accepted) = transforms.entry(part.partId.clone()).or_insert_with(|| {
                        let mut placeholder = part.clone();
                        placeholder.content.clear();
                        publish(AiResponseEvent::Part(placeholder));
                        (program.stream(scope), 0)
                    });
                    let delta = match &event {
                        AiResponseEvent::Text { text, .. } | AiResponseEvent::TextDelta { text, .. } => Some(text.as_str()),
                        _ => part.content.get(*accepted..),
                    };
                    if let Some(delta) = delta {
                        let text = transform.push(delta);
                        *accepted += delta.len();
                        if !text.is_empty() { publish(AiResponseEvent::TextDelta { partId: part.partId.clone(), kind: part.kind.clone(), text }); }
                    } else {
                        error = Some("A text part changed without a restore event".into());
                    }
                } else {
                    let mut displayed = None;
                    if let Some(handler) = &toolHandler {
                        if part.kind == MessagePartKind::ToolCall && matches!(&event, AiResponseEvent::Part(_)) {
                            let name = if part.toolName.as_deref() == Some("package_proxy") {
                                part.arguments.as_ref().and_then(|arguments| arguments.string("tool_name"))
                            } else { part.toolName.as_deref() };
                            if let Some(display) = name.and_then(|name| handler.toolDisplayDeclaration(name)) {
                                let mut projected = part.clone();
                                projected.attributes.insert("display".into(), serde_json::to_string(&display).expect("tool display serializes"));
                                displayed = Some(projected);
                            }
                        }
                    }
                    match event {
                        AiResponseEvent::Text { kind, text } => publish(AiResponseEvent::TextDelta { partId: part.partId.clone(), kind, text }),
                        AiResponseEvent::TextDelta { .. } => publish(event),
                        AiResponseEvent::Part(_) => publish(AiResponseEvent::Part(displayed.unwrap_or_else(|| part.clone()))),
                        _ => unreachable!("text or part event"),
                    }
                }
            }
            AiResponseEvent::RoundCommitted => {
                for (id, (transform, _)) in &mut transforms {
                    let text = transform.finish();
                    if !text.is_empty() {
                        let kind = state.parts().iter().find(|part| part.partId == *id).expect("transformed part exists").kind.clone();
                        publish(AiResponseEvent::TextDelta { partId: id.clone(), kind, text });
                    }
                }
                publish(AiResponseEvent::RoundCommitted);
            }
            AiResponseEvent::Timing { .. } => publish(event),
        }
    };
    tokio::select! {
        biased;
        _ = sender.closed() => return,
        _ = async {
            let (snapshot, mut tail) = stream.presentation();
            // Bracket the projected history so observers can display it in one frame.
            let boundary = |kind: &str| {
                let mut event = MarkdownStreamEvent::reset(streamKey.clone(), None);
                event.eventType = kind.into();
                sendCoreTextEvent(&sender, &request.requestId, request.target.clone(), &request.propertyName,
                    CoreEventKind::Changed, operit_link::toCoreValue(event).expect("snapshot boundary serializes"));
            };
            boundary("messageSnapshotStart");
            for (index, event) in snapshot.into_iter().enumerate() {
                if index % 16 == 15 { tokio::task::yield_now().await; }
                if sender.is_closed() { return; }
                collect(event);
            }
            boundary("messageSnapshotEnd");
            while let Some(event) = tail.recv().await { collect(event); }
        } => {},
    }
    drop(collect);
    for (id, (transform, _)) in &mut transforms {
        let text = transform.finish();
        if !text.is_empty() {
            let kind = state.parts().iter().find(|part| part.partId == *id).expect("transformed part exists").kind.clone();
            publish(AiResponseEvent::TextDelta { partId: id.clone(), kind, text });
        }
    }
    drop(publish);
    for event in markdown.finish() {
        sendCoreTextEvent(&sender, &request.requestId, request.target.clone(), &request.propertyName,
            CoreEventKind::Changed, operit_link::toCoreValue(event).expect("Markdown event serializes"));
    }
    let failure = stream.terminal_failure().or(error).or(renderError);
    let mut transport = MarkdownStreamEvent::reset(streamKey, None);
    transport.eventType = if failure.is_some() { "error" } else { "completed" }.into();
    transport.value = failure;
    sendCoreTextEvent(&sender, &request.requestId, request.target, &request.propertyName,
        CoreEventKind::Completed, operit_link::toCoreValue(transport).expect("message transport serializes"));
}

/// Sends one typed Markdown event through a Core stream channel.
fn sendCoreTextEvent(
    sender: &tokio::sync::mpsc::UnboundedSender<CoreEvent>,
    requestId: &CoreRequestId,
    target: String,
    propertyName: &str,
    kind: CoreEventKind,
    value: CoreValue,
) {
    // A disposed observer owns no output channel; its producer remains independent.
    let _ = sender.send(CoreEvent {
        requestId: Some(requestId.clone()),
        target,
        propertyName: propertyName.to_string(),
        kind,
        value,
    });
}

/// Waits for the actual originating stream and persistence completion without retaining the chat holder lock.
#[derive(Debug)]
pub(crate) enum ChatTurnSubmission {
    /// Observes one specific originating generation, including its failure or cancellation.
    Pending(mpsc::UnboundedReceiver<Result<MessageSendResultData, String>>),
    /// Returns an explicit input-ownership decision that is not a completed generation.
    Handled(MessageSendResultData),
}

impl ChatTurnSubmission {
    /// Awaits only this originating generation and reports a lost completion channel as an actual error.
    pub(crate) async fn wait(self) -> Result<MessageSendResultData, String> {
        match self {
            Self::Handled(result) => Ok(result),
            Self::Pending(mut receiver) => receiver.recv().await
                .ok_or_else(|| "Chat turn completion channel closed before a terminal receipt".to_string())?,
        }
    }
}

/// Tracks exact commit identities on one real turn instead of searching the most recent history row.
#[derive(Debug)]
struct ChatTurnReceiptState {
    turnId: u64,
    nativeExecutionId: Option<String>,
    sender: mpsc::UnboundedSender<Result<MessageSendResultData, String>>,
    snapshot: ArcSwap<ChatTurnReceiptSnapshot>,
}

#[derive(Clone, Debug)]
struct ChatTurnReceiptSnapshot {
    result: MessageSendResultData,
    delivered: bool,
}

impl ChatTurnReceiptState {
    /// Creates the single-delivery state for an admitted generation.
    fn new(turnId: u64, nativeExecutionId: Option<String>,
        sender: mpsc::UnboundedSender<Result<MessageSendResultData, String>>,
        result: MessageSendResultData,
    ) -> Self {
        Self { turnId, nativeExecutionId, sender,
            snapshot: ArcSwap::from_pointee(ChatTurnReceiptSnapshot { result, delivered: false }),
        }
    }

    /// Preserves the original submission and forwards the final continuation result.
    fn deliverContinuation(&self, result: Result<MessageSendResultData, String>) {
        self.deliver(|original| result.clone().map(|mut continuation| {
            continuation.message = original.message.clone();
            continuation.sentAt = original.sentAt;
            if let MessageSendOutcome::Committed { userMessageTimestamp, .. } = &mut continuation.outcome {
                *userMessageTimestamp = match &original.outcome {
                    MessageSendOutcome::Committed { userMessageTimestamp, .. } => *userMessageTimestamp,
                    MessageSendOutcome::NotPersisted { .. } => None,
                    MessageSendOutcome::Blocked { .. } | MessageSendOutcome::Consumed { .. } =>
                        unreachable!("Input decisions never own a generation receipt"),
                };
            }
            continuation
        }));
    }

    /// Claims delivery in the same snapshot that contains the committed result.
    fn deliver(&self, build: impl Fn(&mut MessageSendResultData) -> Result<MessageSendResultData, String>) {
        let result = updateSnapshot(&self.snapshot, |snapshot| {
            if snapshot.delivered { return None; }
            snapshot.delivered = true;
            Some(build(&mut snapshot.result))
        });
        if let Some(result) = result {
            if self.sender.send(result).is_err() {
                AppLogger::v_with_level("ChatTurnReceipt", "Originating UI observer detached from the accepted turn", operit_util::AppLogger::VERBOSE_LEVEL_4);
            }
        }
    }
}

/// Owns resources and generation identity for one active or recently active send turn.
#[derive(Clone, Debug)]
pub struct ChatRuntime {
    pub activeTurnId: u64,
    pub workId: Option<String>,
    receipt: Option<Arc<ChatTurnReceiptState>>,
    pub executionLease: Option<ChatExecutionLease>,
    pub isCancelling: bool,
    pub activeStreamingAiMessage: Option<ChatMessage>,
    pub tokenUsage: TurnTokenUsage,
    pub sendJob: Option<String>,
    pub responseStream: Option<SharedAiResponseStream>,
    pub enhancedAiService: Option<EnhancedAIService>,
    pub cancellationToken: MessageCancellationToken,
    workspaceToolHook: Option<Arc<WorkspaceToolHookRegistration<AIToolHandler>>>,
    pub guidanceInbox: Option<ChatGuidanceInbox>,
    mossForeground: Option<Arc<Foreground>>,
    pub streamCollectionJob: Option<String>,
    pub stateCollectionJob: Option<String>,
    pub currentTurnOptions: ChatTurnOptions,
    pub requestSentAt: i64,
    pub requestStartElapsed: i64,
    pub firstResponseElapsed: Option<i64>,
}

/// Carries resources claimed by the winning runtime transition.
struct TurnResources {
    inbox: Option<ChatGuidanceInbox>,
    hook: Option<Arc<WorkspaceToolHookRegistration<AIToolHandler>>>,
    lease: Option<ChatExecutionLease>,
}

impl TurnResources {
    /// Closes resources only after their removal from the runtime has been published.
    fn close(self) {
        if let Some(inbox) = self.inbox { inbox.closeAndClear(); }
        if let Some(hook) = self.hook { hook.close(); }
        if let Some(lease) = self.lease { lease.release().expect("Execution lease release must succeed"); }
    }
}

impl ChatRuntime {
    /// Removes the resources owned by this turn from a candidate snapshot.
    fn takeTurnResources(&mut self) -> TurnResources {
        let lease = self.executionLease.take();
        TurnResources {
            inbox: self.guidanceInbox.take(),
            hook: self.workspaceToolHook.take(),
            lease: lease.filter(|_| !self.currentTurnOptions.deferSequenceCompletion),
        }
    }

    /// Creates an idle chat runtime state.
    pub fn new() -> Self {
        Self {
            activeTurnId: 0,
            workId: None,
            receipt: None,
            executionLease: None,
            isCancelling: false,
            activeStreamingAiMessage: None,
            tokenUsage: TurnTokenUsage::default(),
            sendJob: None,
            responseStream: None,
            enhancedAiService: None,
            cancellationToken: MessageCancellationToken::default(),
            workspaceToolHook: None,
            guidanceInbox: None,
            mossForeground: None,
            streamCollectionJob: None,
            stateCollectionJob: None,
            currentTurnOptions: ChatTurnOptions::default(),
            requestSentAt: 0,
            requestStartElapsed: 0,
            firstResponseElapsed: None,
        }
    }
}

impl ChatRuntime {
    /// Reserves cancellation on an owned runtime, then signals its resources.
    #[cfg(test)]
    pub(crate) fn reserveCancellation(&mut self, expectedTurnId: Option<u64>, isProcessing: bool) -> Result<Option<(u64, u64)>, String> {
        let reservation = self.reserveCancellationState(expectedTurnId, isProcessing)?;
        if reservation.is_some() {
            self.cancellationToken.cancel();
            if let Some(inbox) = &self.guidanceInbox { inbox.closeAndClear(); }
        }
        Ok(reservation)
    }

    /// Advances cancellation ownership without signaling resources before publication.
    fn reserveCancellationState(
        &mut self,
        expectedTurnId: Option<u64>,
        isProcessing: bool,
    ) -> Result<Option<(u64, u64)>, String> {
        if expectedTurnId.is_some_and(|expected| self.activeTurnId != expected) {
            return Err("Work generation is no longer active".to_string());
        }
        if !isProcessing || self.isCancelling {
            if expectedTurnId.is_some() { return Err("Work execution is no longer running".to_string()); }
            return Ok(None);
        }
        let cancelledTurnId = self.activeTurnId;
        self.isCancelling = true;
        self.activeTurnId = self.activeTurnId.checked_add(1).expect("chat turn id must not overflow");
        Ok(Some((cancelledTurnId, self.activeTurnId)))
    }
}

/// Stores the authoritative lifecycle shared by execution queries and observable projections.
#[derive(Clone, Debug, PartialEq)]
pub struct ChatExecutionState {
    pub taskTitle: Option<String>,
    pub currentRound: i32,
    pub isLoading: bool,
    pub inputProcessingState: InputProcessingState,
}

impl ChatExecutionState {
    /// Creates an idle logical execution state.
    pub fn idle() -> Self {
        Self {
            taskTitle: None,
            currentRound: 0,
            isLoading: false,
            inputProcessingState: InputProcessingState::Idle,
        }
    }

    /// Reports whether streaming or another nonterminal operation still occupies the chat.
    pub fn isProcessing(&self) -> bool {
        self.isLoading
            || !matches!(
                self.inputProcessingState,
                InputProcessingState::Idle
                    | InputProcessingState::Completed
                    | InputProcessingState::Error { .. }
            )
    }
}

/// Stores the chat runtime statistics delivered to one ToolPkg hook invocation.
struct ToolPkgChatRuntimeStatistics {
    activeChatIds: Vec<String>,
    currentTurnToolInvocationCount: i32,
    activeConversationCount: i32,
    currentSessionToolCount: i32,
}

/// Collects active-chat statistics from one atomic chat execution-state snapshot.
fn collectToolPkgChatRuntimeStatistics(
    chatId: &str,
    executionStates: &HashMap<String, ChatExecutionState>,
    currentTurnToolInvocationCounts: &HashMap<String, i32>,
) -> ToolPkgChatRuntimeStatistics {
    let activeChatIds = executionStates
        .iter()
        .filter_map(|(id, state)| state.isLoading.then_some(id.clone()))
        .collect::<Vec<_>>();
    let currentTurnToolInvocationCount = *currentTurnToolInvocationCounts
        .get(chatId)
        .expect("tool invocation count must be initialized before dispatching a chat runtime hook");
    let currentSessionToolCount = activeChatIds
        .iter()
        .map(|activeChatId| {
            currentTurnToolInvocationCounts
                .get(activeChatId)
                .copied()
                .expect("active chat tool invocation count must be initialized before dispatching a chat runtime hook")
        })
        .sum();
    ToolPkgChatRuntimeStatistics {
        activeConversationCount: activeChatIds.len() as i32,
        activeChatIds,
        currentTurnToolInvocationCount,
        currentSessionToolCount,
    }
}

/// Captures enough turn state to preserve or discard partial output during cancellation.
#[derive(Clone, Debug)]
pub struct TurnCancellationSnapshot {
    pub chatId: String,
    pub turnId: u64,
    pub aiMessage: Option<ChatMessage>,
    pub partialParts: Vec<MessagePart>,
    pub turnOptions: ChatTurnOptions,
    pub tokenSnapshot: TurnTokenSnapshot,
}

impl TurnCancellationSnapshot {
    /// Finalizes partial output with the exact turn's settled usage before it is persisted.
    fn intoPartialMessage(self) -> Option<ChatMessage> {
        let mut aiMessage = self.aiMessage?;
        let tokens = self.tokenSnapshot;
        aiMessage.inputTokens = tokens.inputTokens;
        aiMessage.outputTokens = tokens.outputTokens;
        aiMessage.cachedInputTokens = tokens.cachedInputTokens;
        aiMessage.parts = self.partialParts;
        MessagePart::settleInterruptedCalls(&mut aiMessage.parts, "本轮生成已取消");
        if self.chatId == MOSS_CHAT_ID {
            moss_tasks::decorate_terminal(&mut aiMessage, "cancelled");
        }
        if let Some(observer) = &self.turnOptions.outputObserver {
            observer.snapshot(aiMessage.timestamp, &aiMessage.parts);
        }
        aiMessage.contentStream = None;
        if let Some(presentation) = aiMessage.pluginExtensions.get_mut(PRESENTATION_EXTENSION) {
            presentation["pending"] = serde_json::Value::Bool(false);
        }
        aiMessage.completedAt = messageTimingNow().startedAtMs as i64;
        Some(aiMessage)
    }
}

/// Request data used to construct the user message sent to the chat model.
pub struct BuildUserMessageContentForSendRequest {
    pub messageText: String,
    pub proxySenderNameOverride: Option<String>,
    pub attachments: Vec<AttachmentInfo>,
    pub workspacePath: Option<String>,
    pub replyToMessage: Option<ChatMessage>,
    pub chatId: String,
    pub participantId: String,
    pub modelBinding: operit_providers::runtime_support::ProviderFunctionModelBinding,
}

/// End-to-end request for sending a user message through enhanced AI processing.
pub struct SendUserMessageProcessingRequest<'a> {
    pub executionLease: ChatExecutionLease,
    pub chatConfiguration: ChatConfigurationResult,
    pub enhancedAiService: &'a mut EnhancedAIService,
    pub chatHistoryDelegate: &'a mut ChatHistoryDelegate,
    pub chatId: String,
    pub messageText: String,
    pub chatHistory: Vec<ChatMessage>,
    pub promptHistoryOverride: Option<Vec<PromptTurn>>,
    pub workspacePath: Option<String>,
    pub workspaceFolders: Vec<String>,
    pub promptFunctionType: PromptFunctionType,
    pub attachments: Vec<AttachmentInfo>,
    pub replyToMessage: Option<ChatMessage>,
    pub enableThinking: bool,
    pub maxTokens: i32,
    pub tokenUsageThreshold: f64,
    pub chatProviderIdOverride: Option<String>,
    pub chatModelIdOverride: Option<String>,
    pub proxySenderNameOverride: Option<String>,
    pub suppressUserMessageInHistory: bool,
    pub isAutoContinuation: bool,
    pub isResume: bool,
    pub turnOptions: ChatTurnOptions,
}

/// Result returned after a user message send finishes and history is updated.
#[derive(Debug)]
pub struct SendUserMessageProcessingResult {
    pub(crate) completion: ChatTurnSubmission,
    pub aiMessage: ChatMessage,
    pub nextWindowSize: Option<i64>,
}

/// Request data used to regenerate one AI message variant.
pub struct RegenerateAiMessageVariantRequest<'a> {
    pub executionLease: ChatExecutionLease,
    pub chatConfiguration: ChatConfigurationResult,
    pub enhancedAiService: &'a mut EnhancedAIService,
    pub chatHistoryDelegate: &'a mut ChatHistoryDelegate,
    pub chatId: String,
    pub targetMessageTimestamp: i64,
    pub requestMessageContent: String,
    pub requestHistory: Vec<ChatMessage>,
    pub workspacePath: Option<String>,
    pub promptFunctionType: PromptFunctionType,
    pub attachments: Vec<AttachmentInfo>,
    pub replyToMessage: Option<ChatMessage>,
    pub enableThinking: bool,
    pub maxTokens: i32,
    pub tokenUsageThreshold: f64,
    pub chatProviderIdOverride: Option<String>,
    pub chatModelIdOverride: Option<String>,
}

/// Tracks one host-owned summary across all processing delegate clones.
#[derive(Clone)]
pub(crate) struct ChatSummaryTask {
    pub taskId: Arc<()>,
    pub abortHandle: AbortHandle,
    pub completion: Shared<BoxFuture<'static, Result<(), String>>>,
}

/// Shares summary ownership and cancellation across all service delegates.
#[derive(Clone, Default)]
struct ChatSummaryTasks {
    tasks: Arc<ArcSwap<HashMap<String, ChatSummaryTask>>>,
}

impl ChatSummaryTasks {
    /// Rejects overlapping summaries instead of replacing their cancellation handles.
    fn register(&self, chatId: String, task: ChatSummaryTask) -> Result<(), String> {
        self.registerOrGet(chatId.clone(), task).map_err(|_| format!(
            "Conversation summary already running for chat: {chatId}"
        ))
    }

    /// Atomically returns the existing owner when another summary already holds the chat.
    fn registerOrGet(&self, chatId: String, task: ChatSummaryTask) -> Result<(), ChatSummaryTask> {
        updateSnapshot(&self.tasks, |tasks| {
            if let Some(existing) = tasks.get(&chatId) { return Err(existing.clone()); }
            tasks.insert(chatId.clone(), task.clone());
            Ok(())
        })
    }

    /// Returns the completion and cancellation identity of an active summary.
    fn get(&self, chatId: &str) -> Option<ChatSummaryTask> {
        self.tasks
            .load()
            .get(chatId)
            .cloned()
    }

    /// Aborts the selected chat's summaries without cancelling another chat's work.
    fn cancel(&self, chatId: Option<&str>) {
        let handles = self
            .tasks
            .load()
            .iter()
            .filter(|(id, _)| chatId.is_none_or(|chatId| id.as_str() == chatId))
            .map(|(_, task)| task.abortHandle.clone())
            .collect::<Vec<_>>();
        for handle in handles {
            handle.abort();
        }
    }

    /// Releases only the exact finishing operation after its UI cleanup has completed.
    fn finish(&self, chatId: &str, taskId: &Arc<()>) {
        updateSnapshot(&self.tasks, |tasks| {
            if tasks.get(chatId).is_some_and(|task| Arc::ptr_eq(&task.taskId, taskId)) {
                tasks.remove(chatId);
            }
        });
    }
}
/// Manages message send state, streaming persistence, cancellation, and UI flows.
pub struct MessageProcessingDelegate {
    pub(crate) mossWorkers: Option<moss_tasks::Workers>,
    pub(crate) mossAdmission: Arc<tokio::sync::Mutex<()>>,
    pub(crate) mossSubmissionId: Option<String>,
    pub(crate) tokenStatisticsDelegate: TokenStatisticsDelegate,
    pub functionalConfigManager: FunctionalConfigManager,
    pub modelConfigManager: ModelConfigManager,
    pub filesystem: Option<VisualFileSystem>,
    executionStateByChatIdFlow: MutableStateFlow<HashMap<String, ChatExecutionState>>,
    pub(crate) pendingQueueStore: std::sync::Weak<crate::services::ChatServiceCore::PendingChatQueueStore>,
    /// Only the submitting delegate owns this signal. Background clones cannot acknowledge another input.
    pub(crate) queuedInputCommitted: Option<Arc<AtomicBool>>,
    pub scrollToBottomEvent: Vec<()>,
    pub nonFatalErrorEvent: Vec<String>,
    pub nonFatalErrorEventFlow: MutableStateFlow<Option<String>>,
    pub toastEventFlow: MutableStateFlow<Option<String>>,
    pub turnCompleteCounterByChatId: HashMap<String, i64>,
    pub turnCompleteCounterByChatIdFlow: MutableStateFlow<HashMap<String, i64>>,
    pub currentTurnToolInvocationCountByChatId: HashMap<String, i32>,
    pub currentTurnToolInvocationCountByChatIdFlow: MutableStateFlow<HashMap<String, i32>>,
    pub chatRuntimes: Arc<ArcSwap<HashMap<String, ChatRuntime>>>,
    pub lastScrollEmitMsByChatKey: Arc<ArcSwap<HashMap<String, i64>>>,
    pub suppressIdleCompletedStateByChatId: Arc<ArcSwap<HashMap<String, bool>>>,
    pub pendingAsyncSummaryUiByChatId: Arc<ArcSwap<HashMap<String, bool>>>,
    summaryTasksByChatId: ChatSummaryTasks,
    pub speakMessageHandler: Option<fn(String, bool)>,
    /// The owning runtime's prompt hook registry; bound when the core receives its services.
    pub promptHooks: std::sync::Arc<
        operit_providers::chat::hooks::PromptHookRegistry::PromptHookRegistry,
    >,
    /// This runtime's tool handler; scopes plugin hook dispatch to the owning application.
    pub toolPkgHandler: Option<operit_tools::tools::AIToolHandler::AIToolHandler>,
}

/// Bridges enhanced AI callbacks back into processing delegate state flows.
struct MessageProcessingCallbacks {
    environment: Option<Arc<ChatEnvironment::Submission>>,
    foreground: Option<Arc<Foreground>>,
    mossSubmission: Option<(i64, Option<serde_json::Value>)>,
    inputProcessingState: MutableStateFlow<InputProcessingState>,
    nonFatalErrorEventFlow: MutableStateFlow<Option<String>>,
    tokenLimitExceeded: Arc<AtomicBool>,
}

impl SendMessageCallbacks for MessageProcessingCallbacks {
    fn on_moss_receipt(&self, receipt: serde_json::Value) {
        if let Some(turn) = &self.foreground { turn.record_receipt(receipt); }
    }

    fn moss_user_timestamp(&self) -> Option<i64> {
        self.foreground.as_ref().map(|turn| turn.user_timestamp)
    }

    fn moss_request_identity(&self) -> Option<operit_providers::chat::EnhancedAIService::MossRequestIdentity> {
        self.foreground.as_ref().map(|turn| turn.identity())
    }

    fn on_moss_tool_boundary(&self, parts: &[MessagePart]) -> Result<(), String> {
        if let Some(turn) = &self.foreground {
            turn.checkpoint(parts)?;
        }
        Ok(())
    }

    fn moss_submission(&self) -> Option<(i64, Option<&serde_json::Value>)> {
        self.mossSubmission.as_ref().map(|(at, result)| (*at, result.as_ref()))
    }

    /// Records the actual finalized device prompt only for persisted executions.
    fn onSystemPrompt(&self, system: &mut String, toolsEnabled: bool) -> Result<Option<PromptTurn>, String> {
        match &self.environment {
            Some(submission) => submission.prepare(system, toolsEnabled),
            None => Ok(None),
        }
    }

    /// Routes retries through the current turn's state subscription and keeps plugin warnings separate.
    #[allow(non_snake_case)]
    fn onNonFatalError(&self, notice: ProviderNotice) {
        match notice {
            ProviderNotice::Retry { attempt, message } => self.inputProcessingState
                .set_value(InputProcessingState::Retrying { attempt, message }),
            ProviderNotice::Warning(message) => self.nonFatalErrorEventFlow.set_value(Some(message)),
        }
    }

    /// Defers compaction until the completed stream has persisted its final tool results.
    fn onTokenLimitExceeded(&self) {
        self.tokenLimitExceeded.store(true, Ordering::Release);
    }
}
impl MessageProcessingDelegate {
    /// Creates a processing delegate backed by the supplied config managers.
    pub fn new(
        functionalConfigManager: FunctionalConfigManager,
        modelConfigManager: ModelConfigManager,
    ) -> Self {
        Self {
            functionalConfigManager,
            modelConfigManager,
            mossWorkers: None,
            mossAdmission: Default::default(),
            mossSubmissionId: None,
            tokenStatisticsDelegate: TokenStatisticsDelegate::default(),
            filesystem: None,
            executionStateByChatIdFlow: mutableStateFlow(HashMap::new()),
            pendingQueueStore: std::sync::Weak::new(),
            queuedInputCommitted: None,
            scrollToBottomEvent: Vec::new(),
            nonFatalErrorEvent: Vec::new(),
            nonFatalErrorEventFlow: mutableStateFlow(None),
            toastEventFlow: mutableStateFlow(None),
            turnCompleteCounterByChatId: HashMap::new(),
            turnCompleteCounterByChatIdFlow: mutableStateFlow(HashMap::new()),
            currentTurnToolInvocationCountByChatId: HashMap::new(),
            currentTurnToolInvocationCountByChatIdFlow: mutableStateFlow(HashMap::new()),
            chatRuntimes: Arc::new(ArcSwap::from_pointee(HashMap::new())),
            lastScrollEmitMsByChatKey: Arc::new(ArcSwap::from_pointee(HashMap::new())),
            suppressIdleCompletedStateByChatId: Arc::new(ArcSwap::from_pointee(HashMap::new())),
            pendingAsyncSummaryUiByChatId: Arc::new(ArcSwap::from_pointee(HashMap::new())),
            summaryTasksByChatId: ChatSummaryTasks::default(),
            speakMessageHandler: None,
            promptHooks: Arc::new(
                operit_providers::chat::hooks::PromptHookRegistry::PromptHookRegistry::new(),
            ),
            toolPkgHandler: None,
        }
    }

    /// Clones the delegate for use by another service core while sharing runtime state flows.
    #[allow(non_snake_case)]
    pub fn clone_for_core(&self) -> Self {
        Self {
            mossWorkers: self.mossWorkers.clone(),
            mossAdmission: self.mossAdmission.clone(),
            mossSubmissionId: self.mossSubmissionId.clone(),
            functionalConfigManager: self.functionalConfigManager.clone(),
            modelConfigManager: self.modelConfigManager.clone(),
            tokenStatisticsDelegate: self.tokenStatisticsDelegate.clone(),
            filesystem: self.filesystem.clone(),
            executionStateByChatIdFlow: self.executionStateByChatIdFlow.clone(),
            pendingQueueStore: self.pendingQueueStore.clone(),
            queuedInputCommitted: None,
            scrollToBottomEvent: self.scrollToBottomEvent.clone(),
            nonFatalErrorEvent: self.nonFatalErrorEvent.clone(),
            nonFatalErrorEventFlow: self.nonFatalErrorEventFlow.clone(),
            toastEventFlow: self.toastEventFlow.clone(),
            turnCompleteCounterByChatId: self.turnCompleteCounterByChatIdFlow.value(),
            turnCompleteCounterByChatIdFlow: self.turnCompleteCounterByChatIdFlow.clone(),
            currentTurnToolInvocationCountByChatId: self
                .currentTurnToolInvocationCountByChatIdFlow
                .value(),
            currentTurnToolInvocationCountByChatIdFlow: self
                .currentTurnToolInvocationCountByChatIdFlow
                .clone(),
            chatRuntimes: self.chatRuntimes.clone(),
            lastScrollEmitMsByChatKey: self.lastScrollEmitMsByChatKey.clone(),
            suppressIdleCompletedStateByChatId: self.suppressIdleCompletedStateByChatId.clone(),
            pendingAsyncSummaryUiByChatId: self.pendingAsyncSummaryUiByChatId.clone(),
            summaryTasksByChatId: self.summaryTasksByChatId.clone(),
            speakMessageHandler: self.speakMessageHandler,
            promptHooks: self.promptHooks.clone(),
            toolPkgHandler: self.toolPkgHandler.clone(),
        }
    }

    /// Builds the initial visible title used while title generation is in progress.
    #[allow(non_snake_case)]
    pub fn provisionalConversationTitle(attachments: &[AttachmentInfo]) -> String {
        attachments
            .first()
            .and_then(|attachment| {
                let file_name = attachment.fileName.trim();
                (!file_name.is_empty()).then_some(file_name.to_string())
            })
            .unwrap_or_else(|| "New Chat".to_string())
    }

    /// Schedules title generation without delaying the primary chat response.
    #[allow(non_snake_case)]
    pub fn launchConversationTitleGeneration(
        &self,
        mut enhanced_ai_service: EnhancedAIService,
        mut chat_history_delegate: ChatHistoryDelegate,
        chat_id: String,
        user_text: String,
        attachments: Vec<AttachmentInfo>,
        provisional_title: String,
    ) {
        let titleErrors = self.toastEventFlow.clone();
        let retryErrors = titleErrors.clone();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "conversation-title-generation",
                Box::new(move || {
                    Box::pin(async move {
                        match enhanced_ai_service
                            .generateConversationTitle(
                                chat_id.clone(),
                                user_text,
                                attachments
                                    .into_iter()
                                    .map(|attachment| attachment.fileName)
                                    .collect(),
                                Arc::new(move |error| {
                                    retryErrors.set_value(Some(format!("会话标题生成：{error}")));
                                }),
                            )
                            .await
                        {
                            Ok(generated_title) => {
                                let current_title = chat_history_delegate
                                    .chatHistoriesFlow()
                                    .value()
                                    .into_iter()
                                    .find(|history| history.id == chat_id)
                                    .map(|history| history.title);
                                if !generated_title.is_empty()
                                    && current_title.as_deref() == Some(provisional_title.as_str())
                                {
                                    chat_history_delegate.updateChatTitle(chat_id, generated_title);
                                }
                            }
                            Err(error) => {
                                AppLogger::e(
                                    "MessageProcessingDelegate",
                                    &format!("conversation title generation failed: {error}"),
                                );
                                titleErrors.set_value(Some(format!("会话标题生成失败：{error}")));
                            }
                        }
                    })
                }),
            )
            .expect("conversation title generation task must be scheduled by the Host");
    }

    /// Emits a toast message to UI observers.
    #[allow(non_snake_case)]
    pub fn showToast(&mut self, message: String) {
        self.toastEventFlow.set_value(Some(message));
    }

    /// Emits a non-fatal error event and stores it in the local event list.
    #[allow(non_snake_case)]
    pub fn emitNonFatalError(&mut self, message: String) {
        self.nonFatalErrorEvent.push(message.clone());
        self.nonFatalErrorEventFlow.set_value(Some(message));
    }

    /// Returns the observable non-fatal error event flow.
    #[allow(non_snake_case)]
    pub fn nonFatalErrorEventFlow(&self) -> StateFlow<Option<String>> {
        self.nonFatalErrorEventFlow.asStateFlow()
    }

    /// Clears the active toast event.
    #[allow(non_snake_case)]
    pub fn clearToastEvent(&mut self) {
        self.toastEventFlow.set_value(None);
    }

    /// Returns the observable toast event flow.
    #[allow(non_snake_case)]
    pub fn toastEventFlow(&self) -> StateFlow<Option<String>> {
        self.toastEventFlow.asStateFlow()
    }

    /// Builds a compact single-line preview for spoken message output.
    #[allow(non_snake_case)]
    pub fn speechPreview(text: String) -> String {
        text.replace('\n', "\\n")
            .chars()
            .take(AUTO_READ_PREVIEW_MAX)
            .collect()
    }

    /// Maps an optional chat id to the runtime map key used by state flows.
    #[allow(non_snake_case)]
    pub fn chatKey(chatId: Option<String>) -> String {
        chatId.unwrap_or_else(|| "__DEFAULT_CHAT__".to_string())
    }

    /// Emits a scroll-to-bottom event for a chat and records the emission time.
    #[allow(non_snake_case)]
    pub fn tryEmitScrollToBottomThrottled(&mut self, chatId: Option<String>) {
        let key = Self::chatKey(chatId);
        let now = messageTimingNow().startedAtMs as i64;
        updateSnapshot(&self.lastScrollEmitMsByChatKey, |entries| entries.insert(key.clone(), now));
        self.scrollToBottomEvent.push(());
    }

    /// Emits a scroll-to-bottom event regardless of recent scroll emissions.
    #[allow(non_snake_case)]
    pub fn forceEmitScrollToBottom(&mut self, chatId: Option<String>) {
        let key = Self::chatKey(chatId);
        let now = messageTimingNow().startedAtMs as i64;
        updateSnapshot(&self.lastScrollEmitMsByChatKey, |entries| entries.insert(key.clone(), now));
        self.scrollToBottomEvent.push(());
    }

    /// Creates or applies a replayable edit to one chat runtime.
    fn withRuntime<R>(&self, chatId: Option<String>, mut edit: impl FnMut(&mut ChatRuntime) -> R) -> R {
        let key = Self::chatKey(chatId);
        updateSnapshot(&self.chatRuntimes, |runtimes| {
            edit(runtimes.entry(key.clone()).or_insert_with(ChatRuntime::new))
        })
    }

    /// Applies a replayable edit only to an existing runtime.
    fn withExistingRuntime<R>(&self, chatId: Option<String>, mut edit: impl FnMut(&mut ChatRuntime) -> R) -> Option<R> {
        let key = Self::chatKey(chatId);
        updateSnapshot(&self.chatRuntimes, |runtimes| runtimes.get_mut(&key).map(&mut edit))
    }

    /// Reads one runtime without publishing a write.
    fn readRuntime<R>(&self, chatId: Option<String>, read: impl FnOnce(&ChatRuntime) -> R) -> Option<R> {
        let key = Self::chatKey(chatId);
        self.chatRuntimes.load().get(&key).map(read)
    }

    /// Starts a fresh chat turn and returns its chat-scoped ownership token.
    #[allow(non_snake_case)]
    fn beginChatTurn(
        &self,
        chatId: String,
        turnOptions: ChatTurnOptions,
        executionLease: ChatExecutionLease,
    ) -> u64 {
        let now = messageTimingNow().startedAtMs as i64;
        let (turnId, retiredInbox) = self.withRuntime(Some(chatId), |runtime| {
            let previousInbox = runtime.guidanceInbox.take();
            let supportsGuidance = turnOptions.persistTurn
                && !turnOptions.deferSequenceCompletion
                && turnOptions.nativeExecutionId.is_none();
            let (guidanceInbox, retiredInbox) = if supportsGuidance {
                match (turnOptions.continuation.is_some(), previousInbox) {
                    (true, Some(inbox)) if inbox.isAccepting() => (Some(inbox), None),
                    (_, previous) => (Some(ChatGuidanceInbox::default()), previous),
                }
            } else {
                (None, previousInbox)
            };
            runtime.guidanceInbox = guidanceInbox;
            runtime.activeTurnId = runtime.activeTurnId.checked_add(1).expect("chat turn id must not overflow");
            runtime.isCancelling = false;
            runtime.cancellationToken = MessageCancellationToken::default();
            runtime.executionLease = Some(executionLease.clone());
            runtime.currentTurnOptions = turnOptions.clone();
            runtime.requestSentAt = now;
            runtime.requestStartElapsed = now;
            runtime.mossForeground = None;
            runtime.firstResponseElapsed = None;
            runtime.activeStreamingAiMessage = None;
            runtime.responseStream = None;
            (runtime.activeTurnId, retiredInbox)
        });
        if let Some(inbox) = retiredInbox { inbox.closeAndClear(); }
        turnId
    }

    /// Returns the receipt of the currently installed generation.
    fn turnReceipt(&self, chatId: &str) -> Option<Arc<ChatTurnReceiptState>> {
        self.readRuntime(Some(chatId.to_string()), |runtime| runtime.receipt.clone()).flatten()
    }

    /// Captures a timestamp only after reading the actual committed user row.
    fn recordCommittedUser(&self, chatId: &str, turnId: u64, timestamp: i64) {
        if let Some(receipt) = self.turnReceipt(chatId).filter(|receipt| receipt.turnId == turnId) {
            updateSnapshot(&receipt.snapshot, |snapshot| {
                if let MessageSendOutcome::Committed { userMessageTimestamp, .. } = &mut snapshot.result.outcome {
                    *userMessageTimestamp = Some(timestamp);
                }
            });
        }
    }

    /// Captures the exact assistant revision only on a successful persistence path for this generation.
    pub(crate) fn recordCommittedAssistant(&self, chatId: &str, turnId: u64, message: &ChatMessage, variantIndex: i32) {
        if let Some(receipt) = self.turnReceipt(chatId).filter(|receipt| receipt.turnId == turnId) {
            updateSnapshot(&receipt.snapshot, |snapshot| {
                if let MessageSendOutcome::Committed { assistant, .. } = &mut snapshot.result.outcome {
                    *assistant = Some(ChatCommittedMessage { messageTimestamp: message.timestamp, variantIndex });
                }
            });
        }
    }

    /// Completes only the originating receipt with already captured persisted identities.
    fn completeTurnReceipt(&self, chatId: &str, turnId: u64, status: MessageSendStatus, message: Option<&ChatMessage>) {
        if let Some(receipt) = self.turnReceipt(chatId).filter(|receipt| receipt.turnId == turnId) {
            let response = JsOptional::from_nullable_option(message.map(ChatMessage::displayText));
            let receivedAt = messageTimingNow().startedAtMs as i64;
            receipt.deliver(|result| {
                match &mut result.outcome {
                    MessageSendOutcome::Committed { status: current, .. } | MessageSendOutcome::NotPersisted { status: current } => *current = status.clone(),
                    MessageSendOutcome::Blocked { .. } | MessageSendOutcome::Consumed { .. } => unreachable!("Input decisions never own a generation receipt"),
                }
                if matches!(result.outcome, MessageSendOutcome::Committed { userMessageTimestamp: None, assistant: None, .. }) {
                    result.outcome = MessageSendOutcome::NotPersisted { status: status.clone() };
                }
                result.aiResponse = response.clone();
                result.receivedAt = JsOptional::Value(receivedAt);
                Ok(result.clone())
            });
        }
    }

    /// Reads only the named native execution's committed receipt, including after failure.
    pub(crate) fn nativeCommittedTurnReceipt(&self, chatId: &str, executionId: &str) -> Result<Option<MessageSendResultData>, String> {
        Ok(self.turnReceipt(chatId)
            .filter(|receipt| receipt.nativeExecutionId.as_deref() == Some(executionId))
            .map(|receipt| receipt.snapshot.load().result.clone()))
    }

    /// Propagates an execution or persistence failure to its waiting send.
    pub(crate) fn failTurnReceipt(&self, chatId: &str, error: String) {
        if let Some(receipt) = self.turnReceipt(chatId) {
            receipt.deliver(|_| Err(error.clone()));
        }
    }

    /// Settles cancellation only after Core commits its explicit partial output or confirms that no output is kept.
    pub(crate) fn completeCancelledTurnReceipt(&self, chatId: &str, message: Option<&ChatMessage>) {
        let turnId = self.turnReceipt(chatId).map(|receipt| receipt.turnId);
        if let Some(turnId) = turnId {
            if let Some(message) = message { self.recordCommittedAssistant(chatId, turnId, message, message.selectedVariantIndex); }
            self.completeTurnReceipt(chatId, turnId, MessageSendStatus::Cancelled, message);
        }
    }

    /// Reports whether an asynchronous action still owns the current chat turn.
    #[allow(non_snake_case)]
    pub(crate) fn isCurrentChatTurn(&self, chatId: &str, turnId: u64) -> bool {
        self.readRuntime(Some(chatId.to_string()), |runtime| {
            runtime.activeTurnId == turnId && !runtime.isCancelling
        })
        .unwrap_or(false)
    }

    /// Called with the admission guard. Only a live native foreground can
    /// transfer ownership. Earlier tool results stay on the executing node.
    pub(crate) fn yieldMossForeground(&mut self, history: &mut ChatHistoryDelegate) -> Result<(), String> {
        let Some(snapshot) = self.readRuntime(Some(MOSS_CHAT_ID.into()), Clone::clone) else {
            return Ok(());
        };
        let Some(lease) = snapshot.executionLease.as_ref() else { return Ok(()) };
        let turn = snapshot.mossForeground.as_ref().ok_or("当前操作正在提交，请在完成后重试。")?;
        if snapshot.isCancelling { return Err("上一轮正在取消。".into()); }
        let mut message = snapshot.activeStreamingAiMessage.clone().ok_or("上一轮正在准备发送。")?;
        let inbox = snapshot.guidanceInbox.as_ref().ok_or("当前消息需要先完成引导。")?;

        // The admission guard serializes handoff with completion. Snapshot
        // updates can retry, so commit the task and deliver its receipt outside.
        turn.detach(inbox, lease)?;
        let released = self.withExistingRuntime(Some(MOSS_CHAT_ID.into()), |runtime| {
            if runtime.activeTurnId != snapshot.activeTurnId { return None; }
            runtime.activeTurnId = runtime.activeTurnId.checked_add(1).expect("chat turn id must not overflow");
            runtime.executionLease = None;
            runtime.activeStreamingAiMessage = None;
            runtime.responseStream = None;
            runtime.enhancedAiService = None;
            runtime.mossForeground = None;
            runtime.workspaceToolHook = None;
            runtime.guidanceInbox = None;
            Some(runtime.receipt.take())
        }).flatten();
        let Some(receipt) = released else { return Ok(()) };
        message.contentStream = None;
        message.replace_with_markdown("已转入后台，正在等待当前步骤结束。".into());
        message.pluginExtensions.insert("host.moss.receipt".into(), turn.receipt("running"));
        if let Some(info) = message.pluginExtensions.get_mut("host.moss.turn") {
            info["status"] = "settling".into();
        }
        self.finishChatExecution(MOSS_CHAT_ID.into(), InputProcessingState::Completed);
        let committed = history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), message.clone(), None);
        if let Some(receipt) = receipt {
            receipt.deliver(|result| {
                if let Err(error) = &committed { return Err(error.to_string()); }
                result.aiResponse = JsOptional::Value(message.displayText());
                if let MessageSendOutcome::Committed { assistant, .. } = &mut result.outcome {
                    *assistant = Some(ChatCommittedMessage { messageTimestamp: message.timestamp, variantIndex: 0 });
                }
                Ok(result.clone())
            });
        }
        committed?;
        Ok(())
    }

    /// Ends source execution after its final segment is committed, before route compaction acquires ownership.
    #[allow(non_snake_case)]
    pub(crate) fn releaseExecutionForRoute(&self, chatId: &str, turnId: u64) -> bool {
        let lease = self.withExistingRuntime(Some(chatId.to_string()), |runtime| {
            if runtime.activeTurnId != turnId || runtime.isCancelling { return None; }
            runtime.executionLease.take()
        }).flatten();
        let Some(lease) = lease else { return false; };
        lease.release().expect("Route handoff must release source execution");
        true
    }

    /// Clears one turn's runtime state without touching a newer turn for the chat.
    #[allow(non_snake_case)]
    fn cleanupRuntimeAfterTurn(&mut self, chatId: String, turnId: u64) -> bool {
        let resources = self.withExistingRuntime(Some(chatId), |runtime| {
            if runtime.activeTurnId != turnId || runtime.isCancelling { return None; }
            let resources = runtime.takeTurnResources();
            runtime.mossForeground = None;
            runtime.sendJob = None;
            runtime.streamCollectionJob = None;
            runtime.stateCollectionJob = None;
            runtime.activeStreamingAiMessage = None;
            Some(resources)
        }).flatten();
        let Some(resources) = resources else { return false; };
        resources.close();
        true
    }

    /// Publishes terminal state only while the originating turn remains current.
    #[allow(non_snake_case)]
    fn finishChatExecutionForTurn(
        &mut self,
        chatId: String,
        turnId: u64,
        terminalState: InputProcessingState,
    ) -> bool {
        if !self.isCurrentChatTurn(&chatId, turnId) {
            return false;
        }
        self.finishChatExecution(chatId, terminalState);
        true
    }

    /// Publishes summary UI after a reply stream has finished for the same turn.
    #[allow(non_snake_case)]
    fn finishChatExecutionWithSummaryForTurn(&mut self, chatId: String, turnId: u64) -> bool {
        let resources = self.withExistingRuntime(Some(chatId.clone()), |runtime| {
            if runtime.activeTurnId != turnId || runtime.isCancelling { return None; }
            let lease = runtime.executionLease.take();
            Some(TurnResources {
                inbox: runtime.guidanceInbox.take(), hook: None,
                lease: lease.filter(|_| !runtime.currentTurnOptions.deferSequenceCompletion),
            })
        }).flatten();
        let Some(resources) = resources else { return false; };
        resources.close();
        self.updateChatExecutionState(chatId, |state| {
            state.isLoading = false;
            state.inputProcessingState = InputProcessingState::Summarizing {
                message: "message_summarizing".to_string(),
            };
        });
        true
    }

    /// Exposes the current revision's display stream without copying the growing response.
    #[allow(non_snake_case)]
    pub(crate) fn activeDisplayStream(
        &self,
        chatId: String,
    ) -> Option<(i64, i32, CoreStream<MarkdownStreamEvent>)> {
        self.readRuntime(Some(chatId), |runtime| {
            let message = runtime.activeStreamingAiMessage.as_ref()?;
            if runtime.isCancelling || !runtime.currentTurnOptions.persistTurn || message.completedAt > 0 {
                return None;
            }
            Some((message.timestamp, message.selectedVariantIndex, message.contentStream.clone()?))
        }).flatten()
    }

    /// Clones the active provider response stream for internal runtime coordination.
    #[allow(non_snake_case)]
    pub(crate) fn activeResponseStreamForChat(
        &self,
        chatId: String,
    ) -> Option<SharedAiResponseStream> {
        self.readRuntime(Some(chatId), |runtime| runtime.responseStream.clone())
            .flatten()
    }

    /// Initializes accounting before publishing chat state; entries live as long as that state.
    #[allow(non_snake_case)]
    fn initializeCurrentTurnToolInvocationCount(&mut self, chatId: &str) {
        self.currentTurnToolInvocationCountByChatIdFlow
            .update(|counts| { counts.entry(chatId.to_string()).or_insert(0); });
        self.currentTurnToolInvocationCountByChatId = self.currentTurnToolInvocationCountByChatIdFlow.value();
    }

    /// Dispatches a ToolPkg chat runtime state change with active-chat statistics.
    #[allow(non_snake_case)]
    fn dispatchToolPkgChatRuntimeStateChange(&self, chatId: &str, state: &InputProcessingState) {
        let executionStates = self.executionStateByChatIdFlow.value();
        let counts = self.currentTurnToolInvocationCountByChatIdFlow.value();
        let statistics = collectToolPkgChatRuntimeStatistics(chatId, &executionStates, &counts);
        if let Some(handler) = &self.toolPkgHandler {
            crate::plugins::toolpkg::ToolPkgChatRuntimeHookBridge::ToolPkgChatRuntimeHookBridge::dispatchStateChanged(
                handler,
                chatId,
                state,
                statistics.activeChatIds,
                statistics.currentTurnToolInvocationCount,
                statistics.activeConversationCount,
                statistics.currentSessionToolCount,
                executionStates.get(chatId).map_or(0, |execution| execution.currentRound),
                executionStates.get(chatId).and_then(|execution| execution.taskTitle.clone()),
            );
        }
    }

    /// Updates one chat's observable logical execution state in a single publication.
    #[allow(non_snake_case)]
    fn updateChatExecutionState(
        &mut self,
        chatId: String,
        mut update: impl FnMut(&mut ChatExecutionState),
    ) {
        let key = Self::chatKey(Some(chatId.clone()));
        self.initializeCurrentTurnToolInvocationCount(&chatId);
        let mut changedState = ChatExecutionState::idle();
        self.executionStateByChatIdFlow.update(|states| {
            let state = states
                .entry(key.clone())
                .or_insert_with(ChatExecutionState::idle);
            update(state);
            changedState = state.clone();
        });
        self.dispatchToolPkgChatRuntimeStateChange(&chatId, &changedState.inputProcessingState);
        self.publishWorkState(&chatId, &changedState.inputProcessingState);
        if !changedState.isProcessing() {
            if let Some(queues) = self.pendingQueueStore.upgrade() {
                queues.schedule(&chatId);
            }
        }
    }

    /// Seeds logical lifecycle state for tests that supply their own execution resources.
    #[cfg(test)]
    pub(crate) fn setChatExecutionStateForTest(&mut self, chatId: String, state: ChatExecutionState) {
        self.updateChatExecutionState(chatId, |execution| *execution = state.clone());
    }

    /// Identifies provider completion events that must wait for execution and summary cleanup.
    #[allow(non_snake_case)]
    fn isProviderCompletionState(state: &InputProcessingState) -> bool {
        matches!(
            state,
            InputProcessingState::Idle | InputProcessingState::Completed
        )
    }

    /// Updates the observable input-processing state for a chat.
    #[allow(non_snake_case)]
    pub fn setChatInputProcessingState(
        &mut self,
        chatId: Option<String>,
        state: InputProcessingState,
    ) {
        self.applyChatInputProcessingState(chatId, state, None);
    }

    fn applyChatInputProcessingState(
        &mut self, chatId: Option<String>, state: InputProcessingState, currentRound: Option<i32>,
    ) {
        if let Some(chatId) = chatId.as_ref() {
            if self.isChatLoading(chatId.clone())
                && Self::isProviderCompletionState(&state)
            {
                return;
            }
            let suppressIdleCompleted = self
                .suppressIdleCompletedStateByChatId
                .load()
                .contains_key(chatId);
            if suppressIdleCompleted && Self::isProviderCompletionState(&state) {
                return;
            }
        }
        if !matches!(
            state,
            InputProcessingState::ExecutingTool { .. } | InputProcessingState::Summarizing { .. }
        ) {
            ToolProgressBus::clear();
        }
        let key = Self::chatKey(chatId);
        self.updateChatExecutionState(key, |execution| {
            execution.inputProcessingState = state.clone();
            if let Some(round) = currentRound { execution.currentRound = round; }
        });
    }

    /// Publishes processing changes to the exact work item owned by this runtime.
    fn publishWorkState(&self, chatId: &str, state: &InputProcessingState) {
        let workId = self.readRuntime(Some(chatId.to_string()), |runtime| runtime.workId.clone()).flatten();
        if let Some(workId) = workId {
            crate::services::WorkActivityService::updateWork(&workId, state);
        }
    }

    /// Enables or clears suppression of idle/completed UI state for one chat.
    #[allow(non_snake_case)]
    pub fn setSuppressIdleCompletedStateForChat(&mut self, chatId: String, suppress: bool) {
        updateSnapshot(&self.suppressIdleCompletedStateByChatId, |states| {
            if suppress {
                states.insert(chatId.clone(), true);
            } else {
                states.remove(&chatId);
            }
        });
    }

    /// Marks whether a send-triggered summary is pending for one chat.
    #[allow(non_snake_case)]
    pub fn setPendingAsyncSummaryUiForChat(&mut self, chatId: String, pending: bool) {
        updateSnapshot(&self.pendingAsyncSummaryUiByChatId, |states| {
            if pending {
                states.insert(chatId.clone(), true);
            } else {
                states.remove(&chatId);
            }
        });
    }

    /// Reports whether post-response summary UI is active for one chat.
    #[allow(non_snake_case)]
    fn hasPendingAsyncSummaryUiForChat(&self, chatId: &str) -> bool {
        self.pendingAsyncSummaryUiByChatId
            .load()
            .contains_key(chatId)
    }

    /// Registers one summary task without replacing an active operation for the same chat.
    pub(crate) fn registerSummaryTask(
        &self,
        chatId: String,
        task: ChatSummaryTask,
    ) -> Result<(), String> {
        self.summaryTasksByChatId.register(chatId, task)
    }

    /// Reserves the chat or returns the already registered summary atomically.
    pub(crate) fn registerSummaryTaskOrGet(
        &self,
        chatId: String,
        task: ChatSummaryTask,
    ) -> Result<(), ChatSummaryTask> {
        self.summaryTasksByChatId.registerOrGet(chatId, task)
    }

    /// Reads the actual summary operation shared by every clone serving this chat.
    pub(crate) fn summaryTaskForChat(&self, chatId: &str) -> Option<ChatSummaryTask> {
        self.summaryTasksByChatId.get(chatId)
    }

    /// Aborts selected host-owned summaries without cancelling another chat's provider stream.
    pub(crate) fn cancelSummaryTasks(&self, chatId: Option<&str>) {
        self.summaryTasksByChatId.cancel(chatId);
    }

    /// Clears the finishing summary's UI before allowing another task to claim the chat.
    pub(crate) fn finishSummaryTask(&mut self, chatId: &str, taskId: &Arc<()>) {
        let ownsTask = self
            .summaryTasksByChatId
            .get(chatId)
            .is_some_and(|task| Arc::ptr_eq(&task.taskId, taskId));
        if !ownsTask {
            return;
        }
        self.setPendingAsyncSummaryUiForChat(chatId.to_string(), false);
        self.setSuppressIdleCompletedStateForChat(chatId.to_string(), false);
        let summarizing = self
            .executionStateByChatIdFlow
            .value()
            .get(chatId)
            .is_some_and(|state| {
                matches!(
                    state.inputProcessingState,
                    InputProcessingState::Summarizing { .. }
                )
            });
        if summarizing {
            self.setInputProcessingStateForChat(chatId.to_string(), InputProcessingState::Idle);
        }
        self.summaryTasksByChatId.finish(chatId, taskId);
    }
    /// Updates input-processing state for a concrete chat id.
    #[allow(non_snake_case)]
    pub fn setInputProcessingStateForChat(&mut self, chatId: String, state: InputProcessingState) {
        self.setChatInputProcessingState(Some(chatId), state);
    }

    /// Publishes provider state only while it belongs to the active chat turn.
    #[allow(non_snake_case)]
    fn setInputProcessingStateForChatIfCurrent(
        &mut self,
        chatId: String,
        turnId: u64,
        state: InputProcessingState,
        currentRound: i32,
    ) {
        if self.isCurrentChatTurn(&chatId, turnId) {
            self.applyChatInputProcessingState(Some(chatId), state, Some(currentRound));
        }
    }

    /// Publishes a new chat generation and retires the work it superseded.
    #[allow(non_snake_case)]
    fn startChatExecution(
        &mut self,
        chatId: String,
        activationChatId: String,
        title: String,
    ) -> crate::services::WorkActivityService::WorkRequestGuard {
        let workId = uuid::Uuid::new_v4().to_string();
        let (turnId, startedAtMillis, previousWorkId) =
            self.withRuntime(Some(chatId.clone()), |runtime| {
                let previousWorkId = runtime.workId.replace(workId.clone());
                (runtime.activeTurnId, runtime.requestSentAt, previousWorkId)
            });
        crate::services::WorkActivityService::beginWork(
            workId.clone(),
            chatId.clone(),
            activationChatId,
            title.clone(),
            turnId,
            startedAtMillis,
            self.clone_for_core(),
            previousWorkId.as_deref(),
        );
        ToolProgressBus::clear();
        self.updateChatExecutionState(chatId.clone(), |state| {
            state.isLoading = true;
            state.currentRound = 0;
            state.taskTitle = Some(title.clone());
            state.inputProcessingState = InputProcessingState::Processing {
                message: "message_processing".to_string(),
            };
        });
        if let Some(queues) = self.pendingQueueStore.upgrade() {
            queues.turnStarted(&chatId);
        }
        crate::services::WorkActivityService::WorkRequestGuard::new(workId)
    }

    /// Publishes the terminal state of one logical chat execution atomically.
    #[allow(non_snake_case)]
    pub fn finishChatExecution(&mut self, chatId: String, terminalState: InputProcessingState) {
        if let InputProcessingState::Error { message } = &terminalState {
            self.failTurnReceipt(&chatId, message.clone());
        }
        debug_assert!(matches!(
            &terminalState,
            InputProcessingState::Idle
                | InputProcessingState::Completed
                | InputProcessingState::Error { .. }
        ));
        let resources = self.withExistingRuntime(Some(chatId.clone()), |runtime| {
            let resources = runtime.takeTurnResources();
            runtime.sendJob = None;
            runtime.responseStream = None;
            runtime.enhancedAiService = None;
            runtime.streamCollectionJob = None;
            runtime.stateCollectionJob = None;
            runtime.activeStreamingAiMessage = None;
            runtime.mossForeground = None;
            resources
        });
        if let Some(resources) = resources { resources.close(); }
        ToolProgressBus::clear();
        self.updateChatExecutionState(chatId, |state| {
            state.isLoading = false;
            state.inputProcessingState = terminalState.clone();
        });
    }

    /// Builds model-ready user message content with attachments, workspace, and reply context.
    #[allow(non_snake_case)]
    pub async fn buildUserMessageContentForSend(
        &self,
        request: BuildUserMessageContentForSendRequest,
    ) -> Result<String, operit_providers::chat::llmprovider::AIService::AiServiceError> {
        // Only attachment tags consume the node identity and direct media
        // capabilities. Plain Moss text uses the native conversation pipeline.
        let (localNodeId, enableDirectImageProcessing, enableDirectAudioProcessing, enableDirectVideoProcessing) =
            if request.chatId == operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID
                && request.attachments.is_empty() {
                (None, false, false, false)
            } else {
                let binding = &request.modelBinding;
                let start = messageTimingNow();
                let config = self.modelConfigManager
                    .getResolvedModelConfig(&binding.providerId, &binding.modelId)
                    .map_err(|error| operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed(
                        error.to_string(),
                    ))?;
                logMessageTiming("delegate.loadModelConfig", start,
                    Some(format!("chatId={}, modelId={}", request.chatId, binding.modelId)));
                let local = operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(
                    self.functionalConfigManager.storageHost(),
                ).identity().ok().map(|identity| identity.nodeId);
                let media = &config.capabilities;
                (local, media.directImage, media.directAudio, media.directVideo)
            };

        let buildUserMessageStartTime = messageTimingNow();
        let finalMessageContent =
            AIMessageManager::buildUserMessageContent(BuildUserMessageContentRequest {
                localNodeId,
                messageText: request.messageText,
                proxySenderName: request.proxySenderNameOverride,
                attachments: request.attachments,
                filesystem: self.filesystem.clone(),
                workspacePath: request.workspacePath,
                replyToMessage: request.replyToMessage,
                enableDirectImageProcessing,
                enableDirectAudioProcessing,
                enableDirectVideoProcessing,
                chatId: Some(request.chatId.clone()),
                participantId: Some(request.participantId),
                promptHooks: self.promptHooks.clone(),
            })
            .await?;
        logMessageTiming(
            "delegate.buildUserMessageContent",
            buildUserMessageStartTime,
            Some(format!(
                "chatId={}, finalLength={}",
                request.chatId,
                finalMessageContent.len()
            )),
        );
        Ok(finalMessageContent)
    }

    /// Commits guidance after its preceding AI segment and returns the continuation source.
    #[allow(clippy::too_many_arguments)]
    async fn commitGuidanceMessages(
        &self,
        chatId: &str,
        turnId: u64,
        inbox: &ChatGuidanceInbox,
        history: &mut ChatHistoryDelegate,
        executionLease: &ChatExecutionLease,
        configuration: &ChatConfigurationResult,
        workspacePath: Option<String>,
    ) -> Result<Option<i64>, String> {
        let mut pending = inbox.drainOrClose();
        if pending.is_empty() {
            return Ok(None);
        }
        let mut latestTimestamp = None;
        loop {
            for guidance in pending.drain(..) {
                if !self.isCurrentChatTurn(chatId, turnId) {
                    return Ok(None);
                }
                let content = self
                    .buildUserMessageContentForSend(BuildUserMessageContentForSendRequest {
                        messageText: guidance.text,
                        proxySenderNameOverride: None,
                        attachments: guidance.attachments,
                        workspacePath: workspacePath.clone(),
                        replyToMessage: None,
                        chatId: chatId.to_string(),
                        participantId: configuration.profile.id.clone(),
                        modelBinding: configuration.profile.modelBinding.clone(),
                    })
                    .await
                    .map_err(|error| error.to_string())?;
                if !self.isCurrentChatTurn(chatId, turnId) {
                    return Ok(None);
                }
                let mut message = ChatMessage {
                    sender: "user".to_string(),
                    parts: vec![MessagePart::markdown("part-0".to_string(), 0, content)],
                    roleName: "user".to_string(),
                    ..ChatMessage::new("user".to_string())
                };
                executionLease
                    .protectRevision(message.timestamp, 0)
                    .map_err(|error| error.to_string())?;
                AIMessageManager::applyConfigurationIdentity(&mut message, configuration);
                let committed = history.commitUserMessage(chatId, message)?;
                latestTimestamp = Some(committed.timestamp);
            }
            pending = inbox.drainPending();
            if pending.is_empty() {
                break;
            }
        }
        Ok(latestTimestamp)
    }

    /// Runs an action while attaching timing metrics to the current turn.
    #[allow(non_snake_case)]
    pub fn withTurnMetrics(
        mut aiMessage: ChatMessage,
        requestSentAt: i64,
        requestStartElapsed: i64,
        firstResponseElapsed: Option<i64>,
        completedElapsed: i64,
    ) -> ChatMessage {
        aiMessage.sentAt = requestSentAt;
        aiMessage.waitDurationMs = firstResponseElapsed
            .map(|first| first - requestStartElapsed)
            .unwrap_or(0);
        aiMessage.outputDurationMs = firstResponseElapsed
            .map(|first| completedElapsed - first)
            .unwrap_or(0);
        aiMessage.completedAt = completedElapsed;
        aiMessage
    }

    /// Reads the latest cancellation snapshot for a chat's active turn.
    #[allow(non_snake_case)]
    pub fn readCurrentTurnCancellationSnapshot(
        &self,
        chatId: String,
    ) -> Option<TurnCancellationSnapshot> {
        self.readRuntime(Some(chatId.clone()), |runtime| TurnCancellationSnapshot {
            chatId,
            turnId: runtime.activeTurnId,
            aiMessage: runtime.activeStreamingAiMessage.clone(),
            partialParts: runtime
                .responseStream
                .as_ref()
                .map(|stream| stream.current_parts())
                .unwrap_or_default(),
            turnOptions: runtime.currentTurnOptions.clone(),
            tokenSnapshot: runtime.tokenUsage.snapshot(),
        })
    }

    /// Removes and returns the active streaming AI message for a chat.
    #[allow(non_snake_case)]
    pub fn detachStreamingAiMessage(&mut self, chatId: String) -> Option<ChatMessage> {
        self.readCurrentTurnCancellationSnapshot(chatId)?.intoPartialMessage()
    }

    /// Matches only an admitted native execution while it owns the actual current streaming runtime.
    pub(crate) fn isNativeExecutionActive(&self, chatId: &str, executionId: &str) -> bool {
        match self.readRuntime(Some(chatId.to_string()), |runtime| {
            self.isChatLoading(chatId.to_string()) && !runtime.isCancelling
                && runtime.currentTurnOptions.nativeExecutionId.as_deref() == Some(executionId)
        }) { Some(active) => active, None => false }
    }

    /// Cancels an active message turn and optionally keeps partial response content.
    #[allow(non_snake_case)]
    pub fn cancelMessageInternal(
        &mut self,
        chatId: String,
        keepPartialResponse: bool,
    ) -> impl std::future::Future<Output = Result<Option<ChatMessage>, String>> + 'static {
        self.cancelMessageInternalForTurn(chatId, keepPartialResponse, None, std::convert::identity)
    }

    /// Cancels only the execution reserved by an exact background-work action.
    pub(crate) async fn cancelWorkGeneration(&mut self, chatId: String, turnId: u64) -> Result<(), String> {
        self.cancelMessageInternalForTurn(chatId, true, Some(turnId), std::convert::identity).await.map(|_| ())
    }

    /// Reserves cancellation and validates optional generation ownership under one runtime lock.
    fn cancelMessageInternalForTurn(
        &mut self, chatId: String, keepPartialResponse: bool, expectedTurnId: Option<u64>,
        settleCancellation: impl FnOnce(Result<Option<ChatMessage>, String>) -> Result<Option<ChatMessage>, String> + 'static,
    ) -> impl std::future::Future<Output = Result<Option<ChatMessage>, String>> + 'static {
        if expectedTurnId.is_none() { self.cancelSummaryTasks(Some(&chatId)); }
        let cancellation = self.withExistingRuntime(Some(chatId.clone()), |runtime| {
            runtime.reserveCancellationState(expectedTurnId, self.isChatProcessing(&chatId)).map(|reservation|
                reservation.map(|(cancelled, cancelling)| (cancelled, cancelling,
                    runtime.responseStream.clone(), runtime.enhancedAiService.take(), runtime.workspaceToolHook.take(),
                    runtime.cancellationToken.clone(), runtime.guidanceInbox.take())))
        });
        if let Some(Ok(Some((_, _, _, _, _, token, inbox)))) = &cancellation {
            token.cancel();
            if let Some(inbox) = inbox { inbox.closeAndClear(); }
        }
        let mut delegate = self.clone_for_core();
        async move {
            let Some(reservation) = cancellation else {
                if expectedTurnId.is_some() { return Err("Work runtime no longer exists".to_string()); }
                return Ok(None);
            };
            let Some((cancelledTurnId, cancellationTurnId, responseStream, service, workspaceToolHook, _, _)) = reservation? else { return Ok(None); };
            if expectedTurnId.is_some() { delegate.cancelSummaryTasks(Some(&chatId)); }
            // The turn owns cancellation even before a send registers or after its stream closes.
            let usageResult = match service {
                Some(mut service) => service.cancelConversation().await,
                None => Ok(()),
            };
            if let Some(registration) = workspaceToolHook { registration.close(); }
            let ownsCancellation = delegate.readRuntime(Some(chatId.clone()), |runtime| {
                runtime.activeTurnId == cancellationTurnId && runtime.isCancelling
            }).unwrap_or(false);
            if !ownsCancellation {
                return usageResult.map(|()| None).map_err(|error| error.to_string());
            }
            let partialMessage = keepPartialResponse
                .then(|| delegate.detachStreamingAiMessage(chatId.clone()))
                .flatten();
            if let Some(responseStream) = responseStream {
                responseStream.close();
            }
            // Commit partial output and settle its receipt before admitting another turn.
            // Duplicate cancellation reservations never reach this callback.
            let result = settleCancellation(usageResult.map(|()| partialMessage).map_err(|error| error.to_string()));
            let cancelled = delegate
                .withExistingRuntime(Some(chatId.clone()), |runtime| {
                    if runtime.activeTurnId != cancellationTurnId || !runtime.isCancelling {
                        return None;
                    }
                    let resources = runtime.takeTurnResources();
                    runtime.responseStream = None;
                    runtime.sendJob = None;
                    runtime.streamCollectionJob = None;
                    runtime.stateCollectionJob = None;
                    if let Some(turn) = runtime.mossForeground.take() {
                        if result.is_ok() { turn.done(); }
                    }
                    runtime.currentTurnOptions = ChatTurnOptions::default();
                    runtime.requestSentAt = 0;
                    runtime.requestStartElapsed = 0;
                    runtime.firstResponseElapsed = None;
                    runtime.isCancelling = false;
                    Some(resources)
                })
                .flatten();
            if let Some(resources) = cancelled {
                resources.close();
                AppLogger::v_with_level(
                    "ResponseExecutionTrace",
                    &format!("response_cancelled chatId={} turnId={}", chatId, cancelledTurnId),
                    operit_util::AppLogger::VERBOSE_LEVEL_2,
                );
                delegate.finishChatExecution(chatId, InputProcessingState::Idle);
            }
            result
        }
    }

    /// Settles the cancelled turn's partial output and receipt before releasing its execution ownership.
    #[allow(non_snake_case)]
    pub fn cancelMessage(
        &mut self, chatId: String,
        settleCancellation: impl FnOnce(Result<Option<ChatMessage>, String>) -> Result<Option<ChatMessage>, String> + 'static,
    ) -> impl std::future::Future<Output = Result<Option<ChatMessage>, String>> + 'static {
        self.cancelMessageInternalForTurn(chatId, true, None, settleCancellation)
    }

    /// Cancels an active message turn before destructive history mutation.
    #[allow(non_snake_case)]
    pub async fn cancelMessageForDestructiveMutation(&mut self, chatId: String) -> Result<(), String> {
        let processing = self.clone_for_core();
        self.cancelMessageInternalForTurn(chatId.clone(), false, None, move |result| {
            match &result {
                Ok(_) => processing.completeCancelledTurnReceipt(&chatId, None),
                Err(error) => processing.failTurnReceipt(&chatId, error.clone()),
            }
            result
        }).await.map(|_| ())
    }

    /// Returns the observable set of chat ids with active streaming turns.
    pub fn activeStreamingChatIdsFlow(&self) -> StateFlow<HashSet<String>> {
        self.executionStateByChatIdFlow.asStateFlow().map(|states| {
            states
                .into_iter()
                .filter_map(|(chatId, state)| {
                    (chatId != "__DEFAULT_CHAT__" && state.isLoading).then_some(chatId)
                })
                .collect()
        })
    }

    /// Returns the observable input-processing state map.
    pub fn inputProcessingStateByChatIdFlow(
        &self,
    ) -> StateFlow<HashMap<String, InputProcessingState>> {
        self.executionStateByChatIdFlow.asStateFlow().map(|states| {
            states
                .into_iter()
                .map(|(chatId, state)| (chatId, state.inputProcessingState))
                .collect()
        })
    }

    /// Returns the observable logical execution state map.
    #[allow(non_snake_case)]
    pub fn executionStateByChatIdFlow(&self) -> StateFlow<HashMap<String, ChatExecutionState>> {
        self.executionStateByChatIdFlow.asStateFlow()
    }

    /// Returns the observable turn-completion counter map.
    pub fn turnCompleteCounterByChatIdFlow(&self) -> StateFlow<HashMap<String, i64>> {
        self.turnCompleteCounterByChatIdFlow.asStateFlow()
    }

    /// Returns the observable current-turn tool invocation count map.
    pub fn currentTurnToolInvocationCountByChatIdFlow(&self) -> StateFlow<HashMap<String, i32>> {
        self.currentTurnToolInvocationCountByChatIdFlow
            .asStateFlow()
    }

    /// Emits a scroll-to-bottom event for the default chat target.
    #[allow(non_snake_case)]
    pub fn scrollToBottom(&mut self) {
        self.forceEmitScrollToBottom(None);
    }

    /// Returns the completion counter for one chat.
    #[allow(non_snake_case)]
    pub fn getTurnCompleteCounter(&self, chatId: String) -> i64 {
        *self
            .turnCompleteCounterByChatIdFlow
            .value()
            .get(&chatId)
            .unwrap_or(&0)
    }

    /// Reads streaming activity from the authoritative logical execution state.
    #[allow(non_snake_case)]
    pub fn isChatLoading(&self, chatId: String) -> bool {
        self.executionStateByChatIdFlow
            .value()
            .get(&chatId)
            .is_some_and(|state| state.isLoading)
    }

    /// Reads chat occupancy from the same state used by observable lifecycle projections.
    pub fn isChatProcessing(&self, chatId: &str) -> bool {
        self.executionStateByChatIdFlow
            .value()
            .get(chatId)
            .is_some_and(ChatExecutionState::isProcessing)
    }

    /// Adds guidance to the exact active turn without cancelling or starting a send.
    #[allow(non_snake_case)]
    pub fn steerMessage(&self, chatId: &str, messageText: &str, attachments: &[AttachmentInfo]) -> Result<(), String> {
        self.readRuntime(Some(chatId.to_owned()), |runtime| {
            if !self.isChatLoading(chatId.to_owned()) || runtime.isCancelling {
                return Err("The current chat turn is no longer running".to_string());
            }
            let inbox = runtime.guidanceInbox.as_ref().ok_or_else(|| {
                "The current chat turn does not accept guidance".to_string()
            })?;
            inbox.enqueue(messageText, attachments)
        })
        .unwrap_or_else(|| Err("The current chat turn is no longer running".to_string()))
    }

    /// Installs the callback used to speak assistant messages.
    #[allow(non_snake_case)]
    pub fn setSpeakMessageHandler(&mut self, handler: fn(String, bool)) {
        self.speakMessageHandler = Some(handler);
    }

    /// Starts a fresh turn's accounting without removing another chat's retained count.
    #[allow(non_snake_case)]
    pub fn resetCurrentTurnToolInvocationCount(&mut self, chatId: String) {
        self.currentTurnToolInvocationCountByChatIdFlow
            .update(|counts| { counts.insert(chatId.clone(), 0); });
        self.currentTurnToolInvocationCountByChatId = self.currentTurnToolInvocationCountByChatIdFlow.value();
    }

    /// Increments current-turn tool invocation count for one chat.
    #[allow(non_snake_case)]
    pub fn incrementCurrentTurnToolInvocationCount(&mut self, chatId: String) {
        self.currentTurnToolInvocationCountByChatIdFlow
            .update(|counts| {
                *counts.get_mut(&chatId)
                    .expect("tool invocation count must be initialized before incrementing") += 1;
            });
        self.currentTurnToolInvocationCountByChatId = self.currentTurnToolInvocationCountByChatIdFlow.value();
    }

    /// Sends a user message, streams the AI response, persists history, and updates UI state.
    #[allow(non_snake_case)]
    pub async fn sendUserMessage(
        &mut self,
        request: SendUserMessageProcessingRequest<'_>,
    ) -> Result<
        SendUserMessageProcessingResult,
        operit_providers::chat::llmprovider::AIService::AiServiceError,
    > {
        let mut executionGuard = request.executionLease.requestGuard();
        if request.turnOptions.deferSequenceCompletion {
            executionGuard.handoff();
        }
        let chatId = request.chatId.clone();
        let configuration = request.chatConfiguration.clone();
        configuration.validate().map_err(
            operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed,
        )?;
        let originalMessageText = request.messageText.trim().to_string();
        ChainLogger::verbose_with_level(
            SEND_CHAIN,
            "send.processing.start",
            &[
                ("chatId", chatId.clone()),
                ("messageChars", ChainLogger::lenField(&originalMessageText)),
                ("attachments", request.attachments.len().to_string()),
                (
                    "suppressUserMessage",
                    ChainLogger::boolField(request.suppressUserMessageInHistory),
                ),

            ],
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        self.resetCurrentTurnToolInvocationCount(chatId.clone());
        let histories = request.chatHistoryDelegate.chatHistoriesFlow().value();
        let findHistory = |id: &str| histories.iter().find(|history| history.id == id)
            .ok_or_else(|| operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed(
                format!("Work conversation metadata is missing: {id}")));
        let execution = findHistory(&chatId)?;
        let presentation = match &request.turnOptions.workParentChatId {
            None => execution,
            Some(id) if execution.parentChatId.as_ref() == Some(id) => findHistory(id)?,
            Some(_) => return Err(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed(
                "Work presentation requires the execution chat's actual parent".to_string())),
        };
        let workTitle = &presentation.title;
        let workTitle = format!("{} · {}", workTitle,
            originalMessageText.chars().map(|character| if character.is_control() { ' ' } else { character }).take(80).collect::<String>());
        let turnId = self.beginChatTurn(
            chatId.clone(),
            request.turnOptions.clone(),
            request.executionLease.clone(),
        );
        let guidanceInbox = self
            .readRuntime(Some(chatId.clone()), |runtime| runtime.guidanceInbox.clone())
            .flatten();
        let (receiptSender, receiptReceiver) = mpsc::unbounded_channel();
        let sentAt = self.readRuntime(Some(chatId.clone()), |runtime| {
            (runtime.activeTurnId == turnId && !runtime.isCancelling).then_some(runtime.requestSentAt)
        }).flatten()
            .ok_or(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestCancelled)?;
        let receipt = Arc::new(ChatTurnReceiptState::new(
            turnId, request.turnOptions.nativeExecutionId.clone(), receiptSender,
                MessageSendResultData {
                    chatId: chatId.clone(), message: request.messageText.clone(),
                    aiResponse: JsOptional::Null, receivedAt: JsOptional::Null, sentAt,
                    outcome: if request.turnOptions.persistTurn {
                        MessageSendOutcome::Committed {
                            status: MessageSendStatus::Completed,
                            userMessageTimestamp: request.turnOptions.continuation.as_ref().map(|turn| turn.userMessageTimestamp),
                            assistant: None,
                        }
                    } else {
                        MessageSendOutcome::NotPersisted { status: MessageSendStatus::Completed }
                    },
                },
        ));
        let cancellationToken = self.withExistingRuntime(Some(chatId.clone()), |runtime| {
            if runtime.activeTurnId != turnId || runtime.isCancelling { return None; }
            runtime.enhancedAiService = Some(request.enhancedAiService.clone());
            runtime.receipt = Some(receipt.clone());
            Some(runtime.cancellationToken.clone())
        }).flatten().ok_or(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestCancelled)?;
        let mut workGuard = self.startChatExecution(chatId.clone(), presentation.id.clone(), workTitle);

        let mut finalMessageContent = if request.turnOptions.continuation.is_some() {
            String::new()
        } else { match self
            .buildUserMessageContentForSend(BuildUserMessageContentForSendRequest {
                messageText: originalMessageText.clone(),
                proxySenderNameOverride: request.proxySenderNameOverride.clone(),
                attachments: request.attachments.clone(),
                workspacePath: request.workspacePath.clone(),
                replyToMessage: request.replyToMessage.clone(),
                chatId: chatId.clone(),
                participantId: configuration.profile.id.clone(),
                modelBinding: configuration.profile.modelBinding.clone(),
            })
            .await
        {
            Ok(content) => content,
            Err(error) => {
                ChainLogger::error(
                    SEND_CHAIN,
                    "send.processing.build_user_content.error",
                    &[("chatId", chatId.clone()), ("error", error.to_string())],
                );
                if self.cleanupRuntimeAfterTurn(chatId.clone(), turnId) {
                    self.finishChatExecutionForTurn(
                        chatId.clone(),
                        turnId,
                        InputProcessingState::Error {
                            message: error.to_string(),
                        },
                    );
                }
                return Err(error);
            }
        } };
        let shouldAddUserMessageToChat = request.turnOptions.persistTurn
            && request.turnOptions.continuation.is_none()
            && !request.suppressUserMessageInHistory
            && !(request.isAutoContinuation
                && originalMessageText.is_empty()
                && request.attachments.is_empty())
            ;
        // Moss has a reserved identity and no workspace title to generate.
        let moss = chatId == MOSS_CHAT_ID;
        let isFirstMessage = !moss && !request.chatHistoryDelegate.hasUserMessage(chatId.clone());
        let provisionalTitle = if request.turnOptions.persistTurn && isFirstMessage {
            let title = Self::provisionalConversationTitle(&request.attachments);
            request
                .chatHistoryDelegate
                .updateChatTitle(chatId.clone(), title.clone());
            Some(title)
        } else {
            None
        };
        if moss {
            if let Some(last) = request.chatHistory.last() {
                ChatMessageTimestampAllocator::observe(last.timestamp);
            }
        }
        // Moss composes the current device's system prompt on each local turn.
        let environment = (request.turnOptions.persistTurn && !moss).then(|| ChatEnvironment::Submission::new(
            request.chatHistoryDelegate, &chatId, &request.chatHistory, &configuration,
            request.enhancedAiService.tool_handler.getHostEnvironmentDescriptor().displayName,
        )).transpose().map_err(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed)?.map(Arc::new);
        let mut userMessageAdded = false;
        let mut userMessage = ChatMessage {
            sender: "user".to_string(),
            parts: vec![MessagePart::markdown(
                "part-0".to_string(),
                0,
                finalMessageContent.clone(),
            )],
            roleName: "user".to_string(),
            displayMode: if request.turnOptions.hideUserMessage {
                ChatMessageDisplayMode::HIDDEN_PLACEHOLDER
            } else {
                ChatMessageDisplayMode::NORMAL
            },
            ..ChatMessage::new("user".to_string())
        };
        if let Some(continuation) = &request.turnOptions.continuation {
            userMessage.timestamp = continuation.userMessageTimestamp;
        }
        let foreground = if moss && request.turnOptions.persistTurn && guidanceInbox.is_some() {
            self.mossWorkers.clone().map(|workers| {
                Foreground::new(workers, &request.chatHistoryDelegate.chatHistoryManager,
                    self.mossSubmissionId.as_deref(), userMessage.timestamp, request.executionLease.clone(),
                    crate::services::MossScheduleService::Model {
                        provider_id: configuration.profile.modelBinding.providerId.clone(),
                        model_id: configuration.profile.modelBinding.modelId.clone(),
                    })
            }).transpose().map_err(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed)?
        } else { None };
        let mut originalMossInput = false;
        if shouldAddUserMessageToChat {
        request
            .executionLease
            .protectRevision(userMessage.timestamp, 0)
            .map_err(|error| {
                operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed(
                    error.to_string(),
                )
            })?;
        AIMessageManager::applyConfigurationIdentity(&mut userMessage, &configuration);
        userMessage = ToolPkgMessageTransformBridge::transform(
            &request.enhancedAiService.tool_handler, &chatId, userMessage, "before_persist", 0, false,
        ).await.map_err(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed)?;
        finalMessageContent = userMessage.displayText();
        originalMossInput = moss && !request.isAutoContinuation && !request.isResume
            && !request.turnOptions.hideUserMessage && request.attachments.is_empty()
            && request.replyToMessage.is_none() && request.proxySenderNameOverride.is_none()
            && request.promptHistoryOverride.is_none() && originalMessageText == finalMessageContent;
        if let Some(turn) = &foreground {
            let mut metadata = turn.metadata("accepted");
            if originalMossInput && self.mossSubmissionId.is_some() {
                metadata["inputDigest"] = crate::services::MossMemoryService::input_digest(
                    userMessage.timestamp, &originalMessageText,
                ).into();
            }
            userMessage.pluginExtensions.insert("host.moss.turn".into(), metadata);
        }
        }
        let mut workspaceToolHookHandler = request.enhancedAiService.tool_handler.clone();
        let workspaceToolHookSession = if let Some(workspacePath) = request
            .workspacePath
            .clone()
            .filter(|path| !path.trim().is_empty())
        {
            let session =
                WorkspaceBackupManager::getInstance(workspaceToolHookHandler.getContext())
                    .createWorkspaceToolHookSession(
                        workspacePath,
                        userMessage.timestamp,
                        Some(chatId.clone()),
                    );
            workspaceToolHookHandler.addToolHook(session.clone());
            Some(session)
        } else {
            None
        };
        let workspaceToolHookCleanupGuard = WorkspaceToolHookDropGuard::new(
            workspaceToolHookSession, workspaceToolHookHandler,
        );
        let registered = self.withExistingRuntime(Some(chatId.clone()), |runtime| {
            if runtime.activeTurnId != turnId || runtime.isCancelling { return false; }
            runtime.workspaceToolHook = Some(workspaceToolHookCleanupGuard.registration.clone());
            true
        }).unwrap_or(false);
        if !registered {
            return Err(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestCancelled);
        }
        if shouldAddUserMessageToChat {
            ChainLogger::verbose(
                MESSAGE_STORE_CHAIN,
                "message.store.user.start",
                &[
                    ("chatId", chatId.clone()),
                    ("timestamp", userMessage.timestamp.to_string()),
                    (
                        "contentChars",
                        userMessage.displayText().chars().count().to_string(),
                    ),
                ],
            );
            if moss {
                userMessage.sentAt = self.withRuntime(Some(chatId.clone()), |runtime| runtime.requestSentAt);
            }
            let committedUser = request.chatHistoryDelegate.commitUserMessage(&chatId, userMessage.clone())
                .map_err(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed)?;
            ChainLogger::verbose(
                MESSAGE_STORE_CHAIN,
                "message.store.user.done",
                &[
                    ("chatId", chatId.clone()),
                    ("timestamp", userMessage.timestamp.to_string()),
                ],
            );

            if let Some(committed) = self.queuedInputCommitted.take() {
                committed.store(true, Ordering::Release);
            }
            self.recordCommittedUser(&chatId, turnId, committedUser.timestamp);
            userMessageAdded = true;
            if let Some(provisionalTitle) = provisionalTitle {
                self.launchConversationTitleGeneration(
                    request.enhancedAiService.clone(),
                    request.chatHistoryDelegate.clone_for_core(),
                    chatId.clone(),
                    originalMessageText.clone(),
                    request.attachments.clone(),
                    provisionalTitle,
                );
            }
        }
        request
            .enhancedAiService
            .setInputProcessingState(InputProcessingState::Processing {
                message: "message_processing".to_string(),
            });
        let inputProcessingState = request.enhancedAiService.inputProcessingState();
        {
            let activeChatId = chatId.clone();
            let activeTurnId = turnId;
            let mut stateDelegate = self.clone_for_core();
            let roundSource = request.enhancedAiService.clone();
            roundSource.resetResponseRound();
            inputProcessingState.subscribe(move |state| {
                let round = roundSource.responseRound();
                stateDelegate.setInputProcessingStateForChatIfCurrent(
                    activeChatId.clone(),
                    activeTurnId,
                    state,
                    round,
                );
            });
        }

        let participantName = configuration.profile.name.clone();
        // Bind follow-ups to the actual visible record captured before this send.
        // Never infer a task from an attachment, quoted text or a replayed turn.
        let mossSubmission = if originalMossInput {
            if self.mossSubmissionId.is_some() {
                if let Err(error) = crate::services::MossMemoryService::direct_preference(
                    request.chatHistoryDelegate.chatHistoryManager.storageHost(),
                    &originalMessageText,
                    userMessage.timestamp,
                ) {
                    self.nonFatalErrorEventFlow.set_value(Some(format!("MOSS 无法保存偏好。{error}")));
                }
            }
            Some((userMessage.timestamp, moss_task_follow_up::preceding_target(&request.chatHistory)))
        } else { None };
        let requestMessageContent = finalMessageContent;
        let summaryContextBase = if moss {
            None
        } else {
            let mut source = request.chatHistory.clone();
            if shouldAddUserMessageToChat && userMessage.displayMode != ChatMessageDisplayMode::HIDDEN_PLACEHOLDER {
                source.push(userMessage.clone());
            }
            let source = AIMessageManager::getMemoryFromMessages(source, &configuration)?;
            Some(operit_providers::chat::enhance::ConversationContext::sourceFingerprint(&source))
        };
        let assistantMessageTimestamp = ChatMessageTimestampAllocator::next();
        let mut aiMessage = ChatMessage {
            sender: "ai".to_string(), timestamp: assistantMessageTimestamp,
            roleName: participantName.clone(), displayMode: ChatMessageDisplayMode::NORMAL,
            ..ChatMessage::new("ai".to_string())
        };
        AIMessageManager::applyConfigurationIdentity(&mut aiMessage, &configuration);
        if let Some(turn) = &foreground {
            aiMessage.pluginExtensions.insert("host.moss.turn".into(), turn.metadata("streaming"));
            turn.attach(assistantMessageTimestamp);
        }
        let tokenLimitExceeded = Arc::new(AtomicBool::new(false));
        let tokenUsageThreshold = if request.turnOptions.persistTurn {
            request.tokenUsageThreshold
        } else {
            f64::MAX
        };
        let (completionStream, displayProgram) = match async {
            let displayProgram = ToolPkgMessageTransformBridge::prepareDisplay(
                &request.enhancedAiService.tool_handler, &chatId, &aiMessage, 0, false,
            ).await
                .map_err(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed)?;
            let stream = AIMessageManager::sendMessage(AIMessageSendRequest {
            cancellationToken,
            chatConfiguration: configuration.clone(),
            enhancedAiService: request.enhancedAiService,
            guidanceInbox: guidanceInbox.clone(),
            chatId: Some(chatId.clone()),
            messageContent: requestMessageContent,
            chatHistory: request.chatHistory,
            promptHistoryOverride: request.promptHistoryOverride.clone(),
            workspacePath: request.workspacePath.clone(),
            workspaceFolders: request.workspaceFolders.clone(),
            promptFunctionType: request.promptFunctionType.clone(),
            enableThinking: request.enableThinking,
            maxTokens: request.maxTokens,
            tokenUsageThreshold,
            proxySenderName: request.proxySenderNameOverride.clone(),
            chatProviderIdOverride: request.chatProviderIdOverride.clone(),
            chatModelIdOverride: request.chatModelIdOverride.clone(),
            disableWarning: request.turnOptions.disableWarning,
            callbacks: Some(Arc::new(MessageProcessingCallbacks {
                environment: environment.clone(),
                foreground: foreground.clone(),
                mossSubmission,
                inputProcessingState,
                nonFatalErrorEventFlow: self.nonFatalErrorEventFlow.clone(),
                tokenLimitExceeded: tokenLimitExceeded.clone(),
            })),
            onToolInvocation: None,
            resume: request.isResume,
        })
            .await?;
            Ok::<_, operit_providers::chat::llmprovider::AIService::AiServiceError>((stream, displayProgram))
        }.await
        {
            Ok(result) => {
                ChainLogger::verbose_with_level(
                    RECEIVE_CHAIN,
                    "receive.stream.created",
                    &[("chatId", chatId.clone())],
                    operit_util::AppLogger::VERBOSE_LEVEL_2,
                );
                result
            }
            Err(error) => {
                ChainLogger::error(
                    RECEIVE_CHAIN,
                    "receive.stream.create.error",
                    &[("chatId", chatId.clone()), ("error", error.to_string())],
                );
                if self.cleanupRuntimeAfterTurn(chatId.clone(), turnId) {
                    self.finishChatExecutionForTurn(
                        chatId.clone(),
                        turnId,
                        InputProcessingState::Error {
                            message: error.to_string(),
                        },
                    );
                }
                return Err(error);
            }
        };
        let sharedResponseStream = completionStream.clone();
        let streamAccepted = self
            .withExistingRuntime(Some(chatId.clone()), |runtime| {
                if runtime.activeTurnId != turnId || runtime.isCancelling {
                    return false;
                }
                runtime.responseStream = Some(sharedResponseStream.clone());
                true
            })
            .unwrap_or(false);
        let modelIdentity = request
            .enhancedAiService
            .getLastTurnModelIdentity()
            .expect("accepted response stream must have a resolved model identity");
        aiMessage.provider = modelIdentity.providerName;
        aiMessage.modelName = modelIdentity.modelName;
        request
            .executionLease
            .protectRevision(aiMessage.timestamp, 0)
            .map_err(|error| {
                operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed(
                    error.to_string(),
                )
            })?;
        let streamKey = format!("chat-message-stream:{}:{}", chatId, aiMessage.timestamp);
        let segmentSource = coreResponseStreamSourceWithProgram(sharedResponseStream.clone(), streamKey,
            Some(request.enhancedAiService.tool_handler.clone()), Arc::new(displayProgram),
            moss);
        aiMessage.contentStream = Some(CoreStream::fromSourceWithId(
            format!("chat-message-stream:{}:{}", chatId, aiMessage.timestamp),
            segmentSource,
        ));
        if !streamAccepted || !self.isCurrentChatTurn(&chatId, turnId) {
            sharedResponseStream.close();
            return Ok(SendUserMessageProcessingResult {
                completion: ChatTurnSubmission::Pending(receiptReceiver),
                aiMessage,
                nextWindowSize: None,
            });
        }
        let turnTokenUsage = request.enhancedAiService.turnTokenUsage();
        self.withExistingRuntime(Some(chatId.clone()), |runtime| {
            if runtime.activeTurnId == turnId && !runtime.isCancelling {
                runtime.mossForeground = foreground.clone();
                runtime.activeStreamingAiMessage = Some(aiMessage.clone());
                runtime.tokenUsage = turnTokenUsage.clone();
            }
        });
        AppLogger::v_with_level(
            "ResponseExecutionTrace",
            &format!(
                "response_started chatId={} timestamp={}",
                chatId, aiMessage.timestamp,
            ),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        let workerChatId = chatId.clone();
        let workerUserMessageTimestamp = userMessage.timestamp;
        let workerTurnId = turnId;
        let workerTurnOptions = request.turnOptions.clone();
        let workerAiMessage = Arc::new(ArcSwap::from_pointee(aiMessage.clone()));
        let workerResponseStream = sharedResponseStream.clone();
        let workerGuidanceInbox = guidanceInbox.clone();
        let workerService = request.enhancedAiService.clone();
        let workerTokenUsage = request.enhancedAiService.turnTokenUsage();
        let workerChatHistoryDelegate =
            Arc::new(AsyncMutex::new(request.chatHistoryDelegate.clone_for_core()));
        let workerMessageProcessingDelegate = self.clone_for_core();
        let admission = self.mossAdmission.clone();
        let presentationSession = if workerTurnOptions.persistTurn {
            let activeDelegate = workerMessageProcessingDelegate.clone_for_core();
            let activeChatId = workerChatId.clone();
            let publishDelegate = Arc::new(workerMessageProcessingDelegate.clone_for_core());
            let publishHistory = workerChatHistoryDelegate.clone();
            let publishChatId = workerChatId.clone();
            match ToolPkgChatResponseHookBridge::start(
                &request.enhancedAiService.tool_handler,
                workerChatId.clone(), workerAiMessage.clone(),
                Arc::new(move || activeDelegate.isCurrentChatTurn(&activeChatId, workerTurnId)),
                Arc::new(move |message| -> BoxFuture<'static, Result<(), String>> {
                    let delegate = publishDelegate.clone();
                    let history = publishHistory.clone();
                    let chatId = publishChatId.clone();
                    Box::pin(async move {
                        let mut history = history.lock().await;
                        if !delegate.isCurrentChatTurn(&chatId, workerTurnId) { return Ok(()); }
                        history.commitAssistantMessageSegment(chatId.clone(), message.clone(), None)?;
                        delegate.withExistingRuntime(Some(chatId), |runtime| {
                            if runtime.activeTurnId == workerTurnId && !runtime.isCancelling {
                                runtime.activeStreamingAiMessage = Some(message.clone());
                            }
                        });
                        Ok(())
                    })
                }),
            ).await {
                Ok(session) => session,
                Err(message) => {
                    sharedResponseStream.close();
                    self.cleanupRuntimeAfterTurn(chatId.clone(), turnId);
                    self.finishChatExecutionForTurn(chatId.clone(), turnId, InputProcessingState::Error { message: message.clone() });
                    return Err(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed(message));
                }
            }
        } else { None };
        aiMessage = (*workerAiMessage.load_full()).clone();
        self.withExistingRuntime(Some(chatId.clone()), |runtime| {
            if runtime.activeTurnId == turnId && !runtime.isCancelling {
                runtime.activeStreamingAiMessage = Some(aiMessage.clone());
            }
        });
        let completionContextWorkspacePath = request.workspacePath.clone();
        let completionContextPromptFunctionType = request.promptFunctionType.clone();
        let completionContextConfiguration = configuration.clone();
        let completionContextEnableThinking = request.enableThinking;
        let completionContextProxySenderName = request.proxySenderNameOverride.clone();
        let completionContextProviderIdOverride = request.chatProviderIdOverride.clone();
        let completionContextModelIdOverride = request.chatModelIdOverride.clone();
        let (workerRequestSentAt, workerRequestStartElapsed) = self
            .readRuntime(Some(chatId.clone()), |runtime| {
                (runtime.requestSentAt, runtime.requestStartElapsed)
            }).ok_or(operit_providers::chat::llmprovider::AIService::AiServiceError::RequestCancelled)?;
        if userMessageAdded && !moss {
            userMessage.sentAt = workerRequestSentAt;
            request
                .chatHistoryDelegate
                .addMessageToChat(userMessage, Some(chatId.clone()));
        }
        if workerTurnOptions.persistTurn {
            ChainLogger::verbose(
                MESSAGE_STORE_CHAIN,
                "message.store.ai.placeholder",
                &[
                    ("chatId", chatId.clone()),
                    ("timestamp", aiMessage.timestamp.to_string()),
                ],
            );
            request
                .chatHistoryDelegate
                .addMessageToChat(aiMessage.clone(), Some(chatId.clone()));
        }
        let chunkChatId = workerChatId.clone();
        let chunkOutputObserver = workerTurnOptions.outputObserver.clone();
        let chunkMessageTimestamp = aiMessage.timestamp;
        let completionChatId = workerChatId.clone();
        let completionTurnId = workerTurnId;
        let completionTurnOptions = workerTurnOptions.clone();
        let completionAiMessage = workerAiMessage.clone();
        let completionChatHistoryDelegate = workerChatHistoryDelegate.clone();
        let mut completionMessageProcessingDelegate = workerMessageProcessingDelegate;
        let completionResponseStream = workerResponseStream.clone();
        let persistChatId = completionChatId.clone();
        let persistTurnId = completionTurnId;
        let persistTurnOptions = completionTurnOptions.clone();
        let persistAiMessage = completionAiMessage.clone();
        let persistChatHistoryDelegate = completionChatHistoryDelegate.clone();
        let persistMessageProcessingDelegate = completionMessageProcessingDelegate.clone_for_core();
        let mut responseItems = workerResponseStream.clone();
        let mut lastStreamingPersistAt = messageTimingNow().startedAtMs as i64;
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "message-response-collection",
                Box::new(move || {
                    Box::pin(async move {
                        let workspaceToolHookCleanupGuard = workspaceToolHookCleanupGuard;
                        let (events, mut pendingEvents) = mpsc::unbounded_channel();
                        let read = async move {
                            responseItems.collect(&mut |event| {
                                let _ = events.send(event);
                            }).await;
                            drop(events);
                        };
                        let process = async move {
                            let mut responseState = AiResponseState::default();
                            let mut firstResponseElapsed = None;
                            while let Some(event) = pendingEvents.recv().await {
                                let firstOutput = event.has_model_output();
                                if let Err(error) = responseState.apply(&event) {
                                    if let Some(observer) = &chunkOutputObserver { observer.failed(error); }
                                    continue;
                                }
                                let snapshot = responseState.parts();
                                if firstOutput {
                                    firstResponseElapsed.get_or_insert_with(|| messageTimingNow().startedAtMs as i64);
                                }
                                if let Some(observer) = &chunkOutputObserver { observer.snapshot(chunkMessageTimestamp, &snapshot); }
                                if let Some(session) = &presentationSession { session.snapshot(&snapshot); }
                                let now = messageTimingNow().startedAtMs as i64;
                                if persistTurnOptions.persistTurn && now.saturating_sub(lastStreamingPersistAt) >= 1000 {
                                    lastStreamingPersistAt = now;
                                    let mut history = persistChatHistoryDelegate.lock().await;
                                    if persistMessageProcessingDelegate.isCurrentChatTurn(&persistChatId, persistTurnId) {
                                        let mut streamingMessage = (*persistAiMessage.load_full()).clone();
                                        streamingMessage.parts = snapshot.to_vec();
                                        history.addMessageToChat(streamingMessage, Some(persistChatId.clone()));
                                    }
                                }
                            }
                            (responseState, firstResponseElapsed, presentationSession)
                        };
                        let ((), (responseState, firstResponseElapsed, presentationSession)) =
                            futures_util::future::join(read, process).await;
                        workspaceToolHookCleanupGuard.registration.close();
                        // Presentation, plugins and file receipt validation may take time.
                        // None of them owns the right to block the next Moss submission.
                        let ownsOrDetached = || foreground.as_ref().is_some_and(|turn| turn.detached())
                            || completionMessageProcessingDelegate
                                .isCurrentChatTurn(&completionChatId, completionTurnId);
                        if !ownsOrDetached() { return; }
                        let finalParts = responseState.parts().to_vec();
                        let mut presentationError = match presentationSession {
                            Some(session) if !foreground.as_ref().is_some_and(|turn| turn.detached()) => session.finish(finalParts.clone()).await.err(),
                            _ => None,
                        };
                        if !ownsOrDetached() { return; }
                        let mut completionChatHistoryDelegate = completionChatHistoryDelegate.lock().await.clone_for_core();
                        let mut workerService = workerService;
                        let tokenSnapshot = workerTokenUsage.snapshot();
                        let localIdentity = if moss && tokenSnapshot.inputTokens == 0 && tokenSnapshot.outputTokens == 0 {
                            workerService.getLastTurnModelIdentity().filter(|identity|
                                identity.providerName == "Operit" && identity.modelName == "MOSS")
                        } else {
                            None
                        };
                        let completedElapsed = messageTimingNow().startedAtMs as i64;
                        let mut finalMessage = {
                            let parts = finalParts;
                            let mut workerAiMessage = (*completionAiMessage.load_full()).clone();
                            workerAiMessage.inputTokens += tokenSnapshot.inputTokens;
                            if let Some(identity) = localIdentity {
                                workerAiMessage.provider = identity.providerName;
                                workerAiMessage.modelName = identity.modelName;
                            }
                            workerAiMessage.outputTokens += tokenSnapshot.outputTokens;
                            workerAiMessage.cachedInputTokens += tokenSnapshot.cachedInputTokens;
                            if let Some(observer) = &completionTurnOptions.outputObserver {
                                observer.snapshot(workerAiMessage.timestamp, &parts);
                            }
                            workerAiMessage.parts = parts;
                            if let Some(presentation) = workerAiMessage.pluginExtensions.get_mut(PRESENTATION_EXTENSION) {
                                presentation["pending"] = serde_json::Value::Bool(false);
                            }
                            MessageProcessingDelegate::withTurnMetrics(
                                ChatMessage {
                                    completedAt: completedElapsed,
                                    ..workerAiMessage.clone()
                                },
                                workerRequestSentAt,
                                workerRequestStartElapsed,
                                firstResponseElapsed,
                                completedElapsed,
                            )
                        };
                        if workerTurnOptions.persistTurn {
                            let transformHandler = completionMessageProcessingDelegate
                                .toolPkgHandler.clone();
                            if let Some(handler) = &transformHandler {
                                let source = finalMessage.clone();
                                finalMessage = match ToolPkgMessageTransformBridge::transform(
                                    handler, &completionChatId, finalMessage, "before_persist", 0, false,
                                ).await {
                                    Ok(message) => message,
                                    Err(error) if moss => {
                                        presentationError = Some(error);
                                        source
                                    }
                                    Err(error) => {
                                        let delegate = &mut completionMessageProcessingDelegate;
                                        delegate.cleanupRuntimeAfterTurn(completionChatId.clone(), completionTurnId);
                                        delegate.finishChatExecutionForTurn(completionChatId.clone(), completionTurnId,
                                            InputProcessingState::Error { message: error });
                                        return;
                                    }
                                };
                            }
                        }
                        if let Some(submission) = &environment { submission.attachBaseline(&mut finalMessage); }
                        if moss {
                            if let Some(turn) = &foreground { turn.attach_receipt(&mut finalMessage); }
                            moss_tasks::turn_metadata(&mut finalMessage, &workerService);
                        }
                        // Wait only for a concurrent admission, never a model response.
                        // A superseded collector can settle its own message, but may
                        // not mutate the next turn's stream, usage or work state.
                        let admissionGuard = if foreground.is_some() {
                            Some(admission.clone().lock_owned().await)
                        } else { None };
                        if let Some(turn) = foreground.as_ref().filter(|turn| turn.detached()) {
                            drop(admissionGuard);
                            finalMessage.contentStream = None;
                            let history = &mut completionChatHistoryDelegate;
                            if let Err(error) = turn.settle(history, finalMessage,
                                completionResponseStream.terminal_failure().or(presentationError)) {
                                AppLogger::e("MossTurn", &format!("handoff failed: {error}"));
                                completionMessageProcessingDelegate
                                    .nonFatalErrorEventFlow.set_value(Some(error));
                            }
                            return;
                        }
                        if !completionMessageProcessingDelegate
                            .isCurrentChatTurn(&completionChatId, completionTurnId)
                        {
                            return;
                        }
                        if moss {
                            if !tokenLimitExceeded.load(Ordering::Acquire)
                                && !workerGuidanceInbox.as_ref().is_some_and(ChatGuidanceInbox::hasPending)
                                && completionResponseStream.terminal_failure().is_none() && presentationError.is_none() {
                                moss_tasks::decorate_terminal(&mut finalMessage, "completed");
                            }
                        }
                        if let Some(mut error) = completionResponseStream.terminal_failure().or(presentationError) {
                            MessagePart::settleInterruptedCalls(&mut finalMessage.parts, &error);
                            if moss { moss_tasks::decorate_terminal(&mut finalMessage, "failed"); }
                            ChainLogger::error(
                                RECEIVE_CHAIN,
                                "receive.stream.failed",
                                &[
                                    ("chatId", completionChatId.clone()),
                                    ("error", error.clone()),
                                ],
                            );
                            if completionTurnOptions.persistTurn {
                                if !completionMessageProcessingDelegate
                                    .isCurrentChatTurn(&completionChatId, completionTurnId)
                                {
                                    return;
                                }
                                let failedMessage = ChatMessage {
                                    contentStream: None,
                                    ..finalMessage
                                };
                                let committed = completionChatHistoryDelegate
                                    .commitAssistantMessageSegment(
                                        completionChatId.clone(), failedMessage.clone(), None,
                                    );
                                match committed {
                                    Ok(_) => {
                                        if let Some(turn) = &foreground { turn.done(); }
                                        completionMessageProcessingDelegate

                                            .recordCommittedAssistant(
                                                &completionChatId, completionTurnId, &failedMessage, 0,
                                            );
                                    }
                                    Err(commitError) => {
                                        error = format!("{error}; failed to persist assistant response: {commitError}");
                                    }
                                }
                            }
                            let delegate = &mut completionMessageProcessingDelegate;
                            delegate.cleanupRuntimeAfterTurn(
                                completionChatId.clone(),
                                completionTurnId,
                            );
                            delegate.finishChatExecutionForTurn(
                                completionChatId.clone(),
                                completionTurnId,
                                InputProcessingState::Error { message: error },
                            );
                            return;
                        }
                        if workerTurnOptions.persistTurn {
                            ChainLogger::verbose(
                                MESSAGE_STORE_CHAIN,
                                "message.store.ai.final",
                                &[
                                    ("chatId", workerChatId.clone()),
                                    ("timestamp", finalMessage.timestamp.to_string()),
                                    (
                                        "contentChars",
                                        finalMessage.displayText().chars().count().to_string(),
                                    ),
                                ],
                            );
                        }
                        // The provider completed this estimate from the actual prepared
                        // request and final reply before closing the response stream.
                        // Completion must not rebuild a send runtime or invoke plugins.
                        let nextWindowSize = workerService.getLastTurnContextWindow();
                        if !completionMessageProcessingDelegate
                            .isCurrentChatTurn(&completionChatId, completionTurnId)
                        {
                            return;
                        }
                        if workerTurnOptions.persistTurn {
                            let workerChatHistoryDelegate = &mut completionChatHistoryDelegate;
                            if !completionMessageProcessingDelegate
                                .isCurrentChatTurn(&completionChatId, completionTurnId)
                            {
                                return;
                            }
                            let completedMessage = ChatMessage {
                                contentStream: None,
                                ..finalMessage.clone()
                            };
                            let commitResult = workerChatHistoryDelegate
                                .commitAssistantMessageSegment(
                                    completionChatId.clone(),
                                    completedMessage.clone(),
                                    nextWindowSize,
                                );
                            if let Err(error) = commitResult {
                                let message = format!(
                                    "failed to commit completed assistant message: {error}"
                                );
                                let delegate = &mut completionMessageProcessingDelegate;
                                delegate.cleanupRuntimeAfterTurn(
                                    completionChatId.clone(),
                                    completionTurnId,
                                );
                                delegate.finishChatExecutionForTurn(
                                    completionChatId.clone(),
                                    completionTurnId,
                                    InputProcessingState::Error { message },
                                );
                                return;
                            }
                            completionMessageProcessingDelegate
                                .recordCommittedAssistant(&completionChatId, completionTurnId, &completedMessage, 0);
                            // Bind the cached provider prefix only to history that actually committed.
                            if let Some(summaryContextBase) = summaryContextBase {
                                match AIMessageManager::committedConversationContextSource(
                                    workerChatHistoryDelegate.getRuntimeChatHistory(completionChatId.clone()),
                                    &completionContextConfiguration, assistantMessageTimestamp, summaryContextBase,
                                    environment.as_ref().and_then(|submission| submission.committedSwitch()).as_deref(),
                                ) {
                                    Ok(Some(source)) => workerService.commitConversationContext(
                                        &completionChatId, &completionContextConfiguration.profile.id, source,
                                    ),
                                    Ok(None) => {
                                        AppLogger::v_with_level("ChatSummary",
                                            "History changed while the response was running; its prepared context is not committed",
                                            operit_util::AppLogger::VERBOSE_LEVEL_2);
                                    }
                                    Err(error) => {
                                        AppLogger::e("ChatSummary", &format!(
                                            "Failed to bind completed conversation context: {error}",
                                        ));
                                    }
                                }
                            }
                        }
                        if let Some(turn) = &foreground { turn.done(); }
                        let guidanceContinuationTimestamp = if let Some(inbox) = workerGuidanceInbox.as_ref() {
                            let (processingDelegate, executionLease) = {
                                let delegate = &completionMessageProcessingDelegate;
                                let executionLease = delegate
                                    .readRuntime(Some(completionChatId.clone()), |runtime| {
                                        if runtime.activeTurnId == completionTurnId && !runtime.isCancelling {
                                            runtime.executionLease.clone()
                                        } else {
                                            None
                                        }
                                    })
                                    .flatten();
                                (delegate.clone_for_core(), executionLease)
                            };
                            let Some(executionLease) = executionLease else {
                                return;
                            };
                            let mut history = completionChatHistoryDelegate
                                .clone_for_core();
                            match processingDelegate
                                .commitGuidanceMessages(
                                    &completionChatId,
                                    completionTurnId,
                                    inbox,
                                    &mut history,
                                    &executionLease,
                                    &completionContextConfiguration,
                                    completionContextWorkspacePath.clone(),
                                )
                                .await
                            {
                                Ok(timestamp) => timestamp,
                                Err(error) => {
                                    let message = format!("failed to commit chat guidance: {error}");
                                    let delegate = &mut completionMessageProcessingDelegate;
                                    delegate.cleanupRuntimeAfterTurn(
                                        completionChatId.clone(),
                                        completionTurnId,
                                    );
                                    delegate.finishChatExecutionForTurn(
                                        completionChatId.clone(),
                                        completionTurnId,
                                        InputProcessingState::Error { message },
                                    );
                                    return;
                                }
                            }
                        } else {
                            None
                        };
                        if !completionMessageProcessingDelegate
                            .isCurrentChatTurn(&completionChatId, completionTurnId)
                        {
                            return;
                        }
                        let pendingRouteChange = workerService.takePendingRouteChange();
                        let hasRouteChange = pendingRouteChange.is_some();
                        let routeResumeContext = pendingRouteChange.as_ref().map(|_| {
                            let completionChatHistory = completionChatHistoryDelegate
                                .getRuntimeChatHistory(completionChatId.clone());
                            let mut turnOptions = completionTurnOptions.clone();
                            if let Some(timestamp) = guidanceContinuationTimestamp {
                                turnOptions.continuation = Some(ChatTurnContinuation {
                                    userMessageTimestamp: timestamp,
                                });
                            }
                            CoreRouteResumeContext {
                                runtimeChatHistory: completionChatHistory,
                                workspacePath: completionContextWorkspacePath.clone(),
                                promptFunctionType: completionContextPromptFunctionType.clone(),
                                enableThinking: completionContextEnableThinking,
                                participantId: completionContextConfiguration.profile.id.clone(),
                                extensionOwner: completionContextConfiguration.extensionOwner.clone(),
                                proxySenderName: completionContextProxySenderName.clone(),
                                notifyReplyOverride: completionTurnOptions.notifyReply,
                                chatProviderIdOverride: completionContextProviderIdOverride.clone(),
                                chatModelIdOverride: completionContextModelIdOverride.clone(),
                                turnOptions,
                            }
                        });
                        if let Some(routeChange) = pendingRouteChange {
                            if !completionMessageProcessingDelegate
                                .releaseExecutionForRoute(&completionChatId, completionTurnId)
                            {
                                return;
                            }
                            ChainLogger::verbose_with_level(
                                SEND_CHAIN,
                                "send.route_change.request",
                                &[
                                    ("chatId", completionChatId.clone()),
                                    ("targetNodeId", routeChange.targetNodeId.clone()),
                                ],
                                operit_util::AppLogger::VERBOSE_LEVEL_2,
                            );
                            if let Err(error) = workerService
                                .requestCoreRouteChange(
                                    completionChatId.clone(),
                                    routeChange.targetNodeId,
                                    routeResumeContext.expect(
                                        "route resume context must be created with route intent",
                                    ),
                                )
                                .await
                            {
                                let message = format!("route change failed: {error}");
                                ChainLogger::error(
                                    SEND_CHAIN,
                                    "send.route_change.error",
                                    &[
                                        ("chatId", completionChatId.clone()),
                                        ("error", message.clone()),
                                    ],
                                );
                                completionMessageProcessingDelegate
                                    .finishChatExecutionForTurn(
                                        completionChatId.clone(),
                                        completionTurnId,
                                        InputProcessingState::Error { message },
                                    );
                                return;
                            }
                            ChainLogger::info(
                                SEND_CHAIN,
                                "send.route_change.completed",
                                &[("chatId", completionChatId.clone())],
                            );
                        }
                        if !hasRouteChange {
                            if let Some(guidanceTimestamp) = guidanceContinuationTimestamp {
                                drop(admissionGuard);
                                let mut delegate = completionMessageProcessingDelegate
                                    .clone_for_core();
                                let history = completionChatHistoryDelegate
                                    .clone_for_core();
                                delegate.withExistingRuntime(Some(completionChatId.clone()), |runtime| {
                                    if runtime.activeTurnId == completionTurnId && !runtime.isCancelling {
                                        runtime.activeStreamingAiMessage = Some(ChatMessage {
                                            contentStream: None,
                                            ..finalMessage.clone()
                                        });
                                    }
                                });
                                delegate
                                    .continueAfterGuidance(
                                        &mut workerService,
                                        history,
                                        completionContextConfiguration.clone(),
                                        completionContextPromptFunctionType.clone(),
                                        completionTurnOptions.clone(),
                                        completionChatId.clone(),
                                        completionTurnId,
                                        guidanceTimestamp,
                                    )
                                    .await;
                                return;
                            }
                        }
                        if !hasRouteChange && tokenLimitExceeded.load(Ordering::Acquire) {
                            drop(admissionGuard);
                            let mut delegate = completionMessageProcessingDelegate
                                .clone_for_core();
                            let history = completionChatHistoryDelegate
                                .clone_for_core();
                            delegate.withExistingRuntime(Some(completionChatId.clone()), |runtime| {
                                if runtime.activeTurnId == completionTurnId && !runtime.isCancelling {
                                    runtime.activeStreamingAiMessage = Some(ChatMessage {
                                        contentStream: None,
                                        ..finalMessage.clone()
                                    });
                                }
                            });
                            let mut options = completionTurnOptions.clone();
                            options.continuation = Some(ChatTurnContinuation {
                                userMessageTimestamp: workerUserMessageTimestamp,
                            });
                            delegate
                                .continueAfterTokenLimit(
                                    &mut workerService,
                                    history,
                                    completionContextConfiguration.clone(),
                                    completionContextPromptFunctionType.clone(),
                                    completionContextProviderIdOverride.clone(),
                                    completionContextModelIdOverride.clone(),
                                    options,
                                    completionChatId.clone(),
                                    completionTurnId,
                                )
                                .await;
                            return;
                        }
                        completionMessageProcessingDelegate
                            .finalizeMessageAndNotify(
                                completionChatId.clone(),
                                completionTurnId,
                                ChatMessage {
                                    contentStream: None,
                                    ..finalMessage
                                },
                                nextWindowSize,
                                completionTurnOptions.clone(),
                            );
                    })
                }),
            )
            .map_err(|error| {
                operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed(
                    error.to_string(),
                )
            })?;
        executionGuard.handoff();
        workGuard.handoff();
        Ok(SendUserMessageProcessingResult {
            completion: ChatTurnSubmission::Pending(receiptReceiver),
            aiMessage,
            nextWindowSize: None,
        })
    }

    /// Regenerates one AI message variant from a prior user request and history snapshot.
    #[allow(non_snake_case)]
    pub async fn regenerateAiMessageVariant(
        &mut self,
        request: RegenerateAiMessageVariantRequest<'_>,
    ) -> Result<ChatMessage, operit_providers::chat::llmprovider::AIService::AiServiceError> {
        let targetMessageTimestamp = request.targetMessageTimestamp;
        let workspaceFolders = request
            .chatHistoryDelegate
            .chatHistoryManager
            .getWorkspaceForChat(&request.chatId)
            .ok()
            .flatten()
            .map(|workspace| workspace.folderPaths())
            .unwrap_or_default();
        let result = self
            .sendUserMessage(SendUserMessageProcessingRequest {
                executionLease: request.executionLease,
                chatConfiguration: request.chatConfiguration,
                enhancedAiService: request.enhancedAiService,
                chatHistoryDelegate: request.chatHistoryDelegate,
                chatId: request.chatId,
                messageText: request.requestMessageContent,
                chatHistory: request.requestHistory,
                promptHistoryOverride: None,
                workspacePath: request.workspacePath,
                workspaceFolders,
                promptFunctionType: request.promptFunctionType,
                attachments: request.attachments,
                replyToMessage: request.replyToMessage,
                enableThinking: request.enableThinking,
                maxTokens: request.maxTokens,
                tokenUsageThreshold: request.tokenUsageThreshold,
                chatProviderIdOverride: request.chatProviderIdOverride,
                chatModelIdOverride: request.chatModelIdOverride,
                proxySenderNameOverride: None,
                suppressUserMessageInHistory: true,
                isAutoContinuation: false,
                isResume: false,
                turnOptions: ChatTurnOptions {
                    persistTurn: false,
                    ..ChatTurnOptions::default()
                },
            })
            .await?;
        Ok(ChatMessage {
            timestamp: targetMessageTimestamp,
            ..result.aiMessage
        })
    }

    /// Reads the original receipt and lease only while this segment still owns the turn.
    fn continuationOwnership(
        &self,
        chatId: &str,
        turnId: u64,
    ) -> Option<(Arc<ChatTurnReceiptState>, ChatExecutionLease)> {
        self.readRuntime(Some(chatId.to_string()), |runtime| {
            if runtime.activeTurnId != turnId || runtime.isCancelling {
                return None;
            }
            Some((
                runtime
                    .receipt
                    .clone()
                    .expect("active turn must have a receipt"),
                runtime
                    .executionLease
                    .clone()
                    .expect("active turn must have an execution lease"),
            ))
        })
        .flatten()
    }

    /// Starts the next physical response segment after committed user guidance.
    #[allow(clippy::too_many_arguments)]
    async fn continueAfterGuidance(
        &mut self,
        enhancedAiService: &mut EnhancedAIService,
        history: ChatHistoryDelegate,
        configuration: ChatConfigurationResult,
        promptFunctionType: PromptFunctionType,
        mut turnOptions: ChatTurnOptions,
        chatId: String,
        turnId: u64,
        guidanceTimestamp: i64,
    ) {
        let Some((receipt, executionLease)) = self.continuationOwnership(&chatId, turnId) else {
            return;
        };
        turnOptions.continuation = Some(ChatTurnContinuation {
            userMessageTimestamp: guidanceTimestamp,
        });
        let mut coordinator = MessageCoordinationDelegate::forBackgroundWork(history, self.clone_for_core());
        let result = match Box::pin(coordinator.sendMessageInternal(
            enhancedAiService,
            promptFunctionType,
            true,
            true,
            false,
            Some(configuration.profile.id.clone()),
            Some(chatId.clone()),
            String::new(),
            None,
            Some(configuration.profile.modelBinding.providerId.clone()),
            Some(configuration.profile.modelBinding.modelId.clone()),
            Vec::new(),
            None,
            true,
            None,
            turnOptions,
            Some(executionLease),
        ))
        .await
        {
            Ok(submission) => submission.wait().await,
            Err(error) => Err(error),
        };
        self.deliverContinuationResult(chatId, turnId, receipt, result);
    }

    /// Forwards a terminal continuation without overwriting the original submission identity.
    fn deliverContinuationResult(
        &mut self,
        chatId: String,
        turnId: u64,
        receipt: Arc<ChatTurnReceiptState>,
        result: Result<MessageSendResultData, String>,
    ) {
        // Explicit cancellation owns the original receipt until its partial output is committed.
        let originCancelled = self
            .readRuntime(Some(chatId.clone()), |runtime| {
                runtime.activeTurnId != turnId
                    && runtime
                        .receipt
                        .as_ref()
                        .is_some_and(|current| Arc::ptr_eq(current, &receipt))
            })
            .is_some_and(|cancelled| cancelled);
        if originCancelled {
            return;
        }
        if let Err(error) = &result {
            if self.isCurrentChatTurn(&chatId, turnId) {
                self.cleanupRuntimeAfterTurn(chatId.clone(), turnId);
                self.finishChatExecutionForTurn(
                    chatId,
                    turnId,
                    InputProcessingState::Error {
                        message: error.clone(),
                    },
                );
            }
        }
        receipt.deliverContinuation(result);
    }

    /// Waits for compaction and forwards the final continuation receipt to the original sender.
    #[allow(clippy::too_many_arguments)]
    async fn continueAfterTokenLimit(
        &mut self,
        enhancedAiService: &mut EnhancedAIService,
        history: ChatHistoryDelegate,
        configuration: ChatConfigurationResult,
        promptFunctionType: PromptFunctionType,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        turnOptions: ChatTurnOptions,
        chatId: String,
        turnId: u64,
    ) {
        let Some((receipt, executionLease)) = self.continuationOwnership(&chatId, turnId) else {
            return;
        };
        let mut coordinator = MessageCoordinationDelegate::forBackgroundWork(history, self.clone_for_core());
        let result = match coordinator
            .handleTokenLimitExceeded(
                enhancedAiService,
                SummaryContinuationRequest {
                    chatId: chatId.clone(),
                    turnId,
                    participantId: Some(configuration.profile.id.clone()),
                    promptFunctionType,
                    chatProviderIdOverride,
                    chatModelIdOverride,
                    turnOptions,
                    executionLease,
                },
            )
            .await
        {
            Ok(submission) => submission.wait().await,
            Err(error) => Err(error),
        };
        self.deliverContinuationResult(chatId, turnId, receipt, result);
    }

    /// Updates completion counters and clears send-time processing state.
    #[allow(non_snake_case)]
    pub fn notifyTurnComplete(
        &mut self,
        chatId: Option<String>,
        _service: &EnhancedAIService,
        _nextWindowSize: Option<i64>,
        _turnOptions: ChatTurnOptions,
    ) {
        if let Some(chatId) = chatId {
            let mut counters = self.turnCompleteCounterByChatIdFlow.value();
            let next = counters.get(&chatId).copied().unwrap_or(0) + 1;
            counters.insert(chatId, next);
            self.turnCompleteCounterByChatId = counters.clone();
            self.turnCompleteCounterByChatIdFlow.set_value(counters);
        }
    }

    /// Records a persisted revision independently of the operating system notification policy.
    fn publishCompletedReply(&self, chatId: &str, message: &ChatMessage, notify: bool) {
        use crate::data::preferences::PreferenceStorageManager::PreferenceStorageManager;
        let handler = self.toolPkgHandler.as_ref().expect("Chat replies require a runtime handler");
        let storage = handler.getContext().runtimeStorageHost.clone().expect("Chat replies require runtime storage");
        let revision = format!("{}:{}", message.timestamp, message.selectedVariantIndex);
        if let Err(error) = PreferenceStorageManager::withStorage(storage).setPreference(
            "chat_replies.preferences.json", &format!("reply:{chatId}"), revision.into(),
        ) {
            AppLogger::e("MessageProcessingDelegate", &format!("Failed to record completed reply: {error}"));
        }
        if notify {
            publishOwnerAppNotificationScoped(&handler.getContext().ownerInteractionScope, RuntimeHostInteractionAppNotificationPayload {
                notificationType: "ai_message_completed".to_string(),
                title: "Operit".to_string(),
                message: aiMessageNotificationPreview(&message.parts),
                chatId: Some(chatId.to_string()),
                messageTimestamp: Some(message.timestamp),
            });
        }
    }

    /// Finalizes a completed AI message and publishes completion notifications.
    #[allow(non_snake_case)]
    pub fn finalizeMessageAndNotify(
        &mut self,
        chatId: String,
        turnId: u64,
        aiMessage: ChatMessage,
        nextWindowSize: Option<i64>,
        turnOptions: ChatTurnOptions,
    ) {
        if !self.isCurrentChatTurn(&chatId, turnId) {
            return;
        }
        let pendingAsyncSummaryUi = self.hasPendingAsyncSummaryUiForChat(&chatId);
        self.publishWorkState(&chatId, &InputProcessingState::Completed);
        self.cleanupRuntimeAfterTurn(chatId.clone(), turnId);
        if pendingAsyncSummaryUi {
            self.setSuppressIdleCompletedStateForChat(chatId.clone(), true);
            self.finishChatExecutionWithSummaryForTurn(chatId.clone(), turnId);
        } else {
            self.finishChatExecutionForTurn(
                chatId.clone(),
                turnId,
                InputProcessingState::Completed,
            );
        }
        if !turnOptions.deferSequenceCompletion {
        let mut counters = self.turnCompleteCounterByChatIdFlow.value();
        let next = counters.get(&chatId).copied().unwrap_or(0) + 1;
        counters.insert(chatId.clone(), next);
        self.turnCompleteCounterByChatId = counters.clone();
        self.turnCompleteCounterByChatIdFlow.set_value(counters);
        }
        if turnOptions.persistTurn && !turnOptions.deferSequenceCompletion {
            self.publishCompletedReply(&chatId, &aiMessage, turnOptions.notifyReply != Some(false));
        }
        self.completeTurnReceipt(&chatId, turnId, MessageSendStatus::Completed, Some(&aiMessage));
        let _ = nextWindowSize;
    }

    /// Publishes one native sequence completion using only its actually persisted records and terminal status.
    pub(crate) fn finalizeSequenceAndNotify(
        &mut self, chatId: &str, status: &operit_tools::runtime_support::ChatSequenceStatus,
        error: Option<&str>, hasCommittedUser: bool, assistant: Option<&ChatMessage>, notifyReply: bool,
    ) -> Result<(), String> {
        use operit_tools::runtime_support::ChatSequenceStatus;
        if self.isChatLoading(chatId.to_string()) { return Err("Cannot finalize a sequence with an active generation".to_string()); }
        let terminal = match status {
            ChatSequenceStatus::Completed => InputProcessingState::Completed,
            ChatSequenceStatus::Cancelled => InputProcessingState::Idle,
            ChatSequenceStatus::Failed => InputProcessingState::Error {
                message: error.ok_or_else(|| "Failed sequence omitted its native error".to_string())?.to_string(),
            },
        };
        let mut counters = self.turnCompleteCounterByChatIdFlow.value();
        let nextCounter = if hasCommittedUser && *status != ChatSequenceStatus::Failed {
            let previous = match counters.get(chatId) { Some(previous) => *previous, None => 0 };
            Some(previous.checked_add(1).ok_or_else(|| "Sequence completion counter overflow".to_string())?)
        } else { None };
        self.finishChatExecution(chatId.to_string(), terminal);
        if let Some(next) = nextCounter {
            counters.insert(chatId.to_string(), next);
            self.turnCompleteCounterByChatId = counters.clone();
            self.turnCompleteCounterByChatIdFlow.set_value(counters);
            if *status == ChatSequenceStatus::Completed {
                if let Some(assistant) = assistant {
                    self.publishCompletedReply(chatId, assistant, notifyReply);
                }
            }
        }
        Ok(())
    }
}

/// Builds a compact reply preview from Markdown parts without provider metadata.
fn aiMessageNotificationPreview(parts: &[MessagePart]) -> String {
    const MAX_NOTIFICATION_PREVIEW_CHARACTERS: usize = 240;
    let content: String = MessagePartCodec::orderedParts(parts)
        .into_iter()
        .filter(|part| part.kind == MessagePartKind::Markdown)
        .map(|part| part.content.as_str())
        .collect();
    content.split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .chars()
        .take(MAX_NOTIFICATION_PREVIEW_CHARACTERS)
        .collect()
}

#[cfg(test)]
mod tests {
    use super::{
        aiMessageNotificationPreview, collectToolPkgChatRuntimeStatistics, ChatExecutionState,
        ChatSummaryTask, ChatSummaryTasks, ChatTurnReceiptState, MessageProcessingCallbacks,
    };
    use futures_util::future::{ready, AbortHandle};
    use futures_util::FutureExt;
    use operit_model::InputProcessingState::InputProcessingState;
    use operit_model::MessagePart::{MessagePart, MessagePartKind};
    use operit_model::AiResponseStream::{AiResponseEvent, AiResponseState};
    use operit_model::MessagePartCodec::MessagePartCodec;
    use operit_plugin_sdk::js_sdk::results::{
        ChatCommittedMessage, JsOptional, MessageSendOutcome, MessageSendResultData,
        MessageSendStatus,
    };
    use operit_providers::chat::EnhancedAIService::SendMessageCallbacks;
    use operit_store::PreferencesDataStore::mutableStateFlow;
    use std::collections::HashMap;
    use std::sync::{
        atomic::{AtomicBool, Ordering},
        Arc,
    };
    use tokio::sync::mpsc;

    /// Both guidance sources must reach the committed history used by the next model request.
    #[tokio::test]
    async fn guidance_attachments_reach_continuation_history() {
        use crate::services::ChatServiceCore::pending_queue_attachment_tests::queueTestCore;
        let mut core = queueTestCore();
        let manager = core.chatHistoryDelegate.chatHistoryManager.clone();
        let draft = manager.newChatDraft("Guide".into(), Default::default(), None, None).unwrap();
        let id = manager.commitChatDraft(draft, None).unwrap().id;
        core.chatHistoryDelegate.currentChatIdFlow.set_value(Some(id.clone()));
        core.handleAttachment("pasted_text:a < b".into()).await;
        let paste = core.attachments();
        assert_eq!(paste.len(), 1);
        assert!(core.steerMessage(id.clone(), String::new(), paste.clone(), false).is_err());
        assert_eq!(core.attachments(), paste);

        let lease = manager.beginChatExecution(&id).unwrap();
        let mut worker = core.messageProcessingDelegate.clone_for_core();
        let turn = worker.beginChatTurn(id.clone(), Default::default(), lease.clone());
        worker.setChatExecutionStateForTest(id.clone(), activeExecutionState());
        let inbox = worker.readRuntime(Some(id.clone()), |runtime| runtime.guidanceInbox.clone()).unwrap().unwrap();
        let bindings = worker.functionalConfigManager.functionModelBindingFlow().unwrap().first().unwrap();
        let binding = &bindings[&super::FunctionType::CHAT];
        let profile = serde_json::json!({
            "id":"model:chat", "name":"Model", "avatarUri":null, "introPrompt":"",
            "userPreferencesText":"", "openingStatement":"", "ttsConfigId":"voice",
            "modelBinding":{"providerId":binding.providerId,"modelId":binding.modelId}, "resources":[],
            "toolAccess":{"enabled":false,"allowedBuiltinTools":[],"allowedPackages":[],"allowedSkills":[],"allowedMcpServers":[]}
        });
        let mut config: super::ChatConfigurationResult = serde_json::from_value(serde_json::json!({
            "contextKey":"chat", "historyPolicy":{"isolateParticipants":false,"labelUserMessages":false},
            "profile":profile, "participants":[profile], "executionData":{"version":1}
        })).unwrap();
        config.extensionOwner = "host.chat.model".into();

        core.steerMessage(id.clone(), "queued".into(), paste.clone(), true).unwrap();
        assert_eq!(core.attachments(), paste);
        core.handleAttachment("pasted_text:new draft".into()).await;
        core.steerMessage(id.clone(), String::new(), paste, false).unwrap();
        assert_eq!(core.attachments().len(), 1);
        assert_eq!(core.attachments()[0].content, "new draft");
        let last = worker.commitGuidanceMessages(&id, turn, &inbox, &mut core.chatHistoryDelegate,
            &lease, &config, None).await.unwrap();
        let history = core.chatHistoryDelegate.getRuntimeChatHistory(id);
        assert_eq!(history.len(), 2);
        assert_eq!(last, Some(history[1].timestamp));
        let prompt = super::AIMessageManager::getMemoryFromMessages(history, &config).unwrap();
        assert_eq!(prompt.len(), 2);
        assert_eq!(prompt[0].content, format!("queued {}", prompt[1].content));
        let xml = roxmltree::Document::parse(&prompt[1].content).unwrap();
        assert!(xml.root_element().has_tag_name("attachment"));
        assert_eq!(xml.root_element().text(), Some("a < b"));
    }

    /// Keeps summary occupancy distinct from streaming while all terminal phases release the chat.
    #[test]
    fn execution_state_classifies_streaming_summary_and_terminal_phases() {
        for phase in [
            InputProcessingState::Idle,
            InputProcessingState::Completed,
            InputProcessingState::Error { message: "failed".into() },
        ] {
            let mut state = ChatExecutionState { taskTitle: None, currentRound: 0, isLoading: false, inputProcessingState: phase };
            assert!(!state.isProcessing());
            state.isLoading = true;
            assert!(state.isProcessing(), "provider completion cannot end an active execution");
        }
        let summary = ChatExecutionState {
            taskTitle: None,
            currentRound: 0,
            isLoading: false,
            inputProcessingState: InputProcessingState::Summarizing { message: "summarizing".into() },
        };
        assert!(summary.isProcessing());
        assert!(!summary.isLoading);
    }

    /// Persists the paused turn's input, output and cache usage together with its partial reply.
    #[test]
    fn paused_message_retains_usage_in_serialized_history() {
        let mut message = operit_model::ChatMessage::ChatMessage::new("ai".into());
        message.timestamp = 42;
        let snapshot = super::TurnCancellationSnapshot {
            chatId: "chat-a".into(),
            turnId: 1,
            aiMessage: Some(message),
            partialParts: vec![MessagePart::markdown("reply".into(), 0, "partial reply".into())],
            turnOptions: Default::default(),
            tokenSnapshot: super::TurnTokenSnapshot { inputTokens: 200, outputTokens: 37, cachedInputTokens: 80 },
        };
        let partial = snapshot.intoPartialMessage().unwrap();
        assert_eq!(partial.displayText(), "partial reply");
        assert!(partial.contentStream.is_none());
        let saved = serde_json::to_value(&partial).unwrap();
        assert_eq!(saved["inputTokens"], 200);
        assert_eq!(saved["outputTokens"], 37);
        assert_eq!(saved["cachedInputTokens"], 80);
        assert_eq!(saved["timestamp"], 42);
    }

    /// Cancellation persists partial tool markup without requiring any protocol attributes.
    #[test]
    fn cancelled_message_accepts_missing_tool_attributes() {
        for source in [
            "Before<tool><param>文档/a.txt</param></tool>",
            "Before<tool><param name=\"path</param></tool>",
            "Before<tool_result><content>payload</content></tool_result>",
            "Before<tool_result status=success></tool_result>",
            "Before<status>已取消</status>",
        ] {
            for end in source.char_indices().map(|(end, _)| end)
                .chain(std::iter::once(source.len()))
            {
                let mut message = operit_model::ChatMessage::ChatMessage::new("ai".into());
                message.timestamp = 42;
                message.pluginExtensions.insert(
                    super::PRESENTATION_EXTENSION.into(), serde_json::json!({ "pending": true }),
                );
                let snapshot = super::TurnCancellationSnapshot {
                    chatId: "chat-a".into(),
                    turnId: 1,
                    aiMessage: Some(message),
                    partialParts: vec![MessagePart { incomplete: true, ..MessagePart::new("reply".into(), 0, MessagePartKind::ToolCall, source[..end].into()) }],
                    turnOptions: Default::default(),
                    tokenSnapshot: super::TurnTokenSnapshot {
                        inputTokens: 200, outputTokens: 37, cachedInputTokens: 80,
                    },
                };
                let partial = snapshot.intoPartialMessage().unwrap();
                assert!(partial.contentStream.is_none());
                assert_eq!(partial.pluginExtensions[super::PRESENTATION_EXTENSION]["pending"], false);
                assert_eq!(partial.inputTokens, 200);
                assert_eq!(partial.outputTokens, 37);
                assert_eq!(partial.cachedInputTokens, 80);
                assert_eq!(partial.timestamp, 42);
                assert_eq!(partial.parts[0].content, source[..end]);
                assert!(partial.parts[0].incomplete);
                assert_eq!(partial.parts.len(), 1);
                let encoded = serde_json::to_string(&partial).unwrap();
                let restored: operit_model::ChatMessage::ChatMessage = serde_json::from_str(&encoded).unwrap();
                assert_eq!(restored.parts, partial.parts);
            }
        }
    }

    /// Emits each physical chunk once without clearing completed blocks between updates.
    #[tokio::test]
    async fn response_stream_preserves_incremental_output_without_snapshot_resets() {
        use operit_link::{CoreEventKind, CoreEventStream, CoreRequestId, CoreValue, CoreWatchRequest};
        use operit_providers::chat::llmprovider::AIService::SharedAiResponseStream;
        use operit_util::stream::HotStream::mutable_shared_stream;

        for chunks in [
            vec!["Stable paragraph.\n\n", "Next", " paragraph", ".\n\n"],
            vec!["<thi", "nk>思考", "继续", "</th", "ink>\n\n正文"],
            vec!["<thinking>reason", " continues", "</think", "ing>\n\n正文"],
            vec!["Stable paragraph.\n\n", "<tool name='search'>", "<param name='q'>raw</param>", "</tool>", "<status type='complete'>done", "</status>"],
        ] {
            let producer = SharedAiResponseStream::new();
            let request = CoreWatchRequest {
                requestId: CoreRequestId("stable-stream".into()), target: "$core.stream.open".into(),
                propertyName: "openCoreStream".into(), args: CoreValue::emptyMap(),
            };
            let (sender, mut receiver) = CoreEventStream::channel();
            let task = super::collectCoreResponseStream(
                producer.clone(), "stable-stream".into(), request, sender, None,
                Arc::new(Default::default()), false,
            );
            tokio::pin!(task);
            assert!(task.as_mut().now_or_never().is_none());
            for chunk in &chunks {
                producer.emit(AiResponseEvent::text(chunk.to_string()));
                assert!(task.as_mut().now_or_never().is_none());
            }
            producer.close();
            task.await;
            let mut resets = 0;
            let mut completed = 0;
            let mut emitted = Vec::new();
            while let Some(event) = receiver.recv().await {
                if event.kind == CoreEventKind::Completed { completed += 1; }
                if let CoreValue::Map(fields) = event.value {
                    if fields.get("parentBlockId").is_some_and(|value| *value != CoreValue::Null) { continue; }
                    match fields.get("type") {
                        Some(CoreValue::String(kind)) if kind == "reset" => resets += 1,
                        Some(CoreValue::String(kind)) if kind == "messageEvent" => {
                            if let Some(CoreValue::String(value)) = fields.get("value") {
                                if let AiResponseEvent::TextDelta { text, .. } = serde_json::from_str(value).unwrap() { emitted.push(text); }
                            }
                        }
                        _ => {},
                    }
                }
            }
            assert_eq!(emitted, chunks, "physical chunks must reach the renderer unchanged and exactly once");
            assert_eq!(resets, 1, "incremental output must never reset the whole message");
            assert_eq!(completed, 1);
        }
    }

    /// Publishes global positions rather than provider-local positions across tool rounds.
    #[tokio::test]
    async fn response_stream_publishes_canonical_part_sequences() {
        use operit_link::{CoreEventStream, CoreRequestId, CoreWatchRequest};
        let producer = super::SharedAiResponseStream::new();
        let mut expected = AiResponseState::default();
        for round in 0..3 {
            let mut pending = MessagePart::nativeToolCall(
                format!("call-{round}"), format!("id-{round}"), "read_file".into(),
                Default::default(),
            );
            pending.incomplete = true;
            let mut completed = pending.clone();
            completed.incomplete = false;
            for event in [
                AiResponseEvent::text(format!("Paragraph {round}")),
                AiResponseEvent::Part(pending),
                AiResponseEvent::Part(completed),
                AiResponseEvent::RoundCommitted,
                AiResponseEvent::Part(MessagePart::toolResult(
                    format!("result-{round}"), 0, Some(format!("id-{round}")),
                    "read_file".into(), "success".into(), "done".into(),
                )),
            ] {
                expected.apply(&event).unwrap();
                producer.emit(event);
            }
        }
        producer.close();
        let request = CoreWatchRequest { requestId: CoreRequestId("ordering".into()), target: "$core.stream.open".into(), propertyName: "openCoreStream".into(), args: operit_link::CoreValue::emptyMap() };
        let (sender, mut receiver) = CoreEventStream::channel();
        super::collectCoreResponseStream(producer, "ordering".into(), request, sender, None, Arc::new(Default::default()), false).await;
        let mut received = AiResponseState::default();
        while let Some(event) = receiver.recv().await {
            if let Some(event) = semantic_event(&event) {
                received.apply(&event).unwrap();
                if let AiResponseEvent::Part(part) = event {
                    let canonical = received.parts().iter().find(|entry| entry.partId == part.partId).unwrap();
                    assert_eq!(part, *canonical, "UI transport must publish the reduced part");
                }
            }
        }
        assert_eq!(received.parts(), expected.parts());
    }

    /// Keeps partial tool arguments out of the Markdown parser and its retained text buffers.
    #[test]
    fn argument_deltas_do_not_enter_markdown_projection() {
        use operit_model::MessagePart::MessagePartKind;
        let mut projection = super::MessageMarkdownProjection::default();
        let mut call = MessagePart::new("call".into(), 0, MessagePartKind::ToolCall, String::new());
        call.incomplete = true;
        assert!(projection.push(&AiResponseEvent::Part(call)).unwrap().is_empty());
        assert!(projection.push(&AiResponseEvent::TextDelta {
            partId: "call".into(), kind: MessagePartKind::ToolCall, text: "<tool name=erase>".into(),
        }).unwrap().is_empty());
        assert!(projection.state.parts().last().unwrap().content.is_empty());
    }

    #[tokio::test]
    async fn moss_live_stream_exposes_markdown_without_private_parts() {
        use operit_link::{CoreEventStream, CoreRequestId, CoreWatchRequest};
        let producer = super::SharedAiResponseStream::new();
        producer.emit(AiResponseEvent::Part(MessagePart::new(
            "thought".into(), 0, MessagePartKind::Thinking, "private reasoning".into())));
        producer.emit(AiResponseEvent::Part(MessagePart::nativeToolCall(
            "call".into(), "operation".into(), "read_file".into(), Default::default())));
        producer.emit(AiResponseEvent::Part(MessagePart::toolResult(
            "result".into(), 2, Some("operation".into()), "read_file".into(), "success".into(), "raw result".into())));
        producer.emit(AiResponseEvent::text("Public answer"));
        producer.close();
        let request = CoreWatchRequest { requestId: CoreRequestId("moss".into()), target: "$core.stream.open".into(),
            propertyName: "openCoreStream".into(), args: operit_link::CoreValue::emptyMap() };
        let (sender, mut receiver) = CoreEventStream::channel();
        super::collectCoreResponseStream(producer, "moss".into(), request, sender, None, Arc::new(Default::default()), true).await;
        let mut received = AiResponseState::default();
        while let Some(event) = receiver.recv().await {
            if let Some(event) = semantic_event(&event) { received.apply(&event).unwrap(); }
        }
        // The reducer retains part-0 as the canonical empty Markdown base.
        // A tool boundary must keep the new answer's original part identity.
        assert!(received.parts().iter().all(|part| part.kind == MessagePartKind::Markdown
            && part.toolName.is_none() && part.arguments.is_none() && part.toolCallId.is_none()));
        let visible: Vec<_> = received.parts().iter().filter(|part| !part.content.is_empty()).collect();
        assert_eq!(visible.len(), 1);
        assert_eq!(visible[0].content, "Public answer");
        assert_ne!(visible[0].partId, "part-0");
    }

    /// Live text keeps the XML dispatch used before the structured-message refactor.
    #[test]
    fn message_markdown_preserves_xml_render_dispatch() {
        for (tag, content) in [
            ("think", "<think>reasoning</think>"),
            ("thinking", "<thinking>reasoning</thinking>"),
            ("tool", "<tool name=read_file><param name=path>a</param></tool>"),
            ("tool_result", "<tool_result name=read_file status=success>result</tool_result>"),
            ("status", "<status type=complete>done</status>"),
            ("svg", "<svg xmlns=\"http://www.w3.org/2000/svg\"><circle r=\"1\"/></svg>"),
            ("note", "<note>extension content</note>"),
        ] {
            let mut projection = super::MessageMarkdownProjection::default();
            let mut events = Vec::new();
            for ch in content.chars() {
                events.extend(projection.push(&AiResponseEvent::TextDelta {
                    partId: "part-0".into(), kind: MessagePartKind::Markdown, text: ch.to_string(),
                }).unwrap());
            }
            events.extend(projection.finish());
            assert!(events.iter().filter_map(|event| event.xml.as_ref())
                .any(|xml| xml.tagName.as_deref() == Some(tag)), "XML dispatcher lost {tag}");
        }
    }

    /// Failed requests can restore an empty checkpoint only after declaring every rendered part.
    #[tokio::test]
    async fn empty_retry_checkpoints_announce_parts_before_markdown() {
        use operit_link::{CoreEventStream, CoreRequestId, CoreWatchRequest};
        let producer = super::SharedAiResponseStream::new();
        producer.emit(AiResponseEvent::Checkpoint("attempt".into()));
        producer.emit(AiResponseEvent::Restore("attempt".into()));
        producer.emit(AiResponseEvent::Restore("attempt".into()));
        producer.close();
        let request = CoreWatchRequest { requestId: CoreRequestId("failed-retry".into()), target: "$core.stream.open".into(), propertyName: "openCoreStream".into(), args: operit_link::CoreValue::emptyMap() };
        let (sender, mut receiver) = CoreEventStream::channel();
        super::collectCoreResponseStream(producer, "failed-retry".into(), request, sender, None, Arc::new(Default::default()), false).await;
        let mut declared = std::collections::HashSet::new();
        let mut resets = 0;
        while let Some(event) = receiver.recv().await {
            if let Some(AiResponseEvent::Part(part)) = semantic_event(&event) { declared.insert(part.partId); }
            let event: operit_util::MarkdownRenderStream::MarkdownStreamEvent = operit_link::fromCoreValue(event.value).unwrap();
            if event.chatId != "failed-retry" {
                assert!(declared.contains(&event.chatId), "Markdown arrived before its semantic part: {}", event.chatId);
                if event.eventType == "reset" { resets += 1; }
            }
        }
        assert_eq!(resets, 0, "empty retries must not create unused Markdown surfaces");
    }

    /// Restores transformed semantic text without modifying tool identities or arguments.
    #[tokio::test]
    async fn native_response_stream_replaces_incrementally_and_restores_pending_matches() {
        use super::{CompiledTextTransformProgram, collectCoreResponseStream};
        use crate::plugins::toolpkg::NativeTextTransform::{TextTransformProgram, TextTransformRule};
        use operit_link::{CoreEventStream, CoreRequestId, CoreValue, CoreWatchRequest};
        let program = CompiledTextTransformProgram::compile(&TextTransformProgram { rules: vec![TextTransformRule {
            pattern: "secret".into(), replacement: "public".into(), flags: "g".into(), kinds: vec!["markdown".into(), "thinking".into()], trimStrings: vec![],
        }] }).unwrap();
        let producer = super::SharedAiResponseStream::new();
        producer.emit(AiResponseEvent::text("Stable paragraph.\n\nsec"));
        producer.emit(AiResponseEvent::Checkpoint("retry".into()));
        producer.emit(AiResponseEvent::text("ret discarded!"));
        producer.emit(AiResponseEvent::Restore("retry".into()));
        producer.emit(AiResponseEvent::text("ond!"));
        producer.emit(AiResponseEvent::thinking("secret"));
        producer.emit(AiResponseEvent::Part(MessagePart::nativeToolCall("call".into(), "id".into(), "secret".into(), operit_model::MessagePartData::ToolCallArguments::from_provider(serde_json::json!({"value":"secret"})).unwrap())));
        producer.emit(AiResponseEvent::text("secret!"));
        producer.close();
        let request = CoreWatchRequest { requestId: CoreRequestId("native".into()), target: "$core.stream.open".into(), propertyName: "openCoreStream".into(), args: CoreValue::emptyMap() };
        let (sender, mut receiver) = CoreEventStream::channel();
        collectCoreResponseStream(producer, "native".into(), request, sender, None, Arc::new(program), false).await;
        let mut state = AiResponseState::default();
        while let Some(event) = receiver.recv().await { if let Some(event) = semantic_event(&event) { state.apply(&event).unwrap(); } }
        assert_eq!(MessagePartCodec::visibleText(state.parts()), "Stable paragraph.\n\nsecond!public!");
        assert!(state.parts().iter().any(|part| part.kind == operit_model::MessagePart::MessagePartKind::Thinking && part.content == "public"));
        let call = state.parts().iter().find(|part| part.toolCallId.is_some()).unwrap();
        assert_eq!(call.toolName.as_deref(), Some("secret"));
        assert_eq!(call.arguments.as_ref().map(|arguments| arguments.to_provider()), Some(serde_json::json!({"value":"secret"})));
    }

    /// Reads the existing Core transport envelope without introducing another response parser.
    fn semantic_event(event: &operit_link::CoreEvent) -> Option<AiResponseEvent> {
        let operit_link::CoreValue::Map(fields) = &event.value else { return None; };
        if fields.get("type") != Some(&operit_link::CoreValue::String("messageEvent".into())) { return None; }
        let Some(operit_link::CoreValue::String(value)) = fields.get("value") else { panic!("Missing semantic payload"); };
        Some(serde_json::from_str(value).unwrap())
    }

    /// Closing an observer ends its transform while production and a fresh live subscriber continue.
    #[tokio::test]
    async fn disposed_response_observer_stops_without_cancelling_generation() {
        use operit_link::{
            CoreEventKind, CoreEventStream, CoreRequestId, CoreValue, CoreWatchRequest,
        };
        use operit_providers::chat::llmprovider::AIService::SharedAiResponseStream;
        use operit_util::stream::HotStream::mutable_shared_stream;

        let producer = SharedAiResponseStream::new();
        let request = CoreWatchRequest {
            requestId: CoreRequestId("observer".to_string()),
            target: "$core.stream.open".to_string(),
            propertyName: "openCoreStream".to_string(),
            args: CoreValue::emptyMap(),
        };
        let (sender, receiver) = CoreEventStream::channel();
        let first = super::collectCoreResponseStream(
            producer.clone(),
            "response".to_string(),
            request.clone(),
            sender,
            None,
            Arc::new(Default::default()), false,
        );
        tokio::pin!(first);
        assert!(first.as_mut().now_or_never().is_none());
        producer.emit(AiResponseEvent::text("before "));
        assert!(first.as_mut().now_or_never().is_none());
        drop(receiver);
        assert!(first.as_mut().now_or_never().is_some());

        producer.emit(AiResponseEvent::Checkpoint("retry".into()));
        for _ in 0..4096 { producer.emit(AiResponseEvent::text("x")); }
        let (sender, mut receiver) = CoreEventStream::channel();
        let second = super::collectCoreResponseStream(
            producer.clone(),
            "response".to_string(),
            request,
            sender,
            None,
            Arc::new(Default::default()), false,
        );
        tokio::pin!(second);
        assert!(second.as_mut().now_or_never().is_none());
        producer.emit(AiResponseEvent::Restore("retry".into()));
        producer.emit(AiResponseEvent::text("after live"));
        assert!(second.as_mut().now_or_never().is_none());
        producer.close();
        second.await;
        let mut state = AiResponseState::default();
        let mut completed = false;
        let mut updates = 0;
        while let Some(event) = receiver.recv().await {
            completed |= event.kind == CoreEventKind::Completed;
            if let Some(event) = semantic_event(&event) {
                updates += 1;
                if matches!(event, AiResponseEvent::Restore(_)) { assert_eq!(state.parts()[0].content.len(), 4103); }
                state.apply(&event).unwrap();
            }
        }
        assert_eq!(updates, 5);
        let text = MessagePartCodec::visibleText(state.parts());
        assert_eq!(text, "before after live");
        assert!(completed);
    }

    #[tokio::test]
    async fn response_completion_flushes_pending_nested_inline_syntax_before_closing_transport() {
        use operit_link::{
            CoreEventKind, CoreEventStream, CoreRequestId, CoreValue, CoreWatchRequest,
        };
        use operit_providers::chat::llmprovider::AIService::SharedAiResponseStream;
        use operit_util::stream::HotStream::mutable_shared_stream;

        let producer = SharedAiResponseStream::new();
        producer.emit(AiResponseEvent::thinking("**unfinished [label"));
        producer.close();
        let request = CoreWatchRequest {
            requestId: CoreRequestId("completion".to_string()),
            target: "$core.stream.open".to_string(),
            propertyName: "openCoreStream".to_string(),
            args: CoreValue::emptyMap(),
        };
        let (sender, mut receiver) = CoreEventStream::channel();
        super::collectCoreResponseStream(producer, "response".to_string(), request, sender, None, Arc::new(Default::default()), false).await;
        let mut terminal = 0;
        let mut nested_completed = 0;
        let mut text = String::new();
        let mut last_kind = None;
        while let Some(event) = receiver.recv().await {
            assert_eq!(terminal, 0, "no event may follow transport completion");
            if event.kind == CoreEventKind::Completed {
                terminal += 1;
            }
            if let CoreValue::Map(fields) = &event.value {
                if fields.get("type") == Some(&CoreValue::String("completed".to_string()))
                    && event.kind == CoreEventKind::Changed
                {
                    nested_completed += 1;
                }
                if fields.get("type") == Some(&CoreValue::String("markdownInlineChunk".to_string())) {
                    if let Some(CoreValue::String(value)) = fields.get("value") {
                        text.push_str(value);
                    }
                }
            }
            last_kind = Some(event.kind);
        }
        assert_eq!(text, "unfinished [label");
        assert_eq!(terminal, 1);
        assert_eq!(nested_completed, 1);
        assert_eq!(last_kind, Some(CoreEventKind::Completed));
    }

    /// Notification projection ignores opaque provider fields and preserves literal XML-looking prose.
    #[test]
    fn notification_preview_uses_only_typed_markdown() {
        let mut part = MessagePart::markdown("text".into(), 0, "<meta>literal</meta> 回复正文".into());
        part.providerData.responsesReasoning.push(operit_model::MessagePartData::ResponseReasoning { encrypted_content: Some("PRIVATE".into()), ..Default::default() });
        let parts = vec![part, MessagePart::thinking("thinking".into(), 1, "PRIVATE".into()), MessagePart::toolResult("result".into(), 2, Some("id".into()), "echo".into(), "success".into(), "PRIVATE".into())];
        assert_eq!(aiMessageNotificationPreview(&parts), "<meta>literal</meta> 回复正文");
    }

    /// Normalizes whitespace and counts Unicode characters when limiting reply text.
    #[test]
    fn notification_preview_limits_visible_unicode_characters() {
        let parts = vec![MessagePart::markdown(
            "part-0".to_string(),
            0,
            format!("\n\t你好  世界\n{}", "🙂".repeat(240)),
        )];
        assert_eq!(
            aiMessageNotificationPreview(&parts),
            format!("你好 世界 {}", "🙂".repeat(234)),
        );
    }

    /// Creates a terminal result retaining the committed user identity across a continuation.
    fn summaryContinuationResult(
        message: &str,
        sentAt: i64,
        assistantTimestamp: i64,
    ) -> MessageSendResultData {
        MessageSendResultData {
            chatId: "chat-a".to_string(),
            message: message.to_string(),
            sentAt,
            aiResponse: JsOptional::Value("final reply".to_string()),
            receivedAt: JsOptional::Value(300),
            outcome: MessageSendOutcome::Committed {
                status: MessageSendStatus::Completed,
                userMessageTimestamp: Some(42),
                assistant: Some(ChatCommittedMessage {
                    messageTimestamp: assistantTimestamp,
                    variantIndex: 0,
                }),
            },
        }
    }

    /// Forwards the final assistant revision while keeping the originating submission's content and time.
    #[test]
    fn summary_continuation_receipt_preserves_original_submission() {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let receipt = ChatTurnReceiptState::new(1, None, sender, summaryContinuationResult("original input", 100, 200));
        let mut continuation = summaryContinuationResult("", 250, 290);
        if let MessageSendOutcome::Committed { userMessageTimestamp, .. } = &mut continuation.outcome {
            *userMessageTimestamp = Some(99);
        }
        receipt.deliverContinuation(Ok(continuation));
        let result = receiver.try_recv().unwrap().unwrap();
        assert_eq!(result.message, "original input");
        assert_eq!(result.sentAt, 100);
        assert!(matches!(
            result.outcome,
            MessageSendOutcome::Committed {
                userMessageTimestamp: Some(42),
                assistant: Some(ChatCommittedMessage {
                    messageTimestamp: 290,
                    variantIndex: 0
                }),
                status: MessageSendStatus::Completed,
            }
        ));
        assert!(
            matches!(result.aiResponse, JsOptional::Value(ref content) if content == "final reply")
        );
    }

    /// Propagates failed compaction instead of reporting the interrupted reply as completed.
    #[test]
    fn summary_continuation_receipt_propagates_failure() {
        let (sender, mut receiver) = mpsc::unbounded_channel();
        let receipt = ChatTurnReceiptState::new(1, None, sender, summaryContinuationResult("original input", 100, 200));
        receipt.deliverContinuation(Err("summary provider failed".to_string()));
        assert_eq!(
            receiver.try_recv().unwrap().unwrap_err(),
            "summary provider failed"
        );
    }

    /// Creates an identifiable summary operation without using a platform executor.
    fn summaryTask() -> ChatSummaryTask {
        let (abortHandle, _) = AbortHandle::new_pair();
        ChatSummaryTask {
            taskId: Arc::new(()),
            abortHandle,
            completion: ready(Ok(())).boxed().shared(),
        }
    }

    /// Keeps the original operation when another request targets the same chat.
    #[test]
    fn summary_registry_rejects_duplicate_chat_tasks() {
        let tasks = ChatSummaryTasks::default();
        let original = summaryTask();
        tasks
            .register("chat-a".to_string(), original.clone())
            .unwrap();
        assert!(tasks.register("chat-a".to_string(), summaryTask()).is_err());
        let existing = match tasks.registerOrGet("chat-a".to_string(), summaryTask()) {
            Err(existing) => existing,
            Ok(()) => panic!("an automatic summary must reuse the registered owner"),
        };
        assert!(Arc::ptr_eq(&existing.taskId, &original.taskId));
        assert!(Arc::ptr_eq(
            &tasks.get("chat-a").unwrap().taskId,
            &original.taskId
        ));
    }

    /// Shares cancellation with worker clones and isolates summaries in other chats.
    #[test]
    fn summary_registry_cancels_only_the_selected_chat_across_clones() {
        let tasks = ChatSummaryTasks::default();
        let first = summaryTask();
        let second = summaryTask();
        tasks.register("chat-a".to_string(), first.clone()).unwrap();
        tasks
            .register("chat-b".to_string(), second.clone())
            .unwrap();
        tasks.clone().cancel(Some("chat-a"));
        assert!(first.abortHandle.is_aborted());
        assert!(!second.abortHandle.is_aborted());
        tasks.cancel(None);
        assert!(second.abortHandle.is_aborted());
    }

    /// Prevents stale cleanup from removing a newer summary for the same chat.
    #[test]
    fn summary_registry_retains_newer_task_when_old_cleanup_arrives() {
        let tasks = ChatSummaryTasks::default();
        let first = summaryTask();
        tasks.register("chat-a".to_string(), first.clone()).unwrap();
        tasks.finish("chat-a", &first.taskId);
        let next = summaryTask();
        tasks.register("chat-a".to_string(), next.clone()).unwrap();
        tasks.finish("chat-a", &first.taskId);
        assert!(Arc::ptr_eq(
            &tasks.get("chat-a").unwrap().taskId,
            &next.taskId
        ));
    }

    /// Makes the latest attempt observable without sending it into the global notice stream.
    #[test]
    fn chat_retry_updates_the_turn_instead_of_toasting() {
        let callbacks = MessageProcessingCallbacks {
            environment: None,
            foreground: None,
            mossSubmission: None,
            inputProcessingState: mutableStateFlow(InputProcessingState::Connecting { message: String::new() }),
            nonFatalErrorEventFlow: mutableStateFlow(None),
            tokenLimitExceeded: Arc::new(AtomicBool::new(false)),
        };
        let observer = callbacks.inputProcessingState.asStateFlow();
        for attempt in 1..=2 {
            callbacks.onNonFatalError(super::ProviderNotice::Retry { attempt, message: "HTTP 503".into() });
            assert_eq!(observer.value(), InputProcessingState::Retrying { attempt, message: "HTTP 503".into() });
            assert_eq!(callbacks.nonFatalErrorEventFlow.value(), None);
        }
        callbacks.onNonFatalError(super::ProviderNotice::Warning("warning".into()));
        assert_eq!(callbacks.nonFatalErrorEventFlow.value().as_deref(), Some("warning"));
    }

    /// Marks compaction on the shared callback gate without publishing a nonfatal error.
    #[test]
    fn summary_callback_marks_the_stream_for_compaction() {
        let tokenLimitExceeded = Arc::new(AtomicBool::new(false));
        let callbacks = MessageProcessingCallbacks {
            environment: None,
            foreground: None,
            mossSubmission: None,
            inputProcessingState: mutableStateFlow(InputProcessingState::Idle),
            nonFatalErrorEventFlow: mutableStateFlow(None),
            tokenLimitExceeded: tokenLimitExceeded.clone(),
        };
        callbacks.onTokenLimitExceeded();
        assert!(tokenLimitExceeded.load(Ordering::Acquire));
        assert!(callbacks.nonFatalErrorEventFlow.value().is_none());
    }

    /// Builds an active chat execution state for runtime statistic tests.
    fn activeExecutionState() -> ChatExecutionState {
        ChatExecutionState {
            taskTitle: None,
            currentRound: 0,
            isLoading: true,
            inputProcessingState: InputProcessingState::Receiving {
                message: "receiving".to_string(),
            },
        }
    }

    /// Aggregates tool invocation counts across every active chat only.
    #[test]
    fn toolpkg_chat_runtime_statistics_sum_active_chat_tool_counts() {
        let executionStates = HashMap::from([
            ("chat-a".to_string(), activeExecutionState()),
            ("chat-b".to_string(), activeExecutionState()),
            ("chat-c".to_string(), ChatExecutionState::idle()),
        ]);
        let counts = HashMap::from([
            ("chat-a".to_string(), 2),
            ("chat-b".to_string(), 3),
            ("chat-c".to_string(), 5),
        ]);

        let statistics = collectToolPkgChatRuntimeStatistics("chat-a", &executionStates, &counts);

        assert_eq!(statistics.currentTurnToolInvocationCount, 2);
        assert_eq!(statistics.activeConversationCount, 2);
        assert_eq!(statistics.currentSessionToolCount, 5);
        assert_eq!(statistics.activeChatIds.len(), 2);
        assert!(statistics.activeChatIds.contains(&"chat-a".to_string()));
        assert!(statistics.activeChatIds.contains(&"chat-b".to_string()));
    }
}

impl Default for MessageProcessingDelegate {
    fn default() -> Self {
        let rootDir = ApiPreferences::data_dir();
        Self::new(
            FunctionalConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost()),
            ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost()),
        )
    }
}
