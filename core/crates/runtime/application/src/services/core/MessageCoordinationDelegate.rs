use futures_util::future::{AbortHandle, AbortRegistration, Abortable, BoxFuture, Shared};
use futures_util::FutureExt;
use operit_store::ChatExecutionLease::ChatExecutionLease;
use operit_store::repository::ChatHistoryManager::summarySnapshotStillCurrent;
use operit_util::stream::Stream::Stream;
use std::sync::Arc;
use tokio::sync::oneshot;

use crate::core::chat::AIMessageManager::{AIMessageManager, StableContextWindowRequest};
use crate::services::core::ChatHistoryDelegate::ChatHistoryDelegate;
use crate::services::core::MessageProcessingDelegate::ChatTurnSubmission;
use crate::services::core::MessageProcessingDelegate::{
    ChatSummaryTask, MessageProcessingDelegate, RegenerateAiMessageVariantRequest,
    SendUserMessageProcessingRequest,
};
use crate::services::core::TokenStatisticsDelegate::TokenStatisticsDelegate;
use crate::services::ProviderRuntimeSupportService::{ChatConfigurationApi, MODEL_CONFIGURATION_OWNER};
use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_model::AttachmentInfo::AttachmentInfo;
use operit_model::ChatMessage::ChatMessage;
use operit_model::ChatMessageTimestampAllocator::ChatMessageTimestampAllocator;
use operit_model::ChatMessageDisplayMode::ChatMessageDisplayMode;
use operit_model::ChatTurnOptions::ChatTurnOptions;
use operit_model::ContextWindowBreakdown::ContextWindowBreakdown;
use operit_model::FunctionType::FunctionType;
use operit_model::InputProcessingState::InputProcessingState;
use operit_model::MessagePart::MessagePart;
use operit_model::MessagePartCodec::MessagePartCodec;
use operit_model::ModelConfigData::ModelSummarySettings;
use operit_model::PromptFunctionType::PromptFunctionType;
use operit_providers::chat::EnhancedAIService::{EnhancedAIService, SendMessageOptions};
use operit_providers::chat::enhance::ConversationService::{SummaryTriggerContext, SummaryTriggerPoint};
use operit_providers::runtime_support::ChatConfigurationResult;
use operit_util::AppLogger::AppLogger;
use operit_util::ChainLogger::{self, SEND_CHAIN};

/// Preserves the originating user turn and execution lease through context compaction.
pub(crate) struct SummaryContinuationRequest {
    pub chatId: String,
    pub turnId: u64,
    pub participantId: Option<String>,
    pub promptFunctionType: PromptFunctionType,
    pub chatProviderIdOverride: Option<String>,
    pub chatModelIdOverride: Option<String>,
    pub turnOptions: ChatTurnOptions,
    pub executionLease: ChatExecutionLease,
}

/// Captures the exact history and execution context of one summary operation.
struct ConversationSummaryRequest {
    chatId: String,
    configuration: ChatConfigurationResult,
    participantId: Option<String>,
    promptFunctionType: PromptFunctionType,
    chatProviderIdOverride: Option<String>,
    chatModelIdOverride: Option<String>,
    autoContinue: bool,
    trigger: Option<SummaryTriggerContext>,
}

/// Releases a manually inserted summary even when its caller drops the request.
struct SummaryInsertionGuard {
    processing: MessageProcessingDelegate,
    chatId: String,
    taskId: Arc<()>,
}

impl Drop for SummaryInsertionGuard {
    /// Clears only this insertion's processing state and cancellation handle.
    fn drop(&mut self) {
        self.processing.finishSummaryTask(&self.chatId, &self.taskId);
    }
}

/// Separates optional history scheduling from the token guard needed during every persisted tool loop.
struct SummarySendPolicy {
    tokenUsageThreshold: f64,
    checkBeforeSend: bool,
}

impl SummarySendPolicy {
    fn new(
        settings: &ModelSummarySettings,
        turnOptions: &ChatTurnOptions,
        checkBeforeSend: bool,
        isBackgroundSend: bool,
    ) -> Self {
        let enabled = settings.enableSummary && turnOptions.persistTurn;
        Self {
            tokenUsageThreshold: if enabled {
                settings.tokenThresholdRatio()
            } else {
                f64::MAX
            },
            checkBeforeSend: enabled
                && checkBeforeSend
                && !isBackgroundSend
                && !turnOptions.deferSummary,
        }
    }
}

/// Coordinates high-level chat sends, generic participant execution and conversation summaries.
pub struct MessageCoordinationDelegate {
    pub chatHistoryDelegate: ChatHistoryDelegate,
    pub messageProcessingDelegate: MessageProcessingDelegate,
    pub tokenStatisticsDelegate: TokenStatisticsDelegate,
    pub isUpdatingMemory: bool,
    pub currentPromptFunctionType: PromptFunctionType,
    pub currentChatProviderIdOverride: Option<String>,
    pub currentChatModelIdOverride: Option<String>,
    pub nonFatalErrorCollectorJob: Option<String>,
}

impl MessageCoordinationDelegate {
    /// Creates a coordinator from history and message-processing delegates.
    pub fn new(
        chatHistoryDelegate: ChatHistoryDelegate,
        messageProcessingDelegate: MessageProcessingDelegate,
    ) -> Self {
        let mut delegate = Self::forBackgroundWork(chatHistoryDelegate, messageProcessingDelegate);
        delegate.ensureNonFatalErrorCollectorStarted();
        delegate
    }

    /// Reuses shared delegates without registering another permanent UI error observer.
    pub(crate) fn forBackgroundWork(
        chatHistoryDelegate: ChatHistoryDelegate,
        messageProcessingDelegate: MessageProcessingDelegate,
    ) -> Self {
        Self {
            tokenStatisticsDelegate: messageProcessingDelegate.tokenStatisticsDelegate.clone(),
            chatHistoryDelegate,
            messageProcessingDelegate,
            isUpdatingMemory: false,
            currentPromptFunctionType: PromptFunctionType::CHAT,
            currentChatProviderIdOverride: None,
            currentChatModelIdOverride: None,
            nonFatalErrorCollectorJob: None,
        }
    }

    /// Captures shared conversation state and options without installing another error observer.
    pub(crate) fn clone_for_core(&self) -> Self {
        Self {
            chatHistoryDelegate: self.chatHistoryDelegate.clone_for_core(),
            messageProcessingDelegate: self.messageProcessingDelegate.clone_for_core(),
            tokenStatisticsDelegate: self.tokenStatisticsDelegate.clone(),
            isUpdatingMemory: self.isUpdatingMemory,
            currentPromptFunctionType: self.currentPromptFunctionType.clone(),
            currentChatProviderIdOverride: self.currentChatProviderIdOverride.clone(),
            currentChatModelIdOverride: self.currentChatModelIdOverride.clone(),
            nonFatalErrorCollectorJob: None,
        }
    }

    /// Selects the single character card that may own a custom summary prompt.
    /// Group chats and model-only chats always follow the global prompt.
    pub(crate) fn summaryCardIdForConfiguration(
        configuration: &ChatConfigurationResult,
    ) -> Option<&str> {
        if configuration.historyPolicy.isolateParticipants || configuration.participants.len() != 1 {
            return None;
        }
        let id = configuration.profile.id.trim();
        if id.is_empty() || id == "model:chat" {
            return None;
        }
        Some(id)
    }

    /// Subscribes non-fatal processing errors into toast notifications.
    fn ensureNonFatalErrorCollectorStarted(&mut self) {
        if self.nonFatalErrorCollectorJob.is_some() {
            return;
        }
        let nonFatalErrorEventFlow = self.messageProcessingDelegate.nonFatalErrorEventFlow();
        let toastEventFlow = self.messageProcessingDelegate.toastEventFlow.clone();
        nonFatalErrorEventFlow.subscribe(move |errorMessage| {
            if let Some(errorMessage) = errorMessage {
                toastEventFlow.set_value(Some(errorMessage));
            }
        });
        self.nonFatalErrorCollectorJob = Some("nonFatalErrorCollectorJob".to_string());
    }

