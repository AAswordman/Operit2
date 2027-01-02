use super::*;
use std::sync::Mutex as StdMutex;
use operit_host_api::{
    HostError, HostResult, HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTaskSchedulerHost,
    HostRuntimeTurnFuture,
};
use operit_peer_link::{PeerEndpoint, PeerTransport};

#[derive(Default)]
struct RecordingScheduler {
    tasks: StdMutex<Vec<(String, HostRuntimeAsyncTask)>>,
    reject: std::sync::atomic::AtomicBool,
}
impl HostRuntimeTaskSchedulerHost for RecordingScheduler {
    fn monotonicTimeMillis(&self) -> HostResult<u64> {
        Ok(100)
    }
    fn scheduleHostRuntimeAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        if self.reject.load(Ordering::Relaxed) {
            return Err(HostError::new("scheduler unavailable"));
        }
        self.tasks.lock().unwrap().push((name.into(), task));
        Ok(())
    }
    fn scheduleHostRuntimeCooperativeAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        self.scheduleHostRuntimeAsyncTask(name, task)
    }
    fn scheduleHostRuntimeTask(&self, _: &str, _: HostRuntimeTask) -> HostResult<()> {
        unreachable!()
    }
    fn scheduleDelayedHostRuntimeTask(
        &self,
        _: &str,
        _: u64,
        _: HostRuntimeTask,
    ) -> HostResult<()> {
        unreachable!()
    }
    fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture {
        Box::pin(std::future::pending())
    }
}

struct UnusedPeer(PeerEndpoint);
#[async_trait::async_trait]
impl PeerConnection for UnusedPeer {
    fn source(&self) -> &PeerEndpoint {
        &self.0
    }
    fn target(&self) -> &PeerEndpoint {
        &self.0
    }
    fn transport(&self) -> PeerTransport {
        PeerTransport::WebSocket
    }
    async fn send(&self, _: PeerMessage) -> Result<(), String> {
        unreachable!()
    }
    async fn receive(&self) -> Result<Option<PeerMessage>, String> {
        unreachable!()
    }
    async fn close(&self) {
        unreachable!()
    }
}

/// Creates a bidirectional channel whose Host tasks are recorded without running.
fn channel(scheduler: Arc<RecordingScheduler>) -> Arc<MultiplexedChannel> {
    let raw = Arc::new(UnusedPeer(PeerEndpoint {
        nodeId: "test".into(),
        address: "unused".into(),
    }));
    let encrypted = Channel::new(raw, &[7; 32], b"test", true, operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES).unwrap();
    let side = super::super::dispatch::InboundSide::new(
        super::super::single_channel_tests::service(), "test".into(), "test".into(),
        super::super::dispatch::Authorization::Inbound);
    MultiplexedChannel::start(encrypted, scheduler, side, || {}).unwrap()
}

/// No Tokio runtime exists on this thread: a dropped watch must use its own Host.
#[test]
fn watchCloseUsesTheOwningSchedulerWithoutAmbientTokio() {
    let scheduler = Arc::new(RecordingScheduler::default());
    let channel = channel(scheduler.clone());
    let (_sender, receiver) = mpsc::unbounded_channel();
    let stream =
        CoreEventStream::<operit_link::CoreEvent>::new(receiver).withOnClose(channel.watchCloseCallback("watch-1".into()));
    drop(stream);
    let names = scheduler
        .tasks
        .lock()
        .unwrap()
        .drain(..)
        .map(|(name, _)| name)
        .collect::<Vec<_>>();
    assert_eq!(
        names,
        [
            "peer-multiplexed-reader",
            "peer-multiplexed-dispatch",
            "peer-multiplexed-watch-close"
        ]
    );
    assert!(!channel.isFailed());
}

