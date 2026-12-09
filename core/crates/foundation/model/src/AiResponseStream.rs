use std::collections::HashMap;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, Mutex};

use operit_util::stream::HotStream::{mutable_shared_stream, MutableSharedStreamImpl};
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
}

/// Reduces the same events for provider rounds, persistence and presentation.
#[derive(Clone, Debug)]
pub struct AiResponseState {
    parts: Vec<MessagePart>,
    checkpoints: HashMap<String, (u64, Vec<MessagePart>)>,
    checkpointSequence: u64,
    committedParts: usize,
}

impl Default for AiResponseState {
    /// Starts with the canonical empty Markdown part required by persisted message revisions.
    fn default() -> Self {
        Self {
            parts: vec![MessagePart::markdown("part-0".into(), 0, String::new())],
            checkpoints: HashMap::new(),
            checkpointSequence: 0,
            committedParts: 0,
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
                    .insert(id.clone(), (self.checkpointSequence, self.parts.clone()));
            }
            AiResponseEvent::Restore(id) => {
                let (sequence, parts) = self
                    .checkpoints
                    .get(id)
                    .ok_or_else(|| format!("Response checkpoint is missing: {id}"))?
                    .clone();
                self.parts = parts;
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

/// Provider output contract shared by streaming and buffered implementations.
pub trait AiResponseStream: Stream<Item = AiResponseEvent> {
    /// Returns the terminal producer failure independently from normal channel closure.
    fn terminal_failure(&self) -> Option<String>;
}

impl<T: AiResponseStream + ?Sized> AiResponseStream for Box<T> {
    /// Preserves terminal errors through trait-object erasure.
    fn terminal_failure(&self) -> Option<String> {
        (**self).terminal_failure()
    }
}

/// A single replayable event channel owns both message updates and revision instructions.
#[derive(Clone, Debug)]
pub struct SharedAiResponseStream {
    events: MutableSharedStreamImpl<AiResponseEvent>,
    state: Arc<Mutex<AiResponseState>>,
    failure: TerminalFailureState,
    closed: Arc<AtomicBool>,
}

impl Default for SharedAiResponseStream {
    /// Creates an empty event stream with exact ordered replay for late subscribers.
    fn default() -> Self {
        Self {
            events: mutable_shared_stream(usize::MAX),
            state: Default::default(),
            failure: TerminalFailureState::new(),
            closed: Arc::new(AtomicBool::new(false)),
        }
    }
}

impl SharedAiResponseStream {
    /// Creates an empty semantic response stream.
    pub fn new() -> Self {
        Self::default()
    }

    /// Applies and publishes an update while preserving producer order across subscribers.
    pub fn emit(&self, event: AiResponseEvent) {
        self.try_emit(event);
    }

    /// Rejects updates after closure without modifying the finalized semantic snapshot.
    pub fn try_emit(&self, event: AiResponseEvent) -> bool {
        let mut state = self.state.lock().expect("response state mutex poisoned");
        if self.closed.load(Ordering::Acquire) {
            return false;
        }
        if let Err(error) = state.apply(&event) {
            self.failure.set(error);
            self.closed.store(true, Ordering::Release);
            self.events.close();
            return false;
        }
        self.events.try_emit(event)
    }

    /// Returns a structured snapshot without serialization or reparsing.
    pub fn current_parts(&self) -> Vec<MessagePart> {
        self.state
            .lock()
            .expect("response state mutex poisoned")
            .parts
            .clone()
    }

    /// Ends event delivery after success, failure or cancellation.
    pub fn close(&self) {
        let _state = self.state.lock().expect("response state mutex poisoned");
        self.closed.store(true, Ordering::Release);
        self.events.close();
    }

    /// Records the producer failure so incomplete content cannot be committed as success.
    pub fn set_terminal_failure(&self, error: String) {
        self.failure.set(error);
    }

    /// Returns the retained producer failure.
    pub fn terminal_failure(&self) -> Option<String> {
        self.failure.get()
    }
}

impl Stream for SharedAiResponseStream {
    type Item = AiResponseEvent;
    /// Replays and observes the same single ordered semantic channel.
    fn collect<'a>(
        &'a mut self,
        collector: &'a mut dyn FnMut(AiResponseEvent),
    ) -> CollectFuture<'a> {
        self.events.collect(collector)
    }
}

impl AiResponseStream for SharedAiResponseStream {
    /// Reports a producer failure to every consumer.
    fn terminal_failure(&self) -> Option<String> {
        self.failure.get()
    }
}

/// Owns a cold semantic producer and its failure state.
pub struct ColdAiResponseStream<S> {
    source: S,
    failure: TerminalFailureState,
}

impl<S: Stream<Item = AiResponseEvent>> ColdAiResponseStream<S> {
    /// Wraps a single semantic producer without creating parallel text or revision channels.
    pub fn new(source: S, failure: TerminalFailureState) -> Self {
        Self { source, failure }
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
}
