use super::super::GatewayLinkTransport::serve_link_connection;
use super::*;
use operit_link::{CoreEventKind, CoreRequestId};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Default)]
struct State {
    connections: AtomicUsize,
    closed_watches: AtomicUsize,
    push_values: Mutex<Vec<CoreValue>>,
    closed_pushes: AtomicUsize,
}

#[derive(Clone)]
struct Echo(Arc<State>);

/// Generates binary stream items for the real standard session dispatcher.
fn event(request: &CoreWatchRequest, index: u8) -> CoreEvent {
    CoreEvent {
        requestId: Some(request.requestId.clone()),
        target: request.target.clone(),
        propertyName: request.propertyName.clone(),
        kind: CoreEventKind::Snapshot,
        value: CoreValue::Bytes(vec![index; 65536].into()),
    }
}

#[async_trait::async_trait(?Send)]
impl CoreLinkClient for Echo {
    /// Returns data or the original service error without a gateway envelope.
    async fn call(&mut self, request: CoreCallRequest) -> CoreCallResponse {
        if request.methodName == "error" {
            return CoreCallResponse::err(
                request.requestId,
                CoreLinkError::new("SERVICE", "original error"),
            );
        }
        if request.methodName == "slow" {
            tokio::time::sleep(std::time::Duration::from_millis(100)).await;
        }
        CoreCallResponse::ok(request.requestId, request.args)
    }
    /// Returns a typed binary snapshot.
    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &mut self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        Ok(event(&request, 255))
    }
    /// Queues a complete stream immediately after its opening acknowledgement.
    async fn watch(&mut self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        if request.propertyName == "error" {
            return Err(CoreLinkError::new("WATCH", "opening error"));
        }
        let (sender, stream) = CoreEventStream::channel();
        for index in 0..100 {
            sender.send(event(&request, index)).unwrap();
        }
        let state = self.0.clone();
        Ok(stream.withOnClose(move || {
            state.closed_watches.fetch_add(1, Ordering::Relaxed);
        }))
    }
    /// Uses CoreLinkSession's own push ordering and close rules.
    #[allow(non_snake_case)]
    async fn openPush(
        &mut self,
        _request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        Ok(Box::new(Push(self.0.clone())))
    }
}

struct Push(Arc<State>);
#[async_trait::async_trait]
impl CoreLinkPushSession for Push {
    /// Records the exact binary input delivered through standard Push messages.
    async fn send(&mut self, value: CoreValue) -> Result<(), CoreLinkError> {
        self.0.push_values.lock().unwrap().push(value);
        Ok(())
    }
    /// Records an acknowledged source close.
    async fn close(self: Box<Self>) -> Result<(), CoreLinkError> {
        self.0.closed_pushes.fetch_add(1, Ordering::Relaxed);
        Ok(())
    }
}

/// Connects a real adapter to CoreLinkSession through a fragmented in-memory carrier.
fn client() -> (GatewayCoreLinkClient, Arc<State>) {
    let state = Arc::new(State::default());
    let connect: GatewayConnector = Arc::new({
        let state = state.clone();
        move |_| {
            let state = state.clone();
            Box::pin(async move {
                state.connections.fetch_add(1, Ordering::Relaxed);
                let (server, client) = tokio::io::duplex(8192);
                tokio::task::spawn_local(async move {
                    let _ = serve_link_connection(Box::new(server), Echo(state)).await;
                });
                Ok(Box::new(client) as ControlStream)
            })
        }
    });
    (
        GatewayCoreLinkClient::with_connector("unused".into(), connect),
        state,
    )
}

