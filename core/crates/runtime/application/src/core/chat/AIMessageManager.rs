use std::collections::HashMap;
use std::sync::Arc;
use arc_swap::{ArcSwap, ArcSwapOption};
use crate::services::core::updateSnapshot;

use crate::core::chat::plugins::MessageProcessingPluginRegistry::MessageProcessingHookParams;
use crate::core::chat::ChatEnvironment;
use crate::core::chat::MossContext;
use operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID;
use crate::plugins::toolpkg::ToolPkgMessageProcessingBridge::ToolPkgMessageProcessingBridge;
use crate::data::preferences::ApiPreferences::ApiPreferences;
use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_model::AttachmentInfo::AttachmentInfo;
use operit_model::ChatMessage::ChatMessage;
use operit_model::ChatMessageTimestampAllocator::ChatMessageTimestampAllocator;
use operit_model::MessagePart::{MessagePart, MessagePartKind};
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::PromptFunctionType::PromptFunctionType;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_providers::chat::enhance::InputProcessor::{InputProcessor, ProcessUserInputRequest};
use operit_providers::chat::llmprovider::AIService::{AiServiceError, SharedAiResponseStream};
use operit_providers::chat::llmprovider::MediaLinkParser::MediaLinkParser;
use operit_providers::chat::EnhancedAIService::{
    ChatGuidanceInbox, EnhancedAIService, MessageCancellationToken, ResumeRequest,
    SendMessageCallbacks, SendMessageOptions, SendMessageRuntime,
    SummaryConversationOptions,
};
use operit_providers::runtime_support::ChatConfigurationResult;
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use operit_store::PreferencesDataStore::FlowLike;
use operit_util::stream::RevisableTextStream::with_event_channel_shared;
use operit_util::stream::Stream::Stream;
use operit_util::AppLogger::AppLogger;
use operit_util::ChainLogger::{self, PLUGIN_CHAIN, RECEIVE_CHAIN, SEND_CHAIN};
use operit_util::ChatMarkupRegex::ChatMarkupRegex;
use operit_util::ImagePoolManager::ImagePoolManager;
use operit_util::MediaLinkBuilder::MediaLinkBuilder;
use operit_util::MediaPoolManager::MediaPoolManager;

const DEFAULT_CHAT_KEY: &str = "__DEFAULT_CHAT__";
const MESSAGE_PROCESS_TIMING_TAG: &str = "MessageProcessTiming";
/// Bounds the appended review independently of the model-generated summary.
const MAX_CONVERSATION_REVIEW_ENTRIES: usize = 100;
const CONVERSATION_REVIEW_HEAD_ENTRIES: usize = 30;

pub struct AIMessageManager;

#[derive(Clone, Debug, PartialEq, Eq)]
pub struct MessageTiming {
    pub startedAtMs: u64,
}

#[derive(Clone)]
pub struct BuildUserMessageContentRequest {
    pub localNodeId: Option<String>,
    pub messageText: String,
    pub proxySenderName: Option<String>,
    pub attachments: Vec<AttachmentInfo>,
    pub filesystem: Option<VisualFileSystem>,
    pub workspacePath: Option<String>,
    pub replyToMessage: Option<ChatMessage>,
    pub enableDirectImageProcessing: bool,
    pub enableDirectAudioProcessing: bool,
    pub enableDirectVideoProcessing: bool,
    pub chatId: Option<String>,
    pub participantId: Option<String>,
    /// The owning runtime's prompt hook registry; hooks registered here and only here run.
    pub promptHooks: std::sync::Arc<
        operit_providers::chat::hooks::PromptHookRegistry::PromptHookRegistry,
    >,
}

pub struct SendMessageRequest<'a> {
    pub cancellationToken: MessageCancellationToken,
    pub chatConfiguration: ChatConfigurationResult,
    pub enhancedAiService: &'a mut EnhancedAIService,
    pub guidanceInbox: Option<ChatGuidanceInbox>,
    pub chatId: Option<String>,
    pub messageContent: String,
    pub chatHistory: Vec<ChatMessage>,
    pub promptHistoryOverride: Option<Vec<PromptTurn>>,
    pub workspacePath: Option<String>,
    pub workspaceFolders: Vec<String>,
    pub promptFunctionType: PromptFunctionType,
    pub enableThinking: bool,
    pub maxTokens: i32,
    pub tokenUsageThreshold: f64,
    pub proxySenderName: Option<String>,
    pub chatProviderIdOverride: Option<String>,
    pub chatModelIdOverride: Option<String>,
    pub disableWarning: bool,
    pub callbacks: Option<Arc<dyn SendMessageCallbacks + Send + Sync>>,
    pub onToolInvocation: Option<Arc<dyn Fn(String) + Send + Sync>>,
    pub resume: bool,
}

pub struct StableContextWindowRequest<'a> {
    pub enhancedAiService: &'a mut EnhancedAIService,
    pub chatId: Option<String>,
    pub messageContent: String,
    pub chatHistory: Vec<ChatMessage>,
    pub workspacePath: Option<String>,
    pub workspaceFolders: Vec<String>,
    pub promptFunctionType: PromptFunctionType,
    pub proxySenderName: Option<String>,
    pub chatProviderIdOverride: Option<String>,
    pub chatModelIdOverride: Option<String>,
    pub publishEstimate: bool,
    pub runtime: SendMessageRuntime,
}

/// Owns the cancellation handle and response stream for the same send operation.
#[derive(Clone)]
struct ActiveChatOperation {
    cancellationToken: MessageCancellationToken,
    enhancedAiService: EnhancedAIService,
    responseStream: Option<SharedAiResponseStream>,
}

/// Prevents a completed or cancelled send from cleaning up a newer send for its chat.
#[derive(Clone)]
struct ChatOperationRegistry<T> {
    nextOperationId: u64,
    operations: HashMap<String, (u64, T)>,
}

impl<T> Default for ChatOperationRegistry<T> {
    fn default() -> Self {
        Self {
            nextOperationId: 0,
            operations: HashMap::new(),
        }
    }
}

impl<T> ChatOperationRegistry<T> {
    fn register(&mut self, chatKey: String, operation: T) -> u64 {
        self.nextOperationId = self
            .nextOperationId
            .checked_add(1)
            .expect("chat operation id must not overflow");
        let operationId = self.nextOperationId;
        self.operations.insert(chatKey, (operationId, operation));
        operationId
    }

    /// Checks whether the specified generation still owns this chat key.
    fn contains(&self, chatKey: &str, operationId: u64) -> bool {
        self.operations.get(chatKey).is_some_and(|(id, _)| *id == operationId)
    }

    fn get_mut(&mut self, chatKey: &str, operationId: u64) -> Option<&mut T> {
        self.operations
            .get_mut(chatKey)
            .filter(|(currentId, _)| *currentId == operationId)
            .map(|(_, operation)| operation)
    }

    fn remove(&mut self, chatKey: &str, operationId: u64) -> Option<T> {
        self.get_mut(chatKey, operationId)?;
        self.operations
            .remove(chatKey)
            .map(|(_, operation)| operation)
    }

    fn take(&mut self, chatKey: &str) -> Option<(u64, T)> {
        self.operations.remove(chatKey)
    }

    fn snapshot(&self) -> Vec<(String, u64)> {
        self.operations
            .iter()
            .map(|(chatKey, (operationId, _))| (chatKey.clone(), *operationId))
            .collect()
    }
}

/// One chat-operation state per assembled application runtime, keyed by its tool handler.
struct ChatManagerState {
    operations: ArcSwap<ChatOperationRegistry<ActiveChatOperation>>,
    lastActiveChatKey: ArcSwap<String>,
}

static CHAT_MANAGER_STATES: ArcSwapOption<HashMap<usize, Arc<ChatManagerState>>> =
    ArcSwapOption::const_empty();

/// Returns the canonical chat manager state for this tool handler's runtime.
#[allow(non_snake_case)]
fn chatManagerState(handler: &operit_tools::tools::AIToolHandler::AIToolHandler) -> Arc<ChatManagerState> {
    let key = handler.registryKey();
    if let Some(state) = CHAT_MANAGER_STATES.load().as_ref().and_then(|states| states.get(&key)) {
        return state.clone();
    }
    let state = Arc::new(ChatManagerState {
        operations: ArcSwap::from_pointee(ChatOperationRegistry::default()),
        lastActiveChatKey: ArcSwap::from_pointee(DEFAULT_CHAT_KEY.to_string()),
    });
    let previous = CHAT_MANAGER_STATES.rcu(|current| {
        let mut states = current.as_deref().cloned().unwrap_or_default();
        states.entry(key).or_insert_with(|| state.clone());
        Some(Arc::new(states))
    });
    previous.and_then(|states| states.get(&key).cloned()).unwrap_or(state)
}

pub fn messageTimingNow() -> MessageTiming {
    let startedAtMs = operit_host_api::TimeUtils::currentTimeMillis() as u64;
    MessageTiming { startedAtMs }
}

pub fn logMessageTiming(stage: &str, startTimeMs: MessageTiming, details: Option<String>) {
    let now = operit_host_api::TimeUtils::currentTimeMillis() as u64;
    let elapsed = now.saturating_sub(startTimeMs.startedAtMs);
    let suffix = details
        .filter(|value| !value.trim().is_empty())
        .map(|value| format!(", {value}"))
        .unwrap_or_default();
    AppLogger::v_with_level(
        MESSAGE_PROCESS_TIMING_TAG,
        &format!("{stage} 耗时={elapsed}ms{suffix}"),
        operit_util::AppLogger::VERBOSE_LEVEL_2,
    );
}

impl AIMessageManager {
    /// Records execution ownership and the assistant's display identity separately.
    pub fn applyConfigurationIdentity(message: &mut ChatMessage, configuration: &ChatConfigurationResult) {
        if message.sender == "ai" {
            message.pluginExtensions.insert(
                "host.chat.identity".into(),
                serde_json::json!({
                    "title": configuration.profile.name,
                    "avatarUri": configuration.profile.avatarUri,
                }),
            );
        } else {
            // The configured participant receives user input; it did not author it.
            message.pluginExtensions.remove("host.chat.identity");
        }
        message.pluginExtensions.insert(
            configuration.extensionOwner.clone(),
            serde_json::json!({ "participantId": configuration.profile.id }),
        );
    }

    pub fn initialize(handler: &operit_tools::tools::AIToolHandler::AIToolHandler) {
        let _ = chatManagerState(handler);
    }

    #[allow(non_snake_case)]
    /// Builds user message content with processed text, attachments, workspace, and reply context.
    pub async fn buildUserMessageContent(
        request: BuildUserMessageContentRequest,
    ) -> Result<String, AiServiceError> {
        let promptInputStartTime = messageTimingNow();
        let originalMessageLength = request.messageText.len();
        let processedMessageText = InputProcessor::process_user_input(
            request.promptHooks,
            ProcessUserInputRequest {
                input: request.messageText,
                chat_id: request.chatId.clone(),
                participant_id: request.participantId.clone(),
            },
        )
        .await
        .map_err(AiServiceError::RequestFailed)?;
        logMessageTiming(
            "buildUserMessageContent.processUserInput",
            promptInputStartTime,
            Some(format!(
                "originalLength={}, processedLength={}",
                originalMessageLength,
                processedMessageText.len()
            )),
        );
        let proxySenderTag = match request.proxySenderName {
            Some(proxySenderName)
                if !proxySenderName.trim().is_empty()
                    && !processedMessageText
                        .to_ascii_lowercase()
                        .contains("<proxy_sender") =>
            {
                format!(
                    "<proxy_sender name=\"{}\"/>",
                    proxySenderName.replace('"', "'")
                )
            }
            _ => String::new(),
        };

        let replyTag = match request.replyToMessage.as_ref() {
            Some(message) => Self::buildReplyTag(message),
            None => String::new(),
        };

        let workspaceTag = match request.workspacePath.as_ref().map(|value| value.trim()) {
            Some(path)
                if !path.is_empty()
                    && !processedMessageText
                        .to_ascii_lowercase()
                        .contains("<workspace_attachment") =>
            {
                format!("<workspace_attachment>{path}</workspace_attachment>")
            }
            _ => String::new(),
        };

        let attachmentTags = request
            .attachments
            .iter()
            .map(|attachment| {
                Self::buildAttachmentTag(
                    attachment,
                    request.filesystem.as_ref(),
                    request.localNodeId.as_deref(),
                    request.enableDirectImageProcessing,
                    request.enableDirectAudioProcessing,
                    request.enableDirectVideoProcessing,
                )
                .map_err(AiServiceError::RequestFailed)
            })
            .collect::<Result<Vec<_>, AiServiceError>>()?
            .join(" ");

        Ok([
            proxySenderTag,
            processedMessageText,
            attachmentTags,
            workspaceTag,
            replyTag,
        ]
        .into_iter()
        .filter(|part| !part.trim().is_empty())
        .collect::<Vec<_>>()
        .join(" "))
    }

