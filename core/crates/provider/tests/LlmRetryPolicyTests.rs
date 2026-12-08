use super::LlmRetryPolicy;
use crate::chat::llmprovider::AIService::AiServiceError;

/// Deterministic client errors must fail immediately instead of burning retries.
#[test]
fn deterministic_client_errors_are_not_retryable() {
    for status in [400, 401, 402, 403, 404, 405, 410, 413, 422] {
        let error = AiServiceError::RequestFailed(format!(
            "{status} reason: {{\"error\":{{\"code\":\"rejected\"}}}}"
        ));
        assert!(
            !LlmRetryPolicy::isRetryable(&error),
            "status {status} must not be retried"
        );
    }
}

/// The field case: a relay rejects an oversized body with 413 and the provider
/// formatted it as `{status}: {body}`.
#[test]
fn payload_too_large_field_message_is_not_retryable() {
    let error = AiServiceError::RequestFailed(
        "413 Payload Too Large: {\"error\":{\"message\":\"Failed to buffer the request body: \
         length limit exceeded\",\"type\":\"payload_too_large_error\"}}"
            .to_string(),
    );
    assert!(!LlmRetryPolicy::isRetryable(&error));
}

/// Transient statuses and transport failures keep the existing retry behaviour.
#[test]
fn transient_failures_stay_retryable() {
    for status in [408, 429, 500, 502, 503, 504] {
        let error = AiServiceError::RequestFailed(format!("{status} reason: retry later"));
        assert!(
            LlmRetryPolicy::isRetryable(&error),
            "status {status} must stay retryable"
        );
    }
    assert!(LlmRetryPolicy::isRetryable(&AiServiceError::ConnectionFailed(
        "connection aborted".to_string()
    )));
    assert!(LlmRetryPolicy::isRetryable(&AiServiceError::FirstOutputTimeout));
    assert!(LlmRetryPolicy::isRetryable(&AiServiceError::RequestFailed(
        "error decoding response body".to_string()
    )));
}

/// An explicit `HTTP ` prefix is tolerated the same way as a bare status.
#[test]
fn http_prefixed_status_is_classified() {
    assert!(!LlmRetryPolicy::isRetryable(&AiServiceError::RequestFailed(
        "HTTP 413: too large".to_string()
    )));
    assert!(LlmRetryPolicy::isRetryable(&AiServiceError::RequestFailed(
        "HTTP 503: unavailable".to_string()
    )));
}

/// Cancellation is never retried; messages without a leading status stay retryable.
#[test]
fn cancellation_and_unrecognized_messages() {
    assert!(!LlmRetryPolicy::isRetryable(&AiServiceError::RequestCancelled));
    assert!(LlmRetryPolicy::isRetryable(&AiServiceError::RequestFailed(
        "the server said 413 somewhere in prose".to_string()
    )));
}