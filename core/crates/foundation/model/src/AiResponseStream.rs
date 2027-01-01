use std::collections::HashMap;
use std::sync::{Arc, Mutex, Weak};

use operit_util::stream::HotStream::{JournalEdit, SharedStreamTail, StreamJournal};
pub use operit_util::stream::RevisableTextStream::{
    TerminalFailureState, TextStreamEvent, TextStreamEventType,
};
use operit_util::stream::Stream::{CollectFuture, Stream};
use serde::{Deserialize, Serialize};

use crate::MessagePart::{MessagePart, MessagePartKind};

/// One ordered semantic update; text is always data and never implicitly reclassified.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(tag = "type", content = "data", rename_all = "snake_case")]
pub enum AiResponseEvent {
    #[serde(rename = "part")]
    Part(MessagePart),
    #[serde(rename = "text")]
    Text {
        kind: MessagePartKind,
        text: String,
    },
    #[serde(rename = "text_delta")]
    TextDelta {
        partId: String,
        kind: MessagePartKind,
        text: String,
    },
    #[serde(rename = "checkpoint")]
    Checkpoint(String),
    #[serde(rename = "restore")]
    Restore(String),
    #[serde(rename = "round_committed")]
    RoundCommitted,
    /// Records producer time for the current part, independently of observers.
    #[serde(rename = "timing")]
    Timing { partId: String, atMs: i64, completed: bool },
}

/// Reduces the same events for provider rounds, persistence and presentation.
#[derive(Clone, Debug)]
pub struct AiResponseState {
    parts: Vec<MessagePart>,
    checkpoints: HashMap<String, (u64, Arc<Vec<MessagePart>>)>,
    checkpointSequence: u64,
    committedParts: usize,
    timedParts: HashMap<String, i64>,
    completion: Option<(String, i64)>,
}

impl Default for AiResponseState {
    /// Starts with the canonical empty Markdown part required by persisted message revisions.
    fn default() -> Self {
        Self {
            parts: vec![MessagePart::markdown("part-0".into(), 0, String::new())],
            checkpoints: HashMap::new(),
            checkpointSequence: 0,
            committedParts: 0,
            timedParts: HashMap::new(),
            completion: None,
        }
    }
}

impl AiResponseState {
    /// Returns the canonical ordered parts, including received incomplete parts.
    pub fn parts(&self) -> &[MessagePart] {
        &self.parts
    }