    /// Serializes original user-only input without selecting a participant, invoking a model, or rewriting submitted text.
    pub(crate) fn buildRecordedUserMessageContent(
        text: &str, attachments: &[AttachmentInfo], reply: Option<&ChatMessage>, localNodeId: Option<&str>,
    ) -> Result<String, String> {
        let mut parts = vec![text.to_string()];
        for attachment in attachments {
            parts.push(Self::buildAttachmentTag(attachment, None, localNodeId, false, false, false)?);
        }
        if let Some(reply) = reply { parts.push(Self::buildReplyTag(reply)); }
        Ok(parts.into_iter().filter(|part| !part.is_empty()).collect::<Vec<_>>().join(" "))
    }

    #[allow(non_snake_case)]
    /// Registers a cancellable send before preparation and transfers its stream to the collector.
    pub async fn sendMessage(
        request: SendMessageRequest<'_>,
    ) -> Result<
        operit_providers::chat::llmprovider::AIService::SharedAiResponseStream,
        operit_providers::chat::llmprovider::AIService::AiServiceError,
    > {
        let chatKey = match &request.chatId {
            Some(chatId) => chatId.clone(),
            None => DEFAULT_CHAT_KEY.to_string(),
        };
        let cancellationToken = request.cancellationToken;
        if cancellationToken.isCancelled() {
            return Err(AiServiceError::RequestCancelled);
        }
        let historyCount = request.chatHistory.len();
        let memory = match request.promptHistoryOverride {
            Some(promptHistory) => promptHistory,
            None if chatKey == MOSS_CHAT_ID => MossContext::project_for_input(
                request.chatHistory,
                &request.chatConfiguration,
                request.resume || request.messageContent.is_empty(),
                request.maxTokens,
                &request.messageContent,
            )?,
            None => Self::getMemoryFromMessages(request.chatHistory, &request.chatConfiguration)?,
        };
        let managerState = chatManagerState(&request.enhancedAiService.tool_handler);
        let operation = ActiveChatOperation {
            cancellationToken: cancellationToken.clone(),
            enhancedAiService: request.enhancedAiService.clone(),
            responseStream: None,
        };
        let operationId = updateSnapshot(&managerState.operations, |operations| {
            operations.register(chatKey.clone(), operation.clone())
        });
        Self::setLastActiveChatKey(&managerState, chatKey.clone());
        ChainLogger::verbose_with_level(
            SEND_CHAIN,
            "send.ai_manager.start",
            &[
                ("chatKey", chatKey.clone()),
                ("operationId", operationId.to_string()),
                (
                    "messageChars",
                    ChainLogger::lenField(&request.messageContent),
                ),
                ("historyCount", historyCount.to_string()),
            ],
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );

        let apiPreferences = ApiPreferences::withStorage(
            request
                .enhancedAiService
                .tool_handler
                .getContext()
                .runtimeStorageHost
                .clone()
                .expect("Message send requires the runtime storage host"),
        );
        let memoryAfterImageLimit =
            Self::limitImageLinksInChatHistory(memory, i32::MAX);
        let memoryForRequest =
            Self::limitMediaLinksInChatHistory(memoryAfterImageLimit, i32::MAX);

        // Moss owns its foreground and continuation streams. Do not clone its
        // transcript for the workspace replacement-dispatch probe.
        let pluginExecution = if chatKey == MOSS_CHAT_ID {
            None
        } else {
            ToolPkgMessageProcessingBridge::createExecutionIfMatched(
                &request.enhancedAiService.tool_handler,
                MessageProcessingHookParams {
                    chat_id: request.chatId.clone(),
                    message_content: request.messageContent.clone(),
                    chat_history: memoryForRequest.clone(),
                    workspace_path: request.workspacePath.clone(),
                    max_tokens: request.maxTokens,
                    token_usage_threshold: request.tokenUsageThreshold,
                },
            ).await
        };
        if let Some(pluginExecution) = pluginExecution {
            ChainLogger::verbose_with_level(
                PLUGIN_CHAIN,
                "plugin.message_processing.matched",
                &[
                    ("chatKey", chatKey.clone()),
                    (
                        "messageChars",
                        ChainLogger::lenField(&request.messageContent),
                    ),
                ],
                operit_util::AppLogger::VERBOSE_LEVEL_3,
            );
            Self::finishOperation(&managerState, &chatKey, operationId);
            return Ok(pluginExecution.stream);
        }

        let disableStreamOutput = apiPreferences
            .disableStreamOutputFlow()
            .first()
            .unwrap_or(false);
        let enableStream = !disableStreamOutput;

        let mut options = SendMessageOptions::new();
        options.cancellationToken = Some(cancellationToken.clone());
        options.guidanceInbox = request.guidanceInbox;
        options.message = request.messageContent;
        options.chatId = request.chatId;
        options.chatHistory = memoryForRequest;
        options.workspacePath = request.workspacePath;
        options.workspaceFolders = request.workspaceFolders;
        options.promptFunctionType = request.promptFunctionType;
        options.executionParticipantId = Some(request.chatConfiguration.profile.id.clone());
        options.enableThinking = request.enableThinking;
        options.maxTokens = request.maxTokens;
        options.tokenUsageThreshold = request.tokenUsageThreshold;
        options.proxySenderName = request.proxySenderName;
        options.chatProviderIdOverride = request.chatProviderIdOverride;
        options.chatModelIdOverride = request.chatModelIdOverride;
        options.disableWarning = request.disableWarning;
        options.callbacks = request.callbacks;
        options.onToolInvocation = request.onToolInvocation;
        options.stream = enableStream;

        let providerOverrideSet = match options.chatProviderIdOverride.as_ref() {
            Some(value) => !value.trim().is_empty(),
            None => false,
        };
        let modelOverrideSet = match options.chatModelIdOverride.as_ref() {
            Some(value) => !value.trim().is_empty(),
            None => false,
        };
        ChainLogger::verbose_with_level(
            SEND_CHAIN,
            "send.provider.request",
            &[
                ("chatKey", chatKey.clone()),
                ("stream", ChainLogger::boolField(enableStream)),
                ("historyCount", options.chatHistory.len().to_string()),
                (
                    "providerOverrideSet",
                    ChainLogger::boolField(providerOverrideSet),
                ),
                ("modelOverrideSet", ChainLogger::boolField(modelOverrideSet)),
            ],
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        // A pre-send hook may have yielded while the user cancelled this operation.
        if !managerState.operations.load().contains(&chatKey, operationId)
        {
            return Err(AiServiceError::RequestCancelled);
        }
        options.chatConfiguration = Some(request.chatConfiguration.clone());
        let providerResponse = cancellationToken.runUntilCancelled(async {
            if request.resume {
                request
                    .enhancedAiService
                    .resume(ResumeRequest { options })
                    .await
            } else {
                request.enhancedAiService.sendMessageWithConfiguration(options, request.chatConfiguration).await
            }
        }).await;
        let providerResponse = match providerResponse {
            Some(result) => result,
            None => Err(AiServiceError::RequestCancelled),
        };
        match providerResponse {
            Ok(stream) => {
                // Register before scheduling cleanup: an already-closed stream can be
                // collected immediately, and a cancelled send must never re-register itself.
                let registered = updateSnapshot(&managerState.operations, |operations| {
                    if let Some(operation) = operations.get_mut(&chatKey, operationId) {
                        operation.responseStream = Some(stream.clone());
                        true
                    } else {
                        false
                    }
                });
                if !registered {
                    stream.close();
                    return Err(AiServiceError::RequestCancelled);
                }
                let cleanupChatKey = chatKey.clone();
                let cleanupState = managerState.clone();
                let mut cleanupStream = stream.clone();
                if let Err(error) = defaultHostRuntimeTaskSchedulerHost()
                    .scheduleHostRuntimeAsyncTask(
                        "ai-message-manager-response-cleanup",
                        Box::new(move || {
                            Box::pin(async move {
                                cleanupStream.collect(&mut |_| {}).await;
                                Self::finishOperation(&cleanupState, &cleanupChatKey, operationId);
                            })
                        }),
                    )
                {
                    Self::cancelOperationForId(&managerState, &chatKey, Some(operationId)).await?;
                    return Err(AiServiceError::RequestFailed(error.to_string()));
                }
                ChainLogger::verbose_with_level(
                    RECEIVE_CHAIN,
                    "receive.provider.stream.ready",
                    &[("chatKey", chatKey.clone())],
                    operit_util::AppLogger::VERBOSE_LEVEL_2,
                );
                Ok(stream)
            }
            Err(error) => {
                ChainLogger::error(
                    SEND_CHAIN,
                    "send.provider.error",
                    &[("chatKey", chatKey.clone()), ("error", error.to_string())],
                );
                Self::finishOperation(&managerState, &chatKey, operationId);
                Err(error)
            }
        }
    }

    #[allow(non_snake_case)]
    /// Builds a summary message and forwards retry errors to the owning chat surface.
    pub async fn summarizeMemory(
        enhancedAiService: &mut EnhancedAIService,
        messages: Vec<ChatMessage>,
        autoContinue: bool,
        chatId: String,
        configuration: &ChatConfigurationResult,
        options: SummaryConversationOptions,
        progress: Option<SharedAiResponseStream>,
        trigger: Option<operit_providers::chat::enhance::ConversationService::SummaryTriggerContext>,
        onNonFatalError: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<Option<ChatMessage>, operit_providers::chat::llmprovider::AIService::AiServiceError>
    {
        let lastSummaryIndex = messages
            .iter()
            .rposition(|message| message.sender == "summary");
        let moss = chatId == MOSS_CHAT_ID;
        let previousSummary = lastSummaryIndex.filter(|_| !moss).and_then(|index| {
            let content = messages[index].displayText().trim().to_string();
            if content.is_empty() {
                None
            } else {
                Some(content)
            }
        });

        let source = &messages[lastSummaryIndex.map_or(0, |i| i + 1)..];
        if !source.iter().any(|message| matches!(message.sender.as_str(), "user" | "ai")) {
            return Ok(None);
        }

        // Manual summaries and the live tool-loop guard use the same Moss view.
        let mut checkpoint = ChatMessage::new("summary".into());
        if !moss {
            ChatEnvironment::checkpoint(&messages, &mut checkpoint).map_err(AiServiceError::RequestFailed)?;
        }
        let mut conversationReviewEntries = Vec::<(String, String)>::new();
        for message in source.iter().filter(|m| !moss && matches!(m.sender.as_str(), "user" | "ai")) {
            let cleanedContent = cleanSummarySourceMessage(message);
            if !cleanedContent.trim().is_empty() {
                let displayContent = if message.sender == "ai" {
                    condenseAssistantMessageForReview(message)
                } else { condenseUserForReview(&cleanedContent) };
                conversationReviewEntries.push((summarySpeakerLabel(message), displayContent));
            }
        }

        let conversationToSummarize = if moss {
            MossContext::project(messages, configuration, autoContinue, 0)?
        } else {
            Self::getMemoryFromMessages(messages, configuration)?
        };
        let startTime = ChatMessageTimestampAllocator::currentTimeMillis();
        let (summary, usage) = enhancedAiService
            .generateSummaryForConfiguration(conversationToSummarize, previousSummary, chatId, configuration, options, progress, trigger, onNonFatalError)
            .await?;
        let endTime = ChatMessageTimestampAllocator::currentTimeMillis();
        if summary.trim().is_empty() {
            return Ok(None);
        }

        // Keep the generated body addressable without parsing localized review headings.
        let mut parts = vec![MessagePart::markdown("summary-body".into(), 0, summary.trim().to_owned())];
        let mut review = String::new();
        if !moss { appendConversationReview(&mut review, &conversationReviewEntries, false); }
        review.truncate(review.trim_end().len());
        if autoContinue {
            review.push_str("\n\n如果任务尚未完成，请基于以上摘要继续。");
        }
        if !review.is_empty() {
            parts.push(MessagePart::markdown("summary-review".into(), 1, review));
        }

        Ok(Some(ChatMessage {
            sender: "summary".to_string(),
            parts,
            timestamp: ChatMessageTimestampAllocator::next(),
            roleName: "system".to_string(),
            inputTokens: usage.input,
            outputTokens: usage.output,
            cachedInputTokens: usage.cached_input,
            waitDurationMs: (endTime - startTime).max(1),
            sentAt: startTime,
            completedAt: endTime,
            ..checkpoint
        }))
    }

    /// Calculates a stable context window with the complete workspace folder set.
    #[allow(non_snake_case)]
    pub async fn calculateStableContextWindow(
        request: StableContextWindowRequest<'_>,
    ) -> Result<i64, operit_providers::chat::llmprovider::AIService::AiServiceError> {
        let (windowSize, _) = Self::calculateStableContextWindowWithBreakdown(request).await?;
        Ok(windowSize)
    }

    /// Calculates a stable context window and category breakdown with the complete workspace folder set.
    #[allow(non_snake_case)]
    pub async fn calculateStableContextWindowWithBreakdown(
        request: StableContextWindowRequest<'_>,
    ) -> Result<
        (i64, Option<operit_model::ContextWindowBreakdown::ContextWindowBreakdown>),
        operit_providers::chat::llmprovider::AIService::AiServiceError,
    > {
        let memory = if request.chatId.as_deref() == Some(MOSS_CHAT_ID) {
            MossContext::project_for_input(request.chatHistory, &request.runtime.chatConfiguration, false,
                request.runtime.modelConfig.context.maxContextTokens, &request.messageContent)?
        } else {
            Self::getMemoryFromMessages(request.chatHistory, &request.runtime.chatConfiguration)?
        };
        request
            .enhancedAiService
            .estimateRequestWindowFromMemoryWithBreakdown(
                request.messageContent,
                memory,
                request.chatId,
                request.workspacePath,
                request.workspaceFolders,
                request.promptFunctionType,
                Some(request.runtime.chatConfiguration.profile.id.clone()),
                request.proxySenderName,
                request.chatProviderIdOverride,
                request.chatModelIdOverride,
                request.publishEstimate,
                request.runtime,
            )
            .await
    }

    #[allow(non_snake_case)]
    /// Automatic summaries depend only on the configured context token threshold.
    pub fn shouldGenerateSummary(
        currentTokens: i64,
        maxTokens: i32,
        tokenUsageThreshold: f64,
        enableSummary: bool,
    ) -> bool {
        enableSummary
            && maxTokens > 0
            && currentTokens as f64 / f64::from(maxTokens) >= tokenUsageThreshold
    }

    /// Projects history using persisted participant identities and the owner's explicit history policy.
    #[allow(non_snake_case)]
    pub fn getMemoryFromMessages(
        messages: Vec<ChatMessage>, configuration: &ChatConfigurationResult,
    ) -> Result<Vec<PromptTurn>, AiServiceError> {
        let lastSummaryIndex = messages.iter().rposition(|message| message.sender == "summary");
        let relevantMessages = match lastSummaryIndex { Some(index) => &messages[index..], None => messages.as_slice() };
        let mut turns = Vec::new();
        for message in relevantMessages {
            match message.sender.as_str() {
                "ai" if configuration.historyPolicy.isolateParticipants => {
                    let author = message.pluginExtensions.get(&configuration.extensionOwner)
                        .and_then(|identity| identity.get("participantId"))
                        .and_then(serde_json::Value::as_str)
                        .filter(|id| !id.trim().is_empty())
                        .ok_or_else(|| AiServiceError::RequestFailed(format!(
                            "History message has no recorded participant: {}", message.timestamp)))?;
                    if author == configuration.profile.id {
                        turns.extend(Self::assistantPromptTurnsFromParts(message));
                    } else {
                        let name = message.pluginExtensions.get("host.chat.identity")
                            .and_then(|identity| identity.get("title"))
                            .and_then(serde_json::Value::as_str)
                            .filter(|name| !name.trim().is_empty())
                            .ok_or_else(|| AiServiceError::RequestFailed(format!(
                                "History message has no recorded display identity: {}", message.timestamp)))?;
                        let speech = MessagePartCodec::orderedParts(&message.parts).into_iter()
                            .filter(|part| part.kind == MessagePartKind::Markdown)
                            .map(|part| part.content.as_str()).collect::<Vec<_>>().join("\n");
                        if !speech.trim().is_empty() {
                            turns.push(PromptTurn::new(PromptTurnKind::USER,
                                format!("[From role: {name}]\n{}", speech.trim())));
                        }
                    }
                }
                "ai" => turns.extend(Self::assistantPromptTurnsFromParts(message)),
                "user" => {
                    let content = message.displayText();
                    let content = if configuration.historyPolicy.labelUserMessages && !content.trim().is_empty() {
                        format!("[From user]\n{content}")
                    } else { content };
                    turns.push(PromptTurn::new(PromptTurnKind::USER, content));
                }
                "summary" => turns.push(PromptTurn::new(PromptTurnKind::SUMMARY, message.displayText())),
                "switch" => ChatEnvironment::project(message, configuration, &mut turns).map_err(AiServiceError::RequestFailed)?,
                _ => {}
            }
        }
        Ok(turns)
    }

    /// Accepts a completed source only when streaming added assistant segments to an unchanged base.
    pub(crate) fn committedConversationContextSource(
        messages: Vec<ChatMessage>,
        configuration: &ChatConfigurationResult,
        firstAssistantTimestamp: i64,
        expectedBase: [u8; 32],
        committedSwitch: Option<&ChatMessage>,
    ) -> Result<Option<Vec<PromptTurn>>, AiServiceError> {
        if committedSwitch.is_some_and(|marker| !messages.iter().any(|message| message == marker)) {
            return Ok(None);
        }
        let base = Self::getMemoryFromMessages(messages.iter()
            .filter(|message| message.timestamp < firstAssistantTimestamp && Some(*message) != committedSwitch).cloned().collect(), configuration)?;
        let baseUnchanged = operit_providers::chat::enhance::ConversationContext::sourceFingerprint(&base) == expectedBase;
        let onlyAssistantAdditions = messages.iter()
            .filter(|message| message.timestamp >= firstAssistantTimestamp)
            .all(|message| message.sender == "ai");
        if !baseUnchanged || !onlyAssistantAdditions { return Ok(None); }
        Self::getMemoryFromMessages(messages, configuration).map(Some)
    }

    /// Passes canonical history parts to AIService without converting them to a text protocol.
    #[allow(non_snake_case)]
    fn assistantPromptTurnsFromParts(message: &ChatMessage) -> Vec<PromptTurn> {
        vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, message.parts.clone())]
    }

