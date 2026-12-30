use arc_swap::{ArcSwap, ArcSwapOption};
use crate::AppLogger::AppLogger;
use crate::OrderedCallbacks::OrderedCallbacks;
use crate::stream::HotStream::{
    mutable_shared_stream, JournalEdit, MutableSharedStreamImpl, SharedStream, StreamJournal,
};
use crate::stream::Stream::{CollectFuture, Stream};
use crate::stream::TextStreamRevisionTracker::TextStreamRevisionTracker;
use im::Vector;
use std::collections::BTreeMap;
use std::sync::Arc;
use std::task::Poll;

const REVISABLE_STREAM_LOG_TAG: &str = "RevisableTextStream";

#[derive(Debug, Clone, Eq, PartialEq)]
pub struct TextStreamEvent {
    pub event_type: TextStreamEventType,
    pub id: String,
}

#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum TextStreamEventType {
    Savepoint,
    Rollback,
}

/// Preserves the source order between response text and revision instructions.
#[derive(Debug, Clone, Eq, PartialEq)]
pub enum ResponseStreamItem {
    Chunk(String),
    Revision(TextStreamEvent),
}

#[derive(Clone, Debug)]
enum ResponseItemStream {
    Chunks,
    Ordered(Arc<OrderedResponse>),
}

/// Holds persistent chunks and the boundaries still eligible for rollback.
#[derive(Clone, Default)]
struct RenderedResponse {
    prefix: Arc<String>,
    chunks: Vector<Arc<str>>,
    bytes: usize,
    savepoints: BTreeMap<String, (usize, usize)>,
}

impl RenderedResponse {
    /// Builds the current display text from immutable chunks.
    fn content(&self) -> String {
        let mut content = String::with_capacity(self.prefix.len() + self.bytes);
        content.push_str(&self.prefix);
        for chunk in &self.chunks { content.push_str(chunk); }
        content
    }
}

type ProjectResponse = Box<dyn FnMut(()) + Send>;

struct OrderedResponse {
    journal: StreamJournal<ResponseStreamItem, RenderedResponse>,
    project: OrderedCallbacks<(), ProjectResponse>,
}

impl std::fmt::Debug for OrderedResponse {
    /// Reports the response journal without formatting callbacks.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        self.journal.fmt(formatter)
    }
}

impl OrderedResponse {
    /// Projects ordered values onto the legacy chunk and revision subscription channels.
    fn new(chunks: MutableSharedStreamImpl<String>, revisions: MutableSharedStreamImpl<TextStreamEvent>) -> Self {
        let journal = StreamJournal::new(RenderedResponse::default(), 0);
        let (_, _, mut tail) = journal.subscribe(false);
        let project: ProjectResponse = Box::new(move |()| {
            loop {
                match tail.try_recv() {
                    Poll::Ready(Some(ResponseStreamItem::Chunk(chunk))) => chunks.emit_live(chunk),
                    Poll::Ready(Some(ResponseStreamItem::Revision(event))) => revisions.emit(event),
                    Poll::Ready(None) => {
                        chunks.close();
                        revisions.close();
                        return;
                    }
                    Poll::Pending => return,
                }
            }
        });
        Self { journal, project: OrderedCallbacks::new(project) }
    }

    /// Commits a chunk or revision and makes it available to all projections in order.
    fn emit(&self, item: ResponseStreamItem) {
        let item = Arc::new(item);
        let (accepted, missing) = self.journal.update(|current, closed| {
            if closed { return ((false, false), None); }
            let mut next = current.clone();
            let missing = match item.as_ref() {
                ResponseStreamItem::Chunk(chunk) => {
                    // Empty chunks remain live events, but do not change the rendered boundary.
                    if !chunk.is_empty() {
                        next.bytes += chunk.len();
                        next.chunks.push_back(Arc::from(chunk.as_str()));
                    }
                    false
                }
                ResponseStreamItem::Revision(event) => match event.event_type {
                    TextStreamEventType::Savepoint => {
                        next.savepoints.insert(event.id.clone(), (next.bytes, next.chunks.len()));
                        false
                    }
                    TextStreamEventType::Rollback => {
                        if let Some(&(bytes, chunks)) = next.savepoints.get(&event.id) {
                            next.bytes = bytes;
                            next.chunks.truncate(chunks);
                            next.savepoints.retain(|_, (position, _)| *position <= bytes);
                            false
                        } else { true }
                    }
                },
            };
            ((true, missing), Some(JournalEdit { state: Some(Arc::new(next)), events: vec![item.clone()], ..Default::default() }))
        });
        if accepted { self.project.submit(()); }
        if missing {
            if let ResponseStreamItem::Revision(event) = item.as_ref() {
                AppLogger::w(REVISABLE_STREAM_LOG_TAG, &format!("shared text stream rollback skipped; savepoint {} is not active", event.id));
            }
        }
    }