    /// Reads a revision's persisted author and propagates storage or missing-identity errors.
    pub(crate) async fn messageAuthorParticipantId(
        &self,
        service: &EnhancedAIService,
        chatId: &str,
        messageTimestamp: i64,
        variantIndex: i32,
    ) -> Result<String, String> {
        let api = ChatConfigurationApi::ready(&service.tool_handler).await;
        if api.extensionOwner() == MODEL_CONFIGURATION_OWNER {
            return Ok("model:chat".into());
        }
        let extensions = self
            .chatHistoryDelegate
            .chatHistoryManager
            .readPluginExtensions(&operit_model::PluginExtensionTarget::PluginExtensionTarget::Message {
                chatId: chatId.to_string(),
                messageTimestamp,
                variantIndex,
            }).await
            .map_err(|error| error.to_string())?;
        extensions
            .get(MODEL_CONFIGURATION_OWNER)
            .or_else(|| extensions.get(api.extensionOwner()))
            .and_then(|identity| identity.get("participantId"))
            .and_then(serde_json::Value::as_str)
            .filter(|id| !id.trim().is_empty())
            .map(str::to_string)
            .ok_or_else(|| format!(
                "Message revision has no recorded execution participant: {chatId}/{messageTimestamp}/{variantIndex}"
            ))
    }

    /// Calculates the stable context window and category breakdown from explicit delegates.
    pub(crate) async fn calculateStableWindowWithBreakdownFromDelegates(
        chatHistoryDelegate: &ChatHistoryDelegate,
        service: &mut EnhancedAIService,
        chatId: &str,
        participantId: Option<String>,
        promptFunctionType: PromptFunctionType,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
    ) -> Result<(i64, Option<ContextWindowBreakdown>), String> {
        let history = operit_host_api::anr::observe("context.loadRuntimeHistory",
            chatHistoryDelegate.getRuntimeChatHistory(chatId.to_string()),
        ).await;
        let options = SendMessageOptions {
            chatId: Some(chatId.to_string()),
            executionParticipantId: participantId.clone(),
            promptFunctionType: promptFunctionType.clone(),
            chatProviderIdOverride: chatProviderIdOverride.clone(),
            chatModelIdOverride: chatModelIdOverride.clone(),
            ..SendMessageOptions::new()
        };
        let request = service.chatConfigurationRequestForOptions(&options).await
            .map_err(|error| error.to_string())?;
        let configurations = operit_host_api::anr::observe("context.resolveParticipants", async {
            ChatConfigurationApi::ready(&service.tool_handler).await.resolveContextParticipants(request).await
        }).await?;
        Self::calculateStableWindowForHistoryFromDelegates(
            chatHistoryDelegate, service, chatId, participantId, promptFunctionType,
            chatProviderIdOverride, chatModelIdOverride, history, configurations,
        ).await
    }

    /// Estimates one captured history while preserving its category breakdown.
    async fn calculateStableWindowForHistoryFromDelegates(
        chatHistoryDelegate: &ChatHistoryDelegate,
        service: &mut EnhancedAIService,
        chatId: &str,
        participantId: Option<String>,
        promptFunctionType: PromptFunctionType,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        history: Vec<ChatMessage>,
        configurations: Vec<ChatConfigurationResult>,
    ) -> Result<(i64, Option<ContextWindowBreakdown>), String> {
        let currentChat = chatHistoryDelegate
            .chatHistoriesFlow()
            .value()
            .into_iter()
            .find(|history| history.id == chatId)
            .ok_or_else(|| format!("Chat not found for context estimation: {chatId}"))?;
        let runtimeOptions = SendMessageOptions {
            chatId: Some(chatId.to_string()),
            executionParticipantId: participantId,
            promptFunctionType: promptFunctionType.clone(),
            chatProviderIdOverride: chatProviderIdOverride.clone(),
            chatModelIdOverride: chatModelIdOverride.clone(),
            ..SendMessageOptions::new()
        };
        let mut windows = Vec::with_capacity(configurations.len());
        for configuration in configurations {
            let runtime = service
                .createSendMessageRuntime(&runtimeOptions, configuration).await
                .map_err(|error| error.to_string())?;
            let estimate = AIMessageManager::calculateStableContextWindowWithBreakdown(
                StableContextWindowRequest {
                    enhancedAiService: service,
                    chatId: Some(chatId.to_string()),
                    messageContent: String::new(),
                    chatHistory: history.clone(),
                    workspacePath: chatHistoryDelegate.primaryWorkspacePathForChat(&currentChat).await,
                    workspaceFolders: chatHistoryDelegate.workspaceFolderPathsForChat(&currentChat).await,
                    promptFunctionType: promptFunctionType.clone(),
                    proxySenderName: None,
                    chatProviderIdOverride: chatProviderIdOverride.clone(),
                    chatModelIdOverride: chatModelIdOverride.clone(),
                    publishEstimate: false,
                    runtime,
                },
            )
            .await
            .map_err(|error| error.to_string())?;
            windows.push(estimate);
        }
        windows
            .into_iter()
            .max_by_key(|(windowSize, _)| *windowSize)
            .ok_or_else(|| {
                "Conversation context requires a current bound participant".to_string()
            })
    }

    /// Recalculates the stable context window size for a chat and prompt mode.
    pub async fn recalculateStableWindowSize(
        &mut self,
        service: &mut EnhancedAIService,
        chatId: String,
        participantId: Option<String>,
        promptFunctionType: PromptFunctionType,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
    ) -> Result<i64, String> {
        let (windowSize, _) = Self::calculateStableWindowWithBreakdownFromDelegates(
            &self.chatHistoryDelegate,
            service,
            &chatId,
            participantId,
            promptFunctionType,
            chatProviderIdOverride,
            chatModelIdOverride,
        )
        .await?;
        Ok(windowSize)
    }

    /// Recalculates the stable context window without changing processing state on failure.
    pub async fn refreshStableContextWindow(
        &mut self,
        service: &mut EnhancedAIService,
        chatId: Option<String>,
        participantId: Option<String>,
        promptFunctionType: Option<PromptFunctionType>,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
    ) -> Option<i64> {
        let targetChatId = chatId.or_else(|| self.chatHistoryDelegate.currentChatIdFlow.value())?;
        let effectivePromptFunctionType =
            promptFunctionType.unwrap_or_else(|| self.currentPromptFunctionType.clone());
        let effectiveChatModelIdOverride =
            chatModelIdOverride.or_else(|| self.currentChatModelIdOverride.clone());
        let effectiveChatProviderIdOverride =
            chatProviderIdOverride.or_else(|| self.currentChatProviderIdOverride.clone());
        let (newWindowSize, breakdown) = match Self::calculateStableWindowWithBreakdownFromDelegates(
            &self.chatHistoryDelegate,
            service,
            &targetChatId,
            participantId,
            effectivePromptFunctionType,
            effectiveChatProviderIdOverride,
            effectiveChatModelIdOverride,
        )
        .await
        {
            Ok(result) => result,
            Err(error) => {
                ChainLogger::error(
                    SEND_CHAIN,
                    "stable_window.recalculate.error",
                    &[("chatId", targetChatId.clone()), ("error", error.clone())],
                );
                return None;
            }
        };
        self.persistStableContextWindow(service, &targetChatId, newWindowSize, breakdown).await
    }

    /// Persists a completed estimate and updates its live accounting projections.
    async fn persistStableContextWindow(
        &mut self,
        service: &mut EnhancedAIService,
        chatId: &str,
        windowSize: i64,
        breakdown: Option<ContextWindowBreakdown>,
    ) -> Option<i64> {
        let chat = match self.chatHistoryDelegate.chatHistoryManager
            .updateChatContextWindow(chatId.to_string(), windowSize).await
        {
            Ok(chat) => chat,
            Err(error) => {
                ChainLogger::error(
                    SEND_CHAIN,
                    "stable_window.context_window_update.error",
                    &[("chatId", chatId.to_string()), ("error", error.to_string())],
                );
                return None;
            }
        };
        service.publishRequestWindowEstimateWithBreakdown(windowSize, breakdown);
        self.tokenStatisticsDelegate.setTokenCountsWithBreakdown(
            Some(chatId.to_string()),
            chat.inputTokens,
            chat.outputTokens,
            windowSize,
            breakdown,
        );
        Some(windowSize)
    }

    /// Public entry point for sending a user message from the active chat UI.
    pub async fn sendUserMessage(
        &mut self,
        enhancedAiService: &mut EnhancedAIService,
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
        admittedLease: Option<ChatExecutionLease>,
    ) -> Result<ChatTurnSubmission, String> {
        let result = self.sendMessageInternal(
            enhancedAiService,
            promptFunctionType,
            turnOptions.continuation.is_some(),
            false,
            false,
            participantId,
            chatIdOverride,
            messageText,
            proxySenderNameOverride,
            chatProviderIdOverride,
            chatModelIdOverride,
            attachments,
            replyToMessage,
            false,
            None,
            turnOptions,
            admittedLease)
        .await;
        result
    }