    /// Applies one update, rejecting invalid lifecycle transitions and missing checkpoints.
    pub fn apply(&mut self, event: &AiResponseEvent) -> Result<(), String> {
        match event {
            AiResponseEvent::Text { kind, text } => {
                if !matches!(kind, MessagePartKind::Markdown | MessagePartKind::Thinking) {
                    return Err("Text events require a text part".into());
                }
                if let Some(part) = self.parts.last_mut().filter(|part| {
                    part.kind == *kind && part.sequence as usize >= self.committedParts
                }) {
                    part.content.push_str(text);
                } else {
                    let sequence = self.parts.len() as i32;
                    self.parts.push(MessagePart::new(
                        format!("part-{sequence}"),
                        sequence,
                        kind.clone(),
                        text.clone(),
                    ));
                }
            }
            AiResponseEvent::Part(part) => {
                let mut accepted = part.clone();
                if accepted.kind == MessagePartKind::ToolCall && !accepted.isValidatedToolCall() { accepted.incomplete = true; }
                if accepted.kind == MessagePartKind::ToolResult && accepted.toolCallId.as_ref().is_none_or(|id| id.is_empty()) { accepted.incomplete = true; }
                let part = &accepted;
                if let Some(existing) = self
                    .parts
                    .iter_mut()
                    .find(|entry| entry.partId == part.partId)
                {
                    if existing.kind != part.kind {
                        return Err("Message part kind changed".into());
                    }
                    if (existing.sequence as usize) < self.committedParts {
                        return Err("A committed message part cannot change".into());
                    }
                    if matches!(
                        existing.kind,
                        MessagePartKind::Markdown | MessagePartKind::Thinking
                    ) && !part.content.starts_with(&existing.content)
                    {
                        return Err("Text changed outside a restore boundary".into());
                    }
                    if existing.kind == MessagePartKind::ToolCall
                        && !existing.incomplete
                        && (part.incomplete
                            || existing.arguments != part.arguments
                            || existing.toolCallId != part.toolCallId
                            || existing.toolName != part.toolName)
                    {
                        return Err("A completed tool call cannot change".into());
                    }
                    let sequence = existing.sequence;
                    *existing = part.clone();
                    existing.sequence = sequence;
                } else {
                    let mut part = part.clone();
                    part.sequence = self.parts.len() as i32;
                    self.parts.push(part);
                }
            }
            AiResponseEvent::TextDelta { partId, kind, text } => {
                if !matches!(kind, MessagePartKind::Markdown | MessagePartKind::Thinking | MessagePartKind::ToolCall) {
                    return Err("Deltas require text or an existing incomplete tool call".into());
                }
                if let Some(existing) = self.parts.iter_mut().find(|entry| entry.partId == *partId)
                {
                    if existing.kind != *kind {
                        return Err("Message part kind changed".into());
                    }
                    if *kind == MessagePartKind::ToolCall && !existing.incomplete {
                        return Err("Completed tool arguments cannot change".into());
                    }
                    if (existing.sequence as usize) < self.committedParts {
                        return Err("A committed text part cannot change".into());
                    }
                    existing.content.push_str(text);
                } else {
                    if *kind == MessagePartKind::ToolCall {
                        return Err("Argument deltas require an announced tool call".into());
                    }
                    self.parts.push(MessagePart::new(
                        partId.clone(),
                        self.parts.len() as i32,
                        kind.clone(),
                        text.clone(),
                    ));
                }
            }
            AiResponseEvent::Checkpoint(id) => {
                self.checkpointSequence += 1;
                self.checkpoints
                    .insert(id.clone(), (self.checkpointSequence, Arc::new(self.parts.clone())));
            }
            AiResponseEvent::Restore(id) => {
                let (sequence, parts) = self
                    .checkpoints
                    .get(id)
                    .ok_or_else(|| format!("Response checkpoint is missing: {id}"))?
                    .clone();
                self.parts = (*parts).clone();
                self.timedParts.retain(|id, _| self.parts.iter().any(|part| part.partId == *id));
                self.checkpoints.retain(|_, (saved, _)| *saved <= sequence);
            }
            AiResponseEvent::RoundCommitted => {
                if self
                    .parts
                    .iter()
                    .any(|part| part.kind == MessagePartKind::ToolCall && part.incomplete)
                {
                    return Err("A response round contains incomplete tool calls".into());
                }
                self.committedParts = self.parts.len();
                self.checkpoints.clear();
            }
            AiResponseEvent::Timing { partId, atMs, completed } => {
                if *completed { self.completion = Some((partId.clone(), *atMs)); }
                else { self.timedParts.insert(partId.clone(), *atMs); }
            }
        }
        Ok(())
    }
}

impl AiResponseEvent {
    /// Distinguishes model output from protocol metadata and retry instructions.
    pub fn has_model_output(&self) -> bool {
        match self {
            Self::Text { text, .. } | Self::TextDelta { text, .. } => !text.is_empty(),
            Self::Part(part) => !part.content.is_empty() || part.kind == MessagePartKind::ToolCall,
            _ => false,
        }
    }

    /// Counts received payload bytes for diagnostic progress only.
    pub fn payload_bytes(&self) -> usize {
        match self {
            Self::Text { text, .. } | Self::TextDelta { text, .. } => text.len(),
            Self::Part(part) => part.content.len(),
            _ => 0,
        }
    }
    /// Creates a literal assistant text update.
    pub fn text(text: impl Into<String>) -> Self {
        Self::Text {
            kind: MessagePartKind::Markdown,
            text: text.into(),
        }
    }