    /// Closes the primary journal, then drains accepted values into the legacy observers.
    fn close(&self) {
        self.journal.close();
        self.project.submit(());
    }
}

impl Drop for OrderedResponse {
    /// Closes the legacy projections when their last owning wrapper is dropped.
    fn drop(&mut self) { self.close(); }
}

pub trait TextStreamEventCarrier {
    fn event_channel(&self) -> &MutableSharedStreamImpl<TextStreamEvent>;
}

/// Shares a terminal producer failure with a cold stream wrapper.
#[derive(Clone, Debug, Default)]
pub struct TerminalFailureState {
    value: Arc<ArcSwapOption<String>>,
}

impl TerminalFailureState {
    /// Creates an empty terminal failure state.
    pub fn new() -> Self {
        Self::default()
    }

    /// Records the error that ended the producer.
    pub fn set(&self, error: String) {
        self.value.store(Some(Arc::new(error)));
    }

    /// Returns the producer error retained by the wrapper.
    pub fn get(&self) -> Option<String> {
        self.value.load().as_deref().cloned()
    }
}

impl<T> TextStreamEventCarrier for Box<T>
where
    T: ?Sized + TextStreamEventCarrier,
{
    fn event_channel(&self) -> &MutableSharedStreamImpl<TextStreamEvent> {
        (**self).event_channel()
    }
}

pub trait RevisableTextStream: Stream<Item = String> + TextStreamEventCarrier {
    /// Returns the producer failure after collection, separately from normal channel closure.
    fn terminal_failure(&self) -> Option<String>;

    /// Collects response text and revision instructions in source order.
    fn collect_ordered<'a>(
        &'a mut self,
        collector: &'a mut dyn FnMut(ResponseStreamItem),
    ) -> CollectFuture<'a>;
}

/// Collects only accepted text and rejects a failed producer or an invalid revision sequence.
pub async fn collect_revised_text<S: RevisableTextStream + ?Sized>(stream: &mut S) -> Result<String, String> {
    collect_revised_text_observed(stream, || {}).await
}

/// Collects only accepted text and reports the first accepted chunk through `on_first_text`.
pub async fn collect_revised_text_observed<S: RevisableTextStream + ?Sized>(
    stream: &mut S,
    mut on_first_text: impl FnMut(),
) -> Result<String, String> {
    let mut tracker = TextStreamRevisionTracker::new("");
    let mut revisionError = None;
    let mut reported = false;
    stream.collect_ordered(&mut |item| match item {
        ResponseStreamItem::Chunk(chunk) => {
            if !reported && !chunk.is_empty() {
                reported = true;
                on_first_text();
            }
            tracker.append(&chunk);
        }
        ResponseStreamItem::Revision(event) => match event.event_type {
            TextStreamEventType::Savepoint => tracker.savepoint(&event.id),
            TextStreamEventType::Rollback => {
                if tracker.rollback(&event.id).is_none() {
                    revisionError = Some(format!("Response rollback savepoint is missing: {}", event.id));
                }
            }
        },
    }).await;
    if let Some(error) = stream.terminal_failure().or(revisionError) { return Err(error); }
    Ok(tracker.current_content().to_owned())
}

/// Exposes the retained prefix required to render a revisable text stream.
pub trait RenderableTextStream: RevisableTextStream {
    /// Returns the content that precedes the next streamed text segment.
    fn initial_render_content(&self) -> String;
}