    /// Regenerates a single AI message variant using the surrounding conversation state.
    pub async fn regenerateSingleAiMessage(
        &mut self,
        enhancedAiService: &mut EnhancedAIService,
        chatId: String,
        messageTimestamp: i64,
    ) -> Result<(), String> {
        if self.messageProcessingDelegate.isChatProcessing(&chatId) {
            return Err("Chat is busy".to_string());
        }
        let targetMessage = self
            .chatHistoryDelegate
            .chatMessagesSnapshotForChat(chatId.clone()).await
            .into_iter()
            .find(|message| message.timestamp == messageTimestamp)
            .ok_or_else(|| format!("Message timestamp not found: {messageTimestamp}"))?;
        if targetMessage.sender != "ai" {
            return Err("Only AI message allowed".to_string());
        }
        let runtimeHistory = self
            .chatHistoryDelegate
            .getRuntimeChatHistoryUpTo(chatId.clone(), targetMessage.timestamp).await;
        let targetRuntimeIndex = runtimeHistory
            .iter()
            .position(|message| message.timestamp == targetMessage.timestamp)
            .ok_or_else(|| format!("Runtime message timestamp not found: {messageTimestamp}"))?;
        let executionLease = crate::services::ChatModelBindingService::ChatModelBindingService::beginExecution(
            &self.chatHistoryDelegate.chatHistoryManager, &chatId,
        ).await?;
        executionLease
            .protectRevision(targetMessage.timestamp, targetMessage.variantCount)
            .map_err(|error| error.to_string())?;
        let configuration = enhancedAiService
            .resolveChatConfigurationForOptions(&SendMessageOptions {
                chatId: Some(chatId.clone()),
                promptFunctionType: self.currentPromptFunctionType.clone(),
                executionParticipantId: Some(
                    self.messageAuthorParticipantId(
                        enhancedAiService,
                        &chatId,
                        targetMessage.timestamp,
                        targetMessage.selectedVariantIndex,
                    )
                    .await?,
                ),
                ..SendMessageOptions::new()
            })
            .await
            .map_err(|error| error.to_string())?;
        let requestHistory = runtimeHistory[..targetRuntimeIndex].to_vec();
        let requestMessageContent = requestHistory
            .last()
            .filter(|message| message.sender == "user")
            .map(ChatMessage::displayText)
            .unwrap_or_default();
        let currentChat = self
            .chatHistoryDelegate
            .chatHistoriesFlow
            .value()
            .iter()
            .find(|history| history.id == chatId)
            .cloned();
        let workspacePath = match currentChat.as_ref() {
            Some(chat) => self.chatHistoryDelegate.primaryWorkspacePathForChat(chat).await,
            None => None,
        };
        let chatContextSettings = self
            .messageProcessingDelegate
            .modelConfigManager
            .getResolvedModelConfig(
                &configuration.profile.modelBinding.providerId,
                &configuration.profile.modelBinding.modelId,
            ).await
            .map_err(|error| error.to_string())?;
        let maxTokens = chatContextSettings.context.maxContextTokens;
        let mut variantMessage = self
            .messageProcessingDelegate
            .regenerateAiMessageVariant(RegenerateAiMessageVariantRequest {
                executionLease,
                chatConfiguration: configuration,
                enhancedAiService,
                chatHistoryDelegate: &mut self.chatHistoryDelegate,
                chatId: chatId.clone(),
                targetMessageTimestamp: targetMessage.timestamp,
                requestMessageContent,
                requestHistory,
                workspacePath,
                promptFunctionType: self.currentPromptFunctionType.clone(),
                attachments: Vec::new(),
                replyToMessage: None,
                enableThinking: true,
                maxTokens,
                tokenUsageThreshold: chatContextSettings.summary.tokenThresholdRatio(),
                chatProviderIdOverride: None,
                chatModelIdOverride: None,
            })
            .await
            .map_err(|error| error.to_string())?;
        self.chatHistoryDelegate.addMessageToChat(
            ChatMessage {
                parts: vec![MessagePart::markdown(
                    "part-0".to_string(),
                    0,
                    String::new(),
                )],
                selectedVariantIndex: targetMessage.variantCount,
                variantCount: targetMessage.variantCount + 1,
                isVariantPreview: true,
                ..variantMessage.clone()
            },
            Some(chatId.clone()),
        ).await;
        let Some(mut contentStream) = self
            .messageProcessingDelegate
            .activeResponseStreamForChat(chatId.clone())
        else {
            return Err("Regenerated message stream is missing".to_string());
        };
        // Match normal sends: accept the live preview now and collect outside Holder.
        let mut history = self.chatHistoryDelegate.clone_for_core();
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
            "message-variant-collection",
            Box::new(move || Box::pin(async move {
                contentStream.collect(&mut |_| {}).await;
                if contentStream.terminal_failure().is_some() { return; }
                variantMessage.parts = contentStream.current_parts();
                variantMessage.isVariantPreview = false;
                history.addMessageVariant(targetMessage.timestamp, variantMessage, Some(chatId)).await;
            })),
        ).map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Executes a routed continuation with its authenticated persisted profile snapshot rather than current selection.
    pub async fn sendRoutedContinuation(
        &mut self,
        service: &mut EnhancedAIService,
        chatId: String,
        configuration: ChatConfigurationResult,
        executionLease: ChatExecutionLease,
        context: operit_tools::runtime_support::CoreRouteResumeContext,
    ) -> Result<(), String> {
        configuration.validate()?;
        if configuration.extensionOwner != MODEL_CONFIGURATION_OWNER
            && (configuration.extensionOwner != context.extensionOwner
                || configuration.profile.id != context.participantId)
        {
            return Err(
                "Routed configuration does not match its execution snapshot identity".to_string(),
            );
        }
        // Resolve ownership again on the target: the source's unqualified
        // external path must not become a different local folder after handoff.
        let targetChat = self.chatHistoryDelegate.chatHistoryManager.loadChatHistory(chatId.clone()).await
            .map_err(|error|error.to_string())?.ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
        let workspacePath = self.chatHistoryDelegate.primaryWorkspacePathForChat(&targetChat).await;
        let workspaceFolders = self.chatHistoryDelegate.workspaceFolderPathsForChat(&targetChat).await;
        let result = self
            .messageProcessingDelegate
            .sendUserMessage(SendUserMessageProcessingRequest {
                executionLease,
                chatConfiguration: configuration,
                enhancedAiService: service,
                chatHistoryDelegate: &mut self.chatHistoryDelegate,
                chatId: chatId.clone(),
                messageText: String::new(),
                chatHistory: context.runtimeChatHistory,
                promptHistoryOverride: None,
                workspacePath,
                workspaceFolders,
                promptFunctionType: context.promptFunctionType,
                attachments: Vec::new(),
                replyToMessage: None,
                enableThinking: context.enableThinking,
                maxTokens: 0,
                tokenUsageThreshold: 0.0,
                chatProviderIdOverride: context.chatProviderIdOverride,
                chatModelIdOverride: context.chatModelIdOverride,
                proxySenderNameOverride: context.proxySenderName,
                suppressUserMessageInHistory: true,
                isAutoContinuation: false,
                isResume: true,
                turnOptions: context.turnOptions.clone(),
            })
            .await
            .map_err(|error| error.to_string())?;
        self.messageProcessingDelegate.notifyTurnComplete(
            Some(chatId),
            service,
            result.nextWindowSize,
            context.turnOptions,
        );
        Ok(())
    }

