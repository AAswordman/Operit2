//! Deliver queued drafts on the owning Core even when there is no chat-state subscriber.
use super::*;
use crate::core::chat::ChatRuntimeHolder::ChatRuntimeHolder;
use std::sync::atomic::{AtomicBool, Ordering};
use operit_host_api::HostRuntimeTaskSchedulerHost;
use tokio::sync::Mutex;

impl PendingChatQueueState {
    pub(super) fn ready(&self) -> bool {
        self.wasBlocked && self.submitting.is_none() && self.waiting.is_empty() && !self.messages.is_empty()
    }
}

impl PendingChatQueueStore {
    pub(crate) fn withRuntime(
        holder: std::sync::Weak<Mutex<ChatRuntimeHolder>>,
        scheduler: Option<Arc<dyn HostRuntimeTaskSchedulerHost>>,
    ) -> Self {
        Self { stateFlow: MutableStateFlow::new(HashMap::new()), holder, scheduler }
    }

    /// Only re-arm rejected drafts once another turn has actually started.
    pub(crate) fn turnStarted(&self, chat: &str) {
        self.stateFlow.update(|queues| {
            if let Some(queue) = queues.get_mut(chat) {
                if !queue.messages.is_empty() { queue.wasBlocked = true; }
            }
        });
    }

    /// Manual edits, legacy clients and automatic delivery compete for the same FIFO head.
    pub(super) fn claim(&self, chat: &str, submitting: bool) -> Option<PendingQueueMessageItem> {
        self.edit(chat, |queue| {
            if !queue.ready() { return None; }
            let item = queue.messages.remove(0);
            queue.wasBlocked = false;
            if submitting { queue.submitting = Some(item.id); }
            Some(item)
        })
    }

    /// Only enqueue and lifecycle notifications wake delivery. No polling or foreground timer.
    pub(crate) fn schedule(self: &Arc<Self>, chat: &str) {
        let Some(scheduler) = &self.scheduler else { return; };
        let runtime = self.holder.clone();
        let timer = scheduler.clone();
        if !self.stateFlow.value().get(chat).is_some_and(PendingChatQueueState::ready) { return; }
        let queues = self.clone();
        let chat = chat.to_owned();
        let scheduled = scheduler.scheduleHostRuntimeAsyncTask(
            "chat-pending-delivery",
            Box::new(move || Box::pin(async move {
                if let Err(error) = timer.waitForHostRuntimeDelay(250).await {
                    AppLogger::e("PendingChatDelivery", &error.to_string());
                    return;
                }
                let Some(holder) = runtime.upgrade() else { return; };
                let (item, mut operation) = {
                    let mut runtime = operit_host_api::tracked_lock!("chatRuntimeHolder", holder);
                    // A floating window and the main window share one queue, but may
                    // have different execution flows. Never overlap a sibling's work.
                    if runtime.cores.values().any(|core| {
                        let processing = &core.messageProcessingDelegate;
                        processing.isChatProcessing(&chat) || processing.summaryTaskForChat(&chat).is_some()
                    }) { return; }
                    let Some(slot) = queues.stateFlow.value().get(&chat).map(|q| q.slot.clone()) else { return; };
                    let Some(core) = runtime.cores.get_mut(&slot) else { return; };
                    if !Arc::ptr_eq(&core.pendingQueueStore, &queues) { return; }
                    let Some(item) = queues.claim(&chat, true) else { return; };
                    (item, core.captureOperation())
                };
                // Plugins may call back into the runtime. Release the holder before awaiting them.
                let committed = Arc::new(AtomicBool::new(false));
                let submission = async {
                    let options = ChatTurnOptions {
                        chatInputSubmitRequestedHandled: item.chatInputSubmitRequestedHandled,
                        ..ChatTurnOptions::default()
                    };
                    let mut starter = operation.captureUserMessageStarter(Some(chat.clone()), &options, None).await?;
                    starter.delegate.messageProcessingDelegate.queuedInputCommitted = Some(committed.clone());
                    starter.start(PromptFunctionType::CHAT, None, item.text.clone(), None, None, None,
                        item.attachments.clone(), item.replyToMessage.clone(), options, None).await
                }.await;
                let accepted = match submission {
                    Ok(ChatTurnSubmission::Pending(_)) => true,
                    Ok(ChatTurnSubmission::Handled(result)) => !matches!(result.outcome, MessageSendOutcome::Blocked { .. }),
                    Err(error) => {
                        AppLogger::e("PendingChatDelivery", &format!("Submission rejected for {chat}: {error}"));
                        operation.messageProcessingDelegate.showToastForChat(Some(chat.clone()), error);
                        committed.load(Ordering::Acquire)
                    }
                };
                queues.finishSubmission(&chat, &item, accepted);
            })),
        );
        if let Err(error) = scheduled {
            AppLogger::e("PendingChatDelivery", &format!("Could not schedule delivery: {error}"));
        }
    }

    fn finishSubmission(self: &Arc<Self>, chat: &str, item: &PendingQueueMessageItem, accepted: bool) {
        self.stateFlow.update(|queues| {
            let Some(queue) = queues.get_mut(chat) else { return; };
            if queue.submitting != Some(item.id) { return; }
            queue.submitting = None;
            if !accepted {
                queue.messages.insert(0, item.clone());
                queue.wasBlocked = false;
            } else if !queue.messages.is_empty() {
                queue.wasBlocked = true;
            }
        });
        // Includes plugin-consumed input and a fast reply that finished during admission.
        if accepted { self.schedule(chat); }
    }
}
