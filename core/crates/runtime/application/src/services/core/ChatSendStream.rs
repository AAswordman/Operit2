//! Bounded, latest-state semantic observation of one owner-authenticated native send.
use std::collections::BTreeMap;
use std::task::Poll;
use std::sync::Arc;

use operit_model::ChatTurnOptions::ChatOutputObserver;
use operit_model::MessagePart::MessagePart;
use operit_plugin_sdk::js_sdk::chat::{ChatMessagePart, ChatSendEvent};
use operit_plugin_sdk::js_sdk::results::MessageSendResultData;
use operit_plugin_sdk::js_sdk::{JsAsyncIterable, JsAsyncIterator, JsFuture, JsHostError};
use arc_swap::ArcSwap;
use futures_util::task::AtomicWaker;
use tokio::sync::Mutex;

use crate::services::core::updateSnapshot;

/// Caps all retained semantic snapshots for this send; an overflow rejects observation explicitly.
const MAX_CHAT_SNAPSHOT_BYTES: usize = 8 * 1024 * 1024;

/// Retains only the latest snapshot of each real assistant message and one terminal outcome.
#[derive(Clone, Debug, Default)]
struct ObservationState {
    revision: u64,
    snapshots: BTreeMap<i64, (Arc<ChatSendEvent>, usize)>,
    terminal: Option<Result<MessageSendResultData, String>>,
    error: Option<String>,
    closed: bool,
}

/// Receives native semantic snapshots without coupling generation to plugin consumption speed.
#[derive(Debug)]
pub(crate) struct ChatSendObservation {
    chatId: String,
    state: ArcSwap<ObservationState>,
    cursorWaker: AtomicWaker,
}

impl ChatSendObservation {
    /// Creates one bounded latest-state mailbox and its single-consumer iterator.
    pub fn create(chatId: String) -> (Arc<Self>, JsAsyncIterable<ChatSendEvent>) {
        let observation = Arc::new(Self { chatId, state: ArcSwap::default(), cursorWaker: AtomicWaker::new() });
        let iterator = Arc::new(ChatSendIterator {
            observation: observation.clone(),
            cursor: Arc::new(Mutex::new(ObservationCursor { seenRevision: 0, finished: false })),
        });
        (observation, iterator)
    }

    /// Publishes the real terminal result only after native finalization and lease release.
    pub fn finish(&self, result: Result<MessageSendResultData, String>) {
        updateSnapshot(&self.state, |state| { state.terminal = Some(result.clone()); });
        self.cursorWaker.wake();
    }

    /// Disposes only observation, releases retained snapshots, and wakes a pending pull.
    fn detach(&self) {
        updateSnapshot(&self.state, |state| { state.closed = true; state.snapshots.clear(); });
        self.cursorWaker.wake();
    }
}

impl ChatOutputObserver for ChatSendObservation {
    /// Publishes an atomic replacement, including rollback removals, from the existing native parser.
    fn snapshot(&self, messageTimestamp: i64, parts: &[MessagePart]) {
        if self.state.load().closed { return; }
        let size = parts.iter().fold(256usize, |size, part| {
            size.saturating_add(serde_json::to_vec(part).expect("message part serializes").len())
        });
        // Bound memory before copying user-controlled model output into the observation mailbox.
        if size > MAX_CHAT_SNAPSHOT_BYTES { self.failed("Chat semantic observation exceeded its 8 MiB snapshot limit".to_string()); return; }
        let parts = parts.iter().map(ChatMessagePart::from).collect::<Vec<_>>();
        updateSnapshot(&self.state, |state| {
            if state.closed || state.error.is_some() { return; }
            let total = state.snapshots.iter().filter(|(timestamp, _)| **timestamp != messageTimestamp)
                .fold(size, |bytes, (_, (_, retained))| bytes.saturating_add(*retained));
            if total > MAX_CHAT_SNAPSHOT_BYTES { state.error = Some("Chat semantic observation exceeded its 8 MiB snapshot limit".to_string()); return; }
            state.revision += 1;
            state.snapshots.insert(messageTimestamp, (Arc::new(ChatSendEvent::Part {
                chatId: self.chatId.clone(), messageTimestamp, revision: state.revision, parts: parts.clone(),
            }), size));
        });
        self.cursorWaker.wake();
    }

    /// Preserves an observation failure without cancelling or changing the accepted native execution.
    fn failed(&self, error: String) {
        updateSnapshot(&self.state, |state| { state.error = Some(error.clone()); });
        self.cursorWaker.wake();
    }
}

/// Serializes pulls and remembers the exact delivered semantic revision and terminal boundary.
struct ObservationCursor {
    seenRevision: u64,
    finished: bool,
}

/// Releases a pending pull's waker before the next pull acquires the cursor.
struct ObservationWakeRegistration<'a>(&'a AtomicWaker);

impl Drop for ObservationWakeRegistration<'_> {
    /// Removes a waker retained by either a completed or a cancelled pull.
    fn drop(&mut self) { self.0.take(); }
}

/// Exposes one pull-based view whose disposal has no model-cancellation authority.
struct ChatSendIterator {
    observation: Arc<ChatSendObservation>,
    cursor: Arc<Mutex<ObservationCursor>>,
}