    /// Shared send pipeline used by direct sends, continuations, and explicitly identified continuation turns.
    pub async fn sendMessageInternal(
        &mut self,
        enhancedAiService: &mut EnhancedAIService,
        promptFunctionType: PromptFunctionType,
        isContinuation: bool,
        isAutoContinuation: bool,
        isResume: bool,
        participantId: Option<String>,
        chatIdOverride: Option<String>,
        messageText: String,
        proxySenderNameOverride: Option<String>,
        chatProviderIdOverride: Option<String>,
        chatModelIdOverride: Option<String>,
        attachments: Vec<AttachmentInfo>,
        replyToMessage: Option<ChatMessage>,
        suppressUserMessageInHistory: bool,
        chatHistoryOverride: Option<Vec<ChatMessage>>,
        turnOptions: ChatTurnOptions,
        admittedLease: Option<ChatExecutionLease>) -> Result<ChatTurnSubmission, String> {
        self.currentPromptFunctionType = promptFunctionType.clone();
        self.currentChatProviderIdOverride = chatProviderIdOverride.clone();
        self.currentChatModelIdOverride = chatModelIdOverride.clone();
        let chatId = match chatIdOverride {
            Some(chatId) if !chatId.trim().is_empty() => chatId,
            Some(_) => {
                self.messageProcessingDelegate
                    .nonFatalErrorEventFlow
                    .set_value(Some("Chat id is empty".to_string()));
                return Err("Chat id is empty".to_string());
            }
            None => match self.chatHistoryDelegate.currentChatIdFlow.value() {
                Some(chatId) => chatId,
                None => match self
                    .chatHistoryDelegate
                    .createNewChat(enhancedAiService, true, None, None, None, None)
                    .await
                {
                    Ok(chatId) => chatId,
                    Err(error) => {
                        self.messageProcessingDelegate
                            .nonFatalErrorEventFlow
                            .set_value(Some(error.clone()));
                        return Err(error);
                    }
                },
            },
        };
        self.chatHistoryDelegate.requireChatExists(&chatId).await?;
        if let Some(continuation) = &turnOptions.continuation {
            if !messageText.is_empty() || !attachments.is_empty() || replyToMessage.is_some() || proxySenderNameOverride.is_some() {
                return Err("Continuation cannot resubmit text, attachments, reply target or sender name".to_string());
            }
            let source = self.chatHistoryDelegate.chatHistoryManager
                .loadChatMessageVariant(&chatId, continuation.userMessageTimestamp, 0).await
                .map_err(|error| error.to_string())?;
            if source.sender != "user" {
                return Err("Continuation requires a real committed user-message timestamp".to_string());
            }
            if self.chatHistoryDelegate.chatHistoryManager.hasUserMessageAfter(&chatId, source.timestamp).await
                .map_err(|error| error.to_string())? {
                return Err("Continuation source was superseded by another committed user turn".to_string());
            }
        }
        let providerOverrideSet = match chatProviderIdOverride.as_ref() {
            Some(value) => !value.trim().is_empty(),
            None => false,
        };
        let modelOverrideSet = match chatModelIdOverride.as_ref() {
            Some(value) => !value.trim().is_empty(),
            None => false,
        };
        ChainLogger::verbose_with_level(
            SEND_CHAIN,
            "send.dispatch.start",
            &[
                ("chatId", chatId.clone()),
                ("prompt", format!("{:?}", promptFunctionType)),
                ("continuation", ChainLogger::boolField(isContinuation)),
                (
                    "autoContinuation",
                    ChainLogger::boolField(isAutoContinuation),
                ),

                ("attachments", attachments.len().to_string()),
                (
                    "persistTurn",
                    ChainLogger::boolField(turnOptions.persistTurn),
                ),
                (
                    "providerOverrideSet",
                    ChainLogger::boolField(providerOverrideSet),
                ),
                ("modelOverrideSet", ChainLogger::boolField(modelOverrideSet)),
            ],
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        self.tokenStatisticsDelegate
            .setActiveChatId(Some(chatId.clone()));
        self.tokenStatisticsDelegate
            .bindChatService(Some(chatId.clone()), enhancedAiService);
        let currentChat = self
            .chatHistoryDelegate
            .chatHistoriesFlow
            .value()
            .iter()
            .find(|history| history.id == chatId)
            .cloned();
        let workspacePath = match currentChat.as_ref() {
            Some(chat) => self.chatHistoryDelegate.primaryWorkspacePathForChat(chat).await,
            None => None,
        };
        let executionLease = match match admittedLease {
            Some(lease) => Ok(lease),
            None => crate::services::ChatModelBindingService::ChatModelBindingService::beginExecution(
                &self.chatHistoryDelegate.chatHistoryManager, &chatId,
            ).await,
        } {
            Ok(lease) => lease,
            Err(error) => {
                self.messageProcessingDelegate
                    .setInputProcessingStateForChat(
                        chatId.clone(),
                        InputProcessingState::Error {
                            message: error.to_string(),
                        },
                    );
                return Err(error.to_string());
            }
        };
        let configurationOptions = SendMessageOptions {
            chatId: Some(chatId.clone()),
            executionParticipantId: participantId.clone(),
            promptFunctionType: promptFunctionType.clone(),
            chatProviderIdOverride: chatProviderIdOverride.clone(),
            chatModelIdOverride: chatModelIdOverride.clone(),
            ..SendMessageOptions::new()
        };
        let configuration = match enhancedAiService
            .resolveChatConfigurationForOptions(&configurationOptions)
            .await
        {
            Ok(configuration) => configuration,
            Err(error) => {
                self.messageProcessingDelegate
                    .setInputProcessingStateForChat(
                        chatId.clone(),
                        InputProcessingState::Error {
                            message: error.to_string(),
                        },
                    );
                return Err(error.to_string());
            }
        };
        let isBackgroundSend = self.chatHistoryDelegate.currentChatIdFlow.value().as_ref() != Some(&chatId);
        let (maxTokens, tokenUsageThreshold) = self.prepareSummaryForSend(
            enhancedAiService,
            &configuration,
            &chatId,
            participantId.clone(),
            promptFunctionType.clone(),
            &turnOptions,
            !isContinuation && !isAutoContinuation && !isResume,
            isBackgroundSend,
        ).await?;
        let runtimeChatHistory = match chatHistoryOverride {
            Some(history) => history,
            None => self
                .chatHistoryDelegate
                .getRuntimeChatHistory(chatId.clone()).await,
        };
        // Chats think at the level set on their model.
        let enableThinking = true;
        let workspaceFolders = match currentChat.as_ref() {
            Some(chat) => self.chatHistoryDelegate.workspaceFolderPathsForChat(chat).await,
            None => Vec::new(),
        };
        let result = self
            .messageProcessingDelegate
            .sendUserMessage(SendUserMessageProcessingRequest {
                executionLease,
                chatConfiguration: configuration,
                enhancedAiService,
                chatHistoryDelegate: &mut self.chatHistoryDelegate,
                chatId: chatId.clone(),
                messageText,
                chatHistory: runtimeChatHistory,
                promptHistoryOverride: None,
                workspacePath,
                workspaceFolders,
                promptFunctionType,
                attachments,
                replyToMessage,
                enableThinking,
                maxTokens,
                tokenUsageThreshold,
                chatProviderIdOverride,
                chatModelIdOverride,
                proxySenderNameOverride,
                suppressUserMessageInHistory: suppressUserMessageInHistory || isContinuation,
                isAutoContinuation,
                isResume,
                turnOptions: turnOptions.clone(),
            })
            .await;
        let result = match result {
            Ok(result) => result,
            Err(error) => {
                ChainLogger::error(
                    SEND_CHAIN,
                    "send.dispatch.error",
                    &[("chatId", chatId.clone()), ("error", error.to_string())],
                );
                return Err(error.to_string());
            }
        };
        // Usage is committed with the terminal assistant segment. Dispatch returns before
        // streaming settles and must not overwrite persisted totals from a previous turn.
        ChainLogger::verbose_with_level(
            SEND_CHAIN,
            "send.dispatch.accepted",
            &[("chatId", chatId.clone())],
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        Ok(result.completion)
    }

    /// Starts snapshot compaction without delaying dispatch and retains the tool-round token guard.
    #[allow(clippy::too_many_arguments)]
    async fn prepareSummaryForSend(
        &mut self,
        enhancedAiService: &EnhancedAIService,
        configuration: &ChatConfigurationResult,
        chatId: &str,
        participantId: Option<String>,
        promptFunctionType: PromptFunctionType,
        turnOptions: &ChatTurnOptions,
        checkBeforeSend: bool,
        isBackgroundSend: bool,
    ) -> Result<(i32, f64), String> {
        let providerId = configuration.profile.modelBinding.providerId.clone();
        let modelId = configuration.profile.modelBinding.modelId.clone();
        let settings = self
            .messageProcessingDelegate
            .modelConfigManager
            .getResolvedModelConfig(&providerId, &modelId).await
            .map_err(|error| error.to_string())?;
        let maxTokens = settings.context.maxContextTokens;
        let policy = SummarySendPolicy::new(
            &settings.summary, turnOptions, checkBeforeSend, isBackgroundSend,
        );
        if policy.checkBeforeSend
            && self
                .messageProcessingDelegate
                .summaryTaskForChat(chatId)
                .is_none()
        {
            let messages = self
                .chatHistoryDelegate
                .getRuntimeChatHistory(chatId.to_string()).await;
            let chat = self
                .chatHistoryDelegate
                .chatHistoryManager
                .loadChatHistory(chatId.to_string()).await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("Chat does not exist: {chatId}"))?;
            let window = self.tokenStatisticsDelegate.contextWindowSize(chatId, chat.currentWindowSize);
            if !messages.is_empty()
                && AIMessageManager::shouldGenerateSummary(
                    window,
                    maxTokens,
                    policy.tokenUsageThreshold,
                    true,
                )
            {
                let _summaryCompletion = self.launchSummary(
                    enhancedAiService,
                    messages,
                    ConversationSummaryRequest {
                        chatId: chatId.to_string(),
                        configuration: configuration.clone(),
                        participantId,
                        promptFunctionType,
                        chatProviderIdOverride: Some(providerId),
                        chatModelIdOverride: Some(modelId),
                        autoContinue: false,
                        trigger: Some(SummaryTriggerContext {
                            current_tokens: window,
                            max_tokens: maxTokens,
                            token_usage_threshold: policy.tokenUsageThreshold,
                            trigger_point: SummaryTriggerPoint::BeforeSend,
                        }),
                    },
                )?;
            }
        }
        Ok((maxTokens, policy.tokenUsageThreshold))
    }

    /// Reports optional post-reply compaction errors without changing the completed turn's outcome.
    pub(crate) async fn checkSummaryAfterReply(
        &mut self, service: &mut EnhancedAIService, chatId: String, participantId: String,
    ) {
        if let Err(error) = self.summarizeAfterReply(service, chatId, participantId).await {
            Self::reportSummaryFailure(&mut self.messageProcessingDelegate, &error);
        }
    }

    /// Checks the completed conversation against every current participant's configured summary threshold.
    async fn summarizeAfterReply(
        &mut self, service: &mut EnhancedAIService, chatId: String, participantId: String,
    ) -> Result<(), String> {
        if let Some(task) = self.messageProcessingDelegate.summaryTaskForChat(&chatId) {
            task.completion.await?;
        }
        let configuration = service.resolveChatConfigurationForOptions(&SendMessageOptions {
            chatId: Some(chatId.clone()), executionParticipantId: Some(participantId),
            ..SendMessageOptions::new()
        }).await.map_err(|error| error.to_string())?;
        // For a single participant, use the same live window as before-send.
        // Rebuilding the stable window can include tools absent from the completed request.
        // In a group, a single persisted window cannot represent all participants.
        let window = if configuration.participants.len() == 1 {
            let persisted = self.chatHistoryDelegate
                .chatHistoryManager
                .loadChatHistory(chatId.clone()).await
                .map_err(|error| error.to_string())?
                .ok_or_else(|| format!("Chat does not exist: {chatId}"))?
                .currentWindowSize;
            self.tokenStatisticsDelegate.contextWindowSize(&chatId, persisted)
        } else {
            self.refreshStableContextWindow(
                service, Some(chatId.clone()), None, Some(PromptFunctionType::CHAT), None, None,
            ).await.ok_or_else(|| format!("Failed to refresh context after reply: {chatId}"))?
        };
        let messages = self.chatHistoryDelegate.getRuntimeChatHistory(chatId.clone()).await;
        for participant in &configuration.participants {
            let settings = self.messageProcessingDelegate.modelConfigManager.getResolvedModelConfig(
                &participant.modelBinding.providerId, &participant.modelBinding.modelId,
            ).await.map_err(|error| error.to_string())?;
            if AIMessageManager::shouldGenerateSummary(
                window, settings.context.maxContextTokens,
                settings.summary.tokenThresholdRatio(), settings.summary.enableSummary,
            ) {
                return self.launchSummary(service, messages, ConversationSummaryRequest {
                    chatId, participantId: Some(configuration.profile.id.clone()),
                    configuration: configuration.clone(), promptFunctionType: PromptFunctionType::CHAT,
                    chatProviderIdOverride: None, chatModelIdOverride: None,
                    autoContinue: false,
                    trigger: Some(SummaryTriggerContext {
                        current_tokens: window,
                        max_tokens: settings.context.maxContextTokens,
                        token_usage_threshold: settings.summary.tokenThresholdRatio(),
                        trigger_point: SummaryTriggerPoint::AfterReply,
                    }),
                })?.await;
            }
        }
        Ok(())
    }

    /// Reports a summary failure directly to the consumable UI toast flow.
    fn reportSummaryFailure(processing: &mut MessageProcessingDelegate, error: &str) {
        AppLogger::e(
            "MessageCoordinationDelegate",
            &format!("Conversation summary failed: {error}"),
        );
        processing.showToast(if error.starts_with("chat.summary.") || error.starts_with("chat.context.limit:") {
            error.to_owned()
        } else {
            format!("chat.summary.failed:{error}")
        });
    }

    /// Preserve actionable errors for both manual insertion and full compaction.
    pub(crate) fn summaryErrorMessage(error: operit_providers::chat::llmprovider::AIService::AiServiceError) -> String {
        use operit_providers::chat::llmprovider::AIService::AiServiceError;
        AppLogger::e("MessageCoordinationDelegate", &format!("Summary generation failed: {error}"));
        match error {
            AiServiceError::ContextLimit(_) => error.to_string(),
            AiServiceError::EmptySummary(model) => format!("chat.summary.empty:{model}"),
            AiServiceError::ConnectionFailed(reason) => format!("chat.summary.connection:{reason}"),
            AiServiceError::RequestFailed(reason) => format!("chat.summary.failed:{reason}"),
            AiServiceError::FirstOutputTimeout { .. } => "chat.summary.timeout".into(),
            AiServiceError::RequestCancelled => "chat.summary.cancelled".into(),
            _ => format!("chat.summary.failed:{error}"),
        }
    }

    /// Creates the shared completion and cancellation handles for one summary.
    fn newSummaryTask() -> (ChatSummaryTask, AbortRegistration, oneshot::Sender<Result<(), String>>) {
        let (abortHandle, registration) = AbortHandle::new_pair();
        let (sender, receiver) = oneshot::channel();
        let completion = receiver
            .map(|result| {
                result.map_err(|error| format!("Summary completion channel closed: {error}"))?
            })
            .boxed()
            .shared();
        let task = ChatSummaryTask { taskId: Arc::new(()), abortHandle, completion };
        (task, registration, sender)
    }

    /// Stops the originating chat's provider after the summary future has been dropped.
    async fn cancelSummaryStream(service: &mut EnhancedAIService) {
        match service.multi_service_manager.getServiceForFunction(FunctionType::SUMMARY).await {
            Ok(summaryService) => summaryService.lock().await.cancel_streaming(),
            Err(error) => AppLogger::w(
                "MessageCoordinationDelegate",
                &format!("Failed to cancel summary stream: {error}"),
            ),
        }
    }

    /// Schedules one cancellable summary through the host and shares its actual completion.
    fn launchSummary(
        &self,
        enhancedAiService: &EnhancedAIService,
        messages: Vec<ChatMessage>,
        request: ConversationSummaryRequest,
    ) -> Result<Shared<BoxFuture<'static, Result<(), String>>>, String> {
        let chatId = request.chatId.clone();
        let (task, registration, sender) = Self::newSummaryTask();
        let taskId = task.taskId.clone();
        let completion = task.completion.clone();
        if request.trigger.is_some() {
            if let Err(existing) = self.messageProcessingDelegate
                .registerSummaryTaskOrGet(chatId.clone(), task)
            {
                return Ok(existing.completion);
            }
        } else {
            self.messageProcessingDelegate.registerSummaryTask(chatId.clone(), task)?;
        }
        let mut worker = self.clone_for_core();
        let mut cleanup = self.messageProcessingDelegate.clone_for_core();
        cleanup.setPendingAsyncSummaryUiForChat(chatId.clone(), true);
        cleanup.setSuppressIdleCompletedStateForChat(chatId.clone(), true);
        cleanup.setInputProcessingStateForChat(
            chatId.clone(),
            InputProcessingState::Summarizing {
                message: "chat_compressing_history".to_string(),
            },
        );
        let mut service = enhancedAiService.clone();
        let workerChatId = chatId.clone();
        let workerTaskId = taskId.clone();
        let scheduled = defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
            "chat-summary",
            Box::new(move || {
                Box::pin(async move {
                    AppLogger::v_with_level(
                        "MessageCoordinationDelegate",
                        &format!("chat.summary.started chatId={workerChatId}"),
                        operit_util::AppLogger::VERBOSE_LEVEL_2,
                    );
                    let errorDelegate = worker.messageProcessingDelegate.clone_for_core();
                    let errorChatId = workerChatId.clone();
                    let errorTaskId = workerTaskId.clone();
                    let onNonFatalError = Arc::new(move |error: String| {
                        let ownsTask = errorDelegate.summaryTaskForChat(&errorChatId)
                            .is_some_and(|task| Arc::ptr_eq(&task.taskId, &errorTaskId));
                        if ownsTask {
                            AppLogger::w("MessageCoordinationDelegate", &format!("Summary retry: {error}"));
                            errorDelegate.toastEventFlow.set_value(Some("chat.summary.retry".into()));
                        }
                    });
                    let outcome = Abortable::new(
                        worker.generateAndStoreSummary(&mut service, messages, request, onNonFatalError),
                        registration,
                    )
                    .await;
                    let result = match outcome {
                        Ok(result) => {
                            if let Err(error) = &result {
                                Self::reportSummaryFailure(
                                    &mut worker.messageProcessingDelegate,
                                    error,
                                );
                            }
                            result
                        }
                        Err(_) => {
                            Self::cancelSummaryStream(&mut service).await;
                            Err("chat.summary.cancelled".to_string())
                        }
                    };
                    AppLogger::v_with_level(
                        "MessageCoordinationDelegate",
                        &format!("chat.summary.finished chatId={workerChatId} result={result:?}"),
                        operit_util::AppLogger::VERBOSE_LEVEL_2,
                    );
                    worker
                        .messageProcessingDelegate
                        .finishSummaryTask(&workerChatId, &workerTaskId);
                    if sender.send(result).is_err() {
                        AppLogger::v_with_level(
                            "MessageCoordinationDelegate",
                            "Summary observer detached",
                            operit_util::AppLogger::VERBOSE_LEVEL_4,
                        );
                    }
                })
            }),
        );
        if let Err(error) = scheduled {
            cleanup.finishSummaryTask(&chatId, &taskId);
            let error = error.to_string();
            Self::reportSummaryFailure(&mut cleanup, &error);
            return Err(error);
        }
        Ok(completion)
    }

    /// Summarizes the captured history and persists it between its original timestamp anchors.
    async fn generateAndStoreSummary(
        &mut self,
        enhancedAiService: &mut EnhancedAIService,
        mut messages: Vec<ChatMessage>,
        mut request: ConversationSummaryRequest,
        onNonFatalError: Arc<dyn Fn(String) + Send + Sync>,
    ) -> Result<(), String> {
        if let Some(trigger) = request.trigger.as_mut() {
            let current = self.chatHistoryDelegate.getRuntimeChatHistory(request.chatId.clone()).await;
            if !summarySnapshotStillCurrent(&messages, &current) { messages = current; }
            let (window, _) = Self::calculateStableWindowForHistoryFromDelegates(
                &self.chatHistoryDelegate,
                enhancedAiService,
                &request.chatId,
                request.participantId.clone(),
                request.promptFunctionType.clone(),
                request.chatProviderIdOverride.clone(),
                request.chatModelIdOverride.clone(),
                messages.clone(),
                vec![request.configuration.clone()],
            ).await?;
            if !AIMessageManager::shouldGenerateSummary(
                window, trigger.max_tokens, trigger.token_usage_threshold, true,
            ) {
                AppLogger::v_with_level(
                    "MessageCoordinationDelegate",
                    &format!("chat.summary.skipped chatId={} snapshotWindow={window}", request.chatId),
                    operit_util::AppLogger::VERBOSE_LEVEL_2,
                );
                return Ok(());
            }
            trigger.current_tokens = window;
        }
        let insertPosition = messages.iter().rposition(|message| message.sender == "ai")
            .map_or(0, |index| index + 1);
        let beforeTimestamp = insertPosition
            .checked_sub(1)
            .and_then(|index| messages.get(index))
            .map(|message| message.timestamp);
        let afterTimestamp = messages
            .get(insertPosition)
            .map(|message| message.timestamp);
        let chat = self.chatHistoryDelegate.chatHistoryManager
            .loadChatHistory(request.chatId.clone()).await.map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Chat does not exist: {}", request.chatId))?;
        let summaryOptions = self.chatHistoryDelegate.summaryOptionsForChat(
            &chat,
            request.promptFunctionType.clone(),
            Self::summaryCardIdForConfiguration(&request.configuration),
        ).await?;
        let summaryInput = messages.clone();
        self.messageProcessingDelegate.setInputProcessingStateForChat(request.chatId.clone(),
            InputProcessingState::Summarizing { message: "summary_preparing".into() });
        let preview = self.chatHistoryDelegate.beginSummaryPreview(request.chatId.clone(), beforeTimestamp, afterTimestamp);
        let summary =
            AIMessageManager::summarizeMemory(
                enhancedAiService, messages, request.autoContinue, request.chatId.clone(), &request.configuration, summaryOptions, Some(preview.stream.clone()), request.trigger, onNonFatalError,
            )
                .await
                .map_err(Self::summaryErrorMessage)?
                .ok_or_else(|| "chat.summary.noContent".to_string())?;
        if self.chatHistoryDelegate.addSummaryMessage(
            summary,
            beforeTimestamp,
            afterTimestamp,
            request.chatId.clone(),
            Some(&summaryInput),
        ).await?.is_none() {
            return Ok(());
        }
        drop(preview);
        let window = Self::calculateStableWindowForHistoryFromDelegates(
            &self.chatHistoryDelegate, enhancedAiService, &request.chatId,
            request.participantId, request.promptFunctionType,
            request.chatProviderIdOverride, request.chatModelIdOverride,
            self.chatHistoryDelegate.getRuntimeChatHistory(request.chatId.clone()).await,
            vec![request.configuration],
        ).await;
        match window {
            Ok((windowSize, breakdown)) => {
                let _ = self.persistStableContextWindow(
                    enhancedAiService, &request.chatId, windowSize, breakdown,
                ).await;
            }
            Err(error) => ChainLogger::error(
                SEND_CHAIN,
                "stable_window.recalculate.error",
                &[("chatId", request.chatId), ("error", error)],
            ),
        }
        Ok(())
    }

    /// Inserts a summary using captured shared delegates without borrowing the runtime holder.
    #[allow(non_snake_case)]
    pub(crate) async fn insertSummary(
        &mut self,
        message: ChatMessage,
        currentChatId: Option<String>,
        service: Option<EnhancedAIService>,
    ) -> bool {
        match self.tryInsertSummary(message, currentChatId, service).await {
            Ok(()) => true,
            Err(error) => {
                if error != "chat.summary.cancelled" {
                    Self::reportSummaryFailure(&mut self.messageProcessingDelegate, &error);
                }
                false
            }
        }
    }

    /// Registers the insertion before exposing the cancel action and commits only a live result.
    async fn tryInsertSummary(
        &mut self,
        message: ChatMessage,
        currentChatId: Option<String>,
        service: Option<EnhancedAIService>,
    ) -> Result<(), String> {
        let (beforeTimestamp, afterTimestamp) = match message.sender.as_str() {
            "ai" => (Some(message.timestamp), None),
            "user" => (None, Some(message.timestamp)),
            _ => return Err("chat.summary.position".into()),
        };
        let chatId = currentChatId.ok_or("chat.summary.unavailable")?;
        let mut service = service.ok_or("chat.summary.unavailable")?;
        let _executionLease = crate::services::ChatModelBindingService::ChatModelBindingService::beginExecution(
            &self.chatHistoryDelegate.chatHistoryManager, &chatId,
        ).await?;
        let (task, registration, sender) = Self::newSummaryTask();
        let abort = task.abortHandle.clone();
        let taskId = task.taskId.clone();
        self.messageProcessingDelegate.registerSummaryTask(chatId.clone(), task)?;
        let guard = SummaryInsertionGuard {
            processing: self.messageProcessingDelegate.clone_for_core(), chatId: chatId.clone(), taskId,
        };
        self.messageProcessingDelegate.setInputProcessingStateForChat(
            chatId.clone(), InputProcessingState::Summarizing { message: String::new() },
        );
        let mut preview = None;
        let generate = Box::pin(async {
            let messages = self.chatHistoryDelegate
                .loadMessagesForSummaryInsertion(chatId.clone(), afterTimestamp, beforeTimestamp).await
                .into_iter()
                .filter(|message| matches!(message.sender.as_str(), "user" | "ai" | "switch"))
                .collect::<Vec<_>>();
            if messages.is_empty() { return Err("chat.summary.position".to_string()); }
            let configuration = service.resolveChatConfigurationForOptions(&SendMessageOptions {
                chatId: Some(chatId.clone()), ..SendMessageOptions::new()
            }).await.map_err(|error| error.to_string())?;
            let chat = self.chatHistoryDelegate.chatHistoryManager.loadChatHistory(chatId.clone()).await
                .map_err(|error| error.to_string())?.ok_or("chat.summary.unavailable")?;
            let options = self.chatHistoryDelegate.summaryOptionsForChat(
                &chat,
                PromptFunctionType::CHAT,
                Self::summaryCardIdForConfiguration(&configuration),
            ).await?;
            let summaryToast = self.messageProcessingDelegate.toastEventFlow.clone();
            let stream = preview.insert(self.chatHistoryDelegate.beginSummaryPreview(
                chatId.clone(), beforeTimestamp, afterTimestamp,
            )).stream.clone();
            let cancellation = abort.clone();
            AIMessageManager::summarizeMemory(
                &mut service, messages, false, chatId.clone(), &configuration, options, Some(stream), None,
                Arc::new(move |error| {
                    if cancellation.is_aborted() { return; }
                    AppLogger::w("ChatSummary", &format!("Summary retry: {error}"));
                    summaryToast.set_value(Some("chat.summary.retry".into()));
                }),
            ).await.map_err(Self::summaryErrorMessage)?
                .ok_or_else(|| "chat.summary.noContent".to_string())
        });
        let result = match Abortable::new(generate, registration).await {
            Ok(summary) if !abort.is_aborted() => async {
                let summary = summary?;
                self.chatHistoryDelegate.addSummaryMessage(
                    summary, beforeTimestamp, afterTimestamp, chatId.clone(), None,
                ).await?.map(|_| ()).ok_or_else(|| "chat.summary.position".to_string())
            }.await,
            _ => {
                if preview.take().is_some() { Self::cancelSummaryStream(&mut service).await; }
                Err("chat.summary.cancelled".into())
            }
        };
        drop(preview);
        if result.is_ok() {
            let _ = self.refreshStableContextWindow(
                &mut service, Some(chatId), None, None, None, None,
            ).await;
        }
        drop(guard);
        let _ = sender.send(result.clone());
        result
    }

    /// Starts a user-requested summary for one explicit chat and waits for its host-owned task.
    #[allow(non_snake_case)]
    pub async fn manuallySummarizeConversationForChat(
        &mut self,
        enhancedAiService: &mut EnhancedAIService,
        chatId: String,
    ) -> Result<bool, String> {
        if self
            .messageProcessingDelegate
            .summaryTaskForChat(&chatId)
            .is_some()
        {
            return Err("chat.summary.busy".to_string());
        }
        let messages = self.chatHistoryDelegate.getRuntimeChatHistory(chatId.clone()).await;
        if !messages.iter().rev().take_while(|message| message.sender != "summary")
            .any(|message| matches!(message.sender.as_str(), "user" | "ai"))
        {
            return Ok(false);
        }
        let configuration = enhancedAiService.resolveChatConfigurationForOptions(&SendMessageOptions {
            chatId: Some(chatId.clone()),
            promptFunctionType: self.currentPromptFunctionType.clone(),
            chatProviderIdOverride: self.currentChatProviderIdOverride.clone(),
            chatModelIdOverride: self.currentChatModelIdOverride.clone(),
            ..SendMessageOptions::new()
        }).await.map_err(|error| error.to_string())?;
        self.launchSummary(
            enhancedAiService,
            messages,
            ConversationSummaryRequest {
                chatId,
                participantId: Some(configuration.profile.id.clone()),
                configuration,
                promptFunctionType: self.currentPromptFunctionType.clone(),
                chatProviderIdOverride: self.currentChatProviderIdOverride.clone(),
                chatModelIdOverride: self.currentChatModelIdOverride.clone(),
                autoContinue: false,
                trigger: None,
            },
        )?.await?;
        Ok(true)
    }

    /// Compacts a persisted tool round and resumes the same committed user turn after compaction.
    pub(crate) async fn handleTokenLimitExceeded(
        &mut self,
        enhancedAiService: &mut EnhancedAIService,
        request: SummaryContinuationRequest,
    ) -> Result<ChatTurnSubmission, String> {
        if let Some(task) = self
            .messageProcessingDelegate
            .summaryTaskForChat(&request.chatId)
        {
            task.completion.await?;
        } else {
            if !self
                .messageProcessingDelegate
                .isCurrentChatTurn(&request.chatId, request.turnId)
            {
                return Err("Summary continuation no longer owns the chat turn".to_string());
            }
            let configuration = enhancedAiService.resolveChatConfigurationForOptions(&SendMessageOptions {
                chatId: Some(request.chatId.clone()),
                executionParticipantId: request.participantId.clone(),
                promptFunctionType: request.promptFunctionType.clone(),
                chatProviderIdOverride: request.chatProviderIdOverride.clone(),
                chatModelIdOverride: request.chatModelIdOverride.clone(),
                ..SendMessageOptions::new()
            }).await.map_err(|error| error.to_string())?;
            let messages = self.chatHistoryDelegate.getRuntimeChatHistory(request.chatId.clone()).await;
            self.launchSummary(
                enhancedAiService,
                messages,
                ConversationSummaryRequest {
                    chatId: request.chatId.clone(),
                    configuration,
                    participantId: request.participantId.clone(),
                    promptFunctionType: request.promptFunctionType.clone(),
                    chatProviderIdOverride: request.chatProviderIdOverride.clone(),
                    chatModelIdOverride: request.chatModelIdOverride.clone(),
                    autoContinue: true,
                    trigger: None,
                },
            )?
            .await?;
        }
        if !self
            .messageProcessingDelegate
            .isCurrentChatTurn(&request.chatId, request.turnId)
        {
            return Err("Summary continuation no longer owns the chat turn".to_string());
        }
        AppLogger::v_with_level(
            "MessageCoordinationDelegate",
            &format!("chat.summary.resume chatId={} turnId={}", request.chatId, request.turnId),
            operit_util::AppLogger::VERBOSE_LEVEL_2,
        );
        Box::pin(self.sendMessageInternal(
            enhancedAiService,
            request.promptFunctionType,
            true,
            true,
            false,
            request.participantId,
            Some(request.chatId),
            String::new(),
            None,
            request.chatProviderIdOverride,
            request.chatModelIdOverride,
            Vec::new(),
            None,
            true,
            None,
            request.turnOptions,
            Some(request.executionLease),
        ))
        .await
    }

    /// Cancels all host-owned summary tasks associated with this coordinator.
    pub fn cancelSummary(&mut self, _enhancedAiService: &mut EnhancedAIService) {
        self.messageProcessingDelegate.cancelSummaryTasks(None);
    }

    /// Cancels the host-owned summary task for one chat.
    pub fn cancelSummaryForChat(
        &mut self,
        _enhancedAiService: &mut EnhancedAIService,
        chatId: String,
    ) {
        self.messageProcessingDelegate
            .cancelSummaryTasks(Some(&chatId));
    }

    /// Cancels summary work before its source history is changed destructively.
    pub fn cancelSummaryForDestructiveMutation(
        &mut self,
        enhancedAiService: &mut EnhancedAIService,
        chatId: String,
    ) {
        self.cancelSummaryForChat(enhancedAiService, chatId);
    }
}

