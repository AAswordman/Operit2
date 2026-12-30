//! Post-commit notifications. Observers may schedule work, but cannot change a sync result.
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

use arc_swap::ArcSwapOption;

use crate::SyncOperationStore::SyncOperation;
use operit_host_api::RuntimeStorageHost;

type Listener = Arc<dyn Fn(&Arc<dyn RuntimeStorageHost>, &[SyncOperation]) + Send + Sync>;
static LISTENERS: ArcSwapOption<BTreeMap<usize, Listener>> = ArcSwapOption::const_empty();
static NEXT_ID: AtomicUsize = AtomicUsize::new(1);

pub struct SyncAppliedSubscription(usize);
impl Drop for SyncAppliedSubscription {
    /// Removes the listener from future publications.
    fn drop(&mut self) {
        LISTENERS.rcu(|current| {
            let mut listeners = current.as_deref().cloned()?;
            listeners.remove(&self.0);
            Some(Arc::new(listeners))
        });
    }
}

/// Subscriptions are runtime-owned and detached on shutdown, not process-wide services.
pub fn subscribe(
    storage: Arc<dyn RuntimeStorageHost>,
    listener: impl Fn(&[SyncOperation]) + Send + Sync + 'static,
) -> SyncAppliedSubscription {
    let id = NEXT_ID.fetch_add(1, Ordering::Relaxed);
    let listener: Listener = Arc::new(move |source, changes| {
        if Arc::ptr_eq(&storage, source) {
            listener(changes);
        }
    });
    LISTENERS.rcu(|current| {
        let mut listeners = current.as_deref().cloned().unwrap_or_default();
        listeners.insert(id, listener.clone());
        Some(Arc::new(listeners))
    });
    SyncAppliedSubscription(id)
}

/// Invoke only after data and sync clocks have committed, and outside store locks.
pub fn publish(storage: &Arc<dyn RuntimeStorageHost>, changes: &[SyncOperation]) {
    if changes.is_empty() {
        return;
    }
    let listeners = LISTENERS.load_full();
    for listener in listeners.iter().flat_map(|listeners| listeners.values()) {
        if std::panic::catch_unwind(std::panic::AssertUnwindSafe(|| listener(storage, changes)))
            .is_err()
        {
            operit_util::AppLogger::AppLogger::e(
                "SyncAppliedChanges",
                "Post-commit observer panicked; synchronized data remains committed",
            );
        }
    }
}
