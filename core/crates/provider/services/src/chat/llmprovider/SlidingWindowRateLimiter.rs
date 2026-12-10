use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use std::collections::VecDeque;
use tokio::sync::Mutex;

pub struct SlidingWindowRateLimiter {
    pub maxRequestsPerMinute: i32,
    windowMs: i64,
    timestamps: Mutex<VecDeque<i64>>,
}

#[cfg(test)]
mod tests {
    use super::*;
    /// Lock contention yields; cancellation preserves capacity and expired entries admit new requests.
    #[tokio::test]
    async fn contention_cancellation_and_window_expiry() {
        let limiter = SlidingWindowRateLimiter::withWindow(1, 100);
        let guard = limiter.timestamps.lock().await;
        let mut cancelled = Box::pin(limiter.tryAcquire(100));
        assert!(futures_util::poll!(&mut cancelled).is_pending());
        drop(cancelled);
        drop(guard);
        assert_eq!(limiter.tryAcquire(100).await, 0);
        assert_eq!(limiter.tryAcquire(101).await, 99);
        assert_eq!(limiter.tryAcquire(200).await, 0);
    }
}

impl SlidingWindowRateLimiter {
    /// Creates a request window with an asynchronously acquired timestamp queue.
    pub fn new(maxRequestsPerMinute: i32) -> Self {
        Self::withWindow(maxRequestsPerMinute, 60_000)
    }

    /// Creates a limiter with an explicit window duration.
    pub fn withWindow(maxRequestsPerMinute: i32, windowMs: i64) -> Self {
        Self {
            maxRequestsPerMinute,
            windowMs,
            timestamps: Mutex::new(VecDeque::new()),
        }
    }

    /// Reserves one request or reports the remaining delay without blocking a scheduler thread.
    pub async fn tryAcquire(&self, nowMs: i64) -> i64 {
        if self.maxRequestsPerMinute <= 0 {
            return 0;
        }

        let mut timestamps = self.timestamps.lock().await;
        while timestamps.front().is_some_and(|oldest| nowMs - *oldest >= self.windowMs) {
            timestamps.pop_front();
        }

        if timestamps.len() >= self.maxRequestsPerMinute as usize {
            let oldest = *timestamps.front().expect("timestamps not empty");
            (self.windowMs - (nowMs - oldest)).max(1)
        } else {
            timestamps.push_back(nowMs);
            0
        }
    }

    /// Waits asynchronously until the next request fits inside the configured window.
    pub async fn acquire(&self) {
        let scheduler = defaultHostRuntimeTaskSchedulerHost();
        loop {
            let retryAfterMs = self.tryAcquire(scheduler.monotonicTimeMillis()
                .expect("rate limiter clock must be provided by the Host") as i64).await;
            if retryAfterMs <= 0 {
                return;
            }
            scheduler
                .waitForHostRuntimeDelay(retryAfterMs as u64)
                .await
                .expect("rate limiter delay must be provided by the Host");
        }
    }
}