    /// Creates a reasoning update whose contents cannot introduce protocol boundaries.
    pub fn thinking(text: impl Into<String>) -> Self {
        Self::Text {
            kind: MessagePartKind::Thinking,
            text: text.into(),
        }
    }

    /// Converts the existing retry instruction into the single semantic event channel.
    pub fn revision(event: TextStreamEvent) -> Self {
        match event.event_type {
            TextStreamEventType::Savepoint => Self::Checkpoint(event.id),
            TextStreamEventType::Rollback => Self::Restore(event.id),
        }
    }
}

/// Tracks background response production independently of the consumer.
#[derive(Clone)]
pub struct ResponseProducerLifetime {
    guards: Weak<ProducerGuards>,
}

type ProducerGuards = Mutex<Option<Vec<Arc<dyn Send + Sync>>>>;

impl std::fmt::Debug for ResponseProducerLifetime {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ResponseProducerLifetime").finish_non_exhaustive()
    }
}

impl ResponseProducerLifetime {
    /// Retains a resource until the producer closes or all publishers disappear.
    /// Adapters hold only a weak reference and cannot keep an abandoned producer alive.
    pub fn retain(&self, guard: Arc<dyn Send + Sync>) {
        if let Some(state) = self.guards.upgrade() {
            if let Some(guards) = state.lock().unwrap().as_mut() {
                guards.push(guard);
            }
        }
    }
}

/// Provider output contract shared by streaming and buffered implementations.
pub trait AiResponseStream: Stream<Item = AiResponseEvent> {
    /// Returns the terminal producer failure independently from normal channel closure.
    fn terminal_failure(&self) -> Option<String>;

    /// A background producer may outlive its consumer; cold streams return None.
    fn producer_lifetime(&self) -> Option<ResponseProducerLifetime> { None }
}

impl<T: AiResponseStream + ?Sized> AiResponseStream for Box<T> {
    /// Preserves terminal errors through trait-object erasure.
    fn terminal_failure(&self) -> Option<String> {
        (**self).terminal_failure()
    }

    fn producer_lifetime(&self) -> Option<ResponseProducerLifetime> {
        (**self).producer_lifetime()
    }
}

/// A single replayable event channel owns both message updates and revision instructions.
#[derive(Clone, Debug)]
pub struct SharedAiResponseStream {
    events: StreamJournal<AiResponseEvent, SharedResponseState>,
    timed: bool,
    lifetime: ProducerLifetimeOwner,
}

#[derive(Clone)]
struct ProducerLifetimeOwner(Arc<ProducerGuards>);

impl std::fmt::Debug for ProducerLifetimeOwner {
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("ProducerLifetimeOwner").finish_non_exhaustive()
    }
}

impl ProducerLifetimeOwner {
    fn new() -> Self {
        Self(Arc::new(Mutex::new(Some(Vec::new()))))
    }

    fn finish(&self) {
        let guards = self.0.lock().unwrap().take();
        drop(guards);
    }

    fn handle(&self) -> ResponseProducerLifetime {
        ResponseProducerLifetime { guards: Arc::downgrade(&self.0) }
    }
}

#[derive(Clone, Debug, Default)]
struct SharedResponseState {
    response: AiResponseState,
    failure: Option<String>,
}

impl Default for SharedAiResponseStream {
    /// Creates an empty event stream with exact ordered replay for late subscribers.
    fn default() -> Self {
        Self {
            events: StreamJournal::new(SharedResponseState::default(), usize::MAX),
            timed: false,
            lifetime: ProducerLifetimeOwner::new(),
        }
    }
}

impl SharedAiResponseStream {
    /// Creates an empty semantic response stream.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records timing only at the owning reply stream, spanning all provider rounds and tools.
    pub fn timed() -> Self {
        Self { timed: true, ..Self::default() }
    }