/// A rejected close task synchronously fails pending calls and releases Watch queues.
#[test]
fn failedWatchCloseSchedulingIsReportedWithoutFallback() {
    let scheduler = Arc::new(RecordingScheduler::default());
    let channel = channel(scheduler.clone());
    let (pending, mut response) = mpsc::unbounded_channel();
    channel.registerReply("call:pending", pending, 1).unwrap();
    let (watch, mut events) = mpsc::unbounded_channel();
    channel.registerWatch("watch-pending", watch).unwrap();
    scheduler.reject.store(true, Ordering::Relaxed);
    let (_sender, receiver) = mpsc::unbounded_channel();
    let stream =
        CoreEventStream::<operit_link::CoreEvent>::new(receiver).withOnClose(channel.watchCloseCallback("watch-1".into()));
    drop(stream);
    assert!(channel.isFailed());
    assert!(matches!(response.try_recv(), Ok(Err(error)) if error.message.contains("scheduler unavailable")));
    assert!(matches!(events.try_recv(), Err(mpsc::error::TryRecvError::Disconnected)));
    assert!(channel.inboundRequests.load().is_none());
    scheduler.tasks.lock().unwrap().clear();
}


#[tokio::test]
async fn duplicate_correlation_does_not_cancel_the_original_request() {
    let channel = channel(Arc::new(RecordingScheduler::default()));
    let (sender, mut receiver) = mpsc::unbounded_channel();
    channel.registerReply("call:same-id", sender, 1).unwrap();
    let duplicate = channel.exchange(CoreLinkRequest::Call(CoreCallRequest::new(
        "same-id", "test", "read", CoreValue::Null,
    ))).await.unwrap_err();
    assert!(duplicate.message.contains("already in flight"));
    channel.dispatchResponse(CoreLinkResponse::Call(CoreCallResponse::ok(
        CoreRequestId("same-id".into()), CoreValue::Null,
    ))).await.unwrap();
    assert!(matches!(receiver.recv().await.unwrap().unwrap().decodeWith(decodeLink).unwrap(), CoreLinkResponse::Call(CoreCallResponse { result: Ok(CoreValue::Null), .. })));
}

/// Delay acknowledgements independently of the writer to check the blob window and close barrier.
#[tokio::test]
async fn sync_push_pipelines_items_and_checks_every_reply_before_close() {
    use super::super::{dispatch, single_channel_tests};
    use futures_util::FutureExt;
    let service = single_channel_tests::service();
    let scheduler = Arc::new(RecordingScheduler::default());
    let raw = Arc::new(PausedPeer {
        endpoint: PeerEndpoint { nodeId: "peer".into(), address: "memory".into() },
        sent: StdMutex::default(), entered: tokio::sync::Notify::new(), release: tokio::sync::Semaphore::new(1),
    });
    let writer = Channel::new(raw.clone(), &[7; 32], b"push", true, operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES).unwrap();
    let side = dispatch::InboundSide::new(service.clone(), "peer".into(), "test".into(), dispatch::Authorization::Inbound);
    let channel = MultiplexedChannel::start(writer, scheduler.clone(), side, || {}).unwrap();
    let reply = |result| channel.dispatchResponse(CoreLinkResponse::Push { pushId: "sync".into(), result });
    let route = RoutedCoreRequest {
        spaceId: "space".into(), originNodeId: "self".into(), targetNodeId: "peer".into(),
        ttl: 4, routeKind: RoutedCoreRequestKind::Target,
        payload: CorePushRequest::new("sync", crate::PeerRouter::NODE_SYNC_TARGET, "syncReceiveBlobs"),
    };
    let mut open = Box::pin(dispatch::openChannelPush(channel.clone(), scheduler, route));
    assert!(futures_util::poll!(&mut open).is_pending());
    reply(Ok(CoreLinkPushResponse::Opened)).await.unwrap();
    let mut push = open.now_or_never().unwrap().unwrap();
    for n in 0..3 {
        push.send(CoreValue::Bytes(vec![n].into())).now_or_never().unwrap().unwrap();
    }
    let mut fourth = push.send(CoreValue::Bytes(vec![3].into()));
    assert!(futures_util::poll!(&mut fourth).is_pending());
    assert_eq!(raw.sent.lock().unwrap().len(), 5);
    reply(Ok(CoreLinkPushResponse::ItemAccepted { sequence: 0 })).await.unwrap();
    fourth.now_or_never().unwrap().unwrap();
    let mut close = push.close();
    for sequence in 1..4 {
        assert!(futures_util::poll!(&mut close).is_pending());
        assert_eq!(raw.sent.lock().unwrap().len(), 5);
        reply(Ok(CoreLinkPushResponse::ItemAccepted { sequence })).await.unwrap();
    }
    assert!(futures_util::poll!(&mut close).is_pending());
    assert_eq!(raw.sent.lock().unwrap().len(), 6);
    reply(Ok(CoreLinkPushResponse::Closed)).await.unwrap();
    close.now_or_never().unwrap().unwrap();
    assert!(channel.routes.load().pending.is_empty());
}