impl<T> RevisableTextStream for Box<T>
where
    T: ?Sized + RevisableTextStream,
{
    /// Preserves the wrapped producer's terminal failure through trait-object erasure.
    fn terminal_failure(&self) -> Option<String> {
        (**self).terminal_failure()
    }

    /// Delegates ordered collection to the wrapped stream.
    fn collect_ordered<'a>(
        &'a mut self,
        collector: &'a mut dyn FnMut(ResponseStreamItem),
    ) -> CollectFuture<'a> {
        (**self).collect_ordered(collector)
    }
}

pub trait RevisableSharedTextStream: SharedStream<String> + RevisableTextStream {}

pub trait RevisableTextStreamLike: RevisableTextStream {}

impl<T> RevisableTextStreamLike for T where T: RevisableTextStream {}

#[derive(Clone, Debug)]
pub struct DelegatingRevisableTextStream<S>
where
    S: Stream<Item = String>,
{
    upstream: S,
    event_channel: MutableSharedStreamImpl<TextStreamEvent>,
    terminalFailure: TerminalFailureState,
}

impl<S> DelegatingRevisableTextStream<S>
where
    S: Stream<Item = String>,
{
    pub fn new(upstream: S, event_channel: MutableSharedStreamImpl<TextStreamEvent>) -> Self {
        Self::new_with_failure(upstream, event_channel, TerminalFailureState::new())
    }

    /// Creates a text stream wrapper with an externally writable terminal failure state.
    pub fn new_with_failure(
        upstream: S,
        event_channel: MutableSharedStreamImpl<TextStreamEvent>,
        terminalFailure: TerminalFailureState,
    ) -> Self {
        Self {
            upstream,
            event_channel,
            terminalFailure,
        }
    }
}

impl<S> Stream for DelegatingRevisableTextStream<S>
where
    S: Stream<Item = String>,
{
    type Item = String;

    fn is_locked(&self) -> bool {
        self.upstream.is_locked()
    }

    fn buffered_count(&self) -> usize {
        self.upstream.buffered_count()
    }

    fn lock(&mut self) {
        self.upstream.lock();
    }

    fn unlock(&mut self) {
        self.upstream.unlock();
    }

    fn clear_buffer(&mut self) {
        self.upstream.clear_buffer();
    }

    fn collect<'a>(&'a mut self, collector: &'a mut dyn FnMut(Self::Item)) -> CollectFuture<'a> {
        self.upstream.collect(collector)
    }
}

impl<S> TextStreamEventCarrier for DelegatingRevisableTextStream<S>
where
    S: Stream<Item = String>,
{
    fn event_channel(&self) -> &MutableSharedStreamImpl<TextStreamEvent> {
        &self.event_channel
    }
}

impl<S> RevisableTextStream for DelegatingRevisableTextStream<S>
where
    S: Stream<Item = String>,
{
    /// Reports no producer failure for an infallible text-only upstream.
    fn terminal_failure(&self) -> Option<String> {
        self.terminalFailure.get()
    }

    /// Collects the text-only source without synthesizing revision events.
    fn collect_ordered<'a>(
        &'a mut self,
        collector: &'a mut dyn FnMut(ResponseStreamItem),
    ) -> CollectFuture<'a> {
        Box::pin(async move {
            self.upstream
                .collect(&mut |chunk| collector(ResponseStreamItem::Chunk(chunk)))
                .await;
        })
    }
}

#[derive(Clone, Debug)]
pub struct DelegatingRevisableSharedTextStream {
    pub upstream: MutableSharedStreamImpl<String>,
    pub event_channel: MutableSharedStreamImpl<TextStreamEvent>,
    item_stream: ResponseItemStream,
    terminalFailure: TerminalFailureState,
    initialContent: Arc<ArcSwap<String>>,
}

impl DelegatingRevisableSharedTextStream {
    /// Creates a shared revisable text stream over independent text and revision channels.
    pub fn new(
        upstream: MutableSharedStreamImpl<String>,
        event_channel: MutableSharedStreamImpl<TextStreamEvent>,
    ) -> Self {
        Self::with_item_stream(upstream, event_channel, ResponseItemStream::Chunks)
    }