#[cfg(test)]
mod summary_send_policy_tests {
    use super::*;
    use operit_model::ChatTurnOptions::ChatTurnContinuation;
    use operit_model::ModelConfigData::ModelContextSpec;

    /// A continued or background tool loop must still compact at 98% with the default 85% threshold.
    #[test]
    fn continued_and_background_tool_loops_keep_the_configured_token_guard() {
        let settings = ModelSummarySettings::default();
        let maxTokens = ModelContextSpec::default().maxContextTokens;
        for deferred in [false, true] {
            for background in [false, true] {
                let options = ChatTurnOptions {
                    continuation: Some(ChatTurnContinuation {
                        userMessageTimestamp: 1,
                    }),
                    deferSummary: deferred,
                    ..Default::default()
                };
                let policy = SummarySendPolicy::new(&settings, &options, false, background);
                assert!(!policy.checkBeforeSend);
                assert!(AIMessageManager::shouldGenerateSummary(
                    i64::from(maxTokens) * 98 / 100,
                    maxTokens,
                    policy.tokenUsageThreshold,
                    true,
                ));
            }
        }
    }

    /// Scheduling a snapshot must leave the current tool loop protected at the configured threshold.
    #[test]
    fn proactive_summary_keeps_the_same_token_threshold_as_tool_continuations() {
        let settings = ModelSummarySettings::default();
        let initial = SummarySendPolicy::new(&settings, &ChatTurnOptions::default(), true, false);
        let continued = SummarySendPolicy::new(
            &settings,
            &ChatTurnOptions {
                deferSummary: true,
                ..Default::default()
            },
            false,
            false,
        );
        assert!(initial.checkBeforeSend);
        assert!(!continued.checkBeforeSend);
        assert_eq!(initial.tokenUsageThreshold, continued.tokenUsageThreshold);
        assert!(initial.tokenUsageThreshold <= 1.0);
    }