    /// Applies and publishes an update while preserving producer order across subscribers.
    pub fn emit(&self, event: AiResponseEvent) {
        self.try_emit(event);
    }

    /// Rejects updates after closure without modifying the finalized semantic snapshot.
    pub fn try_emit(&self, event: AiResponseEvent) -> bool {
        let atMs = self.timed.then(operit_host_api::TimeUtils::currentTimeMillis);
        let event = Arc::new(event);
        self.events.update(|current, closed| {
            if closed { return (false, None); }
            let mut next = current.clone();
            let state = &mut next.response;
            if let Err(error) = state.apply(&event) {
                next.failure = Some(error);
                return (false, Some(Self::finish(next, atMs)));
            }
            let mut events = vec![event.clone()];
            if let Some(atMs) = atMs.filter(|_| event.has_model_output()) {
                let partId = match event.as_ref() {
                    AiResponseEvent::Part(part) => Some(part.partId.as_str()),
                    AiResponseEvent::TextDelta { partId, .. } => Some(partId.as_str()),
                    _ => state.parts.last().map(|part| part.partId.as_str()),
                };
                if let Some(partId) = partId.filter(|id| !state.timedParts.contains_key(*id)) {
                    let partId = partId.to_owned();
                    state.timedParts.insert(partId.clone(), atMs);
                    events.push(Arc::new(AiResponseEvent::Timing { partId, atMs, completed: false }));
                }
            }
            (true, Some(JournalEdit { state: Some(Arc::new(next)), events, retain: true, close: false }))
        })
    }

    /// Commits the completion mark together with closure.
    fn finish(mut next: SharedResponseState, atMs: Option<i64>) -> JournalEdit<AiResponseEvent, SharedResponseState> {
        let mut events = Vec::new();
        if let (Some(atMs), Some(part)) = (atMs, next.response.parts.last()) {
            let partId = part.partId.clone();
            next.response.completion = Some((partId.clone(), atMs));
            events.push(Arc::new(AiResponseEvent::Timing { partId, atMs, completed: true }));
        }
        JournalEdit { state: Some(Arc::new(next)), events, retain: true, close: true }
    }

    /// Subscribes at the snapshot boundary and reconstructs only still-restorable revisions.
    pub fn presentation(&self) -> (Vec<AiResponseEvent>, SharedStreamTail<AiResponseEvent>) {
        use AiResponseEvent::*;
        let (snapshot, _, tail) = self.events.subscribe(false);
        let state = &snapshot.response;
        let mut events = Vec::new();
        let mut previous = &state.parts[..state.committedParts];
        events.extend(previous.iter().cloned().map(Part));
        if !previous.is_empty() { events.push(RoundCommitted); }
        let mut checkpoints: Vec<_> = state.checkpoints.iter().collect();
        checkpoints.sort_by_key(|(_, (sequence, _))| *sequence);
        let revisions = checkpoints.into_iter().map(|(id, (_, parts))| (Some(id), parts.as_ref()));
        for (checkpoint, parts) in revisions.chain(std::iter::once((None, &state.parts))) {
            for (index, part) in parts.iter().enumerate().skip(state.committedParts) {
                if previous.get(index) != Some(part) { events.push(Part(part.clone())); }
            }
            if let Some(id) = checkpoint { events.push(Checkpoint(id.clone())); }
            previous = parts;
        }
        for part in &state.parts {
            if let Some(&atMs) = state.timedParts.get(&part.partId) {
                events.push(Timing { partId: part.partId.clone(), atMs, completed: false });
            }
        }
        if let Some((partId, atMs)) = &state.completion {
            events.push(Timing { partId: partId.clone(), atMs: *atMs, completed: true });
        }
        (events, tail)
    }

    /// Returns a structured snapshot without serialization or reparsing.
    pub fn current_parts(&self) -> Vec<MessagePart> {
        self.events.state().response.parts.clone()
    }

