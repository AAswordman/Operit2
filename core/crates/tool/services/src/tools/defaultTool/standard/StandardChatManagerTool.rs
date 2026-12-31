use operit_host_api::TimeUtils::currentTimeMillis;
use regex::Regex;
use std::collections::{BTreeMap, HashMap};
use std::sync::Arc;

use crate::runtime_support::{
    RuntimeChatCallRequest, RuntimeChatSendRequest, RuntimeChatSlot, ToolRuntimeSupport,
};
use crate::tools::ToolInvocation::prepareInvocation;
use crate::tools::ToolResultDataClasses::{
    stringResultData, ChatCallResultData, ChatCallTurnData,
    ChatCancelResultData, ChatCreationResultData, ChatDeleteExtensionResultData,
    ChatDeleteResultData, ChatFindResultData, ChatInfo, ChatListResultData, ChatMessageInfo,
    ChatMessagesResultData, ChatObservationResultData, ChatReadExtensionResultData,
    ChatSendMessageResultData, ChatServiceStartResultData, ChatSwitchResultData,
    ChatTitleUpdateResultData, ChatWriteExtensionResultData, JsNullable,
    MessageSendResultData, ToolResultData,
};
use crate::ConversationMarkupManager::ToolResult;
use crate::ToolExecutionManager::{
    AITool, AsyncToolExecutor, PreparedToolInvocation, SharedToolExecutor, ToolAccessSpec,
    ToolBoundary, ToolCall, ToolEffect, ToolExecutionManager, ToolInvocationContext,
    ToolInvocationFuture, ToolValidationResult,
};
use operit_model::AttachmentInfo::AttachmentInfo;
use operit_model::ChatHistory::ChatHistory;
use operit_plugin_sdk::js_sdk::chat::{ChatExtensionEntry, ChatExtensionQuery, ChatMessagePart};
use operit_store::PreferencesDataStore::StateFlow;
use operit_model::ChatTurnOptions::{ChatTurnContinuation, ChatTurnOptions};
use operit_model::FunctionType::FunctionType;
use operit_model::PromptTurn::{PromptTurn, PromptTurnKind};
use operit_store::dao::MessageDao::TranscriptFilter;
use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
use serde_json::{json, Value};

use super::ToolArguments::{decodeArguments, requireExactIdentifier, RequestArguments};
use operit_plugin_sdk::js_sdk::chat::{
    ChatCallOptions, ChatExtensionTarget, ChatSendAttachment, ChatSendEvent, ChatSendRequest,
};
use operit_plugin_sdk::js_sdk::core::JsonObject;

#[derive(Clone)]
/// Defines built-in chat management tool names and runtime holder state.
pub struct StandardChatManagerTool {
    runtimeSupport: Arc<dyn ToolRuntimeSupport>,
}

#[derive(Clone, Copy)]
/// Operations supported by the standard chat manager tool.
pub enum ChatManagerToolOperation {
    StartChatService,
    StopChatService,
    CreateNewChat,
    ListChats,
    FindChat,
    AgentStatus,
    SwitchChat,
    UpdateChatTitle,
    UpdateChatGroup,
    UpdateChatPinned,
    UpdateChatLocked,
    PromoteChatToRoot,
    ReorderChats,
    DeleteChat,
    SendMessageToAi,
    SendMessageToAiStreaming,
    CallChatModel,
    GetChatMessages,
    GetChatMessagesRange,
}

#[derive(Clone)]
/// Dispatches chat-management tool calls to runtime chat services.
pub struct ChatManagerToolExecutor {
    pub tools: StandardChatManagerTool,
    pub operation: ChatManagerToolOperation,
}

impl StandardChatManagerTool {
    /// Creates a chat manager tool set bound to one tool runtime.
    pub fn new(runtimeSupport: Arc<dyn ToolRuntimeSupport>) -> Self {
        Self { runtimeSupport }
    }

    #[allow(non_snake_case)]
    /// Starts chat service processing for the main and floating runtime slots.
    pub async fn startChatService(&self, tool: &AITool) -> ToolResult {
        match self.runtimeSupport.startChatServices().await {
            Ok(()) => successData(
                tool,
                ToolResultData::ChatServiceStartResultData(ChatServiceStartResultData {
                    isConnected: true,
                    connectionTime: currentTimeMillis(),
                }),
            ),
            Err(error) => toolError(tool, error),
        }
    }

    #[allow(non_snake_case)]
    /// Stops chat service processing by clearing active runtime cores.
    pub async fn stopChatService(&self, tool: &AITool) -> ToolResult {
        match self.runtimeSupport.stopChatServices().await {
            Ok(()) => successData(
                tool,
                ToolResultData::ChatServiceStartResultData(ChatServiceStartResultData {
                    isConnected: false,
                    connectionTime: currentTimeMillis(),
                }),
            ),
            Err(error) => toolError(tool, error),
        }
    }

    /// Creates a workspace conversation using an explicit source and opaque creation input.
    #[allow(non_snake_case)]
    pub async fn createNewChat(&self, tool: &AITool) -> ToolResult {
        if let Err(error) =
            validateChatParameterNames(tool, &["set_as_current_chat", "source_chat_id", "parent_chat_id", "input"])
        {
            return toolError(tool, error);
        }
        let sourceChatId = match optionalParameterValue(tool, "source_chat_id") {
            None => None,
            Some(value) if value == "null" => None,
            Some(value) if value.trim().is_empty() => {
                return toolError(tool, "source_chat_id must not be blank".to_string())
            }
            Some(value) => Some(value),
        };
        let parentChatId = match optionalParameterValue(tool, "parent_chat_id") {
            Some(value) if value == "null" => None,
            Some(value) if value.trim().is_empty() => return toolError(tool, "parent_chat_id must not be blank".to_string()),
            value => value,
        };
        let input = match optionalParameterValue(tool, "input") {
            None => None,
            Some(value) => match serde_json::from_str::<Value>(&value) {
                Ok(Value::Null) => None,
                Ok(value @ Value::Object(_)) => Some(value),
                Ok(_) => return toolError(tool, "input must be a JSON object or null".to_string()),
                Err(error) => return toolError(tool, error.to_string()),
            },
        };
        let setAsCurrentChat = match parseOptionalBoolean(tool, "set_as_current_chat") {
            Ok(Some(value)) => value,
            Ok(None) => true,
            Err(error) => return toolError(tool, error),
        };
        match self
            .runtimeSupport
            .createChatRuntime(setAsCurrentChat, sourceChatId, parentChatId, input)
            .await
        {
            Ok(chatId) => successData(
                tool,
                ToolResultData::ChatCreationResultData(ChatCreationResultData {
                    chatId,
                    createdAt: currentTimeMillis(),
                }),
            ),
            Err(error) => toolError(tool, error),
        }
    }