/// Records ciphertext while the first write deliberately holds the authenticated writer.
struct PausedPeer {
    endpoint: PeerEndpoint,
    sent: StdMutex<std::collections::VecDeque<PeerMessage>>,
    entered: tokio::sync::Notify,
    release: tokio::sync::Semaphore,
}
#[async_trait::async_trait]
impl PeerConnection for PausedPeer {
    /// Supplies the test carrier identity.
    fn source(&self) -> &PeerEndpoint { &self.endpoint }
    /// Supplies the test carrier destination.
    fn target(&self) -> &PeerEndpoint { &self.endpoint }
    /// Uses the same authenticated writer as a serial Host carrier.
    fn transport(&self) -> PeerTransport { PeerTransport::Serial }
    /// Pauses only the first frame so a competing operation must wait behind the burst.
    async fn send(&self, message: PeerMessage) -> Result<(), String> {
        let first = {
            let mut sent = self.sent.lock().unwrap();
            sent.push_back(message);
            sent.len() == 1
        };
        if first {
            self.entered.notify_one();
            self.release.acquire().await.unwrap().forget();
        }
        Ok(())
    }
    /// Replays the recorded ciphertext for verification by the peer's decrypting reader.
    async fn receive(&self) -> Result<Option<PeerMessage>, String> { Ok(self.sent.lock().unwrap().pop_front()) }
    /// Closes this in-memory carrier without further work.
    async fn close(&self) {}
}

/// A competing control message runs between complete events while fragmented events stay intact.
#[tokio::test]
async fn delayed_watch_burst_yields_between_complete_messages() {
    for prepared in [false, true] {
    let raw = Arc::new(PausedPeer {
        endpoint: PeerEndpoint { nodeId: "peer".into(), address: "memory".into() },
        sent: StdMutex::default(), entered: tokio::sync::Notify::new(), release: tokio::sync::Semaphore::new(0),
    });
    let sender = Channel::new(raw.clone(), &[7; 32], b"burst", true, operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES).unwrap();
    let receiver = Channel::new(raw.clone(), &[7; 32], b"burst", false, operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES).unwrap();
    let event = |id: &str| PeerMessage::Response(CoreLinkResponse::Watch {
        requestId: CoreRequestId::new("watch"), result: Ok(CoreLinkWatchResponse::Event(CoreEvent {
            requestId: None, target: "test".into(), propertyName: "state".into(),
            kind: CoreEventKind::Changed, value: CoreValue::String(id.into()),
        })),
    });
    let burst = async {
        let messages = vec![event(&"first".repeat(20_000)), event("second")];
        if prepared {
            sender.sendEncodedBatch(messages.into_iter().map(|message| encodeLink(message).unwrap()).collect()).await
        } else { sender.sendBatch(messages).await }
    };
    let competing = async {
        raw.entered.notified().await;
        let call = sender.send(PeerMessage::Request(CoreLinkRequest::Call(CoreCallRequest::new("call", "test", "read", CoreValue::Null))));
        tokio::pin!(call);
        assert!(futures_util::poll!(&mut call).is_pending());
        raw.release.add_permits(1);
        call.await.unwrap();
    };
    let (result, ()) = tokio::join!(burst, competing);
    result.unwrap();
    for (index, expected) in ["first".repeat(20_000), "second".into()].into_iter().enumerate() {
        if index == 1 {
            assert!(matches!(receiver.receive().await.unwrap(), Some(PeerMessage::Request(CoreLinkRequest::Call(request))) if request.requestId.0 == "call"));
        }
        let retained = {
            let sent = raw.sent.lock().unwrap();
            match sent.front().unwrap() {
                PeerMessage::Request(CoreLinkRequest::Call(request)) => match &request.args {
                    CoreValue::Bytes(bytes) => bytes.clone(),
                    _ => panic!("encrypted bytes expected"),
                },
                _ => panic!("encrypted Call expected"),
            }
        };
        let before = retained.to_vec();
        assert!(matches!(receiver.receive().await.unwrap(), Some(PeerMessage::Response(CoreLinkResponse::Watch {
            result: Ok(CoreLinkWatchResponse::Event(CoreEvent { value: CoreValue::String(value), .. })), ..
        })) if value == expected));
        assert_eq!(retained.as_ref(), before.as_slice(), "decrypt must not mutate another reader's ciphertext");
    }
    assert!(receiver.receive().await.unwrap().is_none());
    }
}