    /// Ends event delivery after success, failure or cancellation.
    pub fn close(&self) {
        let atMs = self.timed.then(operit_host_api::TimeUtils::currentTimeMillis);
        self.events.update(|current, closed| ((), (!closed).then(|| Self::finish(current.clone(), atMs))));
        self.lifetime.finish();
    }

    /// Records the producer failure so incomplete content cannot be committed as success.
    pub fn set_terminal_failure(&self, error: String) {
        self.events.update(|current, _| {
            let mut next = current.clone();
            next.failure = Some(error.clone());
            ((), Some(JournalEdit { state: Some(Arc::new(next)), ..Default::default() }))
        });
    }

    /// Returns the retained producer failure.
    pub fn terminal_failure(&self) -> Option<String> {
        self.events.state().failure.clone()
    }

}

impl Stream for SharedAiResponseStream {
    type Item = AiResponseEvent;
    /// Replays and observes the same single ordered semantic channel.
    fn collect<'a>(
        &'a mut self,
        collector: &'a mut dyn FnMut(AiResponseEvent),
    ) -> CollectFuture<'a> {
        Box::pin(async move {
            let (_, history, mut tail) = self.events.subscribe(true);
            for event in history { collector(event); }
            while let Some(event) = tail.recv().await { collector(event); }
        })
    }
}

impl AiResponseStream for SharedAiResponseStream {
    /// Reports a producer failure to every consumer.
    fn terminal_failure(&self) -> Option<String> {
        SharedAiResponseStream::terminal_failure(self)
    }

    fn producer_lifetime(&self) -> Option<ResponseProducerLifetime> {
        Some(self.lifetime.handle())
    }
}

/// Owns a cold semantic producer and its failure state.
pub struct ColdAiResponseStream<S> {
    source: S,
    failure: TerminalFailureState,
    upstream_lifetime: Option<ResponseProducerLifetime>,
}

impl<S: Stream<Item = AiResponseEvent>> ColdAiResponseStream<S> {
    /// Wraps a single semantic producer without creating parallel text or revision channels.
    pub fn new(source: S, failure: TerminalFailureState) -> Self {
        Self { source, failure, upstream_lifetime: None }
    }

    /// Preserves a wrapped background producer's lifecycle through a cold adapter.
    pub fn with_upstream_lifetime(mut self, lifetime: Option<ResponseProducerLifetime>) -> Self {
        self.upstream_lifetime = lifetime;
        self
    }
}

impl<S: Stream<Item = AiResponseEvent>> Stream for ColdAiResponseStream<S> {
    type Item = AiResponseEvent;
    /// Delegates ordered semantic collection to the producer.
    fn collect<'a>(
        &'a mut self,
        collector: &'a mut dyn FnMut(AiResponseEvent),
    ) -> CollectFuture<'a> {
        self.source.collect(collector)
    }
}

impl<S: Stream<Item = AiResponseEvent>> AiResponseStream for ColdAiResponseStream<S> {
    /// Preserves terminal failures from the cold producer.
    fn terminal_failure(&self) -> Option<String> {
        self.failure.get()
    }

    fn producer_lifetime(&self) -> Option<ResponseProducerLifetime> {
        self.upstream_lifetime.clone()
    }
}

