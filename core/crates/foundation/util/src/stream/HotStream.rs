use std::sync::Arc;
pub use super::StreamJournal::SharedStreamTail;
#[doc(hidden)]
pub use super::StreamJournal::{JournalEdit, StreamJournal};

use crate::AppLogger::AppLogger;

const STREAM_DISPATCH_LOG_TAG: &str = "StreamDispatch";

use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;

use crate::stream::Stream::{CollectFuture, Stream};

/// Stream that can have multiple collectors and optional replayed items.
pub trait SharedStream<T>: Stream<Item = T>
where
    T: Clone,
{
    /// Returns the number of active collectors currently subscribed.
    fn subscription_count(&self) -> usize;

    /// Returns the items retained for replay to new collectors.
    fn replay_cache(&self) -> Vec<T>;
}

/// Mutable shared stream whose producer can emit items.
pub trait MutableSharedStream<T>: SharedStream<T>
where
    T: Clone,
{
    /// Emits one item to active collectors and stores it in replay when configured.
    fn emit(&mut self, value: T);

    /// Attempts to emit one item, returning false when the stream is closed.
    fn try_emit(&mut self, value: T) -> bool;

    /// Clears retained replay items without closing the stream.
    fn reset_replay_cache(&mut self);
}

/// Shared stream with a current value.
pub trait StateStream<T>: SharedStream<T>
where
    T: Clone,
{
    /// Returns the latest value.
    fn value(&self) -> T;
}

/// Mutable state stream.
pub trait MutableStateStream<T>: StateStream<T> + MutableSharedStream<T>
where
    T: Clone + PartialEq,
{
    /// Replaces the latest value and emits it when it changed.
    fn set_value(&mut self, value: T);

    /// Replaces the latest value only when it currently equals `expect`.
    fn compare_and_set(&mut self, expect: T, update: T) -> bool;
}

/// Controls when a shared stream starts collecting from its upstream source.
#[derive(Debug, Clone, Copy, Eq, PartialEq)]
pub enum StreamStart {
    /// Start upstream collection immediately.
    Eagerly,
    /// Start upstream collection when the runtime explicitly decides to do so.
    Lazily,
}

/// A shared stream with optional retained replay and an explicit close boundary.
#[derive(Debug, Clone)]
pub struct MutableSharedStreamImpl<T> {
    journal: StreamJournal<T, ()>,
}

impl<T: Clone + Send + Sync + 'static> MutableSharedStreamImpl<T> {
    /// Creates a shared stream retaining at most `replay` emitted items.
    pub fn new(replay: usize) -> Self {
        Self {
            journal: StreamJournal::new((), replay),
        }
    }

    /// Closes the producer while allowing active collectors to drain accepted events.
    pub fn close(&self) {
        self.journal.close();
    }

    /// Emits a value to active collectors and retains it for subsequent replay.
    pub fn emit(&self, value: T) {
        self.try_emit(value);
    }

    /// Emits a value only to collectors already attached.
    pub fn emit_live(&self, value: T) {
        self.publish(value, false);
    }

    /// Attaches to subsequent values at the current publication boundary.
    pub fn listen_tail(&self) -> SharedStreamTail<T> {
        self.journal.subscribe(false).2
    }

    /// Publishes a value unless the stream is closed.
    pub fn try_emit(&self, value: T) -> bool {
        self.publish(value, true)
    }

    /// Selects whether a live event is retained in the replay history.
    fn publish(&self, value: T, retain: bool) -> bool {
        let value = Arc::new(value);
        self.journal.update(|(), closed| {
            (
                !closed,
                (!closed).then(|| JournalEdit {
                    events: vec![value.clone()],
                    retain,
                    ..Default::default()
                }),
            )
        })
    }

    /// Clears retention without notifying collectors.
    pub fn reset_replay_cache(&self) {
        self.journal.reset_replay();
    }

    /// Returns retained values in stream order.
    pub fn replay_cache(&self) -> Vec<T> {
        self.journal.replay()
    }

    /// Returns the number of collectors attached to the open producer.
    pub fn subscription_count(&self) -> usize {
        self.journal.subscription_count()
    }
}