    #[allow(non_snake_case)]
    /// Lists stored chat histories with the requested filters.
    pub async fn listChats(&self, tool: &AITool) -> ToolResult {
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, error),
        };
        match buildFilteredChatList(&manager, tool).await {
            Ok((totalCount, currentChatId, chats)) => successData(
                tool,
                ToolResultData::ChatListResultData(ChatListResultData {
                    totalCount,
                    currentChatId: JsNullable::from_option(currentChatId),
                    chats,
                }),
            ),
            Err(error) => toolError(tool, error),
        }
    }

    #[allow(non_snake_case)]
    /// Finds a chat by matching the requested query and match mode.
    pub async fn findChat(&self, tool: &AITool) -> ToolResult {
        let query = parameterValue(tool, "query");
        if query.trim().is_empty() {
            return toolError(tool, "Invalid parameter: missing query".to_string());
        }
        let matchMode = match parseMatchMode(tool) {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let targetIndex = match optionalParameterValue(tool, "index") {
            Some(value) if !value.trim().is_empty() => match value.parse::<usize>() {
                Ok(index) => index,
                Err(_) => {
                    return toolError(
                        tool,
                        "Invalid parameter: index must be an integer".to_string(),
                    )
                }
            },
            _ => 0,
        };
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, format!("Error opening chat history: {error}")),
        };
        let histories = match manager.loadChatHistories().await {
            Ok(value) => value,
            Err(error) => return toolError(tool, format!("Error loading chats: {error}")),
        };
        let currentChatId = match manager.currentChatIdFlow() {
            Ok(value) => value,
            Err(error) => return toolError(tool, format!("Error loading current chat: {error}")),
        };
        let messageCounts = match manager.getMessageCountsByChatId().await {
            Ok(value) => value,
            Err(error) => return toolError(tool, format!("Error loading message counts: {error}")),
        };
        let idMatches = histories
            .iter()
            .filter(|chat| chat.id == query)
            .cloned()
            .collect::<Vec<_>>();
        let matched = if !idMatches.is_empty() {
            idMatches
        } else {
            match filterByTitle(histories, &query, &matchMode) {
                Ok(value) => value,
                Err(error) => return toolError(tool, error),
            }
        };
        if matched.is_empty() {
            return toolError(tool, format!("Chat not found by query: {query}"));
        }
        if targetIndex >= matched.len() {
            return toolError(
                tool,
                format!(
                    "Chat index out of range: index={targetIndex}, matched={}",
                    matched.len()
                ),
            );
        }
        successData(
            tool,
            ToolResultData::ChatFindResultData(ChatFindResultData {
                matchedCount: matched.len(),
                chat: JsNullable::Value(buildChatInfo(
                    &matched[targetIndex],
                    &messageCounts,
                    currentChatId.as_deref(),
                )),
            }),
        )
    }

    #[allow(non_snake_case)]
    /// Reports whether the selected chat is processing or idle.
    pub fn agentStatus(&self, tool: &AITool) -> ToolResult {
        let chatId = parameterValue(tool, "chat_id");
        if chatId.trim().is_empty() {
            return toolError(tool, "Invalid parameter: missing chat_id".to_string());
        }
        let status = match self.runtimeSupport.chatAgentStatus(&chatId) {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        successData(
            tool,
            ToolResultData::AgentStatusResultData(status),
        )
    }

    #[allow(non_snake_case)]
    /// Switches the main runtime slot to a persisted chat.
    pub async fn switchChat(&self, tool: &AITool) -> ToolResult {
        let chatId = parameterValue(tool, "chat_id");
        if chatId.trim().is_empty() {
            return toolError(tool, "Invalid parameter: missing chat_id".to_string());
        }
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, format!("Error opening chat history: {error}")),
        };
        let title = match manager.getChatTitle(chatId.clone()).await {
            Ok(Some(title)) => title,
            Ok(None) => return toolError(tool, format!("Chat does not exist: {chatId}")),
            Err(error) => return toolError(tool, format!("Error loading chat: {error}")),
        };
        if let Err(error) = self.runtimeSupport.switchMainChat(&chatId).await {
            return toolError(tool, error);
        }
        successData(
            tool,
            ToolResultData::ChatSwitchResultData(ChatSwitchResultData {
                chatId,
                chatTitle: title,
                switchedAt: currentTimeMillis(),
            }),
        )
    }

    #[allow(non_snake_case)]
    /// Updates the title for a persisted chat.
    pub async fn updateChatTitle(&self, tool: &AITool) -> ToolResult {
        let chatId = parameterValue(tool, "chat_id");
        if chatId.trim().is_empty() {
            return toolError(tool, "Invalid parameter: missing chat_id".to_string());
        }
        let title = parameterValue(tool, "title");
        if title.trim().is_empty() {
            return toolError(tool, "Invalid parameter: missing title".to_string());
        }
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, format!("Error opening chat history: {error}")),
        };
        match manager.getChatTitle(chatId.clone()).await {
            Ok(Some(_)) => {}
            Ok(None) => return toolError(tool, format!("Chat does not exist: {chatId}")),
            Err(error) => return toolError(tool, format!("Error loading chat: {error}")),
        }
        match manager.updateChatTitle(chatId.clone(), title.clone()).await {
            Ok(()) => successData(
                tool,
                ToolResultData::ChatTitleUpdateResultData(ChatTitleUpdateResultData {
                    chatId,
                    title,
                    updatedAt: currentTimeMillis(),
                }),
            ),
            Err(error) => toolError(tool, format!("Error updating chat title: {error}")),
        }
    }

    /// Clears only the parent relationship through the canonical history repository.
    #[allow(non_snake_case)]
    pub async fn promoteChatToRoot(&self, tool: &AITool) -> ToolResult {
        if let Err(error) = validateChatParameterNames(tool, &["chat_id"]) {
            return toolError(tool, error);
        }
        let chatId = parameterValue(tool, "chat_id");
        if let Err(error) = requireExactIdentifier(&chatId) {
            return toolError(tool, error);
        }
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, error.to_string()),
        };
        match manager.promoteChatToRoot(chatId).await {
            Ok(()) => successData(tool, stringResultData("Conversation promoted to root".to_string())),
            Err(error) => toolError(tool, error.to_string()),
        }
    }

    /// Mutates only neutral chat metadata through the existing store operations.
    #[allow(non_snake_case)]
    pub async fn updateChatFlag(&self, tool: &AITool, pinned: bool) -> ToolResult {
        let flag = if pinned { "pinned" } else { "locked" };
        if let Err(error) = validateChatParameterNames(tool, &["chat_id", flag]) {
            return toolError(tool, error);
        }
        let chatId = parameterValue(tool, "chat_id");
        if chatId.trim().is_empty() { return toolError(tool, "chat_id is required".to_string()); }
        let value = match parameterValue(tool, flag).as_str() {
            "true" => true, "false" => false,
            _ => return toolError(tool, format!("{flag} must be a boolean")),
        };
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, error.to_string()),
        };
        match manager.chatExists(chatId.clone()).await {
            Ok(true) => {},
            Ok(false) => return toolError(tool, format!("Chat does not exist: {chatId}")),
            Err(error) => return toolError(tool, error.to_string()),
        }
        let result = if pinned { manager.updateChatPinned(chatId, value).await }
                     else { manager.updateChatLocked(chatId, value).await };
        match result {
            Ok(()) => successData(tool, stringResultData("")),
            Err(error) => toolError(tool, error.to_string()),
        }
    }

    /// Mutates native folder membership, never character-card repository data.
    #[allow(non_snake_case)]
    pub async fn updateChatGroup(&self, tool: &AITool) -> ToolResult {
        if let Err(error) = validateChatParameterNames(tool, &["chat_ids", "group_name"]) {
            return toolError(tool, error);
        }
        let ids = match serde_json::from_str::<Vec<String>>(&parameterValue(tool, "chat_ids")) {
            Ok(ids) if !ids.is_empty() && ids.iter().all(|id| !id.trim().is_empty()) => ids,
            _ => return toolError(tool, "chat_ids must be a nonempty array of chat IDs".to_string()),
        };
        let name = match optionalParameterValue(tool, "group_name") {
            None => return toolError(tool, "group_name is required (string or null)".to_string()),
            Some(value) if value == "null" => None,
            Some(value) => Some(value),
        };
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, error.to_string()),
        };
        match manager.updateChatGroups(ids, name).await {
            Ok(()) => successData(tool, stringResultData("")),
            Err(error) => toolError(tool, error.to_string()),
        }
    }

    /// Persists the same canonical ordering used by the native drawer, with no group fields.
    #[allow(non_snake_case)]
    pub async fn reorderChats(&self, tool: &AITool) -> ToolResult {
        if let Err(error) = validateChatParameterNames(tool, &["chat_ids"]) {
            return toolError(tool, error);
        }
        let ids = match serde_json::from_str::<Vec<String>>(&parameterValue(tool, "chat_ids")) {
            Ok(ids) if !ids.is_empty() && ids.iter().all(|id| !id.trim().is_empty()) => ids,
            _ => return toolError(tool, "chat_ids must be a nonempty array of chat IDs".to_string()),
        };
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, error.to_string()),
        };
        match manager.updateChatOrder(ids).await {
            Ok(()) => successData(tool, stringResultData("")),
            Err(error) => toolError(tool, error.to_string()),
        }
    }

    #[allow(non_snake_case)]
    /// Deletes a chat through the chat history manager.
    pub async fn deleteChat(&self, tool: &AITool) -> ToolResult {
        let chatId = parameterValue(tool, "chat_id");
        if chatId.trim().is_empty() {
            return toolError(tool, "Invalid parameter: missing chat_id".to_string());
        }
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, format!("Error opening chat history: {error}")),
        };
        match manager.deleteChatHistory(chatId.clone()).await {
            Ok(true) => successData(
                tool,
                ToolResultData::ChatDeleteResultData(ChatDeleteResultData {
                    chatId,
                    deletedAt: currentTimeMillis(),
                }),
            ),
            Ok(false) => toolError(tool, format!("Chat does not exist or is locked: {chatId}")),
            Err(error) => toolError(tool, format!("Error deleting chat: {error}")),
        }
    }

    #[allow(non_snake_case)]
    /// Sends a user message to the selected chat runtime and waits for a response.
    pub async fn sendMessageToAi(&self, tool: &AITool) -> ToolResult {
        let message = parameterValue(tool, "message");
        if message.trim().is_empty() && optionalParameterValue(tool, "continuation").is_none() {
            return toolError(tool, "Invalid parameter: missing message".to_string());
        }
        let runtimeSlot = match parseRuntimeSlot(optionalParameterValue(tool, "runtime").as_deref())
        {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        if let Err(error) = validateChatParameterNames(
            tool,
            &[
                "message",
                "runtime",
                "chat_id",
                "participant_id",
                "sender_name",
                "persist_turn",
                "notify_reply",
                "hide_user_message",
                "disable_warning",
                "timeout_ms",
                "attachments",
                "reply_to_message_timestamp",
                "continuation",
            ],
        ) {
            return toolError(tool, error);
        }
        let participantId = optionalParameterValue(tool, "participant_id");
        if participantId
            .as_ref()
            .is_some_and(|value| value.trim().is_empty())
        {
            return toolError(tool, "participant_id must not be blank".to_string());
        }
        let chatId =
            optionalParameterValue(tool, "chat_id").filter(|value| !value.trim().is_empty());
        if let Some(chatId) = chatId.as_deref() {
            let manager = match self.runtimeSupport.chatHistoryManager() {
                Ok(manager) => manager,
                Err(error) => return toolError(tool, format!("Error loading chat: {error}")),
            };
            match manager.chatExists(chatId.to_string()).await {
                Ok(true) => {}
                Ok(false) => {
                    return toolError(tool, format!("Specified chat does not exist: {chatId}"))
                }
                Err(error) => return toolError(tool, format!("Error loading chat: {error}")),
            }
        }
        let proxySenderName =
            optionalParameterValue(tool, "sender_name").filter(|value| !value.trim().is_empty());
        let turnOptions = match parseTurnOptions(tool) {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let attachments = match parseSendAttachments(tool) {
            Ok(value) => value, Err(error) => return toolError(tool, error),
        };
        let replyToMessageTimestamp = match parseReplyTimestamp(tool) {
            Ok(value) => value, Err(error) => return toolError(tool, error),
        };
        if turnOptions.continuation.is_some() && (!message.is_empty() || !attachments.is_empty() || replyToMessageTimestamp.is_some() || proxySenderName.is_some()) {
            return toolError(tool, "Continuation cannot resubmit text, attachments, reply target or sender name".to_string());
        }
        let request = RuntimeChatSendRequest {
            slot: runtimeSlot,
            participantId,
            chatId: chatId.clone(),
            message: message.clone(),
            proxySenderName,
            attachments,
            replyToMessageTimestamp,
            turnOptions,
        };
        match self.runtimeSupport.sendChatMessage(request).await {
            Ok(result) => successData(tool, ToolResultData::MessageSendResultData(result)),
            Err(error) => toolError(tool, error),
        }
    }

    /// Calls a configured functional model without persisting a chat turn.
    #[allow(non_snake_case)]
    pub async fn callChatModel(&self, tool: &AITool) -> ToolResult {
        let functionType = match parseFunctionType(parameterValue(tool, "function_type")) {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let turns = match parsePromptTurns(parameterValue(tool, "turns")) {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let recordTokenUsage = match parseChatCallBoolean(tool, "record_token_usage", true) {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let enableThinking = match parseChatCallBoolean(tool, "enable_thinking", false) {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        let request = RuntimeChatCallRequest {
            snapshots: None,
            functionType,
            turns,
            recordTokenUsage,
            enableThinking,
        };
        let output = match self.runtimeSupport.callChatModel(request).await {
            Ok(value) => value,
            Err(error) => return toolError(tool, error),
        };
        successData(
            tool,
            ToolResultData::ChatCallResultData(parseChatCallOutput(&output)),
        )
    }

    #[allow(non_snake_case)]
    /// Loads stored messages for a chat.
    pub async fn getChatMessages(&self, tool: &AITool) -> ToolResult {
        let chatId = parameterValue(tool, "chat_id");
        if chatId.trim().is_empty() {
            return toolError(tool, "Invalid parameter: missing chat_id".to_string());
        }
        let order = match optionalParameterValue(tool, "order") {
            Some(value) if value.trim().is_empty() => "desc".to_string(),
            Some(value)
                if value.eq_ignore_ascii_case("asc") || value.eq_ignore_ascii_case("desc") =>
            {
                value.to_ascii_lowercase()
            }
            Some(_) => {
                return toolError(
                    tool,
                    "Invalid parameter: order must be asc/desc".to_string(),
                )
            }
            None => "desc".to_string(),
        };
        let limit = match optionalParameterValue(tool, "limit") {
            Some(value) if !value.trim().is_empty() => match value.parse::<i32>() {
                Ok(value) => value.clamp(1, 200),
                Err(_) => {
                    return toolError(
                        tool,
                        "Invalid parameter: limit must be an integer".to_string(),
                    )
                }
            },
            _ => 20,
        };
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, format!("Error opening chat history: {error}")),
        };
        match manager.getChatTitle(chatId.clone()).await {
            Ok(Some(_)) => {}
            Ok(None) => return toolError(tool, format!("Chat does not exist: {chatId}")),
            Err(error) => return toolError(tool, format!("Error loading chat: {error}")),
        }
        let revision = match (optionalParameterValue(tool, "message_timestamp"), optionalParameterValue(tool, "variant_index")) {
            (None, None) => None,
            (Some(timestamp), Some(variant)) => match (timestamp.parse::<i64>(), variant.parse::<i32>()) {
                (Ok(timestamp), Ok(variant)) if timestamp > 0 && variant >= 0 => Some((timestamp, variant)),
                _ => return toolError(tool, "Invalid committed message revision".into()),
            },
            _ => return toolError(tool, "A message revision requires both timestamp and variant index".into()),
        };
        let messages = match revision {
            Some((timestamp, variant)) => manager.loadChatMessageVariant(&chatId, timestamp, variant).await.map(|message| vec![message]),
            None => manager.loadChatMessagesRange(chatId.clone(), order.clone(), 0, limit - 1).await,
        };
        match messages {
            Ok(messages) => successData(
                tool,
                ToolResultData::ChatMessagesResultData(ChatMessagesResultData {
                    chatId,
                    order,
                    limit: if revision.is_some() { 1 } else { limit },
                    start: None,
                    end: None,
                    messages: messages
                        .into_iter()
                        .filter(|message| message.sender != "summary")
                        .map(|message| ChatMessageInfo {
                            parts: revision.map(|_| message.parts.iter().map(ChatMessagePart::from).collect()),
                            content: message.displayText(),
                            sender: message.sender,
                            timestamp: message.timestamp,
                            variantIndex: message.selectedVariantIndex,
                            variantCount: message.variantCount,
                            provider: message.provider,
                            modelName: message.modelName,
                        })
                        .collect(),
                }),
            ),
            Err(error) => toolError(tool, format!("Error getting chat messages: {error}")),
        }
    }

    #[allow(non_snake_case)]
    /// Loads an inclusive zero-based message range from a chat.
    pub async fn getChatMessagesRange(&self, tool: &AITool) -> ToolResult {
        let chatId = parameterValue(tool, "chat_id");
        if chatId.trim().is_empty() {
            return toolError(tool, "Invalid parameter: missing chat_id".to_string());
        }
        let order = match optionalParameterValue(tool, "order") {
            Some(value) if value.trim().is_empty() => "asc".to_string(),
            Some(value)
                if value.eq_ignore_ascii_case("asc") || value.eq_ignore_ascii_case("desc") =>
            {
                value.to_ascii_lowercase()
            }
            Some(_) => {
                return toolError(
                    tool,
                    "Invalid parameter: order must be asc/desc".to_string(),
                )
            }
            None => "asc".to_string(),
        };
        let start = match optionalParameterValue(tool, "start") {
            Some(value) if !value.trim().is_empty() => match value.parse::<i32>() {
                Ok(value) => value,
                Err(_) => {
                    return toolError(
                        tool,
                        "Invalid parameter: start must be an integer".to_string(),
                    )
                }
            },
            _ => {
                return toolError(
                    tool,
                    "Invalid parameter: start and end are required".to_string(),
                )
            }
        };
        let end = match optionalParameterValue(tool, "end") {
            Some(value) if !value.trim().is_empty() => match value.parse::<i32>() {
                Ok(value) => value,
                Err(_) => {
                    return toolError(
                        tool,
                        "Invalid parameter: end must be an integer".to_string(),
                    )
                }
            },
            _ => {
                return toolError(
                    tool,
                    "Invalid parameter: start and end are required".to_string(),
                )
            }
        };
        let limit = match end
            .checked_sub(start)
            .and_then(|value| value.checked_add(1))
        {
            Some(value) if start >= 0 && end >= start => value,
            _ => {
                return toolError(
                    tool,
                    "Invalid parameter: range requires 0 <= start <= end".to_string(),
                )
            }
        };
        let manager = match self.runtimeSupport.chatHistoryManager() {
            Ok(manager) => manager,
            Err(error) => return toolError(tool, format!("Error opening chat history: {error}")),
        };
        match manager.getChatTitle(chatId.clone()).await {
            Ok(Some(_)) => {}
            Ok(None) => return toolError(tool, format!("Chat does not exist: {chatId}")),
            Err(error) => return toolError(tool, format!("Error loading chat: {error}")),
        }
        let filter = match (optionalParameterValue(tool, "timestamps"), optionalParameterValue(tool, "through_timestamp")) {
            (None, None) => TranscriptFilter::All,
            (Some(keys), None) => match serde_json::from_str(&keys) {
                Ok(timestamps) => TranscriptFilter::Timestamps(timestamps),
                Err(error) => return toolError(tool, format!("Invalid timestamps: {error}")),
            },
            (None, Some(value)) => match value.parse() {
                Ok(timestamp) => TranscriptFilter::Through(timestamp),
                Err(error) => return toolError(tool, format!("Invalid through_timestamp: {error}")),
            },
            (Some(_), Some(_)) => return toolError(tool, "timestamps and through_timestamp are mutually exclusive".into()),
        };
        match manager.loadChatTranscriptRange(&chatId, order == "desc", start, limit, filter).await {
            Ok(messages) => successData(
                tool,
                ToolResultData::ChatMessagesResultData(ChatMessagesResultData {
                    chatId,
                    order,
                    limit,
                    start: Some(start),
                    end: Some(end),
                    messages: messages
                        .into_iter()
                        .map(|message| ChatMessageInfo {
                            parts: None,
                            content: message.content,
                            sender: message.sender,
                            timestamp: message.timestamp,
                            variantIndex: message.variantIndex,
                            variantCount: message.variantCount,
                            provider: message.provider,
                            modelName: message.modelName,
                        })
                        .collect(),
                }),
            ),
            Err(error) => toolError(tool, format!("Error getting chat messages range: {error}")),
        }
    }
}

impl AsyncToolExecutor for ChatManagerToolExecutor {
    /// Validates the exact registered chat-tool request before asynchronous execution.
    fn validateParameters(&self, tool: &AITool) -> ToolValidationResult {
        validateChatTool(self.operation, tool)
    }

    /// Declares the generic chat operation effect without consulting plugin domain storage.
    fn accessSpec(&self, _tool: &AITool) -> Result<ToolAccessSpec, String> {
        let effect = match self.operation {
            ChatManagerToolOperation::ListChats
            | ChatManagerToolOperation::FindChat
            | ChatManagerToolOperation::AgentStatus
            | ChatManagerToolOperation::GetChatMessages
            | ChatManagerToolOperation::GetChatMessagesRange => ToolEffect::READ,
            ChatManagerToolOperation::StartChatService
            | ChatManagerToolOperation::StopChatService
            | ChatManagerToolOperation::CreateNewChat
            | ChatManagerToolOperation::SwitchChat
            | ChatManagerToolOperation::UpdateChatTitle
            | ChatManagerToolOperation::UpdateChatGroup
            | ChatManagerToolOperation::UpdateChatPinned
            | ChatManagerToolOperation::UpdateChatLocked
            | ChatManagerToolOperation::PromoteChatToRoot
            | ChatManagerToolOperation::ReorderChats
            | ChatManagerToolOperation::DeleteChat
            | ChatManagerToolOperation::SendMessageToAi
            | ChatManagerToolOperation::SendMessageToAiStreaming => ToolEffect::WRITE,
            ChatManagerToolOperation::CallChatModel => ToolEffect::READ,
        };
        Ok(ToolAccessSpec {
            effect,
            boundary: ToolBoundary::None,
        })
    }

    /// Creates local runtime futures on their owning scheduler and awaits only a Send receipt.
    fn invokeAndStreamAsync<'a>(&'a self, tool: &'a AITool, context: &'a ToolInvocationContext) -> ToolInvocationFuture<'a> {
        let tools = self.tools.clone();
        let operation = self.operation;
        let request = tool.clone();
        let context = ToolExecutionManager::currentToolRuntimeContext();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        let scheduled = operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask("chat-tool-invocation", Box::new(move || {
                Box::pin(async move {
                    let invocation = async move {
                        let tool = request;
                        let result = match operation {
                            ChatManagerToolOperation::StartChatService => tools.startChatService(&tool).await,
                            ChatManagerToolOperation::StopChatService => tools.stopChatService(&tool).await,
                            ChatManagerToolOperation::CreateNewChat => tools.createNewChat(&tool).await,
                            ChatManagerToolOperation::ListChats => tools.listChats(&tool).await,
                            ChatManagerToolOperation::FindChat => tools.findChat(&tool).await,
                            ChatManagerToolOperation::AgentStatus => tools.agentStatus(&tool),
                            ChatManagerToolOperation::SwitchChat => tools.switchChat(&tool).await,
                            ChatManagerToolOperation::UpdateChatTitle => tools.updateChatTitle(&tool).await,
                            ChatManagerToolOperation::UpdateChatGroup => tools.updateChatGroup(&tool).await,
                            ChatManagerToolOperation::UpdateChatPinned => tools.updateChatFlag(&tool, true).await,
                            ChatManagerToolOperation::UpdateChatLocked => tools.updateChatFlag(&tool, false).await,
                            ChatManagerToolOperation::PromoteChatToRoot => tools.promoteChatToRoot(&tool).await,
                            ChatManagerToolOperation::ReorderChats => tools.reorderChats(&tool).await,
                            ChatManagerToolOperation::DeleteChat => tools.deleteChat(&tool).await,
                            ChatManagerToolOperation::SendMessageToAi => tools.sendMessageToAi(&tool).await,
                            ChatManagerToolOperation::SendMessageToAiStreaming => {
                                tools.sendMessageToAi(&tool).await
                            }
                            ChatManagerToolOperation::CallChatModel => tools.callChatModel(&tool).await,
                            ChatManagerToolOperation::GetChatMessages => tools.getChatMessages(&tool).await,
                            ChatManagerToolOperation::GetChatMessagesRange => {
                                tools.getChatMessagesRange(&tool).await
                            }
                        };
                        result
                    };
                    let result = match context {
                        Some(context) => ToolExecutionManager::scopeToolRuntimeContext(context, invocation).await,
                        None => invocation.await,
                    };
                    let _ = sender.send(result);
                })
            }));
        Box::pin(async move {
            let result = match scheduled {
                Err(error) => toolError(tool, format!("Chat tool scheduling failed: {error}")),
                Ok(()) => match receiver.await {
                    Ok(result) => result,
                    Err(error) => toolError(tool, format!("Chat tool execution ended without a result: {error}")),
                },
            };
            vec![result]
        })
    }
}

#[allow(non_snake_case)]
fn validateChatTool(operation: ChatManagerToolOperation, tool: &AITool) -> ToolValidationResult {
    let invalid = |message: &str| ToolValidationResult {
        valid: false,
        errorMessage: message.to_string(),
    };
    match operation {
        ChatManagerToolOperation::FindChat => {
            if parameterValue(tool, "query").trim().is_empty() {
                return invalid("query is required.");
            }
        }
        ChatManagerToolOperation::AgentStatus
        | ChatManagerToolOperation::SwitchChat
        | ChatManagerToolOperation::UpdateChatTitle
        | ChatManagerToolOperation::UpdateChatPinned
        | ChatManagerToolOperation::UpdateChatLocked
        | ChatManagerToolOperation::PromoteChatToRoot
        | ChatManagerToolOperation::DeleteChat
        | ChatManagerToolOperation::GetChatMessages => {
            if parameterValue(tool, "chat_id").trim().is_empty() {
                return invalid("chat_id is required.");
            }
        }
        ChatManagerToolOperation::UpdateChatGroup | ChatManagerToolOperation::ReorderChats => {
            if parameterValue(tool, "chat_ids").trim().is_empty() {
                return invalid("chat_ids is required.");
            }
        }
        ChatManagerToolOperation::GetChatMessagesRange => {
            if parameterValue(tool, "chat_id").trim().is_empty() {
                return invalid("chat_id is required.");
            }
            if let Some(order) = optionalParameterValue(tool, "order") {
                if !order.trim().is_empty()
                    && !order.eq_ignore_ascii_case("asc")
                    && !order.eq_ignore_ascii_case("desc")
                {
                    return invalid("order must be asc/desc.");
                }
            }
            let start = match optionalParameterValue(tool, "start") {
                Some(value) if !value.trim().is_empty() => match value.parse::<i32>() {
                    Ok(value) => value,
                    Err(_) => return invalid("start must be an integer."),
                },
                _ => return invalid("start is required."),
            };
            let end = match optionalParameterValue(tool, "end") {
                Some(value) if !value.trim().is_empty() => match value.parse::<i32>() {
                    Ok(value) => value,
                    Err(_) => return invalid("end must be an integer."),
                },
                _ => return invalid("end is required."),
            };
            if start < 0
                || end < start
                || end
                    .checked_sub(start)
                    .and_then(|value| value.checked_add(1))
                    .is_none()
            {
                return invalid("range requires 0 <= start <= end.");
            }
        }
        ChatManagerToolOperation::SendMessageToAi
        | ChatManagerToolOperation::SendMessageToAiStreaming => {
            if parameterValue(tool, "message").trim().is_empty() && optionalParameterValue(tool, "continuation").is_none() {
                return invalid("message is required for an initial submit.");
            }
        }
        ChatManagerToolOperation::CallChatModel => {
            if parameterValue(tool, "function_type").trim().is_empty() {
                return invalid("function_type is required.");
            }
            if parameterValue(tool, "turns").trim().is_empty() {
                return invalid("turns is required.");
            }
        }
        ChatManagerToolOperation::StartChatService
        | ChatManagerToolOperation::StopChatService
        | ChatManagerToolOperation::CreateNewChat
        | ChatManagerToolOperation::ListChats => {}
    }
    ToolValidationResult {
        valid: true,
        errorMessage: String::new(),
    }
}

/// Parses a functional model enum using the public uppercase wire names.
fn parseFunctionType(value: String) -> Result<FunctionType, String> {
    match value.trim().to_ascii_uppercase().as_str() {
        "CHAT" => Ok(FunctionType::CHAT),
        "SUMMARY" => Ok(FunctionType::SUMMARY),
        "TITLE_GENERATION" => Ok(FunctionType::TITLE_GENERATION),
        "MEMORY" => Ok(FunctionType::MEMORY),
        "UI_CONTROLLER" => Ok(FunctionType::UI_CONTROLLER),
        "TRANSLATION" => Ok(FunctionType::TRANSLATION),
        "GREP" => Ok(FunctionType::GREP),
        "ROLE_RESPONSE_PLANNER" => Ok(FunctionType::ROLE_RESPONSE_PLANNER),
        "IMAGE_RECOGNITION" => Ok(FunctionType::IMAGE_RECOGNITION),
        "AUDIO_RECOGNITION" => Ok(FunctionType::AUDIO_RECOGNITION),
        "VIDEO_RECOGNITION" => Ok(FunctionType::VIDEO_RECOGNITION),
        other => Err(format!("Invalid functionType: {other}")),
    }
}

/// Parses the Kotlin-compatible boolean spellings used by call_chat_model.
fn parseChatCallBoolean(tool: &AITool, name: &str, defaultValue: bool) -> Result<bool, String> {
    let value = tool
        .parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.trim().to_ascii_lowercase());
    match value.as_deref() {
        None | Some("") => Ok(defaultValue),
        Some("true") | Some("1") | Some("yes") => Ok(true),
        Some("false") | Some("0") | Some("no") => Ok(false),
        Some(_) => Err(format!(
            "{} must be true/false",
            if name == "record_token_usage" {
                "recordTokenUsage"
            } else {
                "enableThinking"
            }
        )),
    }
}