    /// Explicit summary opt-out and ephemeral turns must continue without automatic compaction.
    #[test]
    fn disabled_summaries_and_ephemeral_turns_disable_both_checks() {
        for (enabled, persisted) in [(false, true), (true, false)] {
            let settings = ModelSummarySettings {
                enableSummary: enabled,
                ..Default::default()
            };
            let options = ChatTurnOptions {
                persistTurn: persisted,
                ..Default::default()
            };
            let policy = SummarySendPolicy::new(&settings, &options, true, false);
            assert!(!policy.checkBeforeSend);
            assert!(!AIMessageManager::shouldGenerateSummary(
                196_000,
                200_000,
                policy.tokenUsageThreshold,
                true,
            ));
        }
    }
}

#[cfg(test)]
#[path = "SummaryLifecycleTests.rs"]
mod summary_lifecycle_tests;

#[cfg(test)]
mod automatic_summary_tests {
    use super::*;

    /// Keeps the provider response and network cause in the events returned to the UI.
    #[test]
    fn summary_failures_keep_provider_details() {
        use operit_providers::chat::llmprovider::AIService::AiServiceError;
        let response = r#"request failed: 429 Too Many Requests: {"error":{"code":"rate_limit_exceeded","message":"Retry in 30s"}}"#;
        assert_eq!(
            MessageCoordinationDelegate::summaryErrorMessage(AiServiceError::RequestFailed(response.into())),
            format!("chat.summary.failed:{response}"),
        );
        assert_eq!(
            MessageCoordinationDelegate::summaryErrorMessage(AiServiceError::ConnectionFailed("DNS lookup failed".into())),
            "chat.summary.connection:DNS lookup failed",
        );
    }

