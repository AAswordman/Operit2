use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;

use super::AIService::AiServiceError;

pub struct LlmRetryPolicy;

impl LlmRetryPolicy {
    pub const MAX_RETRY_ATTEMPTS: i32 = 5;
    const RETRY_BASE_DELAY_MS: i64 = 1000;

    /// Reports whether a failed attempt may succeed when replayed unchanged.
    ///
    /// Deterministic client errors (400/401/402/403/404/405/410/413/422) reject the
    /// request itself: replaying the identical body fails identically, so retrying
    /// only burns the exponential backoff budget and rolls back streamed output.
    /// 408 (timeout) and 429 (rate limit) stay retryable, as do 5xx and transport
    /// failures. This mirrors the key-pool classification (`key_outcome`), which
    /// already treats 400/404/413/422 as non-retryable.
    #[allow(non_snake_case)]
    pub fn isRetryable(error: &AiServiceError) -> bool {
        match error {
            AiServiceError::RequestCancelled => false,
            AiServiceError::RequestFailed(message) => {
                match Self::httpStatusInMessage(message) {
                    Some(status) => !matches!(
                        status,
                        400 | 401 | 402 | 403 | 404 | 405 | 410 | 413 | 422
                    ),
                    None => true,
                }
            }
            _ => true,
        }
    }

    /// Reads the leading HTTP status from a `RequestFailed` message such as
    /// `413 Payload Too Large: {…}` or `HTTP 429: …`.
    #[allow(non_snake_case)]
    fn httpStatusInMessage(message: &str) -> Option<u16> {
        let trimmed = message.trim_start();
        let digits = trimmed
            .strip_prefix("HTTP")
            .map(str::trim_start)
            .unwrap_or(trimmed);
        let code: String = digits.chars().take(3).collect();
        if code.len() == 3 && code.chars().all(|c| c.is_ascii_digit()) {
            code.parse().ok()
        } else {
            None
        }
    }

    /// Calculates the exponential retry delay for an attempt.
    #[allow(non_snake_case)]
    pub fn nextDelayMs(retryAttempt: i32) -> i64 {
        let normalizedAttempt = retryAttempt.max(1);
        Self::RETRY_BASE_DELAY_MS * (1_i64 << (normalizedAttempt - 1))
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

#[cfg(test)]
#[path = "../../../../tests/LlmRetryPolicyTests.rs"]
mod retry_policy_tests;