/// Parses the Kotlin-compatible PromptTurn JSON contract used by functional calls.
fn parsePromptTurns(value: String) -> Result<Vec<PromptTurn>, String> {
    let decoded = serde_json::from_str::<Value>(value.trim())
        .map_err(|_| "turns must be a JSON array".to_string())?;
    let items = decoded
        .as_array()
        .ok_or_else(|| "turns must be a JSON array".to_string())?;
    if items.is_empty() {
        return Err("turns must contain at least one PromptTurn".to_string());
    }
    items
        .iter()
        .enumerate()
        .map(|(index, item)| parsePromptTurn(index, item))
        .collect()
}

/// Parses one PromptTurn object with the same validation rules as the Kotlin implementation.
fn parsePromptTurn(index: usize, value: &Value) -> Result<PromptTurn, String> {
    let object = value
        .as_object()
        .ok_or_else(|| format!("turns[{index}] must be an object"))?;
    let kindValue = object
        .get("kind")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .ok_or_else(|| format!("turns[{index}].kind is required"))?;
    let kind = match kindValue.to_ascii_uppercase().as_str() {
        "SYSTEM" => PromptTurnKind::SYSTEM,
        "USER" => PromptTurnKind::USER,
        "ASSISTANT" => PromptTurnKind::ASSISTANT,
        "TOOL_CALL" => PromptTurnKind::TOOL_CALL,
        "TOOL_RESULT" => PromptTurnKind::TOOL_RESULT,
        "SUMMARY" => PromptTurnKind::SUMMARY,
        "SWITCH" => PromptTurnKind::SWITCH,
        _ => return Err(format!("Invalid turns[{index}].kind: {kindValue}")),
    };
    let content = object
        .get("content")
        .and_then(Value::as_str)
        .ok_or_else(|| format!("turns[{index}].content must be a string"))?;
    let toolName = match object.get("toolName") {
        None | Some(Value::Null) => None,
        Some(Value::String(value)) => {
            let value = value.trim();
            (!value.is_empty()).then(|| value.to_string())
        }
        Some(_) => return Err(format!("turns[{index}].toolName must be a string")),
    };
    let metadata = match object.get("metadata") {
        None | Some(Value::Null) => HashMap::new(),
        Some(Value::Object(value)) => value
            .iter()
            .map(|(key, value)| (key.clone(), value.clone()))
            .collect(),
        Some(_) => return Err(format!("turns[{index}].metadata must be an object")),
    };
    Ok(PromptTurn { parts: Vec::new(),
        kind,
        content: content.to_string(),
        tool_name: toolName,
        metadata,
    })
}

