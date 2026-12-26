use std::ptr;
use std::sync::Arc;
use std::sync::atomic::{AtomicPtr, Ordering};

use arc_swap::ArcSwap;

/// Commits a snapshot change and returns only the result of the committed attempt.
pub(super) fn update<T: Clone, R>(state: &ArcSwap<T>, change: impl Fn(&mut T) -> R) -> R {
    let mut previous = state.load_full();
    loop {
        let mut next = (*previous).clone();
        let result = change(&mut next);
        let observed = state.compare_and_swap(&previous, Arc::new(next));
        if Arc::ptr_eq(&previous, &observed) {
            return result;
        }
        previous = arc_swap::Guard::into_inner(observed);
    }
}

/// Transfers an exclusively owned value once, even when several snapshots refer to it.
pub(super) struct TakeOnce<T: Send> {
    value: AtomicPtr<T>,
    owner: std::marker::PhantomData<T>,
}

// Shared access only exchanges ownership. It never exposes a shared reference to T.
unsafe impl<T: Send> Sync for TakeOnce<T> {}

impl<T: Send> TakeOnce<T> {
    /// Stores a value for exclusive transfer.
    pub(super) fn new(value: T) -> Self {
        Self {
            value: AtomicPtr::new(Box::into_raw(Box::new(value))),
            owner: std::marker::PhantomData,
        }
    }

    /// Removes the value with one atomic exchange.
    pub(super) fn take(&self) -> Option<T> {
        let value = self.value.swap(ptr::null_mut(), Ordering::AcqRel);
        if value.is_null() {
            return None;
        }
        // Only the exchange that removed the pointer owns the allocation.
        Some(*unsafe { Box::from_raw(value) })
    }
}

impl<T: Send> Drop for TakeOnce<T> {
    /// Drops a value that was never transferred.
    fn drop(&mut self) {
        self.take();
    }
}