/// Collects accepted semantic output, rejecting failed producers and invalid revisions.
pub async fn collect_response_parts(
    mut stream: Box<dyn AiResponseStream>,
) -> Result<Vec<MessagePart>, String> {
    let mut state = AiResponseState::default();
    let mut error = None;
    stream
        .collect(&mut |event| {
            if error.is_none() {
                error = state.apply(&event).err();
            }
        })
        .await;
    if let Some(error) = stream.terminal_failure().or(error) {
        return Err(error);
    }
    if state
        .parts
        .iter()
        .any(|part| part.kind == MessagePartKind::ToolCall && part.incomplete)
    {
        return Err("Provider output contains an incomplete tool call".into());
    }
    Ok(state.parts)
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps timing in stream replay only; persisted parts and their JSON contain no timing state.
    #[test]
    fn timing_never_enters_message_snapshots() {
        let stream = SharedAiResponseStream::timed();
        stream.emit(AiResponseEvent::thinking("plan"));
        stream.emit(AiResponseEvent::Checkpoint("retry".into()));
        stream.emit(AiResponseEvent::text("discarded"));
        stream.emit(AiResponseEvent::Restore("retry".into()));
        stream.emit(AiResponseEvent::RoundCommitted);
        stream.close();
        let mut replayed = AiResponseState::default();
        for event in stream.events.replay() { replayed.apply(&event).unwrap(); }
        assert_eq!(replayed.parts(), stream.current_parts());
        assert!(replayed.parts().iter().all(|part| part.attributes.is_empty()));
        let restored: Vec<MessagePart> = serde_json::from_str(&serde_json::to_string(replayed.parts()).unwrap()).unwrap();
        assert_eq!(restored, stream.current_parts());
        assert!(stream.events.replay().iter().any(|event| matches!(event, AiResponseEvent::Timing { completed: true, .. })));
        let completed = stream.current_parts();
        stream.close();
        assert!(!stream.try_emit(AiResponseEvent::text("late")));
        assert_eq!(stream.current_parts(), completed);
    }

    /// Allows argument progress only on an announced incomplete call, preserving rollback and completion boundaries.
    #[test]
    fn argument_deltas_cannot_create_or_mutate_completed_calls() {
        let mut state = AiResponseState::default();
        let delta = AiResponseEvent::TextDelta { partId: "call".into(), kind: MessagePartKind::ToolCall, text: "{\"n\":1}".into() };
        assert!(state.apply(&delta).is_err());
        let mut call = MessagePart::new("call".into(), 0, MessagePartKind::ToolCall, String::new());
        call.incomplete = true;
        state.apply(&AiResponseEvent::Part(call)).unwrap();
        state.apply(&delta).unwrap();
        state.apply(&AiResponseEvent::Checkpoint("saved".into())).unwrap();
        state.apply(&delta).unwrap();
        state.apply(&AiResponseEvent::Restore("saved".into())).unwrap();
        assert_eq!(state.parts().last().unwrap().content, "{\"n\":1}");
        let call = MessagePart::nativeToolCall("call".into(), "id".into(), "tool".into(), Default::default());
        state.apply(&AiResponseEvent::Part(call)).unwrap();
        assert!(state.apply(&delta).is_err());
    }

    /// Replays the same semantic state whether the consumer attaches during publication or afterward.
    #[test]
    fn concurrent_presentation_matches_closed_state() {
        use std::future::Future;
        use std::sync::Barrier;
        use std::task::{Context, Poll, Waker};

        let stream = SharedAiResponseStream::new();
        let barrier = Barrier::new(3);
        let (history, mut tail) = std::thread::scope(|scope| {
            for text in ["a", "b"] {
                let stream = &stream;
                let barrier = &barrier;
                scope.spawn(move || {
                    barrier.wait();
                    for _ in 0..64 { assert!(stream.try_emit(AiResponseEvent::text(text))); }
                });
            }
            barrier.wait();
            stream.presentation()
        });
        stream.close();
        let mut state = AiResponseState::default();
        for event in history { state.apply(&event).unwrap(); }
        loop {
            let mut recv = std::pin::pin!(tail.recv());
            match recv.as_mut().poll(&mut Context::from_waker(Waker::noop())) {
                Poll::Ready(Some(event)) => state.apply(&event).unwrap(),
                Poll::Ready(None) => break,
                Poll::Pending => panic!("closed response has a pending tail"),
            }
        }
        assert_eq!(state.parts(), stream.current_parts());
        assert_eq!(state.parts()[0].content.len(), 128);
    }

}