#[derive(Clone)]
/// Represents one tool markup range and its optional public tool name.
struct ChatCallToolMatch {
    start: usize,
    end: usize,
    content: String,
    toolName: Option<String>,
}

/// Collects paired and self-closing tool calls in the order used by the Kotlin parser.
fn collectChatCallToolMatches(content: &str) -> Vec<ChatCallToolMatch> {
    let mut matches = operit_util::ChatMarkupRegex::ChatMarkupRegex::tool_call_matches(content)
        .into_iter()
        .map(|matched| ChatCallToolMatch {
            start: matched.start,
            end: matched.end,
            content: content[matched.start..matched.end].trim().to_string(),
            toolName: Some(matched.name),
        })
        .collect::<Vec<_>>();
    let mut cursor = 0;
    while let Some(relativeStart) = content[cursor..].find('<') {
        let start = cursor + relativeStart;
        let Some(tagName) = operit_util::ChatMarkupRegex::ChatMarkupRegex::extract_opening_tag_name(
            &content[start..],
        ) else {
            cursor = start + 1;
            continue;
        };
        if !operit_util::ChatMarkupRegex::ChatMarkupRegex::is_tool_tag_name(Some(&tagName)) {
            cursor = start + 1;
            continue;
        }
        let Some(relativeEnd) = content[start..].find('>') else {
            break;
        };
        let end = start + relativeEnd + 1;
        let raw = &content[start..end];
        if raw.trim_end().ends_with("/>") {
            matches.push(ChatCallToolMatch {
                start,
                end,
                content: raw.trim().to_string(),
                toolName: operit_util::ChatMarkupRegex::attr_value(raw, "name")
                    .map(|value| value.trim().to_string())
                    .filter(|value| !value.is_empty()),
            });
        }
        cursor = end;
    }
    matches.sort_by_key(|matched| matched.start);
    matches
}