    /// Creates a shared response stream whose text and revisions have one order.
    pub fn new_ordered(
        upstream: MutableSharedStreamImpl<String>,
        event_channel: MutableSharedStreamImpl<TextStreamEvent>,
    ) -> Self {
        let ordered = OrderedResponse::new(upstream.clone(), event_channel.clone());
        Self::with_item_stream(upstream, event_channel, ResponseItemStream::Ordered(Arc::new(ordered)))
    }

    /// Creates a shared stream with one concrete ordered-item strategy.
    fn with_item_stream(
        upstream: MutableSharedStreamImpl<String>,
        event_channel: MutableSharedStreamImpl<TextStreamEvent>,
        item_stream: ResponseItemStream,
    ) -> Self {
        Self {
            upstream,
            event_channel,
            item_stream,
            terminalFailure: TerminalFailureState::new(),
            initialContent: Arc::new(ArcSwap::from_pointee(String::new())),
        }
    }

    /// Emits one response chunk to both legacy and ordered subscribers.
    pub fn emit_chunk(&self, chunk: String) {
        match &self.item_stream {
            ResponseItemStream::Ordered(ordered) => ordered.emit(ResponseStreamItem::Chunk(chunk)),
            ResponseItemStream::Chunks => self.upstream.emit(chunk),
        }
    }

    /// Emits one response revision to both legacy and ordered subscribers.
    pub fn emit_revision(&self, event: TextStreamEvent) {
        let ResponseItemStream::Ordered(ordered) = &self.item_stream else {
            panic!("revisable response stream must preserve item order");
        };
        ordered.emit(ResponseStreamItem::Revision(event));
    }

    /// Closes every response channel after draining its committed output.
    pub fn close(&self) {
        match &self.item_stream {
            ResponseItemStream::Ordered(ordered) => ordered.close(),
            ResponseItemStream::Chunks => {
                self.upstream.close();
                self.event_channel.close();
            }
        }
    }

    /// Records the terminal failure that stopped this shared text stream.
    pub fn set_terminal_failure(&self, error: String) {
        self.terminalFailure.set(error);
    }

    /// Returns the terminal failure recorded for this shared text stream.
    pub fn terminal_failure(&self) -> Option<String> {
        self.terminalFailure.get()
    }

    /// Returns a cloneable text-only stream for lifecycle subscribers.
    pub fn chunk_stream(&self) -> MutableSharedStreamImpl<String> {
        self.upstream.clone()
    }

    /// Stores the retained content that precedes newly emitted text chunks.
    pub fn set_initial_content(&self, content: String) {
        let prefix = Arc::new(content);
        match &self.item_stream {
            ResponseItemStream::Chunks => self.initialContent.store(prefix),
            ResponseItemStream::Ordered(ordered) => ordered.journal.update(|current, _| {
                let mut next = current.clone();
                next.prefix = prefix.clone();
                ((), Some(JournalEdit { state: Some(Arc::new(next)), ..Default::default() }))
            }),
        }
    }

    /// Returns the retained content that precedes newly emitted text chunks.
    pub fn initial_content(&self) -> String {
        match &self.item_stream {
            ResponseItemStream::Chunks => (**self.initialContent.load()).clone(),
            ResponseItemStream::Ordered(ordered) => (*ordered.journal.state().prefix).clone(),
        }
    }

    /// Returns the rendered text at one committed revision boundary.
    pub fn current_render_content(&self) -> String {
        match &self.item_stream {
            ResponseItemStream::Chunks => {
                let mut text = self.initial_content();
                for chunk in self.upstream.replay_cache() { text.push_str(&chunk); }
                text
            }
            ResponseItemStream::Ordered(ordered) => ordered.journal.state().content(),
        }
    }

}

impl Stream for DelegatingRevisableSharedTextStream {
    type Item = String;

    fn is_locked(&self) -> bool {
        self.upstream.is_locked()
    }

    fn buffered_count(&self) -> usize {
        self.upstream.buffered_count()
    }

    fn lock(&mut self) {
        self.upstream.lock();
    }

