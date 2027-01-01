use arc_swap::ArcSwap;
use futures_util::task::AtomicWaker;
use im::Vector;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;
use std::task::{Context, Poll};

/// A semantic state update and its ordered events, published as one stream transaction.
#[doc(hidden)]
pub struct JournalEdit<T, S> {
    pub state: Option<Arc<S>>,
    pub events: Vec<Arc<T>>,
    pub retain: bool,
    pub close: bool,
}

impl<T, S> Default for JournalEdit<T, S> {
    /// Leaves stream state, events, and closure unchanged.
    fn default() -> Self {
        Self {
            state: None,
            events: Vec::new(),
            retain: false,
            close: false,
        }
    }
}

struct Cursor {
    next: AtomicUsize,
    waker: AtomicWaker,
}

struct Snapshot<T, S> {
    state: Arc<S>,
    replay: Vector<Arc<T>>,
    live: Vector<Arc<T>>,
    subscribers: Arc<Vec<Arc<Cursor>>>,
    next: usize,
    closed: bool,
}

impl<T, S> Clone for Snapshot<T, S> {
    /// Shares immutable event history and semantic state with a proposed transaction.
    fn clone(&self) -> Self {
        Self {
            state: self.state.clone(),
            replay: self.replay.clone(),
            live: self.live.clone(),
            subscribers: self.subscribers.clone(),
            next: self.next,
            closed: self.closed,
        }
    }
}

impl<T, S> Snapshot<T, S> {
    /// Releases events that every active collector has consumed.
    fn trim(&mut self) {
        let firstNeeded = self
            .subscribers
            .iter()
            .map(|cursor| cursor.next.load(Ordering::Acquire))
            // Shared cursors can advance past this snapshot before its CAS.
            .fold(self.next, usize::min);
        let first = self.next - self.live.len();
        let consumed = firstNeeded.saturating_sub(first);
        if consumed != 0 {
            self.live = self.live.skip(consumed);
        }
    }
}

struct JournalCore<T, S> {
    snapshot: ArcSwap<Snapshot<T, S>>,
    replayLimit: usize,
}

impl<T, S> JournalCore<T, S> {
    /// Closes the journal after the last publisher disappears and wakes its readers.
    fn close(&self) {
        let previous = self.snapshot.rcu(|current| {
            let mut next = (**current).clone();
            next.closed = true;
            next.trim();
            Arc::new(next)
        });
        if !previous.closed {
            for cursor in previous.subscribers.iter() {
                cursor.waker.wake();
            }
        }
    }
}

struct Publisher<T, S>(Arc<JournalCore<T, S>>);

impl<T, S> Drop for Publisher<T, S> {
    /// Ends live reads while allowing registered readers to drain committed values.
    fn drop(&mut self) {
        self.0.close();
    }
}

/// Atomically publishes stream state, replay, live history, and closure.
#[doc(hidden)]
pub struct StreamJournal<T, S>(Arc<Publisher<T, S>>);

impl<T, S> Clone for StreamJournal<T, S> {
    /// Creates another publisher for this journal.
    fn clone(&self) -> Self {
        Self(self.0.clone())
    }
}

impl<T, S> std::fmt::Debug for StreamJournal<T, S> {
    /// Reports stream metadata without inspecting payloads.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        let state = self.0 .0.snapshot.load();
        formatter
            .debug_struct("StreamJournal")
            .field("replayCount", &state.replay.len())
            .field(
                "subscriptionCount",
                &if state.closed {
                    0
                } else {
                    state.subscribers.len()
                },
            )
            .field("closed", &state.closed)
            .finish()
    }
}

impl<T: Clone + Send + Sync + 'static, S: Send + Sync + 'static> StreamJournal<T, S> {
    /// Creates an open stream with its initial semantic state.
    pub fn new(state: S, replayLimit: usize) -> Self {
        Self(Arc::new(Publisher(Arc::new(JournalCore {
            replayLimit,
            snapshot: ArcSwap::from_pointee(Snapshot {
                state: Arc::new(state),
                replay: Vector::new(),
                live: Vector::new(),
                subscribers: Arc::new(Vec::new()),
                next: 0,
                closed: false,
            }),
        }))))
    }

    /// Reads the currently committed semantic state.
    pub fn state(&self) -> Arc<S> {
        self.0 .0.snapshot.load().state.clone()
    }

    /// Runs a pure update against one snapshot, retrying only after another commit.
    pub fn update<R>(&self, mut edit: impl FnMut(&S, bool) -> (R, Option<JournalEdit<T, S>>)) -> R {
        let core = &self.0 .0;
        let mut current = core.snapshot.load_full();
        loop {
            let (result, delta) = edit(&current.state, current.closed);
            let Some(edit) = delta else { return result };
            let mut next = (*current).clone();
            if let Some(state) = edit.state {
                next.state = state;
            }
            let notify = !current.closed && (edit.close || !edit.events.is_empty());
            if !current.closed {
                next.trim();
                for event in edit.events {
                    if edit.retain && core.replayLimit != 0 {
                        if next.replay.len() == core.replayLimit {
                            next.replay.pop_front();
                        }
                        next.replay.push_back(event.clone());
                    }
                    if !next.subscribers.is_empty() {
                        next.live.push_back(event);
                    }
                    next.next += 1;
                }
                next.closed = edit.close;
            }
            let previous = core.snapshot.compare_and_swap(&current, Arc::new(next));
            if Arc::ptr_eq(&current, &previous) {
                if notify {
                    for cursor in current.subscribers.iter() {
                        cursor.waker.wake();
                    }
                }
                return result;
            }
            current = Arc::clone(&previous);
        }
    }