/// Collects all complete and self-closing tool markup ranges for response text cleanup.
fn collectToolMarkupRanges(content: &str) -> Vec<(usize, usize)> {
    let mut ranges = Vec::new();
    let mut cursor = 0;
    while let Some(relativeStart) = content[cursor..].find('<') {
        let start = cursor + relativeStart;
        let Some(tagName) = operit_util::ChatMarkupRegex::ChatMarkupRegex::extract_opening_tag_name(
            &content[start..],
        ) else {
            cursor = start + 1;
            continue;
        };
        if !operit_util::ChatMarkupRegex::ChatMarkupRegex::is_tool_tag_name(Some(&tagName)) {
            cursor = start + 1;
            continue;
        }
        let Some(relativeOpenEnd) = content[start..].find('>') else {
            break;
        };
        let openEnd = start + relativeOpenEnd + 1;
        let opening = &content[start..openEnd];
        if opening.trim_end().ends_with("/>") {
            ranges.push((start, openEnd));
            cursor = openEnd;
            continue;
        }
        let close = format!("</{}>", tagName.to_ascii_lowercase());
        let lowerTail = content[start..].to_ascii_lowercase();
        let Some(relativeClose) = lowerTail.find(&close) else {
            cursor = start + 1;
            continue;
        };
        let end = start + relativeClose + close.len();
        ranges.push((start, end));
        cursor = end;
    }
    ranges
}

/// Removes ordered response markup ranges, including overlapping hidden blocks.
fn removeRanges(content: &str, ranges: &[(usize, usize)]) -> String {
    let mut output = String::with_capacity(content.len());
    let mut cursor = 0;
    for &(start, end) in ranges {
        if start > cursor {
            output.push_str(&content[cursor..start]);
        }
        cursor = cursor.max(end);
    }
    output.push_str(&content[cursor..]);
    output
}

/// Converts one raw model response into the legacy ChatCallResultData protocol.
fn parseChatCallOutput(rawContent: &str) -> ChatCallResultData {
    let mut metadata = BTreeMap::new();
    for (start, end) in operit_util::ChatMarkupRegex::tag_ranges(rawContent, "meta") {
        let tag = &rawContent[start..end];
        if let Some(provider) = operit_util::ChatMarkupRegex::attr_value(tag, "provider") {
            if let Some(body) = operit_util::ChatMarkupRegex::tag_body(tag, "meta") {
                let entry = json!({ "provider": provider, "payload": body.trim() });
                let values = metadata
                    .entry("protocolMeta".to_string())
                    .or_insert_with(|| Value::Array(Vec::new()));
                if let Value::Array(values) = values {
                    values.push(entry);
                }
            }
        }
    }
    let content = removeChatCallHiddenMarkup(rawContent);
    let matches = collectChatCallToolMatches(&content);
    let mut turns = Vec::new();
    let mut cursor = 0;
    for matched in matches {
        if matched.start > cursor {
            appendAssistantTurn(&mut turns, &content[cursor..matched.start]);
        }
        turns.push(ChatCallTurnData {
            kind: "TOOL_CALL".to_string(),
            content: matched.content,
            toolName: matched.toolName,
            metadata: BTreeMap::new(),
        });
        cursor = matched.end;
    }
    if cursor < content.len() {
        appendAssistantTurn(&mut turns, &content[cursor..]);
    }
    let text = removeRanges(&content, &collectToolMarkupRanges(&content));
    let finishReason = if turns.iter().any(|turn| turn.kind == "TOOL_CALL") {
        "tool_call"
    } else {
        "stop"
    };
    ChatCallResultData {
        text: text.trim().to_string(),
        turns,
        finishReason: finishReason.to_string(),
        metadata,
        receivedAt: currentTimeMillis(),
    }
}

/// Removes thinking and all metadata blocks before interpreting assistant or tool-call segments.
fn removeChatCallHiddenMarkup(rawContent: &str) -> String {
    let mut ranges = operit_util::ChatMarkupRegex::ChatMarkupRegex::think_ranges(rawContent);
    ranges.extend(operit_util::ChatMarkupRegex::tag_ranges(rawContent, "meta"));
    ranges.sort_unstable();
    removeRanges(rawContent, &ranges).trim().to_string()
}

/// Adds one non-empty assistant response segment to the result turn list.
fn appendAssistantTurn(turns: &mut Vec<ChatCallTurnData>, segment: &str) {
    let text = segment.trim();
    if !text.is_empty() {
        turns.push(ChatCallTurnData {
            kind: "ASSISTANT".to_string(),
            content: text.to_string(),
            toolName: None,
            metadata: BTreeMap::new(),
        });
    }
}

/// Reads and trims one required-style tool parameter.
fn parameterValue(tool: &AITool, name: &str) -> String {
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.trim().to_string())
        .unwrap_or_default()
}

fn optionalParameterValue(tool: &AITool, name: &str) -> Option<String> {
    tool.parameters
        .iter()
        .find(|parameter| parameter.name == name)
        .map(|parameter| parameter.value.trim().to_string())
}

/// Validates exact neutral chat parameter identities and rejects duplicate or undeclared inputs.
fn validateChatParameterNames(tool: &AITool, allowed: &[&str]) -> Result<(), String> {
    let mut seen = std::collections::HashSet::new();
    for parameter in &tool.parameters {
        if !allowed.iter().any(|name| *name == parameter.name) {
            return Err(format!("Unknown chat parameter: {}", parameter.name));
        }
        if !seen.insert(&parameter.name) {
            return Err(format!("Duplicate chat parameter: {}", parameter.name));
        }
    }
    Ok(())
}

/// Parses explicitly supplied booleans and never converts an invalid value into parameter absence.
fn parseOptionalBoolean(tool: &AITool, name: &str) -> Result<Option<bool>, String> {
    match optionalParameterValue(tool, name) {
        Some(value) if value.eq_ignore_ascii_case("true") => Ok(Some(true)),
        Some(value) if value.eq_ignore_ascii_case("false") => Ok(Some(false)),
        Some(_) => Err(format!("Invalid parameter: {name} must be true/false")),
        None => Ok(None),
    }
}

/// Resolves a chat surface identifier to its runtime slot.
fn parseRuntimeSlot(value: Option<&str>) -> Result<RuntimeChatSlot, String> {
    match value.map(|value| value.trim().to_ascii_lowercase()) {
        Some(value) if value == "main" => Ok(RuntimeChatSlot::MAIN),
        Some(value) if value == "floating" || value.is_empty() => Ok(RuntimeChatSlot::FLOATING),
        Some(_) => Err("Invalid parameter: runtime must be main/floating".to_string()),
        None => Ok(RuntimeChatSlot::FLOATING),
    }
}

/// Decodes exact original attachment records instead of fabricating objects from count or filenames.
fn parseSendAttachments(tool: &AITool) -> Result<Vec<AttachmentInfo>, String> {
    match optionalParameterValue(tool, "attachments") {
        None => Ok(Vec::new()),
        Some(value) => {
            let records: Vec<ChatSendAttachment> = serde_json::from_str(&value)
                .map_err(|error| format!("attachments must be a complete attachment array: {error}"))?;
            Ok(records.into_iter().map(|record| AttachmentInfo {
                vfsPath: record.vfsPath.as_value().cloned(),
                filePath: record.filePath, nodeId: record.nodeId.as_value().cloned(), fileName: record.fileName,
                mimeType: record.mimeType, fileSize: record.fileSize, content: record.content,
            }).collect())
        }
    }
}

/// Decodes an explicitly supplied canonical reply target timestamp without treating invalid input as absence.
fn parseReplyTimestamp(tool: &AITool) -> Result<Option<i64>, String> {
    optionalParameterValue(tool, "reply_to_message_timestamp").map(|value| value.parse::<i64>()
        .map_err(|error| format!("replyToMessageTimestamp must be an integer: {error}"))).transpose()
}

/// Decodes a concrete existing user-turn locator and rejects forged namespace or extra continuation fields.
fn parseContinuation(tool: &AITool) -> Result<Option<ChatTurnContinuation>, String> {
    optionalParameterValue(tool, "continuation").map(|value| {
        let continuation: ChatTurnContinuation = serde_json::from_str(&value)
            .map_err(|error| format!("Invalid continuation: {error}"))?;
        if continuation.userMessageTimestamp <= 0 {
            return Err("Continuation userMessageTimestamp must be positive".to_string());
        }
        Ok(continuation)
    }).transpose()
}

/// Applies declared omitted-option semantics while preserving explicit malformed values as errors.
fn parseTurnOptions(tool: &AITool) -> Result<ChatTurnOptions, String> {
    Ok(ChatTurnOptions {
        persistTurn: match parseOptionalBoolean(tool, "persist_turn")? { Some(value) => value, None => true },
        notifyReply: parseOptionalBoolean(tool, "notify_reply")?,
        hideUserMessage: match parseOptionalBoolean(tool, "hide_user_message")? { Some(value) => value, None => false },
        disableWarning: match parseOptionalBoolean(tool, "disable_warning")? { Some(value) => value, None => false },
        continuation: parseContinuation(tool)?,
        chatInputSubmitRequestedHandled: false,
        chatInputSubmittedHandled: false,
        nativeExecutionId: None,
        workParentChatId: None,
        outputObserver: None,
        deferSequenceCompletion: false,
        deferSummary: false,
    })
}

fn parseMatchMode(tool: &AITool) -> Result<String, String> {
    match optionalParameterValue(tool, "match").map(|value| value.to_ascii_lowercase()) {
        Some(value) if value == "exact" || value == "regex" || value == "contains" => Ok(value),
        Some(value) if value.trim().is_empty() => Ok("contains".to_string()),
        Some(_) => Err("Invalid parameter: match must be contains/exact/regex".to_string()),
        None => Ok("contains".to_string()),
    }
}