/// Cancellation after the first fragment poisons the writer instead of splicing in a new message.
#[tokio::test]
async fn interrupted_fragmented_send_cannot_be_reused() {
    let raw = Arc::new(PausedPeer {
        endpoint: PeerEndpoint { nodeId: "peer".into(), address: "memory".into() },
        sent: StdMutex::default(), entered: tokio::sync::Notify::new(), release: tokio::sync::Semaphore::new(0),
    });
    let sender = Channel::new(raw.clone(), &[7; 32], b"cancelled-send", true, 8192).unwrap();
    {
        let send = sender.sendEncodedBatch(vec![vec![42; 24 * 1024]]);
        tokio::pin!(send);
        assert!(futures_util::poll!(&mut send).is_pending());
        assert_eq!(raw.sent.lock().unwrap().len(), 1);
    }
    let failure = sender.sendEncodedBatch(vec![vec![7]]).await.unwrap_err();
    assert!(failure.message.contains("write was interrupted"));
    assert_eq!(raw.sent.lock().unwrap().len(), 1);
}

/// Exposes transport failures independently of authenticated envelope validation.
struct FailedPeer {
    endpoint: PeerEndpoint,
    readFailure: bool,
}

#[async_trait::async_trait]
impl PeerConnection for FailedPeer {
    /// Supplies the fixture's authenticated endpoint.
    fn source(&self) -> &PeerEndpoint { &self.endpoint }
    /// Supplies the fixture's authenticated destination.
    fn target(&self) -> &PeerEndpoint { &self.endpoint }
    /// Exercises the common session layer above a TCP carrier.
    fn transport(&self) -> PeerTransport { PeerTransport::Tcp }
    /// Reports an I/O failure without accepting any ciphertext.
    async fn send(&self, _: PeerMessage) -> Result<(), String> { Err("socket write failed".into()) }
    /// Distinguishes a carrier read failure from a clean remote EOF.
    async fn receive(&self) -> Result<Option<PeerMessage>, String> {
        if self.readFailure { Err("socket read failed".into()) } else { Ok(None) }
    }
    /// Releases the fixture's carrier without additional asynchronous work.
    async fn close(&self) {}
}

/// Transport shutdown releases pending operations and watches with a connection error.
#[tokio::test]
async fn carrier_shutdown_is_not_an_authentication_failure() {
    for readFailure in [false, true] {
        let raw = Arc::new(FailedPeer {
            endpoint: PeerEndpoint { nodeId: "peer".into(), address: "memory".into() }, readFailure,
        });
        let encrypted = Channel::new(raw, &[7; 32], b"shutdown", true,
            operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES).unwrap();
        let side = super::super::dispatch::InboundSide::new(
            super::super::single_channel_tests::service(), "peer".into(), "pairing".into(),
            super::super::dispatch::Authorization::Inbound);
        let scheduler = Arc::new(RecordingScheduler::default());
        let channel = MultiplexedChannel::start(encrypted, scheduler.clone(), side, || {}).unwrap();
        let (pending, mut response) = mpsc::unbounded_channel();
        channel.registerReply("call:waiting", pending, 1).unwrap();
        let (watch, mut events) = mpsc::unbounded_channel();
        channel.registerWatch("watch:waiting", watch).unwrap();
        channel.clone().readLoop(100).await;
        let failure = response.recv().await.unwrap().err().unwrap();
        assert_eq!(failure.code, "PEER_CONNECTION_CLOSED");
        assert_eq!(failure.message, if readFailure { "socket read failed" } else { "Authenticated channel closed by peer" });
        assert!(channel.isFailed());
        assert!(channel.routes.load().pending.is_empty());
        assert!(matches!(events.try_recv(), Err(mpsc::error::TryRecvError::Disconnected)));
        assert!(channel.inboundRequests.load().is_none());
        scheduler.tasks.lock().unwrap().clear();
    }
}