    /// Builds display-only reply markup without selecting an execution identity.
    fn buildReplyTag(message: &ChatMessage) -> String {
        let cleanContent = strip_xml_tags(&message.displayText()).trim().to_string();
        let clipped = if cleanContent.chars().count() > 100 {
            let mut text = cleanContent.chars().take(100).collect::<String>();
            text.push_str("...");
            text
        } else {
            cleanContent
        };
        let roleName = if message.roleName.trim().is_empty() {
            if message.sender == "ai" {
                "AI".to_string()
            } else {
                "user".to_string()
            }
        } else {
            message.roleName.clone()
        };
        format!(
            "<reply_to sender=\"{}\" timestamp=\"{}\">replying to previous message \"{}\"</reply_to>",
            roleName, message.timestamp, clipped
        )
    }

    /// Builds the serialized markup for one attachment.
    fn buildAttachmentTag(
        attachment: &AttachmentInfo,
        filesystem: Option<&VisualFileSystem>,
        currentNodeId: Option<&str>,
        enableDirectImageProcessing: bool,
        enableDirectAudioProcessing: bool,
        enableDirectVideoProcessing: bool,
    ) -> Result<String, String> {
        if attachment.vfsPath.is_none()
            && attachment.nodeId.is_none()
            && attachment.filePath.starts_with("pasted_text_")
            && attachment.mimeType == "text/plain"
        {
            let attributes = Self::buildAttachmentAttributes(attachment);
            // Selected document text is data and must not close or introduce markup.
            let content = attachment
                .content
                .replace('&', "&amp;")
                .replace('<', "&lt;")
                .replace('>', "&gt;");
            return Ok(format!("<attachment {attributes}>{content}</attachment>"));
        }
        let replica = filesystem.zip(attachment.vfsPath.as_deref()).map(|(files, path)| {
            let address = attachment.nodeId.as_deref().map(|node| operit_vfs::VfsPath::nodePath(node, path)).unwrap_or_else(|| path.to_owned());
            files.localFilePath(&address, currentNodeId).map(|path| path.map(|path| {
                let mut local = attachment.clone(); local.filePath = path; local
            }))
        }).transpose()?.flatten();
        let attachment = replica.as_ref().unwrap_or(attachment);
        if replica.is_none() && !attachment.isLocalToNode(currentNodeId) {
            // File hosts and media pools are node-local. Preserve the source locator instead
            // of attempting to open a remote path (especially fatal for audio/video).
            return Ok(format!(
                "<attachment {}>{}</attachment>",
                Self::buildAttachmentAttributes(attachment),
                attachment.content
            ));
        }
        if enableDirectImageProcessing
            && attachment
                .mimeType
                .to_ascii_lowercase()
                .starts_with("image/")
        {
            match Self::buildDirectImageAttachmentTag(attachment, filesystem) {
                Ok(tag) => return Ok(tag),
                Err(error) => {
                    // Match the Kotlin chain: a failed image-pool registration must fall
                    // back to the ordinary attachment instead of aborting the whole send.
                    AppLogger::e(
                        "AIMessageManager",
                        &format!(
                            "direct image attachment failed, falling back to ordinary attachment: {}: {}",
                            attachment.filePath, error
                        ),
                    );
                }
            }
        }
        if enableDirectAudioProcessing
            && attachment
                .mimeType
                .to_ascii_lowercase()
                .starts_with("audio/")
        {
            return Self::buildDirectMediaAttachmentTag(attachment, filesystem, "audio");
        }
        if enableDirectVideoProcessing
            && attachment
                .mimeType
                .to_ascii_lowercase()
                .starts_with("video/")
        {
            return Self::buildDirectMediaAttachmentTag(attachment, filesystem, "video");
        }

        let attributes = Self::buildAttachmentAttributes(attachment);
        Ok(format!(
            "<attachment {attributes}>{}</attachment>",
            attachment.content
        ))
    }

    /// Builds an attachment tag and media link for a direct image attachment.
    fn buildDirectImageAttachmentTag(
        attachment: &AttachmentInfo,
        filesystem: Option<&VisualFileSystem>,
    ) -> Result<String, String> {
        let attributes = Self::buildAttachmentAttributes(attachment);
        let imageId = Self::registerDirectImageAttachment(attachment, filesystem)?;
        let imageLink = MediaLinkBuilder::image(&imageId);
        let mut attachedContent = "Image content has been attached as multimodal input with this message. Do not call file reading tools to read this path.".to_string();
        if !attachment.content.trim().is_empty() {
            attachedContent.push('\n');
            attachedContent.push_str(&attachment.content);
        }
        Ok(format!(
            "{imageLink} <attachment {attributes}>{attachedContent}</attachment>"
        ))
    }