fn filterByTitle(
    histories: Vec<ChatHistory>,
    query: &str,
    matchMode: &str,
) -> Result<Vec<ChatHistory>, String> {
    if query.trim().is_empty() {
        return Ok(histories);
    }
    match matchMode {
        "exact" => Ok(histories
            .into_iter()
            .filter(|chat| chat.title == query)
            .collect()),
        "regex" => {
            let regex = Regex::new(query).map_err(|_| "Invalid regex query".to_string())?;
            Ok(histories
                .into_iter()
                .filter(|chat| regex.is_match(&chat.title))
                .collect())
        }
        _ => Ok(histories
            .into_iter()
            .filter(|chat| chat.title.contains(query))
            .collect()),
    }
}

/// Reads and sorts chat summaries using the explicit complete-list or bounded-list contract.
async fn buildFilteredChatList(manager: &ChatHistoryManager, tool: &AITool) -> Result<(usize, Option<String>, Vec<ChatInfo>), String> {
    let (histories, messageCounts) = match optionalParameterValue(tool, "chat_ids") {
        Some(value) => {
            let ids: Vec<String> = serde_json::from_str(&value)
                .map_err(|error| format!("Invalid chat_ids: {error}"))?;
            let unique = ids.iter().collect::<std::collections::BTreeSet<_>>();
            if ids.is_empty()
                || ids.len() > 200
                || unique.len() != ids.len()
                || ids.iter().any(|id| id.trim().is_empty())
            {
                return Err("chat_ids requires 1..200 unique nonempty identities".into());
            }
            let histories = manager
                .loadChatHistoriesByIds(&ids).await
                .map_err(|error| format!("Error loading selected chats: {error}"))?;
            let counts = manager
                .getMessageCountsForChats(&ids).await
                .map_err(|error| format!("Error loading selected message counts: {error}"))?;
            (histories, counts)
        }
        None => (
            manager
                .loadChatHistories().await
                .map_err(|error| format!("Error loading chats: {error}"))?,
            manager
                .getMessageCountsByChatId().await
                .map_err(|error| format!("Error loading message counts: {error}"))?,
        ),
    };
    let currentChatId = manager
        .currentChatIdFlow()
        .map_err(|error| format!("Error loading current chat: {error}"))?;
    let query = optionalParameterValue(tool, "query").unwrap_or_default();
    let matchMode = parseMatchMode(tool)?;
    let sortBy = match optionalParameterValue(tool, "sort_by") {
        Some(value) if value == "createdAt" || value == "updatedAt" || value == "messageCount" => {
            value
        }
        Some(value) if value.trim().is_empty() => "updatedAt".to_string(),
        Some(_) => {
            return Err(
                "Invalid parameter: sort_by must be updatedAt/createdAt/messageCount".to_string(),
            )
        }
        None => "updatedAt".to_string(),
    };
    let sortOrder =
        match optionalParameterValue(tool, "sort_order").map(|value| value.to_ascii_lowercase()) {
            Some(value) if value == "asc" || value == "desc" => value,
            Some(value) if value.trim().is_empty() => "desc".to_string(),
            Some(_) => return Err("Invalid parameter: sort_order must be asc/desc".to_string()),
            None => "desc".to_string(),
        };
    let mut matched = filterByTitle(histories, &query, &matchMode)?;
    matched.sort_by(|left, right| {
        let leftValue = sortableChatValue(left, &messageCounts, &sortBy);
        let rightValue = sortableChatValue(right, &messageCounts, &sortBy);
        if sortOrder == "asc" {
            leftValue.cmp(&rightValue)
        } else {
            rightValue.cmp(&leftValue)
        }
    });
    let (totalCount, matched) = selectChatListRecords(tool, matched)?;
    let chats = matched
        .into_iter()
        .map(|chat| buildChatInfo(&chat, &messageCounts, currentChatId.as_deref()))
        .collect();
    Ok((totalCount, currentChatId, chats))
}

/// Returns every matched record for listAll and retains listChats' declared result limits.
fn selectChatListRecords<T>(tool: &AITool, mut records: Vec<T>) -> Result<(usize, Vec<T>), String> {
    let totalCount = records.len();
    match parseOptionalBoolean(tool, "list_all")? {
        Some(true) => {}
        Some(false) | None => {
            let limit = match optionalParameterValue(tool, "limit") {
                Some(value) if !value.trim().is_empty() => value
                    .parse::<usize>()
                    .map_err(|_| "Invalid parameter: limit must be an integer".to_string())?
                    .clamp(1, 200),
                _ => 50,
            };
            records.truncate(limit);
        }
    }
    Ok((totalCount, records))
}

fn sortableChatValue(
    chat: &ChatHistory,
    messageCounts: &std::collections::HashMap<String, i32>,
    sortBy: &str,
) -> i64 {
    match sortBy {
        "messageCount" => messageCounts.get(&chat.id).copied().unwrap_or(0) as i64,
        "createdAt" => chat.createdAt.parse::<i64>().unwrap_or(0),
        _ => chat.updatedAt.parse::<i64>().unwrap_or(0),
    }
}

/// Projects only workspace conversation metadata without resolving plugin-owned membership.
fn buildChatInfo(
    chat: &ChatHistory,
    messageCounts: &std::collections::HashMap<String, i32>,
    currentChatId: Option<&str>,
) -> ChatInfo {
    ChatInfo {
        workspaceName: JsNullable::from_option(chat.workspaceName.clone()),
        group: JsNullable::from_option(chat.group.clone()),
        id: chat.id.clone(),
        title: chat.title.clone(),
        messageCount: messageCounts.get(&chat.id).copied().unwrap_or(0),
        createdAt: chat.createdAt.clone(),
        updatedAt: chat.updatedAt.clone(),
        isCurrent: currentChatId == Some(chat.id.as_str()),
        inputTokens: chat.inputTokens,
        outputTokens: chat.outputTokens,
    }
}



fn successData(tool: &AITool, value: ToolResultData) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: true,
        result: value,
        error: None,
    }
}

fn toolError(tool: &AITool, message: String) -> ToolResult {
    ToolResult {
        toolName: tool.name.clone(),
        success: false,
        result: stringResultData(""),
        error: Some(message),
    }
}

/// Carries the existing public chat cancellation argument.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ChatIdArguments {
    #[serde(rename = "chatId")]
    chat_id: String,
}

/// Carries the typed chat extension target without any caller identity parameter.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtensionArguments {
    target: ChatExtensionTarget,
}

/// Carries a complete owner-scoped extension replacement value.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ExtensionWriteArguments {
    target: ChatExtensionTarget,
    value: JsonObject,
}

/// Carries one observation resource operation through the common tool entry.
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct ObservationArguments {
    observation: ChatObservationRequest,
}

#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct EmptyPreparedChatArguments {}
#[derive(serde::Deserialize)]
#[serde(deny_unknown_fields)]
struct PreparedNotificationIdArguments { id: String }

/// Selects one owner-scoped Chat operation registered on the common tool pipeline.
#[derive(Clone, Copy)]
pub(crate) enum PluginChatToolOperation {
    ListScheduledMessages,
    DeliverPrepared,
    ScheduleMessage,
    CancelScheduledMessage,
    SendMessage,
    Observe,
    Cancel,
    ReadExtension,
    WriteExtension,
    DeleteExtension,
}

/// Allows an observation close to run while another invocation awaits its next event.
pub(crate) struct PluginChatToolExecutor {
    pub operation: PluginChatToolOperation,
}

impl SharedToolExecutor for PluginChatToolExecutor {
    fn prepare<'a>(
        &'a self,
        request: &'a ToolCall,
        context: &'a ToolInvocationContext,
        checkAccess: bool,
    ) -> Result<PreparedToolInvocation<'a>, String> {
        match self.operation {
            PluginChatToolOperation::ListScheduledMessages => {
                let _: EmptyPreparedChatArguments = decodeArguments(request)?;
                let owner = context.requirePluginOwner()?;
                Ok(prepareInvocation(request, checkAccess, ToolEffect::READ, async move {
                    Ok(ToolResultData::ChatScheduledMessagesResultData(context.host().runtimeSupport().listScheduledChatMessages(&owner).await?))
                }))
            }
            PluginChatToolOperation::DeliverPrepared => {
                let args: RequestArguments<operit_plugin_sdk::js_sdk::chat::ChatPreparedMessageRequest> = decodeArguments(request)?;
                context.requirePluginOwner()?;
                operit_plugin_sdk::js_sdk::chat::validatePreparedMessageRequest(&args.request, currentTimeMillis())?;
                Ok(prepareInvocation(request, checkAccess, ToolEffect::WRITE, async move {
                    Ok(ToolResultData::ChatPreparedDeliveryResultData(context.host().runtimeSupport().deliverPreparedChatMessage(args.request).await?))
                }))
            }
            PluginChatToolOperation::ScheduleMessage => {
                let args: RequestArguments<operit_plugin_sdk::js_sdk::chat::ChatScheduledMessageRequest> = decodeArguments(request)?;
                let owner = context.requirePluginOwner()?;
                Ok(prepareInvocation(request, checkAccess, ToolEffect::WRITE, async move {
                    Ok(ToolResultData::ChatScheduleMessageResultData(context.host().runtimeSupport().scheduleChatMessage(&owner, args.request).await?))
                }))
            }
            PluginChatToolOperation::CancelScheduledMessage => {
                let args: PreparedNotificationIdArguments = decodeArguments(request)?;
                let owner = context.requirePluginOwner()?;
                operit_plugin_sdk::js_sdk::chat::validatePreparedNotificationId(&args.id)?;
                Ok(prepareInvocation(request, checkAccess, ToolEffect::WRITE, async move {
                    Ok(ToolResultData::ChatCancelScheduledMessageResultData(context.host().runtimeSupport().cancelScheduledChatMessage(&owner, args.id).await?))
                }))
            }
            PluginChatToolOperation::SendMessage => {
                let args: RequestArguments<ChatSendRequest> = decodeArguments(request)?;
                args.request.validate()?;
                Ok(prepareInvocation(
                    request,
                    checkAccess,
                    ToolEffect::WRITE,
                    async move {
                        let receipt = executePluginChatSend(args.request, context).await?;
                        Ok(ToolResultData::ChatSendMessageResultData(
                            ChatSendMessageResultData::from(receipt),
                        ))
                    },
                ))
            }
            PluginChatToolOperation::Observe => {
                let args: ObservationArguments = decodeArguments(request)?;
                let effect = match &args.observation {
                    ChatObservationRequest::Open { request } => {
                        request.validate()?;
                        ToolEffect::WRITE
                    }
                    ChatObservationRequest::OpenCall { .. } | ChatObservationRequest::OpenExtensions { .. } => ToolEffect::READ,
                    ChatObservationRequest::Next { handle }
                    | ChatObservationRequest::Close { handle } => {
                        requireExactIdentifier(handle)?;
                        ToolEffect::READ
                    }
                };
                Ok(prepareInvocation(
                    request,
                    checkAccess,
                    effect,
                    async move {
                        let result =
                            executePluginChatObservation(args.observation, context).await?;
                        Ok(ToolResultData::ChatObservationResultData(result))
                    },
                ))
            }
            PluginChatToolOperation::Cancel => {
                let args: ChatIdArguments = decodeArguments(request)?;
                requireExactIdentifier(&args.chat_id)?;
                Ok(prepareInvocation(
                    request,
                    checkAccess,
                    ToolEffect::WRITE,
                    async move {
                        let result = context
                            .host()
                            .runtimeSupport()
                            .requestPluginChatCancellation(
                                &context.requirePluginOwner()?,
                                &args.chat_id,
                            )?;
                        Ok(ToolResultData::ChatCancelResultData(ChatCancelResultData {
                            chatId: result.chatId,
                            cancelRequested: result.cancelRequested,
                        }))
                    },
                ))
            }
            PluginChatToolOperation::ReadExtension => {
                let args: ExtensionArguments = decodeArguments(request)?;
                args.target.validate()?;
                Ok(prepareInvocation(
                    request,
                    checkAccess,
                    ToolEffect::READ,
                    async move {
                        let extension = context
                            .host()
                            .runtimeSupport()
                            .readChatExtension(&context.requirePluginOwner()?, &args.target).await?;
                        Ok(ToolResultData::ChatReadExtensionResultData(
                            ChatReadExtensionResultData {
                                extension: JsNullable::from_option(extension),
                            },
                        ))
                    },
                ))
            }
            PluginChatToolOperation::WriteExtension => {
                let args: ExtensionWriteArguments = decodeArguments(request)?;
                args.target.validate()?;
                Ok(prepareInvocation(
                    request,
                    checkAccess,
                    ToolEffect::WRITE,
                    async move {
                        let extension = context.host().runtimeSupport().writeChatExtension(
                            &context.requirePluginOwner()?,
                            &args.target,
                            args.value,
                        ).await?;
                        Ok(ToolResultData::ChatWriteExtensionResultData(
                            ChatWriteExtensionResultData { extension },
                        ))
                    },
                ))
            }
            PluginChatToolOperation::DeleteExtension => {
                let args: ExtensionArguments = decodeArguments(request)?;
                args.target.validate()?;
                Ok(prepareInvocation(
                    request,
                    checkAccess,
                    ToolEffect::WRITE,
                    async move {
                        let deleted = context
                            .host()
                            .runtimeSupport()
                            .deleteChatExtension(&context.requirePluginOwner()?, &args.target).await?;
                        Ok(ToolResultData::ChatDeleteExtensionResultData(
                            ChatDeleteExtensionResultData { deleted },
                        ))
                    },
                ))
            }
        }
    }
}

