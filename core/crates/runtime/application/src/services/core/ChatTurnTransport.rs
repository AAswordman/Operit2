//! Owner-scoped native admission, cancellation and commit receipts for existing chat execution.
use std::collections::HashMap;
use std::sync::Arc;
use arc_swap::ArcSwap;

use operit_plugin_sdk::js_sdk::chat::{ChatInitialTurn, ChatRuntime, ChatSendRequest, ChatSummaryPolicy, ChatTurnInput};
use operit_plugin_sdk::js_sdk::results::{
    MessageSendOutcome, MessageSendResultData, MessageSendStatus,
};
use operit_tools::runtime_support::{ChatSequenceFinishResultData, ChatSequenceStatus, ChatTurnHandle};
use operit_model::ChatTurnOptions::ChatOutputObserver;
use operit_store::ChatExecutionLease::ChatExecutionLease;
use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
use crate::services::core::updateSnapshot;

use crate::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;

/// Owns exactly one real conversation lease and the receipts of its admitted native executions.
#[derive(Clone)]
pub(crate) struct NativeChatSequence {
    pub owner: String,
    pub chatId: String,
    pub slot: ChatRuntimeSlot,
    pub lease: ChatExecutionLease,
    pub notifyReply: bool,
    pub userMessageTimestamp: Option<i64>,
    executions: Vec<String>,
    activeExecution: Option<String>,
    finishing: bool,
}

/// Keeps the actual terminal result observable independently from the Holder and plugin-local request keys.
#[derive(Clone)]
struct NativeChatExecution {
    owner: String,
    sequenceId: String,
    cancelled: bool,
    terminal: Option<Result<MessageSendResultData, String>>,
    committedReceipt: Option<MessageSendResultData>,
}

/// Keeps execution and sequence records in the same atomic snapshot.
#[derive(Clone, Default)]
struct ChatTurnRecords {
    sequences: HashMap<String, NativeChatSequence>,
    executions: HashMap<String, NativeChatExecution>,
}

/// Publishes native turn transitions atomically for synchronous and asynchronous callers.
#[derive(Default)]
pub(crate) struct ChatTurnTransport {
    records: Arc<ArcSwap<ChatTurnRecords>>,
}

/// Carries immutable native-owned admission state into one asynchronous execution.
#[derive(Clone)]
pub(crate) struct AdmittedChatTurn {
    pub handle: ChatTurnHandle,
    pub slot: ChatRuntimeSlot,
    pub lease: ChatExecutionLease,
    records: Arc<ArcSwap<ChatTurnRecords>>,
    pub work: AdmittedChatTurnWork,
    /// Retains the exact admitted completion-notification policy for authoritative submit hooks.
    pub notifyReply: bool,
    pub outputObserver: Option<Arc<dyn ChatOutputObserver>>,
}

impl AdmittedChatTurn {
    /// Reads cancellation from the same publication that owns this execution.
    pub fn isCancelled(&self) -> bool {
        self.records.load().executions.get(&self.handle.executionId)
            .is_some_and(|execution| execution.cancelled)
    }
}

/// Preserves the original input only on submission and only a canonical timestamp on continuation.
#[derive(Clone)]
pub(crate) enum AdmittedChatTurnWork {
    Submit { input: ChatTurnInput, turn: ChatInitialTurn },
    Continue { userMessageTimestamp: i64, participantId: String, summaryPolicy: ChatSummaryPolicy },
}

impl AdmittedChatTurnWork {
    /// Selects post-reply summary checks only for an explicitly completed persisted reply.
    pub fn summaryParticipantAfter<'a>(&'a self, outcome: &MessageSendOutcome) -> Option<&'a str> {
        match (self, outcome) {
            (Self::Continue { participantId, summaryPolicy: ChatSummaryPolicy::AfterReply, .. },
                MessageSendOutcome::Committed { status: MessageSendStatus::Completed, assistant: Some(_), .. }) => Some(participantId),
            _ => None,
        }
    }
}

