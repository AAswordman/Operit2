use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;

pub struct LlmRetryPolicy;

impl LlmRetryPolicy {
    pub const MAX_RETRY_ATTEMPTS: i32 = 10;
    const RETRY_DELAY_MS: i64 = 6000;

    /// Returns the fixed delay between retry attempts.
    #[allow(non_snake_case)]
    pub fn nextDelayMs(_retryAttempt: i32) -> i64 {
        Self::RETRY_DELAY_MS
    }
}

/// Waits for the retry delay selected by the provider implementation policy.
pub async fn delay_retry_ms(retry_attempt: i32) {
    let delay_ms = LlmRetryPolicy::nextDelayMs(retry_attempt);
    defaultHostRuntimeTaskSchedulerHost()
        .waitForHostRuntimeDelay(delay_ms as u64)
        .await
        .expect("runtime retry delay must be provided by the Host");
}
