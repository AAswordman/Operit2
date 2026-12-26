use std::sync::Arc;

use arc_swap::ArcSwap;

/// Publishes immutable snapshots of state shared by synchronous provider callbacks.
#[derive(Debug, Default)]
pub(crate) struct Snapshot<T>(ArcSwap<T>);

impl<T> Snapshot<T> {
    /// Creates state with the supplied initial snapshot.
    pub(crate) fn new(initial: T) -> Self {
        Self(ArcSwap::from_pointee(initial))
    }

    /// Loads a consistent revision that can be retained across later publications.
    pub(crate) fn load(&self) -> Arc<T> {
        self.0.load_full()
    }

    /// Publishes a replacement if the observed revision is still current.
    pub(crate) fn publish(&self, observed: &Arc<T>, value: T) -> bool {
        let previous = self.0.compare_and_swap(observed, Arc::new(value));
        Arc::ptr_eq(observed, &previous)
    }

    /// Publishes a replacement independently of previous revisions.
    pub(crate) fn store(&self, value: T) {
        self.0.store(Arc::new(value));
    }
}

impl<T: Clone> Snapshot<T> {
    /// Applies a replayable change to the latest revision and returns the committed result.
    pub(crate) fn update<R>(&self, change: impl Fn(&mut T) -> R) -> R {
        let mut result = None;
        self.0.rcu(|current| {
            let mut next = current.as_ref().clone();
            result = Some(change(&mut next));
            next
        });
        result.expect("snapshot publication always applies the change")
    }
}
