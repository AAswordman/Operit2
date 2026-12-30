#[path = "EdgeChatProjection.rs"]
pub(crate) mod EdgeChatProjection;
#[path = "ChatHistoryDelegate.rs"]
pub mod ChatHistoryDelegate;
#[path = "MessageCoordinationDelegate.rs"]
pub mod MessageCoordinationDelegate;
#[path = "MessageProcessingDelegate.rs"]
pub mod MessageProcessingDelegate;
#[path = "TokenStatisticsDelegate.rs"]
pub mod TokenStatisticsDelegate;
#[path = "ChatTurnTransport.rs"]
pub(crate) mod ChatTurnTransport;

#[path = "ChatSendStream.rs"]
pub(crate) mod ChatSendStream;

/// Commits a replayable snapshot edit and returns the result of the winning edit.
/// Perform external side effects only after this function returns.
pub(crate) fn updateSnapshot<T: Clone, R>(
    state: &arc_swap::ArcSwap<T>,
    mut edit: impl FnMut(&mut T) -> R,
) -> R {
    use std::sync::Arc;

    let mut current = state.load_full();
    loop {
        let mut next = (*current).clone();
        let result = edit(&mut next);
        let previous = state.compare_and_swap(&current, Arc::new(next));
        if Arc::ptr_eq(&previous, &current) {
            return result;
        }
        current = arc_swap::Guard::into_inner(previous);
    }
}

/// Returns the canonical entry even when several callers initialize it concurrently.
pub(crate) fn snapshotEntry<K: Clone + Eq + std::hash::Hash, V: Clone>(
    map: &arc_swap::ArcSwap<std::collections::HashMap<K, V>>,
    key: K,
    create: impl FnOnce() -> V,
) -> V {
    if let Some(value) = map.load().get(&key) {
        return value.clone();
    }
    let value = create();
    updateSnapshot(map, |entries| {
        entries.entry(key.clone()).or_insert_with(|| value.clone()).clone()
    })
}