impl<T: Clone + Send + Sync + 'static> Stream for MutableSharedStreamImpl<T> {
    type Item = T;

    /// Collects replay first and then drains the live continuation.
    fn collect<'a>(&'a mut self, collector: &'a mut dyn FnMut(T)) -> CollectFuture<'a> {
        Box::pin(async move {
            let (_, history, mut tail) = self.journal.subscribe(true);
            for value in history {
                collector(value);
            }
            while let Some(value) = tail.recv().await {
                collector(value);
            }
        })
    }
}

impl<T: Clone + Send + Sync + 'static> SharedStream<T> for MutableSharedStreamImpl<T> {
    /// Counts the current subscriptions.
    fn subscription_count(&self) -> usize {
        self.subscription_count()
    }

    /// Reads the replay buffer.
    fn replay_cache(&self) -> Vec<T> {
        self.replay_cache()
    }
}

impl<T: Clone + Send + Sync + 'static> MutableSharedStream<T> for MutableSharedStreamImpl<T> {
    /// Publishes a retained value.
    fn emit(&mut self, value: T) {
        Self::emit(self, value);
    }

    /// Attempts to publish a retained value.
    fn try_emit(&mut self, value: T) -> bool {
        Self::try_emit(self, value)
    }

    /// Clears retention for later subscribers.
    fn reset_replay_cache(&mut self) {
        Self::reset_replay_cache(self);
    }
}

/// A stream whose current value and publication order share a single commit boundary.
#[derive(Debug, Clone)]
pub struct MutableStateStreamImpl<T> {
    journal: StreamJournal<T, T>,
}

impl<T: Clone + Send + Sync + 'static> MutableStateStreamImpl<T> {
    /// Creates a state stream with an initially retained value.
    pub fn new(initial_value: T) -> Self {
        let journal = StreamJournal::new(initial_value, 1);
        let initial_value = journal.state();
        journal.update(|_, _| {
            (
                (),
                Some(JournalEdit {
                    events: vec![initial_value.clone()],
                    retain: true,
                    ..Default::default()
                }),
            )
        });
        Self { journal }
    }

    /// Updates the current value and publishes it at the same sequence point.
    fn publish(&self, value: T, accept: impl Fn(&T) -> bool) -> bool {
        let value = Arc::new(value);
        self.journal.update(|current, closed| {
            let accepted = !closed && accept(current);
            (
                accepted,
                accepted.then(|| JournalEdit {
                    state: Some(value.clone()),
                    events: vec![value.clone()],
                    retain: true,
                    ..Default::default()
                }),
            )
        })
    }
}

impl<T: Clone + Send + Sync + 'static> Stream for MutableStateStreamImpl<T> {
    type Item = T;

    /// Delivers the initial snapshot and ordered subsequent values.
    fn collect<'a>(&'a mut self, collector: &'a mut dyn FnMut(T)) -> CollectFuture<'a> {
        Box::pin(async move {
            let (_, history, mut tail) = self.journal.subscribe(true);
            for value in history {
                collector(value);
            }
            while let Some(value) = tail.recv().await {
                collector(value);
            }
        })
    }
}

impl<T: Clone + Send + Sync + 'static> SharedStream<T> for MutableStateStreamImpl<T> {
    /// Counts the current subscriptions.
    fn subscription_count(&self) -> usize {
        self.journal.subscription_count()
    }

    /// Reads the retained value as replay.
    fn replay_cache(&self) -> Vec<T> {
        self.journal.replay()
    }
}

impl<T: Clone + Send + Sync + 'static> MutableSharedStream<T> for MutableStateStreamImpl<T> {
    /// Publishes a new current value.
    fn emit(&mut self, value: T) {
        self.publish(value, |_| true);
    }

    /// Attempts to publish a new current value.
    fn try_emit(&mut self, value: T) -> bool {
        self.publish(value, |_| true)
    }

    /// Preserves the current value for future collectors.
    fn reset_replay_cache(&mut self) {}
}

impl<T: Clone + Send + Sync + 'static> StateStream<T> for MutableStateStreamImpl<T> {
    /// Returns the most recently committed value.
    fn value(&self) -> T {
        (*self.journal.state()).clone()
    }
}