/// Describes operations on a single engine-owned chat observation.
#[derive(serde::Deserialize)]
#[serde(tag = "op", rename_all = "snake_case", deny_unknown_fields)]
pub(crate) enum ChatObservationRequest {
    OpenExtensions { request: ChatExtensionQuery },
    OpenCall {
        request: ChatCallOptions,
    },
    Open {
        request: ChatSendRequest,
    },
    Next {
        handle: String,
    },
    Close {
        handle: String,
    },
}

/// Sends through the canonical native chat service and drains its actual terminal receipt.
pub(crate) async fn executePluginChatSend(
    request: ChatSendRequest,
    context: &ToolInvocationContext,
) -> Result<MessageSendResultData, String> {
    let owner = context.requirePluginOwner()?;
    let stream = context
        .host()
        .runtimeSupport()
        .openPluginChatMessage(&owner, request, false).await?;
    let result = loop {
        match stream.next().await {
            Ok(Some(ChatSendEvent::Part { .. })) => {}
            Ok(Some(ChatSendEvent::Completed { result })) => break Ok(result),
            Ok(None) => break Err("Chat send ended without its terminal receipt".into()),
            Err(error) => break Err(error.to_string()),
        }
    };
    let closed = stream.close().await.map_err(|error| error.to_string());
    match (result, closed) {
        (Ok(result), Ok(())) => Ok(result),
        (Err(error), Ok(())) | (Ok(_), Err(error)) => Err(error),
        (Err(error), Err(close)) => Err(format!(
            "{error}; chat observation disposal failed: {close}"
        )),
    }
}

/// Keeps the native metadata subscription alive only for the observing engine.
pub(crate) struct ExtensionWatch {
    flow: StateFlow<Vec<ChatHistory>>,
    id: usize,
    updates: tokio::sync::Mutex<tokio::sync::watch::Receiver<Vec<ChatExtensionEntry>>>,
}

impl Drop for ExtensionWatch {
    /// Releases subscriptions also when an engine is disposed without an explicit close.
    fn drop(&mut self) {
        self.flow.unsubscribe(self.id);
    }
}

impl ExtensionWatch {
    /// Projects native membership and only the authenticated extension, without loading messages.
    fn open(flow: StateFlow<Vec<ChatHistory>>, owner: String, query: ChatExtensionQuery) -> Self {
        let (tx, mut updates) = tokio::sync::watch::channel(Vec::new());
        let id = flow.subscribe(move |chats| {
            let entries: Vec<_> = chats.into_iter().filter_map(|mut chat| {
                if query.parentChatId.is_some() && chat.parentChatId != query.parentChatId { return None; }
                let Value::Object(fields) = chat.pluginExtensions.remove(&owner)? else { return None; };
                Some(ChatExtensionEntry {
                    chatId: chat.id,
                    parentChatId: JsNullable::from_option(chat.parentChatId),
                    value: fields.into_iter().collect(),
                })
            }).collect();
            tx.send_if_modified(|current| {
                if *current == entries { return false; }
                *current = entries;
                true
            });
        });
        updates.mark_changed();
        Self { flow, id, updates: tokio::sync::Mutex::new(updates) }
    }
}

/// Keeps functional requests and persisted chat sends scoped to the same authenticated engine.
#[derive(Clone)]
pub(crate) enum ChatObservation {
    Extensions(Arc<ExtensionWatch>),
    Send(operit_plugin_sdk::js_sdk::JsAsyncIterable<ChatSendEvent>),
    Call {
        updates: Arc<tokio::sync::Mutex<tokio::sync::watch::Receiver<Result<String, String>>>>,
        cancel: tokio::sync::watch::Sender<()>,
    },
}

impl ChatObservation {
    /// Starts a non-persistent provider request and retains at most its latest visible snapshot.
    fn call(options: ChatCallOptions, runtime: Arc<dyn ToolRuntimeSupport>) -> Result<Self, String> {
        let (snapshots, updates) = tokio::sync::watch::channel(Ok(String::new()));
        let (cancel, mut cancelled) = tokio::sync::watch::channel(());
        let request = RuntimeChatCallRequest {
            functionType: parseFunctionType(options.functionType)?,
            turns: parsePromptTurns(serde_json::to_string(&options.turns).map_err(|e| e.to_string())?)?,
            recordTokenUsage: options.recordTokenUsage.unwrap_or(true),
            enableThinking: options.enableThinking.unwrap_or(false),
            snapshots: Some(snapshots.clone()),
        };
        let context = ToolExecutionManager::currentToolRuntimeContext();
        operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask("functional-model-stream", Box::new(move || Box::pin(async move {
                let call = async {
                    let future = runtime.callChatModel(request);
                    match context {
                        Some(context) => ToolExecutionManager::scopeToolRuntimeContext(context, future).await,
                        None => future.await,
                    }
                };
                tokio::select! {
                    biased;
                    _ = cancelled.changed() => (),
                    result = call => if let Err(error) = result {
                        let _ = snapshots.send_replace(Err(error));
                    },
                }
            }))).map_err(|error| error.to_string())?;
        Ok(Self::Call { updates: Arc::new(tokio::sync::Mutex::new(updates)), cancel })
    }

    /// Pulls the last pending revision before reporting end of stream.
    async fn next(&self) -> Result<ChatObservationResultData, String> {
        match self {
            Self::Extensions(watch) => {
                let mut receiver = watch.updates.lock().await;
                if receiver.changed().await.is_err() {
                    return Ok(ChatObservationResultData::Close);
                }
                let event = receiver.borrow_and_update().clone();
                Ok(ChatObservationResultData::Extensions { event })
            }
            Self::Send(stream) => Ok(ChatObservationResultData::Next {
                event: JsNullable::from_option(stream.next().await.map_err(|error| error.to_string())?),
            }),
            Self::Call { updates, .. } => {
                let mut receiver = updates.lock().await;
                let event = match receiver.changed().await {
                    Ok(()) => Some(receiver.borrow_and_update().clone()?),
                    Err(_) => None,
                };
                Ok(ChatObservationResultData::Call { event: JsNullable::from_option(event) })
            }
        }
    }

    /// Detaches persisted sends and cancels uncommitted functional inference, waking pending pulls.
    async fn close(self) -> Result<(), String> {
        match self {
            Self::Extensions(watch) => { watch.flow.unsubscribe(watch.id); Ok(()) }
            Self::Send(stream) => stream.close().await.map_err(|error| error.to_string()),
            Self::Call { cancel, .. } => { cancel.send_replace(()); Ok(()) }
        }
    }
}

/// Operates on the authenticated caller's observation without holding the registry lock across a pull.
pub(crate) async fn executePluginChatObservation(
    request: ChatObservationRequest,
    context: &ToolInvocationContext,
) -> Result<ChatObservationResultData, String> {
    let owner = context.requirePluginOwner()?;
    let host = context.host();
    let stream = match request {
        ChatObservationRequest::Open { request } => ChatObservation::Send(
            host.runtimeSupport().openPluginChatMessage(&owner, request, true).await?
        ),
        ChatObservationRequest::OpenExtensions { request } => ChatObservation::Extensions(Arc::new(
            ExtensionWatch::open(
                host.runtimeSupport().chatHistoryManager()?.chatHistoriesFlow().map_err(|error| error.to_string())?,
                owner.to_string(),
                request,
            )
        )),
        ChatObservationRequest::OpenCall { request } => ChatObservation::call(request, host.runtimeSupport())?,
        ChatObservationRequest::Next { handle } => {
            let stream = host.chatObservations.lock().await.get(&handle).cloned()
                .ok_or("Unknown Chat observation")?;
            return stream.next().await;
        }
        ChatObservationRequest::Close { handle } => {
            let stream = host.chatObservations.lock().await.remove(&handle)
                .ok_or("Unknown Chat observation")?;
            stream.close().await?;
            return Ok(ChatObservationResultData::Close);
        }
    };
    let handle = uuid::Uuid::new_v4().to_string();
    host.chatObservations.lock().await.insert(handle.clone(), stream);
    Ok(ChatObservationResultData::Open { handle })
}

