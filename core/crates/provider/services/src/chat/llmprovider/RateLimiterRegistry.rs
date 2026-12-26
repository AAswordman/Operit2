use std::collections::HashMap;
use std::sync::Arc;

use arc_swap::ArcSwapOption;

use crate::chat::llmprovider::SlidingWindowRateLimiter::SlidingWindowRateLimiter;

pub struct RateLimiterRegistry;

static LIMITERS: ArcSwapOption<HashMap<String, Arc<SlidingWindowRateLimiter>>> =
    ArcSwapOption::const_empty();

impl RateLimiterRegistry {
    /// Shares the rate limiter for requests with the same key and configured budget.
    pub fn getOrCreate(key: &str, maxRequestsPerMinute: i32) -> Arc<SlidingWindowRateLimiter> {
        assert!(maxRequestsPerMinute > 0, "maxRequestsPerMinute must be > 0");
        let matching = |map: &HashMap<String, Arc<SlidingWindowRateLimiter>>| {
            map.get(key)
                .filter(|limiter| limiter.maxRequestsPerMinute == maxRequestsPerMinute)
                .cloned()
        };
        if let Some(existing) = LIMITERS.load().as_deref().and_then(matching) {
            return existing;
        }
        let candidate = Arc::new(SlidingWindowRateLimiter::new(maxRequestsPerMinute));
        let mut selected = candidate.clone();
        LIMITERS.rcu(|current| {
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