impl JsAsyncIterator<ChatSendEvent> for ChatSendIterator {
    /// Delivers pending authoritative snapshots before the finalized receipt, then ends exactly once.
    fn next(&self) -> JsFuture<Option<ChatSendEvent>> {
        let cursor = self.cursor.clone();
        let observation = self.observation.clone();
        Box::pin(async move {
            let mut cursor = cursor.lock().await;
            let _registration = ObservationWakeRegistration(&observation.cursorWaker);
            std::future::poll_fn(|cx| {
                if cursor.finished { return Poll::Ready(Ok(None)); }
                observation.cursorWaker.register(cx.waker());
                let state = observation.state.load();
                if state.closed { cursor.finished = true; return Poll::Ready(Ok(None)); }
                if let Some(error) = &state.error {
                    cursor.finished = true;
                    return Poll::Ready(Err(JsHostError::new(error.clone())));
                }
                let pending = state.snapshots.values().filter_map(|(event, _)| match event.as_ref() {
                    ChatSendEvent::Part { revision, .. } if *revision > cursor.seenRevision => Some((*revision, event.as_ref())),
                    _ => None,
                }).min_by_key(|(revision, _)| *revision);
                let result = if let Some((revision, event)) = pending {
                    cursor.seenRevision = revision;
                    Ok(Some(event.clone()))
                } else if let Some(result) = &state.terminal {
                    cursor.finished = true;
                    result.clone().map(|result| Some(ChatSendEvent::Completed { result })).map_err(JsHostError::new)
                } else {
                    return Poll::Pending;
                };
                Poll::Ready(result)
            }).await
        })
    }

    /// Wakes pending pulls and releases observation without requesting cancellation.
    fn close(&self) -> JsFuture<()> {
        self.observation.detach();
        Box::pin(async { Ok(()) })
    }
}

impl Drop for ChatSendIterator {
    /// Releases observations abandoned by engine teardown while native cleanup remains host-owned.
    fn drop(&mut self) { self.observation.detach(); }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_plugin_sdk::js_sdk::chat::ChatMessagePartKind;
    use operit_plugin_sdk::js_sdk::results::{JsOptional, MessageSendOutcome, MessageSendStatus};

    /// Builds a terminal receipt solely for deterministic mailbox tests, not a live host execution.
    fn receipt() -> MessageSendResultData {
        MessageSendResultData { chatId: "chat".to_string(), message: "input".to_string(), aiResponse: JsOptional::Null,
            receivedAt: JsOptional::Null, sentAt: 1, outcome: MessageSendOutcome::NotPersisted { status: MessageSendStatus::Completed } }
    }

    /// Coalesces unconsumed revisions and preserves an explicit rollback's complete semantic replacement.
    #[tokio::test]
    async fn delivers_latest_semantic_replacement_before_terminal_receipt() {
        let (observation, stream) = ChatSendObservation::create("chat".to_string());
        observation.snapshot(10, &[MessagePart::markdown("part".to_string(), 0, "discarded".to_string())]);
        observation.snapshot(10, &[MessagePart::thinking("part".to_string(), 0, "retained".to_string())]);
        observation.finish(Ok(receipt()));
        match stream.next().await.unwrap().unwrap() {
            ChatSendEvent::Part { revision, parts, .. } => {
                assert_eq!(revision, 2); assert_eq!(parts.len(), 1);
                assert_eq!(parts[0].kind, ChatMessagePartKind::Thinking); assert_eq!(parts[0].content, "retained");
            }
            _ => panic!("Expected the latest parsed semantic snapshot"),
        }
        assert!(matches!(stream.next().await.unwrap(), Some(ChatSendEvent::Completed { .. })));
        assert!(stream.next().await.unwrap().is_none());
    }

    /// Retains the final snapshot of each physical assistant message without an append-only chunk queue.
    #[tokio::test]
    async fn preserves_each_real_assistant_message() {
        let (observation, stream) = ChatSendObservation::create("chat".to_string());
        observation.snapshot(10, &[MessagePart::markdown("part".to_string(), 0, "first".to_string())]);
        observation.snapshot(20, &[MessagePart::markdown("part".to_string(), 0, "second".to_string())]);
        observation.finish(Ok(receipt()));
        assert!(matches!(stream.next().await.unwrap(), Some(ChatSendEvent::Part { messageTimestamp: 10, .. })));
        assert!(matches!(stream.next().await.unwrap(), Some(ChatSendEvent::Part { messageTimestamp: 20, .. })));
        assert!(matches!(stream.next().await.unwrap(), Some(ChatSendEvent::Completed { .. })));
    }

    /// Detaches and wakes a pending pull without holding any cancellation authority.
    #[tokio::test]
    async fn disposal_ends_pending_observation() {
        let (observation, stream) = ChatSendObservation::create("chat".to_string());
        let pending = tokio::spawn(stream.next());
        stream.close().await.unwrap();
        assert!(pending.await.unwrap().unwrap().is_none());
        observation.finish(Ok(receipt()));
        assert!(stream.next().await.unwrap().is_none());
    }

    /// Rejects oversized semantic state explicitly while retaining the separate actual terminal outcome.
    #[tokio::test]
    async fn rejects_snapshot_overflow_without_fabricating_a_part() {
        let (observation, stream) = ChatSendObservation::create("chat".to_string());
        observation.snapshot(10, &[MessagePart::markdown("part".to_string(), 0, "x".repeat(MAX_CHAT_SNAPSHOT_BYTES))]);
        observation.finish(Ok(receipt()));
        assert!(stream.next().await.unwrap_err().message.ends_with("8 MiB snapshot limit"));
        assert!(observation.state.load().snapshots.is_empty());
        assert!(observation.state.load().terminal.is_some());
    }
}
