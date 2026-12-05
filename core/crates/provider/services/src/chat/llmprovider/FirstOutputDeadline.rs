use std::future::Future;
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::Arc;

use operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost;
use operit_host_api::{HostResult, HostRuntimeTaskSchedulerHost};
use tokio::sync::Notify;

use super::AIService::AiServiceError;

/// Bounds one model attempt until its first decoded content, reasoning or tool output.
#[derive(Default)]
pub(super) struct FirstOutputDeadline {
    output: Notify,
    received_output: AtomicBool,
    /// Armed by the Host timer driver so expiry wakes this attempt even while its worker is starved.
    expiry: Arc<Notify>,
}

impl FirstOutputDeadline {
    const TIMEOUT_MS: u64 = 120_000;

    /// Releases the deadline only after a provider decodes actual model output.
    pub(super) fn mark_output(&self) {
        if !self.received_output.swap(true, Ordering::AcqRel) {
            self.output.notify_one();
        }
    }

    /// Starts one Host-owned deadline covering request dispatch, headers and model decoding.
    ///
    /// The expiry is armed on the Host timer driver instead of awaited as a plain delay future:
    /// a deadline that only advances when this task's own worker polls it cannot fire while that
    /// worker is starved, which is exactly when the bound matters most. The driver marks the
    /// attempt expired and wakes it through `Notify`, so the bound holds without worker progress.
    pub(super) async fn run<T>(
        &self,
        operation: impl Future<Output = Result<T, AiServiceError>>,
    ) -> Result<T, AiServiceError> {
        self.run_armed(operation, |expiry| {
            defaultHostRuntimeTaskSchedulerHost()
                .scheduleImmediateDelayedHostRuntimeTask(
                    "operit-first-output-deadline",
                    Self::TIMEOUT_MS,
                    Box::new(move || {
                        expiry.notify_one();
                    }),
                )
                .map_err(|error| AiServiceError::RequestFailed(error.to_string()))
        })
        .await
    }

    /// Bounds one attempt with an expiry armed by `arm`, which must wake `expiry` when it fires.
    async fn run_armed<T>(
        &self,
        operation: impl Future<Output = Result<T, AiServiceError>>,
        arm: impl FnOnce(Arc<Notify>) -> Result<(), AiServiceError>,
    ) -> Result<T, AiServiceError> {
        arm(self.expiry.clone())?;

        tokio::pin!(operation);
        loop {
            tokio::select! {
                biased;
                _ = self.output.notified() => return operation.await,
                result = &mut operation => return result,
                _ = self.expiry.notified() => {
                    // Output decoded by this poll takes precedence over the armed timer.
                    if self.received_output.load(Ordering::Acquire) {
                        return operation.await;
                    }
                    return Err(AiServiceError::FirstOutputTimeout);
                }
            }
        }
    }

    /// Drops the pending HTTP operation on expiry and the timer on first model output.
    #[cfg(test)]
    async fn run_with_delay<T>(
        &self,
        operation: impl Future<Output = Result<T, AiServiceError>>,
        elapsed: impl Future<Output = HostResult<()>>,
    ) -> Result<T, AiServiceError> {
        tokio::pin!(operation);
        tokio::select! {
            biased;
            _ = self.output.notified() => operation.await,
            result = &mut operation => result,
            result = elapsed => {
                // Output decoded by this poll takes precedence over the still-ready timer.
                if self.received_output.load(Ordering::Acquire) {
                    return operation.await;
                }
                result.map_err(|error| AiServiceError::RequestFailed(error.to_string()))?;
                Err(AiServiceError::FirstOutputTimeout)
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
                .run_with_delay(operation, async { Ok(()) })
                .await
                .unwrap(),
            "continued response"
        );
    }

    /// A failed Host timer reports its own failure instead of inventing a model timeout.
    #[tokio::test]
    async fn host_timer_failure_is_not_a_first_output_timeout() {
        let result: Result<(), _> = FirstOutputDeadline::default()
            .run_with_delay(std::future::pending(), async {
                Err(operit_host_api::HostError::new("timer unavailable"))
            })
            .await;
        assert_eq!(
            result,
            Err(AiServiceError::RequestFailed("timer unavailable".into()))
        );
    }

    /// An expiry armed on the driver releases a stalled attempt without worker progress.
    #[tokio::test]
    async fn driver_expiry_bounds_a_stalled_attempt() {
        let deadline = FirstOutputDeadline::default();
        let result: Result<(), _> = deadline
            .run_armed(std::future::pending(), |expiry| {
                // Stands in for the Host timer driver firing after the delay.
                expiry.notify_one();
                Ok(())
            })
            .await;
        assert_eq!(result, Err(AiServiceError::FirstOutputTimeout));
    }

    /// Output decoded before the driver fires must win over the armed expiry.
    #[tokio::test]
    async fn output_wins_over_an_armed_expiry() {
        let deadline = FirstOutputDeadline::default();
        deadline.mark_output();
        let result = deadline
            .run_armed(async { Ok("model output") }, |expiry| {
                expiry.notify_one();
                Ok(())
            })
            .await;
        assert_eq!(result.unwrap(), "model output");
    }

    /// A driver that cannot arm the expiry reports its own failure instead of hanging.
    #[tokio::test]
    async fn arming_failure_is_reported_before_the_attempt_starts() {
        let deadline = FirstOutputDeadline::default();
        let result: Result<(), _> = deadline
            .run_armed(std::future::pending(), |_| {
                Err(AiServiceError::RequestFailed("timer unavailable".into()))
            })
            .await;
        assert_eq!(
            result,
            Err(AiServiceError::RequestFailed("timer unavailable".into()))
        );
    }
}