    /// Only a single character-card chat selects the card-owned summary prompt.
    #[test]
    fn summary_prompt_uses_the_card_only_for_single_card_chats() {
        fn configuration(participants: Vec<&str>, isolate: bool) -> ChatConfigurationResult {
            let profile = |id: &str| serde_json::json!({
                "id": id, "name": id, "avatarUri": null,
                "introPrompt": "", "userPreferencesText": "", "openingStatement": "",
                "modelBinding": {"providerId": "provider", "modelId": "model"}, "ttsConfigId": "voice",
                "toolAccess": {"enabled": false, "allowedBuiltinTools": [], "allowedPackages": [], "allowedSkills": [], "allowedMcpServers": []},
                "resources": []
            });
            let profiles = participants.iter().map(|id| profile(id)).collect::<Vec<_>>();
            let mut result: ChatConfigurationResult = serde_json::from_value(serde_json::json!({
                "contextKey": "context",
                "historyPolicy": {"isolateParticipants": isolate, "labelUserMessages": false},
                "profile": profiles[0].clone(), "participants": profiles, "executionData": {"version": 1}
            })).unwrap();
            result.extensionOwner = "owner".into();
            result
        }
        assert_eq!(
            MessageCoordinationDelegate::summaryCardIdForConfiguration(&configuration(vec!["card-a"], false)),
            Some("card-a")
        );
        assert_eq!(
            MessageCoordinationDelegate::summaryCardIdForConfiguration(&configuration(vec!["model:chat"], false)),
            None
        );
        assert_eq!(
            MessageCoordinationDelegate::summaryCardIdForConfiguration(&configuration(vec!["card-a", "card-b"], true)),
            None
        );
        assert_eq!(
            MessageCoordinationDelegate::summaryCardIdForConfiguration(&configuration(vec!["card-a"], true)),
            None
        );
        assert_eq!(
            MessageCoordinationDelegate::summaryCardIdForConfiguration(&configuration(vec!["  "], false)),
            None
        );
    }