impl ChatTurnTransport {
    /// Admits one send, acquiring its real store lease and validating an exact persisted continuation.
    pub async fn admit(&self, owner: &str, request: ChatSendRequest, manager: &ChatHistoryManager,
        outputObserver: Option<Arc<dyn ChatOutputObserver>>) -> Result<AdmittedChatTurn, String> {
        if owner.trim().is_empty() { return Err("Chat admission requires an authenticated owner".to_string()); }
        request.validate()?;
        let (chatId, runtime, notifyReply, userMessageTimestamp, work) = match request {
            ChatSendRequest::Submit { chatId, runtime, input, turn, notifyReply } => {
                if let Some(timestamp) = input.replyToMessageTimestamp.as_value().copied() {
                    manager.loadChatMessageVariant(&chatId, timestamp, 0).await.map_err(|error| error.to_string())?;
                }
                (chatId, runtime, notifyReply, None, AdmittedChatTurnWork::Submit { input, turn })
            }
            ChatSendRequest::Continue { chatId, runtime, userMessageTimestamp, participantId, notifyReply, summaryPolicy } => {
                let source = manager.loadChatMessageVariant(&chatId, userMessageTimestamp, 0).await.map_err(|error| error.to_string())?;
                if source.sender != "user" { return Err("Continuation source is not a committed user message".to_string()); }
                if manager.hasUserMessageAfter(&chatId, userMessageTimestamp).await.map_err(|error| error.to_string())? {
                    return Err("Continuation source was superseded by another committed user message".to_string());
                }
                (chatId, runtime, notifyReply, Some(userMessageTimestamp), AdmittedChatTurnWork::Continue { userMessageTimestamp, participantId, summaryPolicy })
            }
        };
        let lease = crate::services::ChatModelBindingService::ChatModelBindingService::beginExecution(manager, &chatId).await?;
        let sequenceId = uuid::Uuid::new_v4().to_string();
        let executionId = uuid::Uuid::new_v4().to_string();
        let slot = match runtime { ChatRuntime::Main => ChatRuntimeSlot::MAIN, ChatRuntime::Floating => ChatRuntimeSlot::FLOATING };
        let sequence = NativeChatSequence {
            owner: owner.to_string(), chatId: chatId.clone(), slot: slot.clone(), lease: lease.clone(), notifyReply,
            userMessageTimestamp, executions: vec![executionId.clone()], activeExecution: Some(executionId.clone()), finishing: false,
        };
        let execution = NativeChatExecution {
            owner: owner.to_string(), sequenceId: sequenceId.clone(), cancelled: false,
            terminal: None, committedReceipt: None,
        };
        updateSnapshot(&self.records, |records| {
            records.sequences.insert(sequenceId.clone(), sequence.clone());
            records.executions.insert(executionId.clone(), execution.clone());
        });
        let handle = ChatTurnHandle { sequenceId, executionId, chatId };
        Ok(AdmittedChatTurn { handle, slot, lease, records: self.records.clone(), work, notifyReply, outputObserver })
    }

    /// Drops the rejected execution from the registry before releasing its canonical lease.
    pub fn rejectScheduling(&self, owner: &str, executionId: &str, error: String) -> Result<(), String> {
        let lease = updateSnapshot(&self.records, |records| records.removeRejected(owner, executionId))?;
        lease.release().map_err(|release| format!("{error}; admission lease release failed: {release}"))
    }

    /// Captures the exact current execution and marks its cancellation before returning.
    pub fn cancelOwnedActiveExecution(&self, owner: &str, chatId: &str) -> Result<Option<(String, String, ChatRuntimeSlot)>, String> {
        updateSnapshot(&self.records, |records| records.cancelOwnedActiveExecution(owner, chatId))
    }

    /// Settles the receipt and reserves finalization in a single publication.
    pub fn settleAndPrepareFinish(
        &self, owner: &str, executionId: &str, sequenceId: &str,
        result: Result<MessageSendResultData, String>, capturedReceipt: Option<MessageSendResultData>,
    ) -> Result<(ChatRuntimeSlot, bool, ChatSequenceFinishResultData), String> {
        updateSnapshot(&self.records, |records| {
            let sequence = records.requireSequence(owner, sequenceId)?;
            if sequence.finishing || sequence.activeExecution.as_deref() != Some(executionId) {
                return Err("Terminal receipt does not belong to the active sequence execution".to_string());
            }
            records.settle(executionId, result.clone(), capturedReceipt.clone())?;
            records.prepareFinish(owner, sequenceId)
        })
    }

    /// Removes finalized handles before releasing their canonical lease.
    pub fn completeFinish(&self, owner: &str, sequenceId: &str) -> Result<(), String> {
        let lease = updateSnapshot(&self.records, |records| records.removeFinished(owner, sequenceId))?;
        lease.release().map_err(|error| error.to_string())
    }
}

