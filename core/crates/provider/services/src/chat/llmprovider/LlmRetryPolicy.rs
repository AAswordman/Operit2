use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::HostRuntimeTaskSchedulerHost;

pub struct LlmRetryPolicy;

impl LlmRetryPolicy {
    pub fn should_retry(error: &super::AIService::AiServiceError) -> bool {
        use super::AIService::AiServiceError::*;
        let message = match error {
            RequestCancelled | ProviderNotImplemented(_) | ContextLimit(_) | EmptySummary(_) | TokenCalculationFailed(_) => return false,
            FirstOutputTimeout => return true,
            ConnectionFailed(message) | RequestFailed(message) => message.to_lowercase(),
        };
        // Providers wrap non-success responses as "<status>: <body>".
        // Only parse the leading status, never numbers from the response body.
        let status = message.trim_start().split([' ', ':']).next().and_then(|s| s.parse::<u16>().ok());
        if let Some(code @ 400..=499) = status {
            return matches!(code, 408 | 409 | 425 | 429);
        }
        !["connection refused", "econnrefused", "os error 111)", "os error 10061)", "os error 61)",
          "积极拒绝", "拒绝连接", "invalid url", "invalid api key", "model_not_found", "invalid model"]
            .iter().any(|term| message.contains(term))
    }

    pub const MAX_RETRY_ATTEMPTS: i32 = 10;
    const RETRY_BASE_DELAY_MS: i64 = 1000;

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
#[test]
fn deterministic_faults_do_not_consume_the_backoff_budget() {
    use super::AIService::AiServiceError::*;
    for err in [ConnectionFailed("Connection refused (os error 111)".into()),
        RequestFailed("connection failed: (os error 10061)".into()),
        RequestFailed("401 Unauthorized: invalid credentials".into()), RequestCancelled] {
        assert!(!LlmRetryPolicy::should_retry(&err));
    }
    for msg in ["429: slow down", "408 Request Timeout: timeout", "502: upstream 401", "connection reset"] {
        assert!(LlmRetryPolicy::should_retry(&RequestFailed(msg.into())));
    }
}
