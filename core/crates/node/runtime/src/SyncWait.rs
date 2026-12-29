//! A deadline belongs to one remote wait. Local transactions are never raced
//! against timers, and a stream making progress has no wall-clock size limit.
use super::*;
use operit_host_api::{HostError, HostErrorKind};
use operit_link::{CoreCallResponse, CoreLinkError};
use std::{future::Future, time::Duration};

const PROBE: Duration = Duration::from_secs(15);
const EXCHANGE: Duration = Duration::from_secs(60);
const TRANSFER_IDLE: Duration = Duration::from_secs(90);
pub(super) const TIMEOUT: &str = "PEER_SYNC_TIMEOUT";
pub(super) const TIMER_FAILED: &str = "PEER_SYNC_TIMER_FAILED";

/// Only accepted blob chunks and advancing coordinator counters renew long
/// requests. A peer answering progress queries with the same values cannot.
#[derive(Clone)]
pub(super) struct Activity(tokio::sync::watch::Sender<()>);

impl Default for Activity {
    fn default() -> Self { Self(tokio::sync::watch::channel(()).0) }
}

impl Activity {
    pub(super) fn advance(&self) {
        self.0.send_replace(());
    }
}

fn waitError(peer: &str, stage: &str, budget: Duration, error: HostError) -> CoreLinkError {
    if error.kind != HostErrorKind::Timeout {
        return CoreLinkError::new(TIMER_FAILED, format!("Synchronization timer failed at {stage}: {error}"));
    }
    let timeoutMs = budget.as_millis() as u64;
    CoreLinkError::withDetails(TIMEOUT,
        format!("Space synchronization with {peer} stalled at {stage} for {timeoutMs} ms"),
        CoreValue::Map(BTreeMap::from([
            ("stage".into(), CoreValue::String(stage.into())),
            ("timeoutMs".into(), CoreValue::Unsigned(timeoutMs)),
        ])))
}

/// Each wait uses the host's timer and drops only the outstanding operation.
pub(super) async fn push<T>(
    peer: &str, stage: &str, operation: impl Future<Output = Result<T, CoreLinkError>>,
) -> Result<T, String> {
    crate::host_time::timeout(EXCHANGE, operation).await
        .map_err(|error| syncLinkError(waitError(peer, stage, EXCHANGE, error)))?
        .map_err(syncLinkError)
}

pub(super) async fn call(
    router: &CoreNodeRouter, peer: &str, request: CoreCallRequest, activity: Option<&Activity>,
) -> CoreCallResponse {
    let id = request.requestId.clone();
    let stage = request.methodName.clone();
    let startedAt = currentTimeMillis();
    let budget = match (activity, stage.as_str()) {
        (Some(_), _) => TRANSFER_IDLE,
        (_, "snapshotHeader" | "syncClockDigest") => Duration::from_secs(6),
        (_, "projectionProtocol" | "protocol" | "syncProgress" | "deviceSpace") => PROBE,
        _ => EXCHANGE,
    };
    let operation = Box::pin(router.callNode(peer.to_owned(), request));
    let result = match activity {
        Some(activity) => untilIdle(operation, activity, || {
            defaultHostRuntimeTaskSchedulerHost().waitForHostRuntimeDelay(TRANSFER_IDLE.as_millis() as u64)
        }).await,
        None => crate::host_time::timeout(budget, operation).await,
    };
    recordSlowSyncCall(peer, &stage, startedAt);
    match result {
        Ok(response) => response,
        Err(error) => CoreCallResponse::err(id, waitError(peer, &stage, budget, error)),
    }
}

async fn untilIdle<T, D>(
    operation: impl Future<Output = T>, activity: &Activity, mut delay: impl FnMut() -> D,
) -> Result<T, HostError>
where D: Future<Output = Result<(), HostError>> {
    let mut changes = activity.0.subscribe();
    let mut operation = Box::pin(operation);
    loop {
        tokio::select! {
            biased;
            result = &mut operation => return Ok(result),
            changed = changes.changed() => {
                changed.map_err(|_| HostError::new("Synchronization activity stream closed"))?;
            }
            elapsed = delay() => {
                elapsed?;
                return Err(HostError::timeout("No synchronization progress"));
            }
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::future::{pending, ready};

    #[tokio::test]
    async fn idle_timeout_is_transport_failure_with_stage_but_a_broken_timer_is_not() {
        let idle = untilIdle(pending::<()>(), &Activity::default(), || ready(Ok(()))).await.unwrap_err();
        let (_, network, link) = classifySync(async {
            let error = syncLinkError(waitError("peer", "syncRequest", TRANSFER_IDLE, idle));
            assert!(exchangeInterrupted());
            Err::<(), _>(error)
        }).await;
        assert!(network);
        let details: Value = fromCoreValue(link.unwrap().details.unwrap()).unwrap();
        assert_eq!(details, json!({"stage":"syncRequest", "timeoutMs":90_000}));
        let broken = untilIdle(pending::<()>(), &Activity::default(),
            || ready(Err(HostError::new("scheduler stopped")))).await.unwrap_err();
        let (_, network, _) = classifySync(async {
            let error = syncLinkError(waitError("peer", "syncClock", EXCHANGE, broken));
            assert!(exchangeInterrupted());
            Err::<(), _>(error)
        }).await;
        assert!(!network);
    }

    #[tokio::test]
    async fn accepted_activity_renews_only_the_wait_and_never_restarts_the_request() {
        let activity = Activity::default();
        let mut polls = 0;
        let request = std::future::poll_fn(|_| {
            polls += 1;
            if polls == 3 { return std::task::Poll::Ready(42); }
            activity.advance();
            std::task::Poll::Pending
        });
        assert_eq!(untilIdle(request, &activity, || ready(Ok(()))).await.unwrap(), 42);
        assert_eq!(polls, 3);
    }
}