    fn unlock(&mut self) {
        self.upstream.unlock();
    }

    fn clear_buffer(&mut self) {
        self.upstream.clear_buffer();
    }

    fn collect<'a>(&'a mut self, collector: &'a mut dyn FnMut(Self::Item)) -> CollectFuture<'a> {
        self.upstream.collect(collector)
    }
}

impl SharedStream<String> for DelegatingRevisableSharedTextStream {
    fn subscription_count(&self) -> usize {
        self.upstream.subscription_count()
    }

    fn replay_cache(&self) -> Vec<String> {
        self.upstream.replay_cache()
    }
}

impl TextStreamEventCarrier for DelegatingRevisableSharedTextStream {
    fn event_channel(&self) -> &MutableSharedStreamImpl<TextStreamEvent> {
        &self.event_channel
    }
}

impl RevisableTextStream for DelegatingRevisableSharedTextStream {
    /// Exposes the recorded producer failure to provider-stream consumers.
    fn terminal_failure(&self) -> Option<String> {
        DelegatingRevisableSharedTextStream::terminal_failure(self)
    }

    /// Captures the rendered state and its savepoints at the live subscription boundary.
    fn collect_ordered<'a>(
        &'a mut self,
        collector: &'a mut dyn FnMut(ResponseStreamItem),
    ) -> CollectFuture<'a> {
        let orderedItems = match &self.item_stream {
            ResponseItemStream::Chunks => {
                let initialContent = self.initial_content();
                return Box::pin(async move {
                    if !initialContent.is_empty() { collector(ResponseStreamItem::Chunk(initialContent)); }
                    self.upstream.collect(&mut |chunk| collector(ResponseStreamItem::Chunk(chunk))).await;
                });
            }
            ResponseItemStream::Ordered(items) => items,
        };
        let (state, _, mut tail) = orderedItems.journal.subscribe(false);
        let snapshot = state.content();
        let initialLen = state.prefix.len();
        let mut savepoints: Vec<_> = state.savepoints.iter().map(|(id, (position, _))| (id.clone(), *position)).collect();
        savepoints.sort_by_key(|(_, position)| *position);
        Box::pin(async move {
            let mut cursor = 0usize;
            for (id, position) in savepoints.drain(..) {
                let split = (initialLen + position).min(snapshot.len());
                if split > cursor {
                    collector(ResponseStreamItem::Chunk(snapshot[cursor..split].to_string()));
                    cursor = split;
                }
                collector(ResponseStreamItem::Revision(TextStreamEvent {
                    event_type: TextStreamEventType::Savepoint,
                    id,
                }));
            }
            if cursor < snapshot.len() {
                collector(ResponseStreamItem::Chunk(snapshot[cursor..].to_string()));
            }
            while let Some(item) = tail.recv().await {
                collector(item);
            }
        })
    }
}

impl RenderableTextStream for DelegatingRevisableSharedTextStream {
    /// Returns the retained prefix required to render this response segment.
    fn initial_render_content(&self) -> String {
        self.initial_content()
    }
}

impl RevisableSharedTextStream for DelegatingRevisableSharedTextStream {}

pub fn with_event_channel<S>(
    stream: S,
    event_channel: MutableSharedStreamImpl<TextStreamEvent>,
) -> DelegatingRevisableTextStream<S>
where
    S: Stream<Item = String>,
{
    DelegatingRevisableTextStream::new(stream, event_channel)
}

/// Wraps a cold stream while exposing a producer failure state to consumers.
pub fn with_event_channel_and_failure<S>(
    stream: S,
    event_channel: MutableSharedStreamImpl<TextStreamEvent>,
    terminalFailure: TerminalFailureState,
) -> DelegatingRevisableTextStream<S>
where
    S: Stream<Item = String>,
{
    DelegatingRevisableTextStream::new_with_failure(stream, event_channel, terminalFailure)
}

/// Carries a cold producer's text and revisions through one ordered collection boundary.
pub struct OrderedRevisableTextStream<S> {
    upstream: S,
    events: MutableSharedStreamImpl<TextStreamEvent>,
    failure: TerminalFailureState,
}

