use std::collections::VecDeque;
use std::sync::Arc;

use arc_swap::ArcSwapOption;

/// Stores shared service state as atomically replaced, immutable snapshots.
pub(super) struct ServiceSnapshot<T>(ArcSwapOption<T>);

impl<T: Default + Clone> ServiceSnapshot<T> {
    /// Creates a slot whose initial state is the type's default.
    pub(super) const fn empty() -> Self {
        Self(ArcSwapOption::const_empty())
    }

    /// Reads one coherent revision of the state.
    pub(super) fn read(&self) -> Arc<T> {
        self.0.load_full().unwrap_or_default()
    }

    /// Atomically applies a pure update and returns the outcome of the committed attempt.
    /// The update can be evaluated again when another writer commits concurrently.
    pub(super) fn update<R>(&self, mut apply: impl FnMut(&mut T) -> R) -> R {
        let mut result = None;
        self.0.rcu(|current| {
            let mut next = current.as_deref().cloned().unwrap_or_default();
            result = Some(apply(&mut next));
            Some(Arc::new(next))
        });
        result.expect("snapshot update evaluates its closure")
    }
}

impl<T: Default + Clone> Default for ServiceSnapshot<T> {
    /// Initializes the state to its default value.
    fn default() -> Self {
        Self::empty()
    }
}

/// Queues side effects in the same revision as the state change that produced them.
#[derive(Clone)]
pub(super) struct OrderedPublications<T> {
    pending: VecDeque<Arc<T>>,
    draining: bool,
}

impl<T> Default for OrderedPublications<T> {
    /// Creates an empty publication queue.
    fn default() -> Self {
        Self {
            pending: VecDeque::new(),
            draining: false,
        }
    }
}

impl<T> OrderedPublications<T> {
    /// Enqueues a publication and grants drain ownership to the first producer.
    pub(super) fn push(&mut self, item: Arc<T>) -> bool {
        self.pending.push_back(item);
        !std::mem::replace(&mut self.draining, true)
    }

    /// Takes the next item or relinquishes ownership when the queue is empty.
    pub(super) fn pop(&mut self) -> Option<Arc<T>> {
        let item = self.pending.pop_front();
        if item.is_none() {
            self.draining = false;
        }
        item
    }
}

/// Hands a value to exactly one synchronous caller.
pub(super) struct AtomicTake<T>(ArcSwapOption<tokio::sync::Mutex<T>>);

impl<T: Send> AtomicTake<T> {
    /// Stores the value for its eventual consumer.
    pub(super) fn new(value: T) -> Self {
        Self(ArcSwapOption::new(Some(Arc::new(tokio::sync::Mutex::new(
            value,
        )))))
    }

    /// Takes exclusive ownership. The slot never lends references to its value.
    pub(super) fn take(&self) -> Option<T> {
        let value = self.0.swap(None)?;
        // A swap transfers the sole strong reference. The mutex makes Send-only values
        // shareable in the slot and is consumed without taking a lock.
        Some(
            Arc::into_inner(value)
                .expect("atomic slot has one owner")
                .into_inner(),
        )
    }
}

impl<T> std::fmt::Debug for AtomicTake<T> {
    /// Reports the slot without acquiring a reference to its contents.
    fn fmt(&self, formatter: &mut std::fmt::Formatter<'_>) -> std::fmt::Result {
        formatter.debug_struct("AtomicTake").finish_non_exhaustive()
    }
}