impl ChatTurnRecords {
    /// Captures only the authenticated owner's current execution in this exact conversation.
    fn cancelOwnedActiveExecution(&mut self, owner: &str, chatId: &str) -> Result<Option<(String, String, ChatRuntimeSlot)>, String> {
        if owner.trim().is_empty() || chatId.trim().is_empty() { return Err("Chat cancellation requires an authenticated owner and chatId".to_string()); }
        let Some(sequence) = self.sequences.values().find(|sequence| {
            sequence.owner == owner && sequence.chatId == chatId && sequence.activeExecution.is_some()
        }) else { return Ok(None); };
        let executionId = sequence.activeExecution.as_ref().ok_or("Chat sequence lost its active execution")?;
        let execution = self.executions.get_mut(executionId).ok_or("Chat sequence lost its active execution")?;
        execution.cancelled = true;
        Ok(Some((executionId.clone(), sequence.chatId.clone(), sequence.slot.clone())))
    }

    /// Rejects unknown or foreign handles without inspecting plugin data or selecting another execution.
    fn requireSequence(&self, owner: &str, sequenceId: &str) -> Result<&NativeChatSequence, String> {
        let sequence = self.sequences.get(sequenceId).ok_or_else(|| format!("Unknown chat sequence: {sequenceId}"))?;
        if sequence.owner != owner { return Err("Chat sequence belongs to another authenticated owner".to_string()); }
        Ok(sequence)
    }

    /// Removes a rejected admission and releases its actual lease without publishing an unreachable send.
    fn removeRejected(&mut self, owner: &str, executionId: &str) -> Result<ChatExecutionLease, String> {
        let execution = self.executions.get(executionId).ok_or_else(|| "Rejected execution disappeared".to_string())?;
        if execution.owner != owner { return Err("Rejected execution belongs to another owner".to_string()); }
        let sequenceId = execution.sequenceId.clone();
        self.requireSequence(owner, &sequenceId)?;
        let sequence = self.sequences.remove(&sequenceId).ok_or_else(|| "Rejected send disappeared".to_string())?;
        self.executions.remove(executionId);
        Ok(sequence.lease)
    }

    /// Stores only receipts delivered by the originating native pipeline and makes each execution terminal once.
    fn settle(
        &mut self, executionId: &str, result: Result<MessageSendResultData, String>,
        capturedReceipt: Option<MessageSendResultData>,
    ) -> Result<(), String> {
        let execution = self.executions.get_mut(executionId).ok_or_else(|| format!("Unknown settling chat execution: {executionId}"))?;
        if execution.terminal.is_some() { return Err("Chat execution already settled".to_string()); }
        let sequence = self.sequences.get_mut(&execution.sequenceId).ok_or_else(|| "Chat execution lost its sequence".to_string())?;
        if sequence.activeExecution.as_deref() != Some(executionId) { return Err("Terminal receipt does not belong to the active sequence execution".to_string()); }
        let committedReceipt = match &result { Ok(receipt) => Some(receipt.clone()), Err(_) => capturedReceipt };
        if let Some(receipt) = &committedReceipt {
            if receipt.chatId != sequence.chatId { return Err("Terminal receipt names a different conversation".to_string()); }
            if let MessageSendOutcome::Committed { userMessageTimestamp: Some(timestamp), .. } = &receipt.outcome {
                if sequence.userMessageTimestamp.is_some_and(|existing| existing != *timestamp) {
                    return Err("Native sequence changed its original committed user identity".to_string());
                }
                sequence.userMessageTimestamp = Some(*timestamp);
            }
        }
        execution.committedReceipt = committedReceipt;
        sequence.activeExecution = None;
        execution.terminal = Some(result);
        Ok(())
    }