/// Checks connection reuse, binary integrity, service failure isolation and concurrent pressure.
#[tokio::test]
async fn standard_calls_reuse_connections_and_preserve_service_errors() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let (client, state) = client();
            let bytes = CoreValue::Bytes(
                (0..65536)
                    .map(|index| index as u8)
                    .collect::<Vec<_>>()
                    .into(),
            );
            for index in 0..100 {
                let mut request = CoreCallRequest::new(
                    format!("sequential-{index}"),
                    "echo",
                    "echo",
                    bytes.clone(),
                );
                request.args = bytes.clone();
                assert_eq!(
                    CoreLinkSharedClient::call(&client, request)
                        .await
                        .result
                        .unwrap(),
                    bytes
                );
            }
            assert_eq!(state.connections.load(Ordering::Relaxed), 1);
            let failure = CoreLinkSharedClient::call(
                &client,
                CoreCallRequest::new("failure", "echo", "error", CoreValue::Null),
            )
            .await;
            assert_eq!(failure.result.unwrap_err().code, "SERVICE");
            let mut tasks = tokio::task::JoinSet::new();
            for index in 0..100 {
                let client = client.clone();
                let bytes = bytes.clone();
                tasks.spawn_local(async move {
                    let mut request = CoreCallRequest::new(
                        format!("concurrent-{index}"),
                        "echo",
                        "echo",
                        bytes.clone(),
                    );
                    request.args = bytes.clone();
                    assert_eq!(
                        CoreLinkSharedClient::call(&client, request)
                            .await
                            .result
                            .unwrap(),
                        bytes
                    );
                });
            }
            while let Some(result) = tasks.join_next().await {
                result.unwrap();
            }
            assert_eq!(state.connections.load(Ordering::Relaxed), 1);
        })
        .await;
}

/// Exercises the existing session's Watch and Push behavior with binary frames and cancellation.
#[tokio::test]
async fn standard_streams_preserve_open_events_close_and_cancellation() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let (client, state) = client();
            let request = CoreWatchRequest::new("watch", "echo", "values", CoreValue::Null);
            assert_eq!(
                CoreLinkSharedClient::watchSnapshot(&client, request.clone())
                    .await
                    .unwrap(),
                event(&request, 255)
            );
            let mut stream = CoreLinkSharedClient::watch(&client, request.clone())
                .await
                .unwrap();
            for index in 0..100 {
                assert_eq!(stream.recv().await.unwrap(), event(&request, index));
            }
            assert!(stream.recv().await.is_none());
            let failure = CoreLinkSharedClient::watch(
                &client,
                CoreWatchRequest::new("error", "echo", "error", CoreValue::Null),
            )
            .await;
            assert!(matches!(failure, Err(CoreLinkError { code, .. }) if code == "WATCH"));
            let mut cancelled = CoreLinkSharedClient::watch(&client, request).await.unwrap();
            assert!(cancelled.recv().await.is_some());
            drop(cancelled);
            tokio::time::timeout(std::time::Duration::from_secs(2), async {
                while state.closed_watches.load(Ordering::Relaxed) < 2 {
                    tokio::task::yield_now().await;
                }
            })
            .await
            .unwrap();
            let mut push = CoreLinkSharedClient::openPush(
                &client,
                CorePushRequest::new("push", "echo", "input"),
            )
            .await
            .unwrap();
            for index in 0..100 {
                push.send(CoreValue::Bytes(vec![index; 1024].into()))
                    .await
                    .unwrap();
            }
            push.close().await.unwrap();
            assert_eq!(state.closed_pushes.load(Ordering::Relaxed), 1);
            let values = state.push_values.lock().unwrap();
            assert_eq!(values.len(), 100);
            for (index, value) in values.iter().enumerate() {
                assert_eq!(*value, CoreValue::Bytes(vec![index as u8; 1024].into()));
            }
        })
        .await;
}

/// A cancelled request keeps its correlation until consumed and cannot steal a later response.
#[tokio::test]
async fn cancelled_calls_cannot_consume_a_later_response() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let (client, state) = client();
            let slow = CoreCallRequest::new("cancelled", "echo", "slow", CoreValue::Null);
            assert!(tokio::time::timeout(
                std::time::Duration::from_millis(20),
                CoreLinkSharedClient::call(&client, slow)
            )
            .await
            .is_err());
            assert_eq!(state.connections.load(Ordering::Relaxed), 1);
            let response = tokio::time::timeout(
                std::time::Duration::from_millis(30),
                CoreLinkSharedClient::call(
                    &client,
                    CoreCallRequest::new("later", "echo", "echo", CoreValue::Null),
                ),
            )
            .await
            .expect("an independent fast call must finish before the cancelled slow call");
            assert_eq!(response.requestId, CoreRequestId::new("later"));
            assert!(response.result.is_ok());
            assert_eq!(state.connections.load(Ordering::Relaxed), 1);
            tokio::time::sleep(std::time::Duration::from_millis(110)).await;
            let after = CoreLinkSharedClient::call(
                &client,
                CoreCallRequest::new("after-cancelled-response", "echo", "echo", CoreValue::Null),
            )
            .await;
            assert!(after.result.is_ok());
            assert_eq!(state.connections.load(Ordering::Relaxed), 1);
        })
        .await;
}