impl<S: Stream<Item = ResponseStreamItem>> Stream for OrderedRevisableTextStream<S> {
    type Item = String;

    /// Reports whether the producer is buffering response items.
    fn is_locked(&self) -> bool { self.upstream.is_locked() }

    /// Counts buffered text and revision items.
    fn buffered_count(&self) -> usize { self.upstream.buffered_count() }

    /// Buffers text and revisions together without changing their order.
    fn lock(&mut self) { self.upstream.lock(); }

    /// Releases the producer's collection buffer.
    fn unlock(&mut self) { self.upstream.unlock(); }

    /// Clears buffered items through their owning producer.
    fn clear_buffer(&mut self) { self.upstream.clear_buffer(); }

    /// Projects text for legacy collectors without changing ordered collection.
    fn collect<'a>(&'a mut self, collector: &'a mut dyn FnMut(String)) -> CollectFuture<'a> {
        Box::pin(async move {
            self.upstream.collect(&mut |item| {
                if let ResponseStreamItem::Chunk(chunk) = item { collector(chunk); }
            }).await;
        })
    }
}

impl<S: Stream<Item = ResponseStreamItem>> TextStreamEventCarrier for OrderedRevisableTextStream<S> {
    /// Exposes the producer's revision channel to legacy subscribers.
    fn event_channel(&self) -> &MutableSharedStreamImpl<TextStreamEvent> { &self.events }
}

impl<S: Stream<Item = ResponseStreamItem>> RevisableTextStream for OrderedRevisableTextStream<S> {
    /// Preserves producer failures separately from successful stream closure.
    fn terminal_failure(&self) -> Option<String> { self.failure.get() }

    /// Delivers text and revision instructions through the same collector in source order.
    fn collect_ordered<'a>(&'a mut self, collector: &'a mut dyn FnMut(ResponseStreamItem)) -> CollectFuture<'a> {
        self.upstream.collect(collector)
    }
}

/// Wraps an ordered cold producer without discarding retry savepoints or rollbacks.
pub fn with_ordered_event_channel_and_failure<S: Stream<Item = ResponseStreamItem>>(
    upstream: S,
    events: MutableSharedStreamImpl<TextStreamEvent>,
    failure: TerminalFailureState,
) -> OrderedRevisableTextStream<S> {
    OrderedRevisableTextStream { upstream, events, failure }
}

pub fn with_event_channel_shared(
    stream: MutableSharedStreamImpl<String>,
    event_channel: MutableSharedStreamImpl<TextStreamEvent>,
) -> DelegatingRevisableSharedTextStream {
    DelegatingRevisableSharedTextStream::new(stream, event_channel)
}