impl<T: Clone + PartialEq + Send + Sync + 'static> MutableStateStream<T>
    for MutableStateStreamImpl<T>
{
    /// Publishes a new current value.
    fn set_value(&mut self, value: T) {
        self.emit(value);
    }

    /// Replaces and publishes only at the commit where the expected value matches.
    fn compare_and_set(&mut self, expect: T, update: T) -> bool {
        self.publish(update, |current| current == &expect)
    }
}

/// Creates a shared stream with the requested replay capacity.
pub fn mutable_shared_stream<T>(replay: usize) -> MutableSharedStreamImpl<T>
where
    T: Clone + Send + Sync + 'static,
{
    MutableSharedStreamImpl::new(replay)
}

/// Creates a state stream with a retained initial value.
pub fn mutable_state_stream<T>(initial_value: T) -> MutableStateStreamImpl<T>
where
    T: Clone + Send + Sync + 'static,
{
    MutableStateStreamImpl::new(initial_value)
}

/// Schedules an upstream source into a shared stream.
pub fn share<S>(stream: S, replay: usize, started: StreamStart) -> MutableSharedStreamImpl<S::Item>
where
    S: Stream + Send + 'static,
    S::Item: Clone + Send + Sync + 'static,
{
    let shared = MutableSharedStreamImpl::new(replay);
    scheduleSharedStreamCollection(stream, shared.clone(), started);
    shared
}

/// Schedules an upstream source into a state stream.
pub fn state<S>(
    stream: S,
    initial_value: S::Item,
    started: StreamStart,
) -> MutableStateStreamImpl<S::Item>
where
    S: Stream + Send + 'static,
    S::Item: Clone + PartialEq + Send + Sync + 'static,
{
    let state_stream = MutableStateStreamImpl::new(initial_value);
    scheduleStateStreamCollection(stream, state_stream.clone(), started);
    state_stream
}

/// Schedules collection into a shared stream through the configured host task scheduler.
fn scheduleSharedStreamCollection<S>(
    source: S,
    shared: MutableSharedStreamImpl<S::Item>,
    started: StreamStart,
) where
    S: Stream + Send + 'static,
    S::Item: Clone + Send + Sync + 'static,
{
    let retryShared = shared.clone();
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask(
            "operit-shared-stream-collection",
            Box::new(move || {
                Box::pin(async move {
                    if matches!(started, StreamStart::Lazily)
                        && retryShared.subscription_count() == 0
                    {
                        AppLogger::v_with_level(
                            STREAM_DISPATCH_LOG_TAG,
                            "shared stream collection deferred until a subscriber is attached",
                            crate::AppLogger::VERBOSE_LEVEL_4,
                        );
                        scheduleSharedStreamCollectionAfterDelay(source, retryShared, started);
                        return;
                    }
                    AppLogger::v_with_level(
                        STREAM_DISPATCH_LOG_TAG,
                        &format!(
                            "shared stream collection started subscribers={}",
                            retryShared.subscription_count()
                        ),
                        crate::AppLogger::VERBOSE_LEVEL_4,
                    );
                    let mut stream = source;
                    {
                        let target = retryShared.clone();
                        stream.collect(&mut move |value| target.emit(value)).await;
                    }
                    retryShared.close();
                    AppLogger::v_with_level(
                        STREAM_DISPATCH_LOG_TAG,
                        "shared stream collection completed",
                        crate::AppLogger::VERBOSE_LEVEL_4,
                    );
                })
            }),
        )
        .expect("shared stream collection task must be scheduled");
}

/// Re-enqueues lazy shared-stream collection after a host-owned short delay.
fn scheduleSharedStreamCollectionAfterDelay<S>(
    source: S,
    shared: MutableSharedStreamImpl<S::Item>,
    started: StreamStart,
) where
    S: Stream + Send + 'static,
    S::Item: Clone + Send + Sync + 'static,
{
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleDelayedHostRuntimeTask(
            "operit-shared-stream-lazy-collection",
            10,
            Box::new(move || scheduleSharedStreamCollection(source, shared, started)),
        )
        .expect("lazy shared stream collection task must be scheduled");
}

