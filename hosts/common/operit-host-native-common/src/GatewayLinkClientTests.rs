use super::super::GatewayLinkTransport::serve_link_connection;
use super::*;
use operit_link::{CoreEventKind, CoreRequestId};
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Mutex;

#[derive(Default)]
struct State {
    connections: AtomicUsize,
    active_connections: AtomicUsize,
    closed_watches: AtomicUsize,
    push_values: Mutex<Vec<CoreValue>>,
    closed_pushes: AtomicUsize,
    snapshot: Mutex<Option<CoreValue>>,
}

#[derive(Clone)]
struct Echo(Arc<State>);

struct ConnectionGuard(Arc<State>);
impl Drop for ConnectionGuard {
    /// Observes the actual carrier closing, independently of business requests.
    fn drop(&mut self) {
        self.0.active_connections.fetch_sub(1, Ordering::Relaxed);
    }
}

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
        if request.methodName == "frozen" {
            return CoreCallResponse::ok(request.requestId, self.0.snapshot.lock().unwrap().as_ref().unwrap().clone());
        }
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
                state.active_connections.fetch_add(1, Ordering::Relaxed);
                let (server, client) = tokio::io::duplex(8192);
                tokio::task::spawn_local(async move {
                    let _connection = ConnectionGuard(state.clone());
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

/// A failed call keeps its cause, and later requests use a fresh carrier.
#[tokio::test]
async fn failed_rpc_reconnects_for_new_calls_without_replaying_calls() {
    tokio::task::LocalSet::new().run_until(async {
        let connections = Arc::new(AtomicUsize::new(0));
        let state = Arc::new(State::default());
        let connect: GatewayConnector = Arc::new({
            let connections = connections.clone();
            move |_| {
                let first = connections.fetch_add(1, Ordering::Relaxed) == 0;
                let state = state.clone();
                Box::pin(async move {
                    let (mut server, client) = tokio::io::duplex(8192);
                    tokio::task::spawn_local(async move {
                        if first {
                            read_link_frame(&mut server, &mut BytesMut::new()).await.unwrap();
                            // The server has received the call, but the response cannot be read.
                            tokio::io::AsyncWriteExt::write_all(&mut server, &[0; 4]).await.unwrap();
                        } else {
                            let _ = serve_link_connection(Box::new(server), Echo(state)).await;
                        }
                    });
                    Ok(Box::new(client) as ControlStream)
                })
            }
        });
        let client = GatewayCoreLinkClient::with_connector("unused".into(), connect);
        let first = CoreLinkSharedClient::call(
            &client, CoreCallRequest::new("first", "echo", "echo", CoreValue::Null),
        ).await.result.unwrap_err();
        assert_eq!(first.code, "GATEWAY_TRANSPORT");
        assert_eq!(first.message, "Gateway Link frame length is outside the allowed range");
        assert_eq!(connections.load(Ordering::Relaxed), 1);
        for id in ["second", "third"] {
            let reply = CoreLinkSharedClient::call(
                &client, CoreCallRequest::new(id, "echo", "echo", CoreValue::Bool(true)),
            ).await;
            assert_eq!(reply.requestId, CoreRequestId::new(id));
            assert_eq!(reply.result.unwrap(), CoreValue::Bool(true));
        }
        assert_eq!(connections.load(Ordering::Relaxed), 2);
    }).await;
}

/// One oversized payload fails only its own request; the carrier stays healthy for later calls
/// instead of poisoning the connection and leaving concurrent plugin actions in a zombie state.
#[tokio::test]
async fn oversized_payload_fails_one_request_without_poisoning_the_connection() {
    tokio::task::LocalSet::new().run_until(async {
        let (client, state) = client();
        // Exceeds MAX_LINK_FRAME_BYTES without allocating the whole buffer: a huge String payload.
        let oversized = "x".repeat(super::MAX_LINK_FRAME_BYTES + 16);
        let error = CoreLinkSharedClient::call(
            &client, CoreCallRequest::new("huge", "echo", "echo", CoreValue::String(oversized)),
        ).await.result.unwrap_err();
        assert_eq!(error.code, "GATEWAY_PAYLOAD_TOO_LARGE");
        // The same carrier continues serving normal traffic without reconnecting.
        for (id, payload) in [
            ("after-1", CoreValue::Bool(true)),
            ("after-2", CoreValue::Bool(false)),
        ] {
            let reply = CoreLinkSharedClient::call(
                &client, CoreCallRequest::new(id, "echo", "echo", payload.clone()),
            ).await;
            assert_eq!(reply.requestId, CoreRequestId::new(id), "correlation is preserved");
            assert_eq!(reply.result.unwrap(), payload, "echo must round-trip");
        }
        assert_eq!(state.connections.load(Ordering::Relaxed), 1, "the carrier must not reconnect");
    }).await;
}

/// An idle frontend keeps one carrier, and dropping its last clone closes that carrier.
#[tokio::test]
async fn idle_frontend_connection_follows_the_last_client_clone() {
    tokio::task::LocalSet::new().run_until(async {
        let (client, state) = client();
        client.connect().await.unwrap();
        let second = client.clone();
        second.connect().await.unwrap();
        assert_eq!(state.connections.load(Ordering::Relaxed), 1);
        drop(client);
        tokio::task::yield_now().await;
        assert_eq!(state.active_connections.load(Ordering::Relaxed), 1);
        drop(second);
        tokio::time::timeout(std::time::Duration::from_secs(1), async {
            while state.active_connections.load(Ordering::Relaxed) != 0 {
                tokio::task::yield_now().await;
            }
        }).await.unwrap();
    }).await;
}

/// Encoded and typed consumers share correlation, errors, watch ordering and cancellation.
#[tokio::test]
async fn relay_outputs_preserve_standard_frames_and_watch_ownership() {
    tokio::task::LocalSet::new().run_until(async {
        let (client, state) = client();
        let output = client.callOutput(CoreCallRequest::new("raw", "echo", "echo", CoreValue::Bytes(vec![7; 65536].into()))).await.unwrap();
        let CoreLinkOutput::Frame(frame) = output else { panic!("encoded frame required"); };
        assert_eq!(frame.request_id, "raw");
        let CoreLinkResponse::Call(response) = frame.decode().unwrap() else { panic!("call required"); };
        assert_eq!(response.result.unwrap(), CoreValue::Bytes(vec![7; 65536].into()));
        let output = client.callOutput(CoreCallRequest::new("error", "echo", "error", CoreValue::Null)).await.unwrap();
        let CoreLinkOutput::Frame(frame) = output else { panic!("encoded frame required"); };
        let CoreLinkResponse::Call(response) = frame.decode().unwrap() else { panic!("call required"); };
        assert_eq!(response.result.unwrap_err().code, "SERVICE");
        let request = CoreWatchRequest::new("watch", "echo", "items", CoreValue::Null);
        let CoreLinkOutput::Frame(frame) = client.watchSnapshotOutput(request.clone()).await.unwrap() else { panic!("encoded snapshot required"); };
        assert_eq!(frame.kind, CoreLinkFrameKind::WatchSnapshot);
        let mut stream = client.watchOutput(request).await.unwrap();
        for index in 0..100 {
            let output = stream.recv().await.unwrap().unwrap();
            assert!(matches!(output, CoreLinkOutput::Frame(_)));
            assert_eq!(output.into_event().unwrap().value, CoreValue::Bytes(vec![index; 65536].into()));
        }
        assert!(stream.recv().await.is_none());
        drop(stream);
        let mut stream = client.watchOutput(CoreWatchRequest::new("cancel", "echo", "items", CoreValue::Null)).await.unwrap();
        stream.recv().await.unwrap().unwrap();
        drop(stream);
        tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while state.closed_watches.load(Ordering::Relaxed) != 2 { tokio::task::yield_now().await; }
        }).await.unwrap();
        assert!(client.watchOutput(CoreWatchRequest::new("bad", "echo", "error", CoreValue::Null)).await.is_err());
    }).await;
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

/// Publication belongs to the immutable value and survives unrelated traffic and client replacement.
#[tokio::test]
async fn frozen_publication_follows_value_ownership_and_revision() {
    tokio::task::LocalSet::new().run_until(async {
        let (first_client, state) = client();
        *state.snapshot.lock().unwrap() = Some(operit_link::codec::freezeLink(vec!["old"; 10_000]).unwrap());
        let first = first_client.callOutput(CoreCallRequest::new("first", "echo", "frozen", CoreValue::Null)).await.unwrap();
        let CoreLinkOutput::Frame(first) = first else { panic!("frame expected") };
        let retained = first.buffers[0].clone();
        let old_bytes = retained.to_vec();
        for index in 0..40 {
            let _ = first_client.callOutput(CoreCallRequest::new(format!("other-{index}"), "echo", "echo", CoreValue::Bytes(vec![index as u8; 4096].into()))).await.unwrap();
        }
        let second_client = GatewayCoreLinkClient::with_connector(first_client.socket_path.clone(), first_client.connect.clone());
        drop(first_client);
        let second = second_client.callOutput(CoreCallRequest::new("second", "echo", "frozen", CoreValue::Null)).await.unwrap();
        let CoreLinkOutput::Frame(second) = second else { panic!("frame expected") };
        assert_eq!(retained.as_ptr(), second.buffers[0].as_ptr());
        *state.snapshot.lock().unwrap() = Some(operit_link::codec::freezeLink(vec!["new"; 10_000]).unwrap());
        let changed = second_client.callOutput(CoreCallRequest::new("changed", "echo", "frozen", CoreValue::Null)).await.unwrap();
        let CoreLinkOutput::Frame(changed) = changed else { panic!("frame expected") };
        assert_ne!(retained.as_ptr(), changed.buffers[0].as_ptr());
        assert_eq!(retained.as_ref(), old_bytes.as_slice());
        let CoreLinkResponse::Call(response) = changed.decode().unwrap() else { panic!("call expected") };
        assert_eq!(operit_link::fromCoreValue::<Vec<String>>(response.result.unwrap()).unwrap()[9999], "new");
    }).await;
}