pub fn empty_revisable_event_channel() -> MutableSharedStreamImpl<TextStreamEvent> {
    mutable_shared_stream(usize::MAX)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use super::*;

    /// Verifies retained render content is shared by every stream clone.
    #[test]
    fn retained_render_content_is_shared() {
        let stream = DelegatingRevisableSharedTextStream::new_ordered(
            mutable_shared_stream(usize::MAX),
            mutable_shared_stream(usize::MAX),
        );
        let clone = stream.clone();

        stream.set_initial_content("persisted prefix".to_string());

        assert_eq!(clone.initial_render_content(), "persisted prefix");
    }

    /// Verifies the render snapshot tracks emitted chunks and ordered revisions.
    #[test]
    fn current_render_content_tracks_chunks_and_revisions() {
        let stream = DelegatingRevisableSharedTextStream::new_ordered(
            mutable_shared_stream(usize::MAX),
            mutable_shared_stream(usize::MAX),
        );

        stream.set_initial_content("prefix ".to_string());
        stream.emit_chunk("first ".to_string());
        stream.emit_revision(TextStreamEvent {
            event_type: TextStreamEventType::Savepoint,
            id: "retry".to_string(),
        });
        stream.emit_chunk("discarded".to_string());
        stream.emit_revision(TextStreamEvent {
            event_type: TextStreamEventType::Rollback,
            id: "retry".to_string(),
        });
        stream.emit_chunk("second".to_string());

        assert_eq!(stream.current_render_content(), "prefix first second");
    }

    /// Preserves the failure and partial text through shared clones and trait-object erasure.
    #[tokio::test]
    async fn boxed_stream_retains_terminal_failure_after_collection() {
        let stream = DelegatingRevisableSharedTextStream::new_ordered(
            mutable_shared_stream(usize::MAX), mutable_shared_stream(usize::MAX),
        );
        let producer = stream.clone();
        let mut response: Box<dyn RevisableTextStreamLike> = Box::new(stream);
        producer.emit_chunk("partial response".to_string());
        producer.set_terminal_failure("original transport error".to_string());
        producer.close();
        let mut items = Vec::new();
        response.collect_ordered(&mut |item| items.push(item)).await;
        assert_eq!(items, vec![ResponseStreamItem::Chunk("partial response".to_string())]);
        assert_eq!(RevisableTextStream::terminal_failure(&response), Some("original transport error".to_string()));
    }

    /// Distinguishes successful empty completion from a producer failure.
    #[tokio::test]
    async fn successful_empty_stream_has_no_terminal_failure() {
        let mut stream = DelegatingRevisableSharedTextStream::new_ordered(
            mutable_shared_stream(usize::MAX), mutable_shared_stream(usize::MAX),
        );
        stream.close();
        let mut items = Vec::new();
        stream.collect_ordered(&mut |item| items.push(item)).await;
        assert!(items.is_empty());
        assert_eq!(RevisableTextStream::terminal_failure(&stream), None);
    }

    /// Replays savepoints recorded before subscription together with the rolled-back snapshot.
    #[tokio::test]
    async fn late_subscriber_replays_active_savepoints() {
        let stream = DelegatingRevisableSharedTextStream::new_ordered(
            mutable_shared_stream(usize::MAX), mutable_shared_stream(usize::MAX),
        );
        stream.emit_revision(TextStreamEvent {
            event_type: TextStreamEventType::Savepoint,
            id: "retry".to_string(),
        });
        stream.emit_chunk("attempt one".to_string());
        stream.emit_revision(TextStreamEvent {
            event_type: TextStreamEventType::Rollback,
            id: "retry".to_string(),
        });
        stream.emit_chunk("attempt two".to_string());
        stream.close();

        let mut consumer = stream.clone();
        let mut items = Vec::new();
        consumer.collect_ordered(&mut |item| items.push(item)).await;

        assert_eq!(
            items,
            vec![
                ResponseStreamItem::Revision(TextStreamEvent {
                    event_type: TextStreamEventType::Savepoint,
                    id: "retry".to_string(),
                }),
                ResponseStreamItem::Chunk("attempt two".to_string()),
            ]
        );
    }

    /// Reproduces the retry rollback race: a savepoint emitted before subscription is
    /// replayed, so a later rollback truncates the partial attempt instead of panicking.
    #[tokio::test]
    async fn late_subscriber_resolves_rollback_from_replayed_savepoint() {
        let stream = DelegatingRevisableSharedTextStream::new_ordered(
            mutable_shared_stream(usize::MAX), mutable_shared_stream(usize::MAX),
        );
        stream.emit_revision(TextStreamEvent {
            event_type: TextStreamEventType::Savepoint,
            id: "retry".to_string(),
        });
        let producer = stream.clone();
        let mut consumer = stream.clone();
        let tracker = Arc::new(Mutex::new(TextStreamRevisionTracker::new("")));
        let workerTracker = tracker.clone();
        let collection = async move {
            let mut content = String::new();
            consumer
                .collect_ordered(&mut |item| match item {
                    ResponseStreamItem::Chunk(chunk) => {
                        workerTracker
                            .lock()
                            .expect("tracker mutex poisoned")
                            .append(&chunk);
                        content.push_str(&chunk);
                    }
                    ResponseStreamItem::Revision(event) => match event.event_type {
                        TextStreamEventType::Savepoint => workerTracker
                            .lock()
                            .expect("tracker mutex poisoned")
                            .savepoint(&event.id),
                        TextStreamEventType::Rollback => {
                            if let Some(rolled) = workerTracker
                                .lock()
                                .expect("tracker mutex poisoned")
                                .rollback(&event.id)
                            {
                                content = rolled.to_owned();
                            }
                        }
                    },
                })
                .await;
        };
        let production = async {
            tokio::task::yield_now().await;
            producer.emit_chunk("discarded attempt".to_string());
            producer.emit_revision(TextStreamEvent {
                event_type: TextStreamEventType::Rollback,
                id: "retry".to_string(),
            });
            producer.emit_chunk("final answer".to_string());
            producer.close();
        };
        tokio::join!(collection, production);
        assert_eq!(
            tracker
                .lock()
                .expect("tracker mutex poisoned")
                .current_content(),
            "final answer"
        );
    }

    /// Orders replayed savepoints by content position rather than by savepoint id.
    #[tokio::test]
    async fn replay_orders_savepoints_by_position() {
        let stream = DelegatingRevisableSharedTextStream::new_ordered(
            mutable_shared_stream(usize::MAX), mutable_shared_stream(usize::MAX),
        );
        stream.emit_chunk("abc".to_string());
        stream.emit_revision(TextStreamEvent {
            event_type: TextStreamEventType::Savepoint,
            id: "b".to_string(),
        });
        stream.emit_chunk("def".to_string());
        stream.emit_revision(TextStreamEvent {
            event_type: TextStreamEventType::Savepoint,
            id: "a".to_string(),
        });
        stream.close();

        let mut consumer = stream.clone();
        let mut items = Vec::new();
        consumer.collect_ordered(&mut |item| items.push(item)).await;

        assert_eq!(
            items,
            vec![
                ResponseStreamItem::Chunk("abc".to_string()),
                ResponseStreamItem::Revision(TextStreamEvent {
                    event_type: TextStreamEventType::Savepoint,
                    id: "b".to_string(),
                }),
                ResponseStreamItem::Chunk("def".to_string()),
                ResponseStreamItem::Revision(TextStreamEvent {
                    event_type: TextStreamEventType::Savepoint,
                    id: "a".to_string(),
                }),
            ]
        );
    }

    /// A legacy observer can publish revisions and close during a chunk notification.
    #[tokio::test]
    async fn legacy_waker_can_reenter_revisions_and_close() {
        use std::future::Future;
        use std::task::{Context, Wake, Waker};

        struct Revise(DelegatingRevisableSharedTextStream);
        impl Wake for Revise {
            /// Rolls back a nested attempt and closes after the accepted chunk.
            fn wake(self: Arc<Self>) {
                self.0.emit_revision(TextStreamEvent { event_type: TextStreamEventType::Savepoint, id: "retry".into() });
                self.0.emit_chunk("discarded".into());
                self.0.emit_revision(TextStreamEvent { event_type: TextStreamEventType::Rollback, id: "retry".into() });
                self.0.emit_chunk("accepted".into());
                self.0.close();
            }
        }

        let mut stream = DelegatingRevisableSharedTextStream::new_ordered(
            mutable_shared_stream(usize::MAX), mutable_shared_stream(usize::MAX),
        );
        let mut chunks = stream.chunk_stream().listen_tail();
        let mut revisions = stream.event_channel.listen_tail();
        let waker = Waker::from(Arc::new(Revise(stream.clone())));
        let mut waiting = Box::pin(chunks.recv());
        assert!(waiting.as_mut().poll(&mut Context::from_waker(&waker)).is_pending());
        drop(waiting);
        stream.emit_chunk("prefix ".into());
        assert_eq!(chunks.recv().await.as_deref(), Some("prefix "));
        assert_eq!(chunks.recv().await.as_deref(), Some("discarded"));
        assert_eq!(chunks.recv().await.as_deref(), Some("accepted"));
        assert_eq!(chunks.recv().await, None);
        assert_eq!(revisions.recv().await.unwrap().event_type, TextStreamEventType::Savepoint);
        assert_eq!(revisions.recv().await.unwrap().event_type, TextStreamEventType::Rollback);
        assert_eq!(revisions.recv().await, None);
        assert_eq!(collect_revised_text(&mut stream).await.unwrap(), "prefix accepted");
    }

}