    /// Leaves chat state unchanged when optional summary work fails.
    #[test]
    fn summary_failures_preserve_chat_state() {
        std::thread::Builder::new().stack_size(16 * 1024 * 1024).spawn(|| {
            tokio::runtime::Builder::new_current_thread().enable_all().build().unwrap().block_on(async {
                use crate::core::application::OperitApplication::OperitApplication;
                use crate::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;
                use crate::services::core::MessageProcessingDelegate::{ChatExecutionState, ChatSummaryTask};
                use operit_host_api::HostManager::HostManager;
                let root = std::env::temp_dir().join(format!("operit-post-reply-{}", uuid::Uuid::new_v4()));
                let storage = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
                    root.join("runtime"), root.join("workspaces"),
                ));
                let mut host = HostManager::withFileSystemHost(Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()))
                    .withRuntimeStorageHost(storage.clone());
                host.runtimeSqliteHost = Some(storage);
                host.hostJavaScriptRuntimeHost = Some(Arc::new(operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new()));
                host.hostRuntimeTaskSchedulerHost = Some(Arc::new(operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()));
                let app = OperitApplication::newWithContext(host).await;
                let mut service = EnhancedAIService::new(app.toolHandler.clone(), app.providerRuntimeContext.clone());
                let mut holder = app.chatRuntimeHolder.lock().await;
                let core = holder.getCore(ChatRuntimeSlot::MAIN);
                let mut processing = core.messageProcessingDelegate.clone_for_core();
                let cause = crate::plugins::toolpkg::ToolPkgHookBridgeSupport::chat_hook_failure(
                    &app.toolHandler.getOrCreatePackageManager().load_full(),
                    "com.operit.waifu", "waifu_prompt", "after_compose_system_prompt",
                    "Chat binding is unavailable: chat".into(),
                );
                let failure = MessageCoordinationDelegate::summaryErrorMessage(
                    operit_providers::chat::llmprovider::AIService::AiServiceError::RequestFailed(cause),
                );
                MessageCoordinationDelegate::reportSummaryFailure(&mut processing, &failure);
                let toast = processing.toastEventFlow.value().unwrap();
                let details: serde_json::Value = serde_json::from_str(
                    toast.strip_prefix("chat.summary.failed:TOOLPKG_HOOK_FAILED: ").unwrap(),
                ).unwrap();
                assert_eq!(details["package"], "com.operit.waifu");
                assert_eq!(details["hook"], "waifu_prompt");
                assert_eq!(details["stage"], "after_compose_system_prompt");
                assert_eq!(details["cause"], "Chat binding is unavailable: chat");
                processing.setChatExecutionStateForTest("chat".into(), ChatExecutionState {
                    taskTitle: None, currentRound: 1, isLoading: false,
                    inputProcessingState: InputProcessingState::Completed,
                });
                let (abortHandle, _) = AbortHandle::new_pair();
                processing.registerSummaryTask("chat".into(), ChatSummaryTask {
                    taskId: Arc::new(()), abortHandle,
                    completion: futures_util::future::ready(Err("summary provider unavailable".into())).boxed().shared(),
                }).unwrap();
                let mut coordinator = MessageCoordinationDelegate::forBackgroundWork(
                    core.chatHistoryDelegate.clone_for_core(), processing,
                );
                drop(holder);
                // The completed-reply boundary returns unit; mandatory continuation errors remain Results.
                coordinator.checkSummaryAfterReply(&mut service, "chat".into(), "model:chat".into()).await;
                assert_eq!(coordinator.messageProcessingDelegate.toastEventFlow.value().as_deref(),
                    Some("chat.summary.failed:summary provider unavailable"));
                let states = coordinator.messageProcessingDelegate.executionStateByChatIdFlow().value();
                let state = &states["chat"];
                assert!(!state.isProcessing());
                assert!(matches!(state.inputProcessingState, InputProcessingState::Completed));

                coordinator.messageProcessingDelegate.setChatExecutionStateForTest("chat".into(), ChatExecutionState {
                    taskTitle: None, currentRound: 1, isLoading: true,
                    inputProcessingState: InputProcessingState::Summarizing {
                        message: "chat_compressing_history".to_string(),
                    },
                });
                assert!(coordinator.refreshStableContextWindow(
                    &mut service, Some("chat".into()), None,
                    Some(PromptFunctionType::CHAT), None, None,
                ).await.is_none());
                let states = coordinator.messageProcessingDelegate.executionStateByChatIdFlow().value();
                assert!(matches!(states["chat"].inputProcessingState,
                    InputProcessingState::Summarizing { .. }));
            });
        }).unwrap().join().unwrap();
    }

    /// Changed history is reconsidered; a new turn alone preserves the captured boundary.
    #[test]
    fn automatic_summary_selects_current_history_when_snapshot_changes() {
        let old = ChatMessage::new_with_markdown_timestamp("summary".into(), "old".into(), 1);
        let next = ChatMessage::new_with_markdown_timestamp("summary".into(), "new".into(), 2);
        let user = ChatMessage::new_with_markdown_timestamp("user".into(), "question".into(), 3);
        let snapshot = vec![old.clone(), user.clone()];
        let replaced = vec![next, user.clone()];
        assert!(!summarySnapshotStillCurrent(&snapshot, &replaced));
        let edited = ChatMessage::new_with_markdown_timestamp("user".into(), "edited".into(), 3);
        let changed = vec![snapshot[0].clone(), edited];
        assert!(!summarySnapshotStillCurrent(&snapshot, &changed));
        let appended = vec![old, user.clone(), user];
        assert!(summarySnapshotStillCurrent(&snapshot, &appended));
    }
}
