use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};

use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::{HostResult, HostRuntimeTaskSchedulerHost};
use tokio::sync::Notify;

use super::AIService::AiServiceError;

/// Bounds one model attempt until its first decoded content, reasoning or tool output.
pub(super) struct FirstOutputDeadline {
    timeout_seconds: Option<u32>,
    output: Notify,
    received_output: AtomicBool,
}

impl Default for FirstOutputDeadline {
    /// Uses the standard watchdog duration for model attempts.
    fn default() -> Self {
        Self::new(Some(Self::DEFAULT_SECONDS))
    }
}

impl FirstOutputDeadline {
    pub(super) const DEFAULT_SECONDS: u32 = 120;

    /// Tracks first output even when the provider has no deadline.
    pub(super) fn new(timeout_seconds: Option<u32>) -> Self {
        Self {
            timeout_seconds,
            output: Notify::new(),
            received_output: AtomicBool::new(false),
        }
    }

    /// Releases the deadline only after a provider decodes actual model output.
    pub(super) fn mark_output(&self) {
        if !self.received_output.swap(true, Ordering::AcqRel) {
            self.output.notify_one();
        }
    }

    /// Reports whether the provider has decoded its first model output.
    pub(super) fn has_output(&self) -> bool {
        self.received_output.load(Ordering::Acquire)
    }

    /// Starts one Host-owned deadline covering request dispatch, headers and model decoding.
    pub(super) async fn run<T>(
        &self,
        operation: impl Future<Output = Result<T, AiServiceError>>,
    ) -> Result<T, AiServiceError> {
        let Some(seconds) = self.timeout_seconds else {
            return operation.await;
        };
        self.run_with_delay(
            operation,
            seconds,
            defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(u64::from(seconds) * 1000),
        )
        .await
    }

    /// Drops the pending HTTP operation on expiry and the timer on first model output.
    async fn run_with_delay<T>(
        &self,
        operation: impl Future<Output = Result<T, AiServiceError>>,
        seconds: u32,
        elapsed: impl Future<Output = HostResult<()>>,
    ) -> Result<T, AiServiceError> {
        tokio::pin!(operation);
        tokio::select! {
            biased;
            _ = self.output.notified() => operation.await,
            result = &mut operation => result,
            result = elapsed => {
                // Output decoded by this poll takes precedence over the still-ready timer.
                if self.has_output() {
                    return operation.await;
                }
                result.map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
                Err(AiServiceError::FirstOutputTimeout { seconds })
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::task::Poll;

    /// A first delta decoded in the timer's ready poll must release the deadline.
    #[tokio::test]
    async fn output_and_deadline_ready_together_preserve_the_response() {
        let deadline = FirstOutputDeadline::default();
        let mut polled = false;
        let operation = std::future::poll_fn(|_| {
            if polled {
                Poll::Ready(Ok("continued response"))
            } else {
                polled = true;
                deadline.mark_output();
                Poll::Pending
            }
        });
        assert_eq!(
            deadline
                .run_with_delay(operation, 120, async { Ok(()) })
                .await
                .unwrap(),
            "continued response"
        );
    }

    /// A failed Host timer reports its own failure instead of inventing a model timeout.
    #[tokio::test]
    async fn host_timer_failure_is_not_a_first_output_timeout() {
        let result: Result<(), _> = FirstOutputDeadline::default()
            .run_with_delay(std::future::pending(), 120, async {
                Err(operit_host_api::HostError::new("timer unavailable"))
            })
            .await;
        assert_eq!(
            result,
            Err(AiServiceError::RequestFailed("timer unavailable".into()))
        );
    }
}