/// A failed ciphertext write retains its I/O cause and never reports bad credentials.
#[tokio::test]
async fn carrier_write_failure_preserves_transport_provenance() {
    let raw = Arc::new(FailedPeer {
        endpoint: PeerEndpoint { nodeId: "peer".into(), address: "memory".into() }, readFailure: false,
    });
    let channel = Channel::new(raw, &[7; 32], b"write-failure", true,
        operit_peer_link::DEFAULT_MAX_PEER_MESSAGE_BYTES).unwrap();
    let failure = channel.send(MultiplexedChannel::control("probe".into(), "ping")).await.unwrap_err();
    assert_eq!(failure.code, "PEER_SEND_FAILED");
    assert_eq!(failure.message, "socket write failed");
}

/// Compact responses retain standard wire encoding and transfer their byte allocation.
#[test]
fn compact_response_preserves_wire_and_allocation() {
    assert_eq!(std::mem::size_of::<EncodedMessage<PeerMessage>>(), std::mem::size_of::<Vec<u8>>());
    let response = CoreLinkResponse::Call(CoreCallResponse::ok(CoreRequestId::new("compact"), CoreValue::String("payload".into())));
    let expected = encodeLink(PeerMessage::Response(response.clone())).unwrap();
    let mut stored = EncodedMessage::new(response).unwrap();
    let pointer = stored.bytesMut().as_ptr();
    let bytes = stored.intoBytes();
    assert_eq!(bytes.as_ptr(), pointer);
    assert_eq!(bytes, expected);
    assert!(matches!(PeerMessage::decode(&bytes).unwrap(), PeerMessage::Response(CoreLinkResponse::Call(response)) if response.requestId.0 == "compact"));
}

/// The reader forwards large Calls and replies without expanding their payloads.
#[tokio::test]
async fn compact_calls_stay_encoded_through_correlation_and_dispatch_queues() {
    let scheduler = Arc::new(RecordingScheduler::default());
    let channel = channel(scheduler);
    let payload = CoreValue::List((0..64).map(|index| CoreValue::String(format!("payload {index}").repeat(20))).collect());
    let request = PeerMessage::Request(CoreLinkRequest::Call(CoreCallRequest::new("deferred", "test", "call", payload.clone())));
    for named in [false, true] {
        let bytes = if named { encodeLink(toCoreValue(&request).unwrap()).unwrap() } else { encodeLink(&request).unwrap() };
        let pointer = bytes.as_ptr();
        let (sent, mut received) = mpsc::unbounded_channel();
        channel.inboundRequests.store(Some(Arc::new(sent)));
        let message = EncodedMessage::fromBytes(bytes);
        let header = message.callHeader().unwrap();
        channel.routeIncoming(message, header).await.unwrap();
        let mut queued = received.recv().await.unwrap();
        assert_eq!(queued.bytesMut().as_ptr(), pointer);
        assert_eq!(encodeLink(queued.decodeWith(PeerMessage::decode).unwrap()).unwrap(), encodeLink(&request).unwrap());
    }
    let response = CoreLinkResponse::Call(CoreCallResponse::ok(CoreRequestId::new("deferred"), payload));
    let bytes = encodeLink(&response).unwrap();
    let pointer = bytes.as_ptr();
    let (sent, mut received) = mpsc::unbounded_channel();
    channel.registerReply("call:deferred", sent, 1).unwrap();
    let message = EncodedMessage::fromBytes(bytes);
    let header = message.callHeader().unwrap();
    channel.routeIncoming(message, header).await.unwrap();
    let mut queued = received.recv().await.unwrap().unwrap();
    assert_eq!(queued.bytesMut().as_ptr(), pointer);
    assert_eq!(queued.decodeWith(decodeLink).unwrap(), response);
}