    /// Atomically captures semantic state and optional replay while registering the live tail.
    pub fn subscribe(&self, replay: bool) -> (Arc<S>, Vec<T>, SharedStreamTail<T>) {
        let core = &self.0 .0;
        let mut current = core.snapshot.load_full();
        loop {
            let tail = if current.closed {
                SharedStreamTail::default()
            } else {
                let cursor = Arc::new(Cursor {
                    next: AtomicUsize::new(current.next),
                    waker: AtomicWaker::new(),
                });
                let mut next = (*current).clone();
                next.trim();
                Arc::make_mut(&mut next.subscribers).push(cursor.clone());
                let previous = core.snapshot.compare_and_swap(&current, Arc::new(next));
                if !Arc::ptr_eq(&current, &previous) {
                    current = Arc::clone(&previous);
                    continue;
                }
                SharedStreamTail {
                    subscription: Some((core.clone(), cursor)),
                }
            };
            let history = if replay {
                current
                    .replay
                    .iter()
                    .map(|value| (**value).clone())
                    .collect()
            } else {
                Vec::new()
            };
            return (current.state.clone(), history, tail);
        }
    }

    /// Closes the journal without discarding previously committed values.
    pub fn close(&self) {
        self.0 .0.close();
    }

    /// Clears replay without affecting subscriptions or semantic state.
    pub fn reset_replay(&self) {
        self.0 .0.snapshot.rcu(|current| {
            let mut next = (**current).clone();
            next.replay.clear();
            Arc::new(next)
        });
    }

    /// Returns retained values in publication order.
    pub fn replay(&self) -> Vec<T> {
        self.0
             .0
            .snapshot
            .load()
            .replay
            .iter()
            .map(|value| (**value).clone())
            .collect()
    }

    /// Counts the registered readers of the open journal.
    pub fn subscription_count(&self) -> usize {
        let state = self.0 .0.snapshot.load();
        if state.closed {
            0
        } else {
            state.subscribers.len()
        }
    }
}

trait TailSource<T>: Send + Sync {
    /// Polls the first available value after the cursor, or waits for a commit.
    fn read(&self, cursor: &Cursor) -> Poll<Option<T>>;
    /// Releases the cursor and any values retained exclusively for it.
    fn remove(&self, cursor: &Arc<Cursor>);
}

impl<T: Clone + Send + Sync, S: Send + Sync> TailSource<T> for JournalCore<T, S> {
    /// Reads the value at the cursor, advancing only when a value is present.
    fn read(&self, cursor: &Cursor) -> Poll<Option<T>> {
        let snapshot = self.snapshot.load();
        let position = cursor.next.load(Ordering::Relaxed);
        if position < snapshot.next {
            let offset = position - (snapshot.next - snapshot.live.len());
            let value = (*snapshot.live[offset]).clone();
            cursor.next.store(position + 1, Ordering::Release);
            Poll::Ready(Some(value))
        } else if snapshot.closed {
            Poll::Ready(None)
        } else {
            Poll::Pending
        }
    }

    /// Removes a completed or cancelled subscription at a single snapshot boundary.
    fn remove(&self, cursor: &Arc<Cursor>) {
        self.snapshot.rcu(|current| {
            let mut next = (**current).clone();
            Arc::make_mut(&mut next.subscribers)
                .retain(|candidate| !Arc::ptr_eq(candidate, cursor));
            next.trim();
            Arc::new(next)
        });
    }
}

/// Receives values emitted after a subscriber attached.
pub struct SharedStreamTail<T> {
    subscription: Option<(Arc<dyn TailSource<T>>, Arc<Cursor>)>,
}

impl<T> Default for SharedStreamTail<T> {
    /// Creates a tail with no live subscription.
    fn default() -> Self {
        Self { subscription: None }
    }
}

impl<T> SharedStreamTail<T> {
    /// Reads the next live value. `None` means the producer has closed.
    pub async fn recv(&mut self) -> Option<T> {
        let (source, cursor) = self.subscription.as_ref()?;
        let value = std::future::poll_fn(|context: &mut Context<'_>| {
            cursor.waker.register(context.waker());
            let value = source.read(cursor);
            if value.is_ready() {
                cursor.waker.take();
            }
            value
        })
        .await;
        if value.is_none() {
            self.detach();
        }
        value
    }

    /// Reads one already committed event without registering a waker.
    pub(crate) fn try_recv(&mut self) -> Poll<Option<T>> {
        let Some((source, cursor)) = self.subscription.as_ref() else {
            return Poll::Ready(None);
        };
        let next = source.read(cursor);
        if matches!(next, Poll::Ready(None)) {
            self.detach();
        }
        next
    }

    /// Removes the subscription and releases any queued events exclusive to it.
    fn detach(&mut self) {
        if let Some((source, cursor)) = self.subscription.take() {
            source.remove(&cursor);
        }
    }
}

impl<T> Drop for SharedStreamTail<T> {
    /// Unregisters a cancelled or completed subscription.
    fn drop(&mut self) {
        self.detach();
    }
}

/// A reader can consume a later publication while an older snapshot is being trimmed.
#[test]
fn trim_stays_within_the_published_snapshot() {
    let journal = StreamJournal::new((), 0);
    let (_, _, mut reader) = journal.subscribe(false);
    let mut stale = (**journal.0.0.snapshot.load()).clone();
    journal.update(|_, _| ((), Some(JournalEdit { events: vec![Arc::new(1)], ..Default::default() })));
    assert_eq!(reader.try_recv(), Poll::Ready(Some(1)));
    stale.trim();
    assert!(stale.live.is_empty());
}