    /// Registers an image attachment in the process image pool.
    fn registerDirectImageAttachment(
        attachment: &AttachmentInfo,
        filesystem: Option<&VisualFileSystem>,
    ) -> Result<String, String> {
        let Some(filesystem) = filesystem else {
            return Err("VFS is required for direct image attachment".to_string());
        };
        let source = filesystem.fileResource(None, &attachment.filePath)?;
        let bytes = operit_host_api::FileSource::readBytes(&source).map_err(|error| error.message)?;
        if bytes.is_empty() {
            return Err(format!(
                "image attachment is empty: {}",
                attachment.filePath
            ));
        }
        let imageId = ImagePoolManager::add_image_bytes(&bytes, Some(&attachment.mimeType), None);
        if imageId == "error" {
            return Err(format!(
                "image attachment could not be registered: {}",
                attachment.filePath
            ));
        }
        Ok(imageId)
    }

    /// Builds a canonical audio or video media link backed by the process media pool.
    fn buildDirectMediaAttachmentTag(
        attachment: &AttachmentInfo,
        filesystem: Option<&VisualFileSystem>,
        mediaType: &str,
    ) -> Result<String, String> {
        let mediaId = Self::registerDirectMediaAttachment(attachment, filesystem, mediaType)?;
        let mediaLink = match mediaType {
            "audio" => MediaLinkBuilder::audio(&mediaId),
            "video" => MediaLinkBuilder::video(&mediaId),
            _ => return Err(format!("Unsupported direct media type: {mediaType}")),
        };
        Ok(format!(
            "{mediaLink} <attachment {}>{mediaType} content has been attached as multimodal input with this message. Do not call file reading tools to read this path.</attachment>",
            Self::buildAttachmentAttributes(attachment)
        ))
    }

    /// Registers an audio or video attachment in the process media pool.
    fn registerDirectMediaAttachment(
        attachment: &AttachmentInfo,
        filesystem: Option<&VisualFileSystem>,
        mediaType: &str,
    ) -> Result<String, String> {
        let Some(filesystem) = filesystem else {
            return Err(format!(
                "VFS is required for direct {mediaType} attachment"
            ));
        };
        let source = filesystem.fileResource(None, &attachment.filePath)?;
        let bytes = operit_host_api::FileSource::readBytes(&source).map_err(|error| error.message)?;
        if bytes.is_empty() {
            return Err(format!(
                "{mediaType} attachment is empty: {}",
                attachment.filePath
            ));
        }
        let mediaId = MediaPoolManager::add_media_bytes(&bytes, &attachment.mimeType);
        if mediaId == "error" {
            return Err(format!(
                "{mediaType} attachment could not be registered: {}",
                attachment.filePath
            ));
        }
        Ok(mediaId)
    }

    /// Builds the XML attributes for an attachment notice.
    fn buildAttachmentAttributes(attachment: &AttachmentInfo) -> String {
        let escape = |value: &str| {
            value
                .replace('&', "&amp;")
                .replace('"', "&quot;")
                .replace('<', "&lt;")
                .replace('>', "&gt;")
                .replace('\'', "&#39;")
        };
        let toolPath = attachment.fileToolPath();
        let mut attributes = format!(
            "id=\"{}\" filename=\"{}\" type=\"{}\"",
            escape(&toolPath),
            escape(&attachment.fileName),
            escape(&attachment.mimeType)
        );
        if let Some(nodeId) = attachment
            .nodeId
            .as_deref()
            .filter(|nodeId| !nodeId.is_empty())
        {
            attributes.push_str(&format!(" node_id=\"{}\"", escape(nodeId)));
        }
        if ["/app/", "/operitapp/", "/mnt/", "/virtual/"].iter().any(|root| toolPath.starts_with(root)) {
            attributes.push_str(&format!(" path=\"{}\"", escape(&toolPath)));
        }
        if attachment.fileSize > 0 {
            attributes.push_str(&format!(" size=\"{}\"", attachment.fileSize));
        }
        attributes
    }

    fn setLastActiveChatKey(managerState: &ChatManagerState, chatKey: String) {
        managerState.lastActiveChatKey.store(Arc::new(chatKey));
    }

    fn finishOperation(managerState: &ChatManagerState, chatKey: &str, operationId: u64) {
        updateSnapshot(&managerState.operations, |operations| operations.remove(chatKey, operationId));
    }

    /// Applies the media window directly to structured text without rewriting tool identities or arguments.
    fn limitHistoryMediaLinks(mut history: Vec<PromptTurn>, keep: i32, has: fn(&str) -> bool, remove: fn(&str) -> String, omitted: &str) -> Vec<PromptTurn> {
        let limit = keep.max(0) as usize;
        let total = history.iter().filter(|turn| turn.kind == PromptTurnKind::USER).count();
        let from = total.saturating_sub(limit);
        let mut seen = 0;
        for turn in &mut history {
            if turn.kind == PromptTurnKind::USER { seen += 1; }
            if limit > 0 && (seen > from || seen == 0 && limit >= total) { continue; }
            for text in std::iter::once(&mut turn.content).chain(turn.parts.iter_mut()
                .filter(|part| matches!(part.kind, MessagePartKind::Markdown | MessagePartKind::ToolResult))
                .flat_map(|part| std::iter::once(&mut part.content).chain(part.attributes.get_mut("model_content")))) {
                if has(text) {
                    let removed = remove(text);
                    *text = if removed.trim().is_empty() { omitted.into() } else { removed.trim().into() };
                }
            }
        }
        history
    }

    /// Limits audio and video references using the shared semantic history window.
    fn limitMediaLinksInChatHistory(history: Vec<PromptTurn>, keep: i32) -> Vec<PromptTurn> {
        Self::limitHistoryMediaLinks(history, keep, MediaLinkParser::has_media_links, MediaLinkParser::remove_media_links, "[Media omitted]")
    }

    /// Limits image references using the shared semantic history window.
    fn limitImageLinksInChatHistory(history: Vec<PromptTurn>, keep: i32) -> Vec<PromptTurn> {
        Self::limitHistoryMediaLinks(history, keep, MediaLinkParser::has_image_links, MediaLinkParser::remove_image_links, "[Image omitted]")
    }

    /// Cancels the most recent send owned by the specified application runtime.
    #[allow(non_snake_case)]
    pub async fn cancelCurrentOperation(handler: &operit_tools::tools::AIToolHandler::AIToolHandler) -> Result<(), AiServiceError> {
        let state = chatManagerState(handler);
        let key = state.lastActiveChatKey.load_full();
        Self::cancelOperationForId(&state, &key, None).await
    }

    /// Cancels a chat only within its owning application runtime.
    #[allow(non_snake_case)]
    pub async fn cancelOperation(handler: &operit_tools::tools::AIToolHandler::AIToolHandler, chatId: String) -> Result<(), AiServiceError> {
        let key = if chatId.trim().is_empty() { DEFAULT_CHAT_KEY } else { &chatId };
        Self::cancelOperationForId(&chatManagerState(handler), key, None).await
    }

