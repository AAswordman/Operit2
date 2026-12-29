//! Streaming delivery is not a persistence acknowledgement. The producer
//! commits a complete batch synchronously and admits the next request under
//! the same inbox lock used by guidance and foreground handoff.
use super::*;
use crate::chat::llmprovider::AIService::AiResponseStream;
use std::future::Future;

/// Foreground Moss passes the committed history *before* the new submission.
/// A finalizer may append a draft of that submission. Only a newly added
/// user slot may be rewritten or deduplicated, even for identical text.
pub(super) fn prior_users(scope: Option<MossScope>, input: &str, history: &[PromptTurn]) -> usize {
    if scope != Some(MossScope::Foreground) || input.is_empty() { return 0; }
    history.iter().filter(|turn| turn.kind == PromptTurnKind::USER).count()
}

pub(super) struct RequestGate {
    inbox: Option<ChatGuidanceInbox>,
    moss: bool,
}

impl RequestGate {
    pub(super) fn new(inbox: Option<ChatGuidanceInbox>, scope: Option<MossScope>) -> Self {
        Self { inbox, moss: scope == Some(MossScope::Foreground) }
    }

    fn blocked(&self, state: &ChatGuidanceInboxState) -> bool {
        !state.pending.is_empty() || (self.moss && state.detached)
    }

    pub(super) fn paused(&self) -> bool {
        self.inbox.as_ref().is_some_and(|inbox| {
            self.blocked(&inbox.state.lock().expect("chat guidance inbox mutex poisoned"))
        })
    }

    async fn wait(&self) {
        let Some(inbox) = &self.inbox else { return std::future::pending().await; };
        loop {
            let changed = inbox.changed.notified();
            tokio::pin!(changed);
            changed.as_mut().enable();
            if self.paused() { return; }
            changed.await;
        }
    }

    /// A checkpoint already exists. Preparation and lock acquisition are
    /// interruptible, but an admitted model request or tool batch is not
    /// interrupted by guidance. A ready preparation error must be retained.
    pub(super) async fn prepare<T>(
        &self, work: impl Future<Output = Result<T, AiServiceError>>,
    ) -> Result<Option<T>, AiServiceError> {
        if self.paused() { return Ok(None); }
        tokio::select! {
            biased;
            result = work => {
                let prepared = result?;
                Ok((!self.paused()).then_some(prepared))
            }
            _ = self.wait() => Ok(None),
        }
    }

    /// Linearization point for a physical request. The closure registers
    /// accounting synchronously. Never poll a future while holding this lock.
    pub(super) fn admit<T>(&self, start: impl FnOnce() -> T) -> Option<T> {
        let state = self.inbox.as_ref().map(|inbox|
            inbox.state.lock().expect("chat guidance inbox mutex poisoned"));
        if state.as_deref().is_some_and(|state| self.blocked(state)) { return None; }
        let started = start();
        drop(state);
        Some(started)
    }
}

/// Commit before sending a completion event to the consumer. A reader can
/// close the stream independently, so build the snapshot from the producer's
/// committed calls and the executor's actual ordered parts, not consumer state.
pub(super) fn publish_batch(
    stream: &SharedAiResponseStream, results: &[ToolResult], parts: &[MessagePart],
    owner: Option<&(dyn SendMessageCallbacks + Send + Sync)>, persistent: bool,
) -> Result<(), AiServiceError> {
    ensure_response_completed(stream)?;
    let mut snapshot = stream.current_parts();
    moss_completed_batch(&snapshot, results, parts)?;
    let mut ids = snapshot.iter().map(|part| part.partId.as_str()).collect::<BTreeSet<_>>();
    if parts.iter().any(|part| !ids.insert(part.partId.as_str())) {
        return Err(AiServiceError::RequestFailed("Duplicate Moss result part identity.".into()));
    }
    drop(ids);
    let first = snapshot.len();
    for part in parts {
        let mut result = part.clone();
        result.sequence = i32::try_from(snapshot.len()).map_err(|_| {
            AiServiceError::RequestFailed("Moss response contains too many parts.".into())
        })?;
        snapshot.push(result);
    }
    let persisted = match owner {
        Some(owner) => owner.on_moss_tool_boundary(&snapshot),
        None if persistent => Err("Missing persistent Moss foreground owner.".into()),
        None => Ok(()),
    }.map_err(AiServiceError::RequestFailed);
    if let Err(error) = &persisted {
        record_failure(stream, error);
    }
    // Preserve the actual completed operations even when the write failed.
    // Do not turn them into unfinished calls or allow a model to retry them.
    let published = snapshot.into_iter().skip(first)
        .all(|part| stream.try_emit(AiResponseEvent::Part(part)));
    persisted?;
    ensure_response_completed(stream)?;
    if !published { return Err(AiServiceError::RequestCancelled); }
    Ok(())
}

/// A late cancellation can suppress stale UI state, never the failure on
/// the producer's own stream. The collector must see it before close().
pub(super) fn record_failure(stream: &SharedAiResponseStream, error: &AiServiceError) {
    if stream.terminal_failure().is_none() {
        stream.set_terminal_failure(error.to_string());
    }
}

/// A cancelled collector is dropped by select!, possibly after the inner
/// producer has already set its terminal error and before collection returns.
pub(super) struct Response<'a> {
    pub(super) source: Box<dyn AiResponseStream>,
    pub(super) output: &'a SharedAiResponseStream,
}

impl Drop for Response<'_> {
    fn drop(&mut self) {
        if let Err(error) = ensure_response_completed(self.source.as_ref()) {
            record_failure(self.output, &error);
        }
    }
}

pub(super) struct StreamFailure {
    pub(super) invalid: bool,
    error: Option<AiServiceError>,
}

impl StreamFailure {
    pub(super) fn cancelled(&self) -> bool {
        matches!(self.error, Some(AiServiceError::RequestCancelled))
    }

    pub(super) fn failed(&self) -> bool {
        self.error.is_some() && !self.cancelled()
    }

    pub(super) fn check(self) -> Result<(), AiServiceError> {
        match self.error { Some(error) => Err(error), None => Ok(()) }
    }
}

pub(super) fn stream_failure(
    output: &SharedAiResponseStream, source: &dyn AiResponseStream, collection: Option<AiServiceError>,
) -> StreamFailure {
    let invalid = matches!(&collection, Some(AiServiceError::RequestFailed(_)));
    let error = match (collection, ensure_response_completed(source)) {
        (Some(AiServiceError::RequestCancelled) | None, Err(error)) => Some(error),
        (error, _) => error,
    };
    if let Some(error) = &error { record_failure(output, error); }
    StreamFailure { invalid, error }
}

#[cfg(test)]
#[path = "MossTurnBoundaryTests.rs"]
mod tests;