#[cfg(test)]
mod chat_call_output_tests {
    use super::*;

    /// Tracks native membership without leaking another package's state or waking on unrelated updates.
    #[tokio::test]
    async fn extensions_follow_native_parent_and_detach_pending_reads() {
        let flow = StateFlow::new(Vec::new());
        let watch = Arc::new(ExtensionWatch::open(flow.clone(), "owner".into(), ChatExtensionQuery {
            parentChatId: Some("parent".into()),
        }));
        let stream = ChatObservation::Extensions(watch.clone());
        assert!(matches!(stream.next().await.unwrap(), ChatObservationResultData::Extensions { event } if event.is_empty()));
        let mut child: ChatHistory = serde_json::from_value(json!({
            "id":"child", "parentChatId":"parent", "title":"title", "messages":[],
            "createdAt":"0", "updatedAt":"1", "inputTokens":0, "outputTokens":0, "currentWindowSize":0,
            "displayOrder":0, "locked":false, "pinned":false, "pluginExtensions":{"other":{"hidden":true}}
        })).unwrap();
        flow.set_value(vec![child.clone()]);
        assert!(!watch.updates.lock().await.has_changed().unwrap());
        child.pluginExtensions.insert("owner".into(), json!({"task":1}));
        flow.set_value(vec![child.clone()]);
        let ChatObservationResultData::Extensions { event } = stream.next().await.unwrap() else { panic!("extension event") };
        assert_eq!(serde_json::to_value(event).unwrap(), json!([{"chatId":"child","parentChatId":"parent","value":{"task":1}}]));
        child.title = "renamed".into();
        flow.set_value(vec![child.clone()]);
        assert!(!watch.updates.lock().await.has_changed().unwrap());
        child.parentChatId = None;
        flow.set_value(vec![child]);
        assert!(matches!(stream.next().await.unwrap(), ChatObservationResultData::Extensions { event } if event.is_empty()));
        let (pending, closed) = tokio::join!(stream.next(), stream.clone().close());
        closed.unwrap();
        assert!(matches!(pending.unwrap(), ChatObservationResultData::Close));
    }

    /// Slow readers receive one current replacement, including the final frame before EOF.
    #[tokio::test]
    async fn functional_stream_keeps_latest_snapshot_and_terminal_error() {
        let (publisher, updates) = tokio::sync::watch::channel(Ok(String::new()));
        let (cancel, mut cancelled) = tokio::sync::watch::channel(());
        let stream = ChatObservation::Call { updates: Arc::new(tokio::sync::Mutex::new(updates)), cancel };
        publisher.send(Ok("cli".into())).unwrap();
        publisher.send(Ok("click 1 2\n".into())).unwrap();
        assert!(matches!(stream.next().await.unwrap(), ChatObservationResultData::Call { event: JsNullable::Value(text) } if text == "click 1 2\n"));
        publisher.send(Err("provider failed".into())).unwrap();
        assert_eq!(stream.next().await.err().as_deref(), Some("provider failed"));
        drop(publisher);
        assert!(matches!(stream.next().await.unwrap(), ChatObservationResultData::Call { event: JsNullable::Null }));
        stream.close().await.unwrap();
        cancelled.changed().await.unwrap();
    }

    /// Keeps functional JSON separate from thinking and metadata while retaining provider metadata.
    #[test]
    fn functional_json_excludes_thinking_and_all_metadata_blocks() {
        let plan = r#"{"rounds":[[{"id":"role-a","speak":true}]]}"#;
        let raw = format!(
            "<meta provider=\"fixture:signature\">signature</meta>\n\
             <think>用户现在需要一轮对话</think>\n\
             <meta>internal metadata</meta><thinking>private reasoning</thinking>\n{plan}\n\
             <meta name=\"usage\">internal usage</meta>"
        );
        let result = parseChatCallOutput(&raw);
        assert_eq!(result.text, plan);
        assert_eq!(result.finishReason, "stop");
        assert_eq!(result.turns.len(), 1);
        assert_eq!(result.turns[0].kind, "ASSISTANT");
        assert_eq!(result.turns[0].content, plan);
        assert_eq!(result.metadata["protocolMeta"], json!([
            { "provider": "fixture:signature", "payload": "signature" }
        ]));
        assert_eq!(serde_json::from_str::<Value>(&result.text).unwrap()["rounds"][0][0]["id"], "role-a");
    }

    /// Removes overlapping hidden blocks without corrupting Unicode byte offsets or adjacent visible text.
    #[test]
    fn nested_hidden_markup_preserves_visible_text() {
        let result = parseChatCallOutput(
            "甲<think>私密<meta>内部</meta><thinking>嵌套</thinking></think>乙\
             <meta><think>另一个嵌套</think></meta>丙<THINKING>hidden</THINKING>丁",
        );
        assert_eq!(result.text, "甲乙丙丁");
        assert_eq!(result.turns.len(), 1);
        assert_eq!(result.turns[0].content, "甲乙丙丁");
    }

    /// Prevents tool markup inside hidden reasoning or metadata from becoming an actual returned tool call.
    #[test]
    fn hidden_tool_markup_is_not_a_tool_call() {
        let result = parseChatCallOutput(
            "<think><tool name=\"private\" /></think>\
             <meta><tool name=\"internal\">hidden</tool></meta>{\"rounds\":[[]]}",
        );
        assert_eq!(result.text, r#"{"rounds":[[]]}"#);
        assert_eq!(result.finishReason, "stop");
        assert_eq!(result.turns.len(), 1);
        assert_eq!(result.turns[0].kind, "ASSISTANT");
    }

    /// Retains genuine tool-call segments and their finish reason after removing hidden blocks.
    #[test]
    fn visible_tool_calls_remain_available() {
        let result = parseChatCallOutput(
            "<think>private</think>before<tool name=\"visible\">arguments</tool>\
             <meta>hidden</meta>after",
        );
        assert_eq!(result.text, "beforeafter");
        assert_eq!(result.finishReason, "tool_call");
        assert_eq!(result.turns.len(), 3);
        assert_eq!(result.turns[1].kind, "TOOL_CALL");
        assert_eq!(result.turns[1].toolName.as_deref(), Some("visible"));
    }

    /// Keeps unfinished hidden payloads out of assistant text without fabricating a JSON plan.
    #[test]
    fn unfinished_hidden_blocks_do_not_become_assistant_answers() {
        for raw in ["<think>unfinished", "<thinking>unfinished", "<meta>unfinished"] {
            let result = parseChatCallOutput(raw);
            assert!(result.text.is_empty());
            assert!(result.turns.is_empty());
            assert!(serde_json::from_str::<Value>(&result.text).is_err());
        }
        let result = parseChatCallOutput("{\"rounds\":[[]]}<meta>unfinished");
        assert_eq!(result.text, r#"{"rounds":[[]]}"#);
    }
}

#[cfg(test)]
mod sidebar_chat_tool_contract_tests {
    use super::*;
    use crate::ToolExecutionManager::ToolParameter;

    /// Builds explicit executor arguments for chat tool contract tests.
    fn request(parameters: &[(&str, &str)]) -> AITool {
        AITool {
            name: "contract-test".to_string(),
            parameters: parameters.iter().map(|(name, value)| ToolParameter {
                name: (*name).to_string(), value: (*value).to_string(),
            }).collect(),
        }
    }

    /// Ensures complete enumeration includes records beyond both bounded-list limits.
    #[test]
    fn list_all_returns_every_declared_record() {
        let records = (0..251).collect::<Vec<_>>();
        let (totalCount, selected) = selectChatListRecords(
            &request(&[("list_all", "true")]), records.clone(),
        ).unwrap();
        assert_eq!(totalCount, 251);
        assert_eq!(selected, records);
        assert_eq!(selectChatListRecords::<i32>(
            &request(&[("list_all", "true")]), Vec::new(),
        ).unwrap(), (0, Vec::new()));
    }

    /// Keeps ordinary list requests bounded while reporting the full matching count.
    #[test]
    fn list_chats_preserves_default_and_explicit_limits() {
        for (parameters, expected) in [
            (vec![], 50),
            (vec![("limit", "7")], 7),
            (vec![("limit", "999")], 200),
            (vec![("list_all", "false")], 50),
        ] {
            let (totalCount, selected) = selectChatListRecords(
                &request(&parameters), (0..251).collect(),
            ).unwrap();
            assert_eq!(totalCount, 251);
            assert_eq!(selected, (0..expected).collect::<Vec<_>>());
        }
    }

    /// Rejects malformed enumeration controls rather than silently limiting the result.
    #[test]
    fn list_chats_rejects_invalid_controls() {
        assert!(selectChatListRecords(&request(&[("list_all", "invalid")]), vec![1]).is_err());
        assert!(selectChatListRecords(&request(&[("limit", "invalid")]), vec![1]).is_err());
    }

    #[test]
    fn generic_metadata_tools_require_an_existing_chat_identity() {
        for operation in [ChatManagerToolOperation::UpdateChatPinned, ChatManagerToolOperation::UpdateChatLocked] {
            assert!(!validateChatTool(operation, &request(&[])).valid);
            assert!(!validateChatTool(operation, &request(&[("chat_id", " ")])).valid);
            assert!(validateChatTool(operation, &request(&[("chat_id", "explicit-chat")])).valid);
        }
    }

    #[test]
    fn canonical_order_tool_requires_an_explicit_id_list() {
        assert!(!validateChatTool(ChatManagerToolOperation::ReorderChats, &request(&[])).valid);
        assert!(validateChatTool(ChatManagerToolOperation::ReorderChats,
            &request(&[("chat_ids", "[\"first\",\"second\"]")])).valid);
        assert!(validateChatParameterNames(&request(&[("chat_ids", "[]"), ("group_id", "plugin-business")]), &["chat_ids"]).is_err());
    }
}
