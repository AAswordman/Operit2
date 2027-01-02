use std::collections::HashMap;
use std::sync::Arc;

use arc_swap::ArcSwapOption;
use tokio::sync::{OwnedSemaphorePermit, Semaphore, SemaphorePermit};

#[derive(Debug)]
pub struct RequestSemaphore {
    maxConcurrentRequests: i32,
    permits: Arc<Semaphore>,
}

impl RequestSemaphore {
    /// Creates an asynchronous request budget whose permits are returned on drop.
    pub fn new(maxConcurrentRequests: i32) -> Self {
        assert!(maxConcurrentRequests > 0, "maxConcurrentRequests must be > 0");
        Self {
            maxConcurrentRequests,
            permits: Arc::new(Semaphore::new(maxConcurrentRequests as usize)),
        }
    }

    /// Yields while occupied and returns a permit owned by the awaiting request.
    pub async fn acquire(&self) -> SemaphorePermit<'_> {
        self.permits.acquire().await.expect("Request semaphore is never closed")
    }

    /// Transfers admission from the sending future to the returned response.
    pub async fn acquire_owned(&self) -> OwnedSemaphorePermit {
        self.permits.clone().acquire_owned().await.expect("Request semaphore is never closed")
    }

    /// Returns the configured request budget.
    pub fn maxConcurrentRequests(&self) -> i32 {
        self.maxConcurrentRequests
    }
}

pub struct RequestConcurrencyRegistry;

static SEMAPHORES: ArcSwapOption<HashMap<String, Arc<RequestSemaphore>>> =
    ArcSwapOption::const_empty();

impl RequestConcurrencyRegistry {
    /// Shares a request budget for the same configured model and limit.
    pub fn getOrCreate(key: &str, maxConcurrentRequests: i32) -> Arc<RequestSemaphore> {
        assert!(
            maxConcurrentRequests > 0,
            "maxConcurrentRequests must be > 0"
        );
        let matching = |map: &HashMap<String, Arc<RequestSemaphore>>| {
            map.get(key)
                .filter(|limiter| limiter.maxConcurrentRequests() == maxConcurrentRequests)
                .cloned()
        };
        if let Some(existing) = SEMAPHORES.load().as_deref().and_then(matching) {
            return existing;
        }
        let candidate = Arc::new(RequestSemaphore::new(maxConcurrentRequests));
        let mut selected = candidate.clone();
        SEMAPHORES.rcu(|current| {
            if let Some(existing) = current.as_deref().and_then(matching) {
                selected = existing;
                return current.clone();
            }
            selected = candidate.clone();
            let mut updated = current.as_deref().cloned().unwrap_or_default();
            updated.insert(key.to_owned(), candidate.clone());
            Some(Arc::new(updated))
        });
        selected
    }
}

#[cfg(test)]
mod tests {
    use super::RequestSemaphore;

    /// Waiting requests yield, and dropping an acquired guard wakes the next request.
    #[tokio::test]
    async fn permits_yield_and_return_on_drop() {
        let semaphore = RequestSemaphore::new(1);
        let permit = semaphore.acquire().await;
        let mut waiting = Box::pin(semaphore.acquire());
        assert!(futures_util::poll!(&mut waiting).is_pending());
        drop(permit);
        let next = waiting.await;
        assert_eq!(semaphore.permits.available_permits(), 0);
        drop(next);
        assert_eq!(semaphore.permits.available_permits(), 1);
    }

    /// Cancelling an enqueued request neither consumes nor strands the remaining budget.
    #[tokio::test]
    async fn dropped_waiter_does_not_lose_a_permit() {
        let semaphore = RequestSemaphore::new(1);
        let permit = semaphore.acquire().await;
        let mut cancelled = Box::pin(semaphore.acquire());
        assert!(futures_util::poll!(&mut cancelled).is_pending());
        drop(cancelled);
        drop(permit);
        assert!(futures_util::poll!(Box::pin(semaphore.acquire())).is_ready());
        assert_eq!(semaphore.permits.available_permits(), 1);
    }
}