/// Schedules collection into a state stream through the configured host task scheduler.
fn scheduleStateStreamCollection<S>(
    source: S,
    stateStream: MutableStateStreamImpl<S::Item>,
    started: StreamStart,
) where
    S: Stream + Send + 'static,
    S::Item: Clone + PartialEq + Send + Sync + 'static,
{
    let retryStateStream = stateStream.clone();
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleHostRuntimeAsyncTask(
            "operit-state-stream-collection",
            Box::new(move || {
                Box::pin(async move {
                    if matches!(started, StreamStart::Lazily)
                        && retryStateStream.subscription_count() == 0
                    {
                        scheduleStateStreamCollectionAfterDelay(source, retryStateStream, started);
                        return;
                    }
                    let mut stream = source;
                    let mut target = retryStateStream.clone();
                    stream
                        .collect(&mut move |value| target.set_value(value))
                        .await;
                })
            }),
        )
        .expect("state stream collection task must be scheduled");
}

/// Re-enqueues lazy state-stream collection after a host-owned short delay.
fn scheduleStateStreamCollectionAfterDelay<S>(
    source: S,
    stateStream: MutableStateStreamImpl<S::Item>,
    started: StreamStart,
) where
    S: Stream + Send + 'static,
    S::Item: Clone + PartialEq + Send + Sync + 'static,
{
    defaultHostRuntimeTaskSchedulerHost()
        .scheduleDelayedHostRuntimeTask(
            "operit-state-stream-lazy-collection",
            10,
            Box::new(move || scheduleStateStreamCollection(source, stateStream, started)),
        )
        .expect("lazy state stream collection task must be scheduled");
}

#[cfg(test)]
mod tests {
    use super::MutableSharedStreamImpl;
    use crate::stream::Stream::Stream;
    use std::sync::{Arc, Mutex};

    /// Verifies async collection replays values, forwards live values, and finishes on close.
    #[tokio::test]
    async fn collect_preserves_replay_live_order_and_close() {
        let stream = MutableSharedStreamImpl::new(8);
        stream.emit("replay".to_string());
        let values = Arc::new(Mutex::new(Vec::new()));
        let mut collectedStream = stream.clone();
        let collectedValues = values.clone();
        let collection = async move {
            collectedStream
                .collect(&mut move |value| {
                    collectedValues
                        .lock()
                        .expect("test values mutex poisoned")
                        .push(value);
                })
                .await;
        };
        let producer = async {
            tokio::task::yield_now().await;
            stream.emit("live".to_string());
            stream.close();
        };
        tokio::join!(collection, producer);

        assert_eq!(
            values
                .lock()
                .expect("test values mutex poisoned")
                .as_slice(),
            ["replay", "live"]
        );
    }

    /// Verifies dropping a collection future removes its shared-stream registration.
    #[tokio::test]
    async fn dropped_collection_removes_subscriber() {
        let stream = MutableSharedStreamImpl::<String>::new(0);
        let mut collectedStream = stream.clone();
        {
            let mut collector = |_| {};
            let collection = collectedStream.collect(&mut collector);
            tokio::pin!(collection);
            tokio::select! {
                _ = &mut collection => panic!("collection must wait for close"),
                _ = tokio::task::yield_now() => {},
            }
            assert_eq!(stream.subscription_count(), 1);
        }
        tokio::task::yield_now().await;
        assert_eq!(stream.subscription_count(), 0);
    }