    /// Takes a send from its exact owner before stopping response delivery.
    async fn cancelOperationForId(state: &ChatManagerState, chatKey: &str, expectedOperationId: Option<u64>) -> Result<(), AiServiceError> {
        let operation = updateSnapshot(&state.operations, |operations| {
            match expectedOperationId {
                Some(id) => operations.remove(chatKey, id).map(|operation| (id, operation)),
                None => operations.take(chatKey),
            }
        });
        let Some((operationId, mut operation)) = operation else {
            return Ok(());
        };
        // Close the per-send gate immediately, including a send that has not yet
        // entered the provider or registered its execution context.
        operation.cancellationToken.cancel();
        ChainLogger::verbose_with_level(
            SEND_CHAIN,
            "send.cancel.start",
            &[
                ("chatKey", chatKey.to_string()),
                ("operationId", operationId.to_string()),
            ],
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        // The token already stops response callbacks and new tool rounds. Close
        // output promptly, without waiting for a busy provider mutex; cleanup cannot
        // lose the service because this call has taken ownership of the whole operation.
        if let Some(stream) = operation.responseStream {
            stream.close();
        }
        let usageResult = operation.enhancedAiService.cancelConversation().await;
        ChainLogger::info(
            SEND_CHAIN,
            "send.cancel.done",
            &[
                ("chatKey", chatKey.to_string()),
                ("operationId", operationId.to_string()),
            ],
        );
        usageResult
    }

    /// Cancels every send owned by one application without touching sibling runtimes.
    #[allow(non_snake_case)]
    pub async fn cancelAllOperations(handler: &operit_tools::tools::AIToolHandler::AIToolHandler) -> Result<(), AiServiceError> {
        let state = chatManagerState(handler);
        let operations = state.operations.load().snapshot();
        let mut errors = Vec::new();
        for (chatKey, operationId) in operations {
            if let Err(error) = Self::cancelOperationForId(&state, &chatKey, Some(operationId)).await {
                errors.push(format!("{chatKey}: {error}"));
            }
        }
        if errors.is_empty() { Ok(()) } else { Err(AiServiceError::RequestFailed(errors.join("; "))) }
    }

}

fn strip_xml_tags(input: &str) -> String {
    let mut output = String::new();
    let mut inside_tag = false;
    for character in input.chars() {
        match character {
            '<' => inside_tag = true,
            '>' => inside_tag = false,
            _ if !inside_tag => output.push(character),
            _ => {}
        }
    }
    output
}


#[allow(non_snake_case)]
fn appendConversationReview(summary: &mut String, entries: &[(String, String)], useEnglish: bool) {
    if entries.is_empty() {
        return;
    }
    summary.push_str(if useEnglish {
        "\n\n【Conversation Review】\n"
    } else {
        "\n\n【对话回顾】\n"
    });
    let appendEntries = |summary: &mut String, entries: &[(String, String)]| {
        for (speaker, content) in entries {
            summary.push_str("- ");
            summary.push_str(speaker);
            summary.push_str(": ");
            summary.push_str(content);
            summary.push('\n');
        }
    };
    if entries.len() <= MAX_CONVERSATION_REVIEW_ENTRIES {
        appendEntries(summary, entries);
        return;
    }
    let tailCount = MAX_CONVERSATION_REVIEW_ENTRIES - CONVERSATION_REVIEW_HEAD_ENTRIES;
    appendEntries(summary, &entries[..CONVERSATION_REVIEW_HEAD_ENTRIES]);
    let omittedCount = entries.len() - MAX_CONVERSATION_REVIEW_ENTRIES;
    if useEnglish {
        summary.push_str(&format!(
            "- [...Middle messages omitted: {omittedCount}...]\n"
        ));
    } else {
        summary.push_str(&format!("- [...中间省略 {omittedCount} 条消息...]\n"));
    }
    appendEntries(summary, &entries[entries.len() - tailCount..]);
}

#[allow(non_snake_case)]
fn cleanSummarySourceMessage(message: &ChatMessage) -> String {
    if message.sender == "ai" {
        let review = condenseAssistantMessageForReview(message);
        return if review == "[Empty]" { String::new() } else { review };
    }
    strip_media_links(&strip_tag_blocks(&message.displayText(), "memory")).trim().to_string()
}

#[allow(non_snake_case)]
fn summarySpeakerLabel(message: &ChatMessage) -> String {
    if message.sender == "user" {
        "user".to_string()
    } else if message.roleName.trim().is_empty() {
        "AI".to_string()
    } else {
        message.roleName.clone()
    }
}

#[allow(non_snake_case)]
fn condenseUserForReview(text: &str) -> String {
    let pruned = strip_tag_blocks(
        &strip_tag_blocks(
            &strip_tag_blocks(
                &ChatMarkupRegex::remove_meta_tags(text),
                "workspace_attachment",
            ),
            "attachment",
        ),
        "reply_to",
    );
    condense_head_tail(&strip_xml_tags(&pruned), 240, 96)
}

/// Condenses structured assistant parts without exposing full tool payloads in the review.
#[allow(non_snake_case)]
fn condenseAssistantMessageForReview(message: &ChatMessage) -> String {
    let mut segments = Vec::<String>::new();
    for part in MessagePartCodec::orderedParts(&message.parts) {
        let content = &part.content;
        let segment = match part.kind {
            MessagePartKind::Markdown | MessagePartKind::Status => {
                let cleaned = strip_media_links(content);
                let condensed = condense_head_tail(&cleaned, 120, 48);
                (!condensed.trim().is_empty()).then_some(condensed)
            }
            MessagePartKind::Thinking => None,
            MessagePartKind::ToolCall if part.incomplete => None,
            MessagePartKind::ToolCall => {
                let tool_label = match &part.toolName {
                    Some(name) => format!("工具: {name}"),
                    None => "工具".to_string(),
                };
                let params = match part.toolParameters() {
                    Ok(params) => params,
                    Err(error) => { segments.push(format!("[{tool_label}: {error}]")); continue; }
                };
                let params = params.iter()
                    .take(8)
                    .map(|(name, value)| {
                        format!(
                            "{}={}",
                            name,
                            condense_head_tail(
                                value,
                                72,
                                32,
                            )
                        )
                    })
                    .collect::<Vec<_>>();
                let params_text = if params.is_empty() {
                    String::new()
                } else {
                    format!(" {}", params.join("; "))
                };
                Some(format!("[{tool_label}]{params_text}"))
            }
            MessagePartKind::ToolResult => {
                let tool_label = match &part.toolName {
                    Some(name) => format!("结果: {name}"),
                    None => "结果".to_string(),
                };
                let status = part
                    .attributes
                    .get("status")
                    .map(|value| match value.to_ascii_lowercase().as_str() {
                        "success" => "成功",
                        "error" => "失败",
                        _ => value.as_str(),
                    })
                    .unwrap_or("");
                let result = condense_head_tail(content, 140, 56);
                let status_text = if status.is_empty() {
                    String::new()
                } else {
                    format!(" {status}")
                };
                let result_text = if result.is_empty() {
                    String::new()
                } else {
                    format!(" {result}")
                };
                Some(format!("[{tool_label}{status_text}]{result_text}"))
            }
        };
        if let Some(segment) = segment {
            segments.push(segment);
        }
    }

    if segments.is_empty() {
        return "[Empty]".to_string();
    }
    if segments.len() > 25 {
        let omitted = segments.len() - 22;
        let mut bounded = segments[..12].to_vec();
        bounded.push(format!("[...省略{omitted}段...]"));
        bounded.extend_from_slice(&segments[segments.len() - 10..]);
        segments = bounded;
    }
    segments.join(" ").trim().to_string()
}

fn condense_head_tail(text: &str, head_chars: usize, tail_chars: usize) -> String {
    let normalized = normalize_for_review(text);
    let total_chars = normalized.chars().count();
    let min_total = head_chars + tail_chars;
    if total_chars <= min_total + 3 {
        return normalized;
    }
    if head_chars == 0 && tail_chars == 0 {
        return "...".to_string();
    }
    if head_chars == 0 {
        return format!(
            "...{}",
            normalized
                .chars()
                .rev()
                .take(tail_chars)
                .collect::<Vec<_>>()
                .into_iter()
                .rev()
                .collect::<String>()
        );
    }
    if tail_chars == 0 {
        return format!(
            "{}...",
            normalized.chars().take(head_chars).collect::<String>()
        );
    }
    let head = normalized.chars().take(head_chars).collect::<String>();
    let tail = normalized
        .chars()
        .rev()
        .take(tail_chars)
        .collect::<Vec<_>>()
        .into_iter()
        .rev()
        .collect::<String>();
    format!("{head}...{tail}")
}

fn normalize_for_review(text: &str) -> String {
    text.replace("\r\n", "\n")
        .replace('\r', "\n")
        .split_whitespace()
        .collect::<Vec<_>>()
        .join(" ")
        .trim()
        .to_string()
}

fn strip_media_links(text: &str) -> String {
    ["image_link", "audio_link", "video_link", "media_link"]
        .into_iter()
        .fold(text.to_string(), |current, tag| {
            strip_self_closing_tags(&current, tag)
        })
}

fn strip_self_closing_tags(text: &str, tag_name: &str) -> String {
    let mut output = String::new();
    let mut cursor = 0;
    let open_prefix = format!("<{tag_name}");
    while let Some(start_offset) = text[cursor..].find(&open_prefix) {
        let start = cursor + start_offset;
        output.push_str(&text[cursor..start]);
        let Some(end_offset) = text[start..].find("/>") else {
            output.push_str(&text[start..]);
            return output;
        };
        cursor = start + end_offset + 2;
    }
    output.push_str(&text[cursor..]);
    output
}

fn strip_tag_blocks(text: &str, tag_name: &str) -> String {
    let mut output = String::new();
    let mut cursor = 0;
    let open_prefix = format!("<{tag_name}");
    let close_tag = format!("</{tag_name}>");
    while let Some(start_offset) = text[cursor..].find(&open_prefix) {
        let start = cursor + start_offset;
        output.push_str(&text[cursor..start]);
        let Some(open_end_offset) = text[start..].find('>') else {
            output.push_str(&text[start..]);
            return output;
        };
        let body_start = start + open_end_offset + 1;
        let Some(close_offset) = text[body_start..].find(&close_tag) else {
            output.push_str(&text[start..]);
            return output;
        };
        cursor = body_start + close_offset + close_tag.len();
    }
    output.push_str(&text[cursor..]);
    output
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::collections::BTreeMap;

    /// Retains all history at the maximum limit and applies smaller limits by user turn.
    #[test]
    fn media_history_turn_limits_preserve_recent_turns() {
        let content = "text <link type=\"image\" id=\"img\"/> <link type=\"audio\" id=\"aud\"/>";
        let history = vec![
            PromptTurn::new(PromptTurnKind::ASSISTANT, content.to_string()),
            PromptTurn::new(PromptTurnKind::USER, content.to_string()),
            PromptTurn::new(PromptTurnKind::ASSISTANT, content.to_string()),
            PromptTurn::new(PromptTurnKind::USER, content.to_string()),
            PromptTurn::new(PromptTurnKind::ASSISTANT, content.to_string()),
        ];
        let apply = |limit| {
            AIMessageManager::limitMediaLinksInChatHistory(
                AIMessageManager::limitImageLinksInChatHistory(history.clone(), limit),
                limit,
            )
        };
        assert!(apply(i32::MAX).iter().all(|turn| turn.content == content));
        let limited = apply(1);
        assert!(limited[..3].iter().all(|turn| turn.content == "text"));
        assert!(limited[3..].iter().all(|turn| turn.content == content));
        assert!(apply(0).iter().all(|turn| turn.content == "text"));
    }

    /// Media trimming edits only typed text fields and leaves executable arguments intact.
    #[test]
    fn structured_media_limits_preserve_tools_and_model_projection() {
        let link = "<link type=\"image\" id=\"img\"/>";
        let mut result = MessagePart::toolResult("result".into(), 2, Some("id".into()), "read_file".into(), "success".into(), format!("display{link}"));
        result.attributes.insert("model_content".into(), format!("model{link}"));
        let call = MessagePart::nativeToolCall("call".into(), "id".into(), "write_file".into(), operit_model::MessagePartData::ToolCallArguments::from_provider(serde_json::json!({"content":link})).unwrap());
        let history = AIMessageManager::limitImageLinksInChatHistory(vec![PromptTurn::from_parts(PromptTurnKind::ASSISTANT, vec![call.clone(), result])], 0);
        assert_eq!(history[0].parts[0], call);
        assert_eq!(history[0].parts[1].content, "display");
        assert_eq!(history[0].parts[1].attributes["model_content"], "model");
    }

    /// Low context usage cannot trigger automatic summaries, even after many user turns.
    #[test]
    fn automatic_summary_requires_context_token_threshold() {
        assert!(!AIMessageManager::shouldGenerateSummary(4_000, 200_000, 0.85, true));
        assert!(!AIMessageManager::shouldGenerateSummary(169_999, 200_000, 0.85, true));
        assert!(AIMessageManager::shouldGenerateSummary(170_000, 200_000, 0.85, true));
        assert!(AIMessageManager::shouldGenerateSummary(200_000, 200_000, 0.85, true));
        assert!(!AIMessageManager::shouldGenerateSummary(200_000, 200_000, 0.85, false));
        assert!(!AIMessageManager::shouldGenerateSummary(4_000, 0, 0.85, true));
    }

    /// Constructs an explicit descriptor for real history projection tests without a host runtime.
    fn historyConfiguration(isolate: bool, labelUsers: bool) -> ChatConfigurationResult {
        let profile = serde_json::json!({
            "id":"author-id","name":"Display name","avatarUri":null,
            "introPrompt":"role","userPreferencesText":"","openingStatement":"",
            "modelBinding":{"providerId":"provider","modelId":"model"},"ttsConfigId":"voice",
            "toolAccess":{"enabled":false,"allowedBuiltinTools":[],"allowedPackages":[],"allowedSkills":[],"allowedMcpServers":[]},"resources":[]
        });
        let mut configuration: ChatConfigurationResult = serde_json::from_value(serde_json::json!({
            "contextKey":"context", "historyPolicy":{"isolateParticipants":isolate,"labelUserMessages":labelUsers},
            "profile":profile,"participants":[profile],"executionData":{"version":1}
        })).unwrap();
        configuration.extensionOwner = "configuration-owner".into();
        configuration
    }

    #[test]
    fn moss_retires_completed_tool_rounds_and_keeps_inflight_guidance() {
        let config = historyConfiguration(false, false);
        let user = ChatMessage::new_with_markdown("user".into(), "check the report".into());
        let mut partial = ChatMessage::new_with_parts("ai".into(), vec![
            MessagePart::thinking("thought".into(), 0, "working notes".into()),
            MessagePart::markdown("draft".into(), 1, "provisional".into()),
            MessagePart::toolCall("call".into(), 2, "x".into(), "read_file".into(), BTreeMap::new()),
            MessagePart::toolResult("result".into(), 3, Some("x".into()), "read_file".into(),
                "success".into(), "payload".repeat(10000)),
        ]);
        let steer = ChatMessage::new_with_markdown("user".into(), "also verify dates".into());
        let pending = vec![user.clone(), partial.clone(), steer];
        let live = MossContext::project(pending.clone(), &config, true, 100_000).unwrap();
        assert_eq!(live, AIMessageManager::getMemoryFromMessages(pending, &config).unwrap());
        partial.parts.push(MessagePart::markdown("answer".into(), 4, "Report done".into()));
        let history = vec![user, partial];
        let moss = MossContext::project(history.clone(), &config, false, 100_000).unwrap();
        assert_eq!(moss.len(), 2);
        assert_eq!(moss[1], PromptTurn::new(PromptTurnKind::ASSISTANT, "Report done"));
        let ordinary = AIMessageManager::getMemoryFromMessages(history, &config).unwrap();
        assert_eq!(ordinary[1].parts.len(), 5);
    }

    #[test]
    fn moss_keeps_the_question_beside_an_oversized_answer() {
        let config = historyConfiguration(false, false);
        let history = vec![
            ChatMessage::new_with_markdown("user".into(), "Compare the dates".into()),
            ChatMessage::new_with_markdown("ai".into(), format!("start{}end", "内容".repeat(12000))),
        ];
        let turns = MossContext::project(history, &config, false, 16_000).unwrap();
        assert_eq!(turns.len(), 2);
        assert_eq!(turns[0].content, "Compare the dates");
        assert!(turns[1].content.starts_with("start"));
        assert!(turns[1].content.ends_with("end"));
        assert!(MossContext::cost(&turns[1].content) <= 1500);
    }

    #[test]
    fn moss_history_is_bounded_and_selected_text_replaces_old_revisions() {
        let config = historyConfiguration(false, false);
        let mut history = vec![
            ChatMessage::new_with_markdown("user".into(), "before checkpoint".into()),
            ChatMessage::new_with_markdown("summary".into(), "prior decision".into()),
        ];
        for i in 0..100 {
            history.push(ChatMessage::new_with_markdown("user".into(), format!("topic {i} {}", "内容".repeat(80))));
            history.push(ChatMessage::new_with_markdown("ai".into(), format!("answer {i}")));
        }
        let mut hidden = ChatMessage::new_with_markdown("user".into(), "hidden input".into());
        hidden.displayMode = operit_model::ChatMessageDisplayMode::ChatMessageDisplayMode::HIDDEN_PLACEHOLDER;
        history.push(hidden);
        let turns = MossContext::project(history.clone(), &config, false, 1_048_576).unwrap();
        assert_eq!(turns[0].kind, PromptTurnKind::SUMMARY);
        assert!(turns[0].content.contains("prior decision"));
        assert_eq!(turns.last().unwrap().content, "answer 99");
        assert!(turns.len() <= 25);
        assert!(turns.iter().map(|t| MossContext::cost(&t.content)).sum::<usize>() <= 6300);
        assert!(!turns.iter().any(|t| t.content.contains("hidden input") || t.content.contains("before checkpoint")));
        history.pop();
        history.last_mut().unwrap().replace_with_markdown("corrected".into());
        let revised = MossContext::project(history, &config, false, 1_048_576).unwrap();
        assert_eq!(revised.last().unwrap().content, "corrected");
        assert!(!revised.iter().any(|t| t.content.contains("answer 99")));
    }

    /// Exercises actual storage and replay on two independent execution nodes without a live provider.
    #[test]
    fn environment_switch_commits_once_and_preserves_the_first_prefix() {
        use crate::services::core::ChatHistoryDelegate::{ChatHistoryDelegate, ChatSelectionMode};
        use operit_host_native_storage::NativeRuntimeStorageHost;
        use operit_store::RuntimeStorePaths::RuntimeStorePaths;

        operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
            operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new(),
        ));
        let root = std::env::temp_dir().join(format!("operit-switch-{}", uuid::Uuid::new_v4()));
        let node = |name: &str| {
            let storage = Arc::new(NativeRuntimeStorageHost::new(root.join(name), root.join(name).join("workspaces")));
            CoreNodeIdentityStore::new(storage.clone()).initialize().unwrap();
            let database = operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(
                storage.clone(), RuntimeStorePaths::default(),
            ).unwrap();
            database.chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new("chat".into(), "test".into(), 1)).unwrap();
            ChatHistoryDelegate::withStorage(ChatSelectionMode::LOCAL_ONLY, storage.clone(), storage)
        };
        let desktop = node("desktop");
        let phone = node("phone");
        let configuration = historyConfiguration(false, true);
        let submit = |history: &ChatHistoryDelegate, messages: &[ChatMessage], platform: &str| {
            ChatEnvironment::Submission::new(history, "chat", messages, &configuration, platform.into()).unwrap()
        };
        let original = "same\r\n\r\ndesktop only";
        let target = "same\n  \nphone only\n\nphone only\n\nlast";
        let initial = submit(&desktop, &[], "Windows");
        assert!(initial.prepare(&mut original.to_owned(), true).unwrap().is_none());
        let mut reply = ChatMessage::new_with_markdown("ai".into(), "work so far".into());
        desktop.chatHistoryManager.addMessage("chat".into(), reply.clone()).unwrap();
        initial.attachBaseline(&mut reply);
        desktop.chatHistoryManager.commitAssistantMessageSegment("chat".into(), reply.clone(), None).unwrap();
        let committed = desktop.getRuntimeChatHistory("chat".into()).remove(0);
        assert_eq!(committed.pluginExtensions, reply.pluginExtensions);
        phone.chatHistoryManager.addMessage("chat".into(), committed).unwrap();
        let source = phone.getRuntimeChatHistory("chat".into());
        drop(submit(&phone, &source, "Android"));
        assert!(submit(&desktop, &source, "Windows").prepare(&mut original.to_owned(), true).unwrap().is_none());
        assert_eq!(phone.getRuntimeChatHistory("chat".into()).len(), 1);

        let manual = submit(&phone, &source, "Android");
        let user = ChatMessage::new_with_markdown("user".into(), "next".into());
        phone.chatHistoryManager.addMessage("chat".into(), user).unwrap();
        let mut system = target.to_owned();
        let delta = manual.prepare(&mut system, true).unwrap().unwrap();
        assert_eq!(system, original);
        assert_eq!(delta.kind, PromptTurnKind::SWITCH);
        assert!(delta.metadata.contains_key(operit_model::ChatMessage::SWITCH_EXTENSION));
        assert!(delta.content.contains("Windows → Android"));
        assert!(delta.content.ends_with("phone only\n\nlast"));
        assert!(!delta.content.contains("same"));
        assert_eq!(delta.content.matches("phone only").count(), 1);
        let switched = phone.getRuntimeChatHistory("chat".into());
        assert_eq!(switched.iter().map(|message| message.sender.as_str()).collect::<Vec<_>>(), ["ai", "switch", "user"]);
        assert_eq!(manual.committedSwitch().as_deref(), Some(&switched[1]));
        assert!(!switched[1].displayText().contains("phone only"));
        assert!(submit(&phone, &switched, "Android").prepare(&mut target.to_owned(), true).unwrap().is_none());
        let first = AIMessageManager::getMemoryFromMessages(switched.clone(), &configuration).unwrap();
        assert_eq!(first[0].content, original);
        assert_eq!(first[2], delta);
        assert_eq!(first[3].content, "[From user]\nnext");
        assert_eq!(ChatEnvironment::switchInstruction(&switched[1]).unwrap(), delta.content);
        let mut edited = switched[1].clone();
        assert!(ChatEnvironment::editSwitch(&mut edited, r#"{"from":" ","to":"B","instruction":"bad"}"#).is_err());
        assert_eq!(edited, switched[1]);
        ChatEnvironment::editSwitch(&mut edited, r#"{"from":"PC → A","to":"Phone","instruction":"custom handoff"}"#).unwrap();
        phone.chatHistoryManager.updateMessage("chat".into(), edited).unwrap();
        let saved = phone.getRuntimeChatHistory("chat".into());
        assert_eq!(saved[1].displayText(), "PC → A → Phone");
        assert_eq!(saved[1].pluginExtensions, switched[1].pluginExtensions);
        assert_eq!(ChatEnvironment::switchInstruction(&saved[1]).unwrap(), "custom handoff");
        assert!(submit(&phone, &saved, "Android").prepare(&mut target.to_owned(), true).unwrap().is_none());
        let replay = AIMessageManager::getMemoryFromMessages(saved, &configuration).unwrap();
        assert_eq!(replay[0], first[0]);
        assert_eq!(replay[2], PromptTurn::new(PromptTurnKind::SWITCH, "custom handoff"));
        let mut cached = phone.getRuntimeChatHistory("chat".into())[1].clone();
        ChatEnvironment::editSwitch(&mut cached, r#"{"sourcePrompt":"old desktop","targetPrompt":"new phone"}"#).unwrap();
        phone.chatHistoryManager.updateMessage("chat".into(), cached).unwrap();
        let saved = phone.getRuntimeChatHistory("chat".into());
        let replay = AIMessageManager::getMemoryFromMessages(saved.clone(), &configuration).unwrap();
        assert_eq!(replay[0].content, "old desktop");
        assert_eq!(replay[2].content, "custom handoff");
        assert_eq!(saved[1].pluginExtensions["host.chat.environment"]["prompt"], "new phone");
        let mut automatic = switched[1].clone();
        let rename = serde_json::json!({"from":"PC","to":"Phone","instruction":delta.content});
        ChatEnvironment::editSwitch(&mut automatic, &rename.to_string()).unwrap();
        ChatEnvironment::editSwitch(&mut automatic, r#"{"sourcePrompt":"old desktop","targetPrompt":"new phone"}"#).unwrap();
        assert!(ChatEnvironment::switchInstruction(&automatic).unwrap().ends_with("new phone"));
        ChatEnvironment::editSwitch(&mut automatic, r#"{"from":"PC","to":"Phone","instruction":""}"#).unwrap();
        let mut blankHistory = switched.clone();
        blankHistory[1] = automatic;
        let blankTurns = AIMessageManager::getMemoryFromMessages(blankHistory, &configuration).unwrap();
        assert!(blankTurns.iter().all(|turn| !matches!(turn.kind, PromptTurnKind::SYSTEM | PromptTurnKind::SWITCH)));
        assert!(blankTurns.iter().any(|turn| turn.content == "[From user]\nnext"));
        phone.chatHistoryManager.deleteMessage("chat".into(), switched[1].timestamp).unwrap();
        let deleted = phone.getRuntimeChatHistory("chat".into());
        assert_eq!(deleted.len(), 2);
        assert!(AIMessageManager::getMemoryFromMessages(deleted, &configuration).unwrap()
            .iter().all(|turn| turn.kind != PromptTurnKind::SWITCH));
        let base = AIMessageManager::getMemoryFromMessages(switched.iter()
            .filter(|message| message.sender != "switch").cloned().collect(), &configuration).unwrap();
        let digest = operit_providers::chat::enhance::ConversationContext::sourceFingerprint(&base);
        let completed = ChatMessage::new_with_markdown("ai".into(), "completed on phone".into());
        let mut completedHistory = switched.clone();
        completedHistory.push(completed.clone());
        assert!(AIMessageManager::committedConversationContextSource(
            completedHistory.clone(), &configuration, completed.timestamp, digest, Some(&switched[1]),
        ).unwrap().is_some());
        completedHistory[1].parts[0].content = "edited switch".into();
        assert!(AIMessageManager::committedConversationContextSource(
            completedHistory, &configuration, completed.timestamp, digest, Some(&switched[1]),
        ).unwrap().is_none());

        for message in switched { desktop.chatHistoryManager.addMessage("chat".into(), message).unwrap(); }
        desktop.chatHistoryManager.addMessage("chat".into(), ChatMessage::new_with_markdown("ai".into(), "tool result".into())).unwrap();
        let resume = submit(&desktop, &desktop.getRuntimeChatHistory("chat".into()), "Windows");
        let returned = resume.prepare(&mut original.to_owned(), true).unwrap().unwrap();
        assert!(returned.content.ends_with("desktop only"));
        let mut messages = desktop.getRuntimeChatHistory("chat".into());
        let replayed = AIMessageManager::getMemoryFromMessages(messages.clone(), &configuration).unwrap();
        assert_eq!(&replayed[..first.len()], &first);
        assert_eq!(replayed.last(), Some(&returned));
        messages.push(ChatMessage::new("ai".into()));
        let mut summary = ChatMessage::new_with_markdown("summary".into(), "checkpoint".into());
        ChatEnvironment::checkpoint(&messages, &mut summary).unwrap();
        messages.push(summary);
        let compacted = AIMessageManager::getMemoryFromMessages(messages.clone(), &configuration).unwrap();
        assert_eq!(compacted, [PromptTurn::new(PromptTurnKind::SUMMARY, "checkpoint")]);
        assert!(submit(&desktop, &messages, "Windows").prepare(&mut original.to_owned(), true).unwrap().is_none());

        // A tool-free request records a switch without reusing the previous device's prompt.
        let tablet = node("tablet");
        let offline = submit(&tablet, &messages, "Android");
        let mut fresh = "character only".to_owned();
        assert!(offline.prepare(&mut fresh, false).unwrap().is_none());
        assert_eq!(fresh, "character only");
        assert_eq!(ChatEnvironment::switchInstruction(&offline.committedSwitch().unwrap()).unwrap(), "");

        // A different configuration still records the device change, but must not inherit its prompt.
        let checkpoint = messages.last().unwrap().clone();
        phone.chatHistoryManager.addMessage("chat".into(), checkpoint).unwrap();
        let source = phone.getRuntimeChatHistory("chat".into());
        let mut changed = configuration.clone();
        changed.extensionOwner = "other-configuration-owner".into();
        changed.profile.modelBinding.modelId = "another-model".into();
        let resumed = ChatEnvironment::Submission::new(&phone, "chat", &source, &changed, "Android".into()).unwrap();
        let flow = phone.chatMessageFlowForChat("chat".into());
        let mut system = "current configuration prompt".to_string();
        assert!(resumed.prepare(&mut system, true).unwrap().is_none());
        assert_eq!(system, "current configuration prompt");
        let marker = resumed.committedSwitch().unwrap();
        assert!(flow.value().iter().any(|message| message == marker.as_ref()));
        assert_eq!(marker.sender, "switch");
        assert_eq!(marker.parts.iter().map(|part| part.partId.as_str()).collect::<Vec<_>>(), ["from", "direction", "to"]);
        assert_eq!(ChatEnvironment::switchInstruction(&marker).unwrap(), "");
        let history = phone.getRuntimeChatHistory("chat".into());
        assert_eq!(history.iter().filter(|message| message.sender == "switch").count(), 1);
        let projected = AIMessageManager::getMemoryFromMessages(history.clone(), &changed).unwrap();
        assert!(projected.iter().all(|turn| !matches!(turn.kind, PromptTurnKind::SYSTEM | PromptTurnKind::SWITCH)));
        assert!(ChatEnvironment::Submission::new(&phone, "chat", &history, &changed, "Android".into()).unwrap()
            .prepare(&mut system, true).unwrap().is_none());

        // Empty edits disable an earlier pinned prefix as well, without hiding the marker.
        let mut turns = first.clone();
        ChatEnvironment::project(&marker, &changed, &mut turns).unwrap();
        assert!(turns.iter().all(|turn| turn.kind != PromptTurnKind::SYSTEM));
        assert!(turns.iter().all(|turn| turn.kind != PromptTurnKind::SWITCH || !turn.content.is_empty()));
        let mut edited = marker.as_ref().clone();
        ChatEnvironment::editSwitch(&mut edited, r#"{"from":"PC","to":"Phone","instruction":"explicit instruction"}"#).unwrap();
        let mut turns = Vec::new();
        ChatEnvironment::project(&edited, &changed, &mut turns).unwrap();
        assert_eq!(turns, [PromptTurn::new(PromptTurnKind::SWITCH, "explicit instruction")]);
        let mut completedHistory = history;
        completedHistory.push(ChatMessage::new_with_markdown("ai".into(), "resumed reply".into()));
        let mut summary = ChatMessage::new("summary".into());
        ChatEnvironment::checkpoint(&completedHistory, &mut summary).unwrap();
        assert_eq!(summary.pluginExtensions["host.chat.environment"], marker.pluginExtensions["host.chat.environment"]);
    }

    /// Refuses to bind an in-flight request to a background checkpoint or edited source.
    #[test]
    fn summary_context_commit_rejects_history_changed_during_streaming() {
        let configuration = historyConfiguration(false, false);
        let mut user = ChatMessage::new_with_parts("user".into(), vec![MessagePart::markdown("user".into(), 0, "question".into())]);
        user.timestamp = 10;
        let base = AIMessageManager::getMemoryFromMessages(vec![user.clone()], &configuration).unwrap();
        let digest = operit_providers::chat::enhance::ConversationContext::sourceFingerprint(&base);
        let mut reply = ChatMessage::new_with_parts("ai".into(), vec![MessagePart::markdown("reply".into(), 0, "answer".into())]);
        reply.timestamp = 20;
        assert!(AIMessageManager::committedConversationContextSource(
            vec![user.clone(), reply.clone()], &configuration, 20, digest, None,
        ).unwrap().is_some());
        let mut checkpoint = ChatMessage::new_with_parts("summary".into(), vec![MessagePart::markdown("checkpoint".into(), 0, "background summary".into())]);
        checkpoint.timestamp = 15;
        assert!(AIMessageManager::committedConversationContextSource(
            vec![user.clone(), checkpoint.clone(), reply.clone()], &configuration, 20, digest, None,
        ).unwrap().is_none());
        checkpoint.timestamp = 21;
        assert!(AIMessageManager::committedConversationContextSource(
            vec![user.clone(), reply.clone(), checkpoint], &configuration, 20, digest, None,
        ).unwrap().is_none());
        user.parts[0].content = "edited question".into();
        assert!(AIMessageManager::committedConversationContextSource(
            vec![user, reply], &configuration, 20, digest, None,
        ).unwrap().is_none());
    }

    /// Builds exact persisted authors independently of the current participant roster or display names.
    fn authoredHistory(id: &str, title: &str, parts: Vec<MessagePart>) -> ChatMessage {
        let mut message = ChatMessage::new_with_parts("ai".into(), parts);
        message.pluginExtensions.insert("configuration-owner".into(), serde_json::json!({"participantId":id}));
        message.pluginExtensions.insert("host.chat.identity".into(), serde_json::json!({"title":title,"avatarUri":null}));
        message
    }

    /// Keeps renamed own messages as assistant turns and treats same-name former members as reference context.
    #[test]
    fn participant_history_uses_ids_across_rename_and_removed_members() {
        let configuration = historyConfiguration(true, true);
        let own = authoredHistory("author-id", "Old name", vec![MessagePart::markdown("own".into(), 0, "My old reply".into())]);
        let peer = authoredHistory("removed-peer", "Display name", vec![MessagePart::markdown("peer".into(), 0, "Another participant".into())]);
        let turns = AIMessageManager::getMemoryFromMessages(vec![own, peer], &configuration).unwrap();
        assert_eq!(turns[0].kind, PromptTurnKind::ASSISTANT);
        assert_eq!(turns[0].parts[0].content, "My old reply");
        assert_eq!(turns[1].kind, PromptTurnKind::USER);
        assert_eq!(turns[1].content, "[From role: Display name]\nAnother participant");
    }

    /// Excludes a peer's private thinking, status and tool protocol from another participant's reference text.
    #[test]
    fn participant_history_exposes_only_other_participants_speech() {
        let peer = authoredHistory("peer", "Peer", vec![
            MessagePart::thinking("thinking".into(), 0, "Private reasoning".into()),
            MessagePart::markdown("speech".into(), 1, "Public reply".into()),
            MessagePart::toolResult("tool".into(), 2, Some("call".into()), "read".into(), "success".into(), "Private tool output".into()),
            MessagePart::status("status".into(), 3, "Internal status".into(), BTreeMap::new()),
        ]);
        let turns = AIMessageManager::getMemoryFromMessages(vec![peer], &historyConfiguration(true, true)).unwrap();
        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].content, "[From role: Peer]\nPublic reply");
    }

    /// Applies group user labels after the last summary while preserving ordinary conversation histories.
    #[test]
    fn participant_history_labels_users_and_respects_summary_boundaries() {
        let invalidOld = ChatMessage::new("ai".into());
        let summary = ChatMessage::new_with_parts("summary".into(), vec![MessagePart::markdown("summary".into(), 0, "Summary".into())]);
        let user = ChatMessage::new_with_parts("user".into(), vec![MessagePart::markdown("user".into(), 0, "Question".into())]);
        let turns = AIMessageManager::getMemoryFromMessages(vec![invalidOld, summary, user.clone()], &historyConfiguration(true, true)).unwrap();
        assert_eq!(turns[0].kind, PromptTurnKind::SUMMARY);
        assert_eq!(turns[1].content, "[From user]\nQuestion");
        let ordinary = AIMessageManager::getMemoryFromMessages(vec![user], &historyConfiguration(false, false)).unwrap();
        assert_eq!(ordinary[0].content, "Question");
    }

    /// Rejects missing persisted authors or peer display identities rather than guessing from current names.
    #[test]
    fn participant_history_requires_persisted_author_identity() {
        let configuration = historyConfiguration(true, true);
        assert!(AIMessageManager::getMemoryFromMessages(vec![ChatMessage::new("ai".into())], &configuration).is_err());
        let mut peer = authoredHistory("peer", "Peer", vec![MessagePart::markdown("peer".into(), 0, "Reply".into())]);
        peer.pluginExtensions.remove("host.chat.identity");
        assert!(AIMessageManager::getMemoryFromMessages(vec![peer], &configuration).is_err());
    }

    #[test]
    fn message_identity_contains_no_execution_settings() {
        let profile = serde_json::json!({
            "id":"author-id","name":"Display name","avatarUri":null,
            "introPrompt":"Do not persist this prompt","userPreferencesText":"Private current USER",
            "openingStatement":"Hello","modelBinding":{"providerId":"provider","modelId":"model"},
            "ttsConfigId":"current-voice","toolAccess":{"enabled":false,"allowedBuiltinTools":[],"allowedPackages":[],"allowedSkills":[],"allowedMcpServers":[]},"resources":[]
        });
        let mut configuration: ChatConfigurationResult = serde_json::from_value(serde_json::json!({
            "contextKey":"current","historyPolicy":{"isolateParticipants":false,"labelUserMessages":false},"profile":profile,"participants":[profile],
            "executionData":{"profile":profile,"private":"Runtime only"}
        })).unwrap();
        configuration.extensionOwner = "configuration-owner".into();
        for sender in ["ai", "user"] {
            let mut message = ChatMessage::new(sender.into());
            message.pluginExtensions.insert("host.chat.identity".into(),
                serde_json::json!({"title":"Operit","avatarUri":null}));
            AIMessageManager::applyConfigurationIdentity(&mut message, &configuration);
            let mut expected = serde_json::json!({
                "configuration-owner":{"participantId":"author-id"}
            });
            if sender == "ai" {
                expected["host.chat.identity"] = serde_json::json!({
                    "title":"Display name","avatarUri":null
                });
            }
            assert_eq!(serde_json::to_value(&message.pluginExtensions).unwrap(), expected);
        }
    }

    #[test]
    fn attachment_markup_keeps_the_source_node_and_portable_tool_path() {
        let mut attachment = AttachmentInfo::new(
            "/device-b/runtime/data/chat_attachments/chat-a/attachment-a/report.pdf".into(),
            "报价单\".pdf".into(),
            "application/pdf".into(),
            3,
        );
        attachment.nodeId = Some("core-b".into());
        attachment.vfsPath = Some("/operitapp/outputs/family/.operit/attachments/id/report.pdf".into());
        let tag =
            AIMessageManager::buildAttachmentTag(&attachment, None, None, false, false, false).unwrap();
        assert!(tag.contains("node_id=\"core-b\""));
        assert!(tag.contains("path=\"/operitapp/outputs/family/.operit/attachments/id/report.pdf\""));
        assert!(tag.contains("filename=\"报价单&quot;.pdf\""));
        assert!(tag.contains("id=\"/operitapp/outputs/family/.operit/attachments/id/report.pdf\""));
        assert!(!tag.contains("/device-b/"));
    }

    #[test]
    fn remote_media_never_reads_the_current_file_host() {
        for mimeType in ["image/png", "audio/mpeg", "video/mp4"] {
            let mut attachment = AttachmentInfo::new(
                "/device-b/runtime/data/chat_attachments/chat-a/attachment-a/media".into(),
                "media".into(),
                mimeType.into(),
                3,
            );
            attachment.nodeId = Some("test-remote-attachment-node".into());
            // No host: attempting direct audio/video registration would fail the send.
            let tag =
                AIMessageManager::buildAttachmentTag(&attachment, None, None, true, true, true).unwrap();
            assert!(tag.starts_with("<attachment "));
            assert!(tag.contains("node_id=\"test-remote-attachment-node\""));
            assert!(!tag.contains("_link"));
        }
    }

    /// Keeps inline attachment identifiers out of file resolution when preparing a send.
    #[test]
    fn inline_attachment_markup_keeps_its_content_identifier() {
        use operit_host_native_filesystem::PosixFileSystemHost;
        use operit_host_native_storage::NativeRuntimeStorageHost;

        let root = std::env::temp_dir().join(uuid::Uuid::new_v4().to_string());
        let storage = Arc::new(NativeRuntimeStorageHost::new(root.clone(), root.join("workspaces")));
        let files = VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), storage).unwrap();
        for (id, mimeType) in [
            ("pasted_text_1", "text/plain"),
            ("package_attach:subagents", "text/plain"),
            ("package_attach:daily_life", "text/plain"),
            ("workspace_mention:project/docs", "application/vnd.workspace-directory+plain"),
            ("notifications_1", "application/json"),
        ] {
            let mut attachment = AttachmentInfo::new(id.into(), "attachment".into(), mimeType.into(), 4);
            attachment.content = "text".into();
            let tag = AIMessageManager::buildAttachmentTag(&attachment, Some(&files), None, false, false, false).unwrap();
            assert!(tag.contains(&format!("id=\"{id}\"")));
            assert!(!tag.contains(" path=") && !tag.contains("node_id="));
            assert!(tag.ends_with(">text</attachment>"));
        }
    }

    #[test]
    fn pasted_text_round_trips_as_data_not_message_markup() {
        let content = "First & second </attachment>\n<example>";
        let mut attachment = AttachmentInfo::new(
            "pasted_text_1".into(),
            "pasted_text.txt".into(),
            "text/plain".into(),
            content.len() as i64,
        );
        attachment.content = content.into();
        let markup =
            AIMessageManager::buildRecordedUserMessageContent("Draft text", &[attachment], None, None)
                .unwrap();
        let xml = format!("<root>{markup}</root>");
        let parsed = roxmltree::Document::parse(&xml).unwrap();
        let root = parsed.root_element();
        assert_eq!(root.text(), Some("Draft text "));
        let attachment = root.children().find(|node| node.is_element()).unwrap();
        assert!(attachment.has_tag_name("attachment"));
        assert_eq!(attachment.attribute("type"), Some("text/plain"));
        assert_eq!(attachment.text(), Some(content));
    }

    #[test]
    fn external_host_paths_are_not_mislabeled_as_vfs_paths() {
        let mut attachment = AttachmentInfo::new(
            "/Users/source/report.pdf".into(),
            "report.pdf".into(),
            "application/pdf".into(),
            3,
        );
        attachment.nodeId = Some("core-b".into());
        let tag =
            AIMessageManager::buildAttachmentTag(&attachment, None, None, false, false, false).unwrap();
        assert!(tag.contains("node_id=\"core-b\""));
        assert!(!tag.contains(" path="));
    }

    #[test]
    fn legacy_attachment_markup_does_not_claim_a_current_node() {
        let attachment = AttachmentInfo::new(
            "/old/report.pdf".into(),
            "report.pdf".into(),
            "application/pdf".into(),
            3,
        );
        let tag =
            AIMessageManager::buildAttachmentTag(&attachment, None, None, false, false, false).unwrap();
        assert!(!tag.contains("node_id="));
    }

    /// Verifies persisted assistant messages keep tool protocol roles in provider history.
    #[test]
    fn assistant_history_preserves_tool_turn_boundaries() {
        let message = ChatMessage::new_with_parts(
            "ai".to_string(),
            vec![
                MessagePart::markdown("part-0".to_string(), 0, "before".to_string()),
                MessagePart::toolCall(
                    "part-1".to_string(),
                    1,
                    "part-1".to_string(),
                    "switch_core".to_string(),
                    BTreeMap::from([("node_id".to_string(), "core-target".to_string())]),
                ),
                MessagePart::toolResult(
                    "part-2".to_string(),
                    2,
                    Some("part-1".to_string()),
                    "switch_core".to_string(),
                    "success".to_string(),
                    "core-target".to_string(),
                ),
                MessagePart::markdown("part-3".to_string(), 3, "after".to_string()),
            ],
        );

        let turns = AIMessageManager::getMemoryFromMessages(vec![message], &historyConfiguration(false, false)).unwrap();

        assert_eq!(turns.len(), 1);
        assert_eq!(turns[0].kind, PromptTurnKind::ASSISTANT);
        assert!(turns[0].content.is_empty());
        assert_eq!(turns[0].parts[0].content, "before");
        assert_eq!(turns[0].parts[1].toolName.as_deref(), Some("switch_core"));
        assert_eq!(turns[0].parts[1].arguments.as_ref().map(|arguments| arguments.to_provider()), Some(serde_json::json!({"node_id":"core-target"})));
        assert_eq!(turns[0].parts[2].toolCallId, turns[0].parts[1].toolCallId);
        assert_eq!(turns[0].parts[3].content, "after");
    }

    /// Enforces a fixed review size even for chats with thousands of messages.
    #[test]
    fn summary_review_bounds_entries_and_omits_the_middle() {
        for count in [0, 1, 100, 101, 10_000] {
            let entries = (0..count)
                .map(|index| ("user".to_string(), format!("entry-{index}")))
                .collect::<Vec<_>>();
            let mut summary = "Model summary".to_string();
            appendConversationReview(&mut summary, &entries, false);
            let retained = summary
                .lines()
                .filter_map(|line| line.strip_prefix("- user: "))
                .collect::<Vec<_>>();
            let indices = if count <= 100 {
                (0..count).collect::<Vec<_>>()
            } else {
                (0..30).chain(count - 70..count).collect::<Vec<_>>()
            };
            assert_eq!(
                retained,
                indices
                    .iter()
                    .map(|index| format!("entry-{index}"))
                    .collect::<Vec<_>>()
            );
            assert!(retained.len() <= MAX_CONVERSATION_REVIEW_ENTRIES);
            if count == 0 {
                assert_eq!(summary, "Model summary");
            } else if count <= 100 {
                assert!(!summary.contains("中间省略"));
            } else {
                assert!(summary.contains(&format!("中间省略 {} 条消息", count - 100)));
                assert!(
                    summary.len() < 3000,
                    "the review must stay bounded at {count} entries"
                );
            }
        }
    }

    #[test]
    fn summary_review_localizes_the_omission_marker() {
        let entries = vec![("AI".to_string(), "reply".to_string()); 101];
        let mut summary = String::new();
        appendConversationReview(&mut summary, &entries, true);
        assert!(summary.contains("【Conversation Review】"));
        assert!(summary.contains("Middle messages omitted: 1"));
        assert!(!summary.contains("对话回顾"));
        assert!(!summary.contains("省略"));
    }

    /// Review prose stays literal while opaque provider records remain outside visible summary text.
    #[test]
    fn summary_review_selects_typed_fields_instead_of_parsing_meta_tags() {
        let text = "前文<meta>字面文本</meta>后文";
        let mut assistant = ChatMessage::new_with_markdown("ai".into(), text.into());
        assistant.parts[0].providerData.responsesReasoning.push(operit_model::MessagePartData::ResponseReasoning { encrypted_content: Some("PRIVATE".into()), ..Default::default() });
        assert_eq!(cleanSummarySourceMessage(&assistant), text);
        assert_eq!(condenseAssistantMessageForReview(&assistant), text);
    }

    #[test]
    fn summary_review_preserves_literal_tags_in_tool_parameters_and_results() {
        let mut params = BTreeMap::new();
        params.insert(
            "query".to_string(),
            "before<meta>SECRET_PARAM</meta>after".to_string(),
        );
        let message = ChatMessage::new_with_parts(
            "ai".to_string(),
            vec![
                MessagePart::toolCall(
                    "call".to_string(),
                    0,
                    "tool".to_string(),
                    "search".to_string(),
                    params,
                ),
                MessagePart::toolResult(
                    "result".to_string(),
                    1,
                    Some("call".to_string()),
                    "search".to_string(),
                    "success".to_string(),
                    "answer<meta>SECRET_RESULT</meta>done".to_string(),
                ),
            ],
        );
        let review = condenseAssistantMessageForReview(&message);
        assert!(review.contains("query=before<meta>SECRET_PARAM</meta>after"));
        assert!(review.contains("answer<meta>SECRET_RESULT</meta>done"));
    }

    /// Verifies summary review condenses structured tool results instead of dumping payloads.
    #[test]
    fn summary_review_condenses_structured_tool_result() {
        let message = ChatMessage::new_with_parts(
            "ai".to_string(),
            vec![
                MessagePart::markdown("part-0".to_string(), 0, "已检查设备".to_string()),
                MessagePart::toolResult(
                    "part-1".to_string(),
                    1,
                    Some("call-1".to_string()),
                    "system_info".to_string(),
                    "success".to_string(),
                    format!("{{\"nodes\":[{}]}}", "{\"nodeId\":\"core\"},".repeat(80)),
                ),
            ],
        );

        let review = condenseAssistantMessageForReview(&message);

        assert!(review.contains("[结果: system_info 成功]"));
        assert!(review.contains("..."));
        assert!(review.len() < 500);
    }
}

#[cfg(test)]
mod cancellation_tests {
    use super::{AIMessageManager, AttachmentInfo, ChatOperationRegistry, MessageCancellationToken};
    use std::sync::{Arc, Mutex};

    #[test]
    fn cancellation_keeps_its_handle_when_stream_cleanup_runs() {
        let registry = Arc::new(Mutex::new(ChatOperationRegistry::default()));
        let cancellationHandle = MessageCancellationToken::default();
        let operationId = registry
            .lock()
            .unwrap()
            .register("chat".into(), cancellationHandle.clone());

        // Cancellation takes the service before closing the stream. Reproduce
        // cleanup waking on a different thread while cancellation owns it.
        let (_, ownedHandle) = registry.lock().unwrap().take("chat").unwrap();
        let cleanupRegistry = registry.clone();
        std::thread::spawn(move || {
            assert!(cleanupRegistry
                .lock()
                .unwrap()
                .remove("chat", operationId)
                .is_none());
        })
        .join()
        .unwrap();

        ownedHandle.cancel();
        assert!(cancellationHandle.isCancelled());
        assert!(registry.lock().unwrap().take("chat").is_none());
    }

    #[test]
    fn old_stream_cleanup_does_not_remove_new_send() {
        let mut registry = ChatOperationRegistry::default();
        let oldId = registry.register("chat".into(), "old-service");
        let newId = registry.register("chat".into(), "new-service");

        assert_ne!(oldId, newId);
        assert!(registry.remove("chat", oldId).is_none());
        assert_eq!(registry.get_mut("chat", newId), Some(&mut "new-service"));
    }

    #[test]
    fn cancelled_send_cannot_register_a_late_response_stream() {
        let mut registry = ChatOperationRegistry::default();
        let oldId = registry.register("chat".into(), None::<&str>);
        registry.take("chat").unwrap();
        assert!(registry.get_mut("chat", oldId).is_none());

        let newId = registry.register("chat".into(), Some("new-stream"));
        assert!(registry.get_mut("chat", oldId).is_none());
        assert_eq!(registry.take("chat"), Some((newId, Some("new-stream"))));
    }

    #[test]
    fn cancel_all_snapshot_cannot_cancel_a_later_send() {
        let mut registry = ChatOperationRegistry::default();
        let oldId = registry.register("chat".into(), "old-service");
        let snapshot = registry.snapshot();
        registry.remove("chat", oldId).unwrap();
        let newId = registry.register("chat".into(), "new-service");

        for (chatKey, operationId) in snapshot {
            assert!(registry.remove(&chatKey, operationId).is_none());
        }
        assert_eq!(registry.take("chat"), Some((newId, "new-service")));
    }

    #[test]
    fn finishing_one_chat_does_not_clear_another_chats_operation() {
        let mut registry = ChatOperationRegistry::default();
        let firstId = registry.register("first".into(), "first-service");
        let secondId = registry.register("second".into(), "second-service");

        assert_eq!(registry.remove("first", firstId), Some("first-service"));
        assert_eq!(registry.take("second"), Some((secondId, "second-service")));
        assert!(registry.snapshot().is_empty());
    }

    #[test]
    fn output_attachment_uses_its_saved_vfs_locator_in_ai_metadata() {
        let mut attachment = AttachmentInfo::new("/device-a/output/report.md".into(), "report.md".into(), "text/markdown".into(), 12);
        attachment.vfsPath = Some("/operitapp/outputs/family/.operit/attachments/id/report.md".into());
        attachment.nodeId = Some("source-node".into());
        let tag = AIMessageManager::buildAttachmentTag(&attachment, None, None, false, false, false).unwrap();
        assert!(tag.contains("path=\"/operitapp/outputs/family/.operit/attachments/id/report.md\""));
        assert!(tag.contains("node_id=\"source-node\""));
        assert!(!tag.contains("/device-a/"));
    }

}