    /// Captures native aggregate receipts and prevents concurrent finish or continuation until publication commits.
    fn prepareFinish(&mut self, owner: &str, sequenceId: &str) -> Result<(ChatRuntimeSlot, bool, ChatSequenceFinishResultData), String> {
        let sequence = self.requireSequence(owner, sequenceId)?;
        if sequence.finishing || sequence.activeExecution.is_some() { return Err("Chat sequence is active or already finishing".to_string()); }
        let mut status = ChatSequenceStatus::Completed;
        let mut assistants = Vec::new();
        let mut failure = None;
        for id in &sequence.executions {
            let execution = self.executions.get(id).ok_or_else(|| "Sequence receipt disappeared".to_string())?;
            if let Some(receipt) = &execution.committedReceipt {
                if let MessageSendOutcome::Committed { assistant: Some(assistant), .. } = &receipt.outcome {
                    assistants.push(assistant.clone());
                }
            }
            match execution.terminal.as_ref().ok_or_else(|| "Chat sequence contains an unsettled execution".to_string())? {
                Err(error) => { status = ChatSequenceStatus::Failed; failure = Some(error.clone()); }
                Ok(receipt) => match &receipt.outcome {
                    MessageSendOutcome::Committed { status: turnStatus, .. } => {
                        if status != ChatSequenceStatus::Failed {
                            status = match turnStatus { MessageSendStatus::Completed => ChatSequenceStatus::Completed, MessageSendStatus::Cancelled => ChatSequenceStatus::Cancelled };
                        }
                    }
                    MessageSendOutcome::NotPersisted { status: turnStatus } => {
                        if status != ChatSequenceStatus::Failed {
                            status = match turnStatus { MessageSendStatus::Completed => ChatSequenceStatus::Completed, MessageSendStatus::Cancelled => ChatSequenceStatus::Cancelled };
                        }
                    }
                    MessageSendOutcome::Blocked { .. } | MessageSendOutcome::Consumed { .. } => {
                        status = ChatSequenceStatus::Failed;
                        failure = Some("Sequence input was blocked or consumed; no native sequence generation completed".to_string());
                    }
                },
            }
        }
        let result = ChatSequenceFinishResultData { sequenceId: sequenceId.to_string(), chatId: sequence.chatId.clone(), status,
            userMessageTimestamp: sequence.userMessageTimestamp, assistants, error: failure };
        let slot = sequence.slot.clone();
        let notifyReply = sequence.notifyReply;
        self.sequences.get_mut(sequenceId).ok_or_else(|| "Finishing sequence disappeared".to_string())?.finishing = true;
        Ok((slot, notifyReply, result))
    }

    /// Removes only the successfully finalized sequence and its handles, releasing its one canonical store lease.
    fn removeFinished(&mut self, owner: &str, sequenceId: &str) -> Result<ChatExecutionLease, String> {
        let sequence = self.requireSequence(owner, sequenceId)?;
        if !sequence.finishing || sequence.activeExecution.is_some() { return Err("Chat sequence was not prepared for finalization".to_string()); }
        let sequence = self.sequences.remove(sequenceId).ok_or_else(|| "Finalized sequence disappeared".to_string())?;
        for id in &sequence.executions { self.executions.remove(id); }
        Ok(sequence.lease)
    }


}

/// Shares only native execution coordination; conversation and message data remain in canonical records.
pub(crate) type SharedChatTurnTransport = Arc<ChatTurnTransport>;

#[cfg(test)]
mod summary_policy_tests {
    use super::*;
    use operit_plugin_sdk::js_sdk::results::ChatCommittedMessage;

    /// Requires final-policy completion and an actual assistant commit before checking summary thresholds.
    #[test]
    fn summary_check_requires_completed_final_reply() {
        let work = AdmittedChatTurnWork::Continue {
            userMessageTimestamp: 10, participantId: "speaker".into(), summaryPolicy: ChatSummaryPolicy::AfterReply,
        };
        let completed = MessageSendOutcome::Committed {
            status: MessageSendStatus::Completed, userMessageTimestamp: Some(10),
            assistant: Some(ChatCommittedMessage { messageTimestamp: 20, variantIndex: 0 }),
        };
        assert_eq!(work.summaryParticipantAfter(&completed), Some("speaker"));
        let deferred = AdmittedChatTurnWork::Continue {
            userMessageTimestamp: 10, participantId: "speaker".into(), summaryPolicy: ChatSummaryPolicy::Defer,
        };
        assert_eq!(deferred.summaryParticipantAfter(&completed), None);
        for outcome in [
            MessageSendOutcome::Committed { status: MessageSendStatus::Cancelled, userMessageTimestamp: Some(10), assistant: Some(ChatCommittedMessage { messageTimestamp: 20, variantIndex: 0 }) },
            MessageSendOutcome::Committed { status: MessageSendStatus::Completed, userMessageTimestamp: Some(10), assistant: None },
            MessageSendOutcome::NotPersisted { status: MessageSendStatus::Completed },
            MessageSendOutcome::Blocked { message: None },
            MessageSendOutcome::Consumed { metadata: Default::default() },
        ] {
            assert_eq!(work.summaryParticipantAfter(&outcome), None);
        }
    }
}