    /// Concurrent producers share one replay boundary, and closure drains every accepted value.
    #[tokio::test]
    async fn concurrent_subscribe_publish_and_close_share_one_boundary() {
        use std::sync::Barrier;

        let stream = MutableSharedStreamImpl::new(usize::MAX);
        let early = stream.listen_tail();
        let barrier = Barrier::new(4);
        let (mut accepted, (history, mut late)) = std::thread::scope(|scope| {
            let first = scope.spawn(|| {
                barrier.wait();
                (0..256)
                    .filter(|value| stream.try_emit(*value))
                    .collect::<Vec<_>>()
            });
            let second = scope.spawn(|| {
                barrier.wait();
                (256..512)
                    .filter(|value| stream.try_emit(*value))
                    .collect::<Vec<_>>()
            });
            let subscription = scope.spawn(|| {
                barrier.wait();
                let (_, history, tail) = stream.journal.subscribe(true);
                (history, tail)
            });
            barrier.wait();
            assert!(stream.try_emit(512));
            stream.close();
            let mut accepted = first.join().unwrap();
            accepted.extend(second.join().unwrap());
            accepted.push(512);
            (accepted, subscription.join().unwrap())
        });
        let replay = stream.replay_cache();
        let mut received = Vec::new();
        let mut early = early;
        while let Some(value) = early.recv().await {
            received.push(value);
        }
        assert_eq!(received, replay);
        assert_eq!(history, replay[..history.len()]);
        let mut lateEvents = history;
        while let Some(value) = late.recv().await {
            lateEvents.push(value);
        }
        assert_eq!(lateEvents, replay);
        accepted.sort_unstable();
        received.sort_unstable();
        assert_eq!(received, accepted);
        assert!(!stream.try_emit(513));
        assert_eq!(stream.subscription_count(), 0);
    }

    /// A wake can subscribe, publish and close the same stream before the publisher returns.
    #[tokio::test]
    async fn notification_allows_reentrant_subscription_publication_and_close() {
        use std::future::Future;
        use std::task::{Context, Wake, Waker};

        struct Reenter {
            stream: MutableSharedStreamImpl<u8>,
            observed: std::sync::mpsc::Sender<(Vec<u8>, super::SharedStreamTail<u8>)>,
        }

        impl Wake for Reenter {
            /// Attaches a reader and closes after publishing from a subscriber notification.
            fn wake(self: Arc<Self>) {
                let (_, history, tail) = self.stream.journal.subscribe(true);
                assert!(self.stream.try_emit(2));
                self.stream.close();
                assert!(self.observed.send((history, tail)).is_ok());
            }
        }

        let stream = MutableSharedStreamImpl::new(8);
        let mut early = stream.listen_tail();
        let (observed, reentrant) = std::sync::mpsc::channel();
        let waker = Waker::from(Arc::new(Reenter {
            stream: stream.clone(),
            observed,
        }));
        let mut pending = Box::pin(early.recv());
        assert!(pending
            .as_mut()
            .poll(&mut Context::from_waker(&waker))
            .is_pending());
        drop(pending);
        assert!(stream.try_emit(1));
        let (history, mut late) = reentrant.try_recv().unwrap();
        assert_eq!(history, [1]);
        assert_eq!(early.recv().await, Some(1));
        assert_eq!(early.recv().await, Some(2));
        assert_eq!(early.recv().await, None);
        assert_eq!(late.recv().await, Some(2));
        assert_eq!(late.recv().await, None);
    }

    /// Competing compare-and-set operations publish only the winning value.
    #[test]
    fn concurrent_compare_and_set_commits_once() {
        use super::{MutableStateStream, MutableStateStreamImpl, SharedStream, StateStream};
        use std::sync::Barrier;

        let stream = MutableStateStreamImpl::new(0);
        let barrier = Barrier::new(2);
        let (first, second) = std::thread::scope(|scope| {
            let mut left = stream.clone();
            let mut right = stream.clone();
            let barrier = &barrier;
            let first = scope.spawn(move || {
                barrier.wait();
                left.compare_and_set(0, 1)
            });
            let second = scope.spawn(move || {
                barrier.wait();
                right.compare_and_set(0, 2)
            });
            (first.join().unwrap(), second.join().unwrap())
        });
        assert_ne!(first, second);
        let winner = if first { 1 } else { 2 };
        assert_eq!(stream.value(), winner);
        assert_eq!(stream.replay_cache(), [winner]);
    }

    /// Reads the accepted tail before reporting closure when the last publisher is dropped.
    #[tokio::test]
    async fn last_publisher_drop_drains_buffered_items() {
        let stream = MutableSharedStreamImpl::new(0);
        let mut tail = stream.listen_tail();
        stream.emit(1);
        drop(stream);
        assert_eq!(tail.recv().await, Some(1));
        assert_eq!(tail.recv().await, None);
    }

}
