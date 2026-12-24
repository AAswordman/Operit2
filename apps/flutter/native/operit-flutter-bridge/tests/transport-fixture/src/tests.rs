use super::*;
use async_trait::async_trait;
use operit_host_native_common::NativeHostRuntimeTaskSchedulerHost;
use operit_link::{
    CoreEvent, CoreEventKind, CoreEventStream, CoreLinkError, CoreLinkPushSession, CorePushRequest,
    CoreValue, CoreWatchRequest,
};
use std::cell::Cell;
use std::collections::HashMap;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::{mpsc as blocking, Mutex};
use tokio::sync::{mpsc, oneshot};

mod performance;

type Gate = (oneshot::Sender<()>, blocking::Receiver<()>);

#[derive(Default)]
struct ScriptedCore {
    call: Mutex<Option<Gate>>,
    pending_calls: Mutex<HashMap<String, (oneshot::Sender<()>, oneshot::Receiver<()>)>>,
    streams: Mutex<HashMap<String, CoreEventStream>>,
    fast_calls_started: AtomicUsize,
}

#[async_trait(?Send)]
impl CoreLinkSharedClient for ScriptedCore {
    /// Provides independently controlled synchronous and asynchronous calls.
    async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
        if request.methodName == "block" {
            let (entered, released) = self.call.lock().unwrap().take().unwrap();
            entered.send(()).unwrap();
            let _ = released.recv();
        }
        if request.methodName == "wait" {
            let (entered, released) = self.pending_calls.lock().unwrap().remove(&request.requestId.0).unwrap();
            entered.send(()).unwrap();
            released.await.unwrap();
        }
        if request.requestId.0 == "fast-call" {
            self.fast_calls_started.fetch_add(1, Ordering::Relaxed);
        }
        CoreCallResponse::ok(request.requestId, request.args)
    }

    /// Keeps snapshot operations outside this scripted scenario.
    async fn watchSnapshot(&self, _: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        unreachable!()
    }

    /// Transfers each independently controlled source into the real bridge owner.
    async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        Ok(self
            .streams
            .lock()
            .unwrap()
            .remove(&request.propertyName)
            .unwrap())
    }

    /// Keeps push operations outside this mixed Call/Watch scenario.
    async fn openPush(
        &self,
        _: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        unreachable!()
    }
}

struct Receipt {
    kind: u8,
    tag: i64,
    value: CoreValue,
}

/// Reads the correlation, frame kind and value emitted by the production transport.
fn receipt(frame: BridgeCodec::NativeFrame) -> Receipt {
    let (bytes, buffers) = frame.into_parts();
    let kind = bytes[0];
    let tag = i64::from_le_bytes(bytes[1..9].try_into().unwrap());
    let value = operit_link::codec::withLinkBuffers(buffers.into(), || match kind {
        0 => BridgeCodec::decode_snapshot::<Result<CoreValue, CoreLinkError>>(
            operit_link::decodeLink(&bytes[9..]).unwrap(),
        )
        .unwrap(),
        1 => {
            let (_, buffer): (String, operit_link::CoreBuffer) =
                operit_link::decodeLink(&bytes[9..]).unwrap();
            let result: Result<operit_link::CoreLinkWatchResponse, CoreLinkError> =
                BridgeCodec::decode_snapshot(buffer);
            let operit_link::CoreLinkWatchResponse::Event(event) = result.unwrap() else {
                panic!("Event required");
            };
            event.value
        }
        3 => CoreValue::Null,
        _ => panic!("Unexpected delivery kind={kind} tag={tag}"),
    });
    Receipt { kind, tag, value }
}

/// Creates a sequenced source event whose order can be checked after transport encoding.
fn event(sequence: u64) -> CoreEvent {
    CoreEvent {
        requestId: None,
        target: "test".into(),
        propertyName: "value".into(),
        kind: CoreEventKind::Changed,
        value: CoreValue::Unsigned(sequence),
    }
}

/// Passes an encoded operation through the actual native connection submission API.
fn submit(session: &Arc<FfiTransport::FfiSession>, operation: u32, tag: i64, bytes: Vec<u8>) {
    let length = bytes.len();
    session.submitRequest(
        operation,
        tag,
        bytes.into_boxed_slice(),
        length,
        Arc::from([]),
    );
}

/// Opens a production watch and requires its encoded acknowledgement to arrive.
async fn open(
    session: &Arc<FfiTransport::FfiSession>,
    received: &mut mpsc::UnboundedReceiver<Receipt>,
    tag: i64,
) {
    let id = format!("stream-{tag}");
    submit(
        session,
        5,
        tag,
        operit_link::encodeLink((&id, &id, "test", &id, CoreValue::Null)).unwrap(),
    );
    let ack = received.recv().await.unwrap();
    assert_eq!((ack.kind, ack.tag), (0, tag));
    assert_eq!(ack.value, CoreValue::String(id));
}

/// Checks real FFI delivery while a call and a source poll block, including ANR and recovery.
#[tokio::test]
async fn blocked_call_and_slow_stream_leave_eight_streams_and_replies_live() {
    let scheduler = Arc::new(NativeHostRuntimeTaskSchedulerHost::new());
    let logs = Arc::new(Mutex::new(Vec::<String>::new()));
    let captured = logs.clone();
    operit_host_api::setHostLogSink(Arc::new(move |tag, message| {
        eprintln!("{tag}: {message}");
        captured.lock().unwrap().push(format!("{tag}: {message}"));
    }));
    let (call_entered, call_started) = oneshot::channel();
    let (release_call, call_released) = blocking::channel();
    let release_call_on_timeout = release_call.clone();
    let core = Arc::new(ScriptedCore::default());
    *core.call.lock().unwrap() = Some((call_entered, call_released));
    let mut healthy = Vec::new();
    for tag in 1..=8 {
        let (sender, stream) = CoreEventStream::channel();
        core.streams
            .lock()
            .unwrap()
            .insert(format!("stream-{tag}"), stream);
        healthy.push(sender);
    }
    let (slow_entered, slow_started) = oneshot::channel();
    let (release_slow, slow_released) = blocking::channel();
    let (slow, values) = mpsc::unbounded_channel();
    let mut slow_entered = Some(slow_entered);
    core.streams.lock().unwrap().insert(
        "stream-50".into(),
        CoreEventStream::fromMappedReceiver(values, move |sequence| {
            if let Some(entered) = slow_entered.take() {
                entered.send(()).unwrap();
                let _ = slow_released.recv();
            }
            Some(event(sequence))
        }),
    );
    let (sporadic, stream) = CoreEventStream::channel();
    core.streams
        .lock()
        .unwrap()
        .insert("stream-51".into(), stream);
    let (delivered, mut received) = mpsc::unbounded_channel();
    let bridge = Arc::new(OperitFlutterBridge {
        localCore: core.clone(),
        scheduler: scheduler.clone(),
    });
    let session = FfiTransport::FfiSession::forWire(
        bridge,
        Arc::new(move |frames| {
            for frame in frames {
                if delivered.send(receipt(frame)).is_err() {
                    return false;
                }
            }
            true
        }),
    )
    .unwrap();
    let phase = Cell::new("opening original subscriptions");
    let round = Cell::new(0);
    let received_in_round = Cell::new(0);
    let received_mask = Cell::new(0u16);
    let scenario = async {
        for tag in (1..=4).chain([50, 51]) {
            open(&session, &mut received, tag).await;
        }
        submit(
            &session,
            0,
            10_000,
            operit_link::encodeLink(("blocked-call", "test", "block", CoreValue::Unsigned(999)))
                .unwrap(),
        );
        phase.set("waiting for blocked Call");
        call_started.await.unwrap();
        slow.send(0).unwrap();
        phase.set("waiting for blocked Watch poll");
        slow_started.await.unwrap();
        // Exercise the same process-wide observer without replacing its publisher in a unit test.
        let mutex = Arc::new(tokio::sync::Mutex::new(()));
        let owner = operit_host_api::tracked_lock!("fixture.lock", mutex);
        let mut waiting = Box::pin(operit_host_api::anr::observe("fixture.wait", async {
            let _guard = operit_host_api::tracked_lock!("fixture.lock", mutex);
        }));
        assert!(futures_util::poll!(waiting.as_mut()).is_pending());
        phase.set("opening subscriptions during both blocks");
        for tag in 5..=8 {
            open(&session, &mut received, tag).await;
        }
        let started = scheduler.monotonicTimeMillis().unwrap();
        let mut slow_count = 0;
        let mut rounds = 0u64;
        let mut max_round_ms = 0;
        phase.set("receiving mixed traffic before release");
        while scheduler.monotonicTimeMillis().unwrap() - started < 2_400 {
            round.set(rounds);
            received_in_round.set(0);
            received_mask.set(0);
            let round_started = scheduler.monotonicTimeMillis().unwrap();
            for sender in &healthy {
                sender.send(event(rounds)).unwrap();
            }
            let sporadic_ready = rounds % 4 == 0;
            if sporadic_ready {
                sporadic.send(event(slow_count)).unwrap();
            }
            submit(
                &session,
                0,
                20_000,
                operit_link::encodeLink(("fast-call", "test", "echo", CoreValue::Unsigned(rounds)))
                    .unwrap(),
            );
            submit(
                &session,
                6,
                30_000,
                operit_link::encodeLink(("absent", 0i64)).unwrap(),
            );
            let mut seen = [false; 8];
            let (mut replied, mut cancelled, mut sporadic_seen) = (false, false, false);
            for index in 0..(10 + usize::from(sporadic_ready)) {
                let receipt = received.recv().await.unwrap();
                received_in_round.set(index + 1);
                let bit = match (receipt.kind, receipt.tag) {
                    (1, tag @ 1..=8) => tag - 1,
                    (1, 51) => 8,
                    (0, 20_000) => 9,
                    (0, 30_000) => 10,
                    _ => 15,
                };
                received_mask.set(received_mask.get() | (1 << bit));
                match (receipt.kind, receipt.tag) {
                    (1, tag @ 1..=8) => {
                        assert!(!seen[tag as usize - 1]);
                        seen[tag as usize - 1] = true;
                        assert_eq!(receipt.value, CoreValue::Unsigned(rounds));
                    }
                    (1, 51) => {
                        assert_eq!(receipt.value, CoreValue::Unsigned(slow_count));
                        sporadic_seen = true;
                    }
                    (0, 20_000) => {
                        assert_eq!(receipt.value, CoreValue::Unsigned(rounds));
                        replied = true;
                    }
                    (0, 30_000) => cancelled = true,
                    (kind, tag) => {
                        panic!("Blocked work or unexpected frame arrived: kind={kind} tag={tag}")
                    }
                }
            }
            assert!(seen.into_iter().all(|seen| seen) && replied && cancelled);
            assert_eq!(sporadic_seen, sporadic_ready);
            slow_count += u64::from(sporadic_ready);
            max_round_ms =
                max_round_ms.max(scheduler.monotonicTimeMillis().unwrap() - round_started);
            rounds += 1;
            scheduler.waitForHostRuntimeDelay(20).await.unwrap();
        }
        let before_release = logs.lock().unwrap().clone();
        let mut waiters = before_release.iter().filter(|line| {
            line.starts_with("HostOperationANR: operation=fixture.lock ") && line.contains("phase=waiting")
        });
        let waiter = waiters.next().expect("lock wait reported before release");
        assert!(waiters.next().is_none());
        assert!(waiter.contains("ownerId=") && waiter.contains("phase=holding"));
        assert!(waiter.contains("ownerStack=") && waiter.contains("entryStack="));
        assert!(waiter.contains("fixture.wait#") && waiter.contains("tests.rs:"));
        assert!(before_release.iter().any(|line| line.starts_with("HostOperationANR: operation=fixture.wait ")
            && line.contains("phase=pending")));
        drop(waiting);
        drop(owner);
        assert!(mutex.try_lock().is_ok());
        assert!(before_release.iter().any(|line| line.starts_with("HostOperationANR: operation=ffi.call method=block request=blocked-call")
            && line.contains("phase=executing") && line.contains("FfiTransport.rs:") && line.contains("entryStack=")));
        assert!(before_release.iter().any(|line| line
            .starts_with("HostRuntimeANR: ANR task=operit-connection-call ")
            && line.contains("active=[operation=ffi.call method=block request=blocked-call")
            && line.ends_with("phase=polling")));
        assert!(before_release.iter().any(|line| line
            .starts_with("HostRuntimeANR: ANR task=operit-bridge-watch id=stream-50 ")
            && line.ends_with("phase=polling")));
        assert!(!before_release
            .iter()
            .any(|line| line.starts_with("HostRuntimeANR: ANR task=operit-ffi-delivery ")));
        assert_eq!(
            before_release
                .iter()
                .filter(|line| line.starts_with("HostRuntimeANR:"))
                .count(),
            2
        );
        release_call.send(()).unwrap();
        release_slow.send(()).unwrap();
        phase.set("waiting for previously blocked work to recover");
        let mut recovered = Vec::new();
        for _ in 0..2 {
            let receipt = received.recv().await.unwrap();
            recovered.push((receipt.kind, receipt.tag, receipt.value));
        }
        assert!(recovered.contains(&(0, 10_000, CoreValue::Unsigned(999))));
        assert!(recovered.contains(&(1, 50, CoreValue::Unsigned(0))));
        for tag in 1..=8 {
            submit(
                &session,
                6,
                40_000 + tag,
                operit_link::encodeLink((format!("stream-{tag}"), tag)).unwrap(),
            );
        }
        let mut closed = 0;
        let mut acknowledgements = 0;
        phase.set("waiting for final cancellation acknowledgements and terminal frames");
        for _ in 0..16 {
            let receipt = received.recv().await.unwrap();
            match receipt.kind {
                0 => acknowledgements += 1,
                3 => closed += 1,
                _ => panic!("Unexpected close frame"),
            }
        }
        assert_eq!((acknowledgements, closed), (8, 8));
        println!("mixed transport: healthyFrames={} sporadicFrames={slow_count} fastCalls={rounds} controlReplies={rounds} maxRoundMs={max_round_ms}; blocked call + blocked source both reported ANR before release; recovery and 8 closes passed", rounds * 8);
        session.close();
    };
    let timed_out = tokio::select! {
        _ = scheduler.waitForHostRuntimeDelay(10_000) => true,
        _ = scenario => false,
    };
    if timed_out {
        let before_release = core.fast_calls_started.load(Ordering::Relaxed);
        let _ = release_call_on_timeout.send(());
        let recovered_call = tokio::select! {
            _ = scheduler.waitForHostRuntimeDelay(500) => false,
            found = async {
                while let Some(frame) = received.recv().await {
                    if (frame.kind, frame.tag) == (0, 20_000) { return true; }
                }
                false
            } => found,
        };
        let _ = release_slow.send(());
        session.close();
        panic!("Mixed transport stalled while {}, round={}, frames={}, receivedMask={:#05x}, fastCallsStartedBeforeRelease={before_release}, fastCallRecoveredAfterReleasingBlockedCall={recovered_call}", phase.get(), round.get(), received_in_round.get(), received_mask.get());
    }
}

/// Keeps a yielded Call alive through repeated idle wakes and a sustained burst of new Calls.
#[tokio::test]
async fn yielded_call_survives_idle_wakes_and_sustained_ingress() {
    let scheduler = Arc::new(NativeHostRuntimeTaskSchedulerHost::new());
    let core = Arc::new(ScriptedCore::default());
    const PENDING: i64 = 16;
    const WATCH_TAG: i64 = 50_000;
    let mut gates = Vec::new();
    for tag in 1..=PENDING {
        let (entered, pending) = oneshot::channel();
        let (release, released) = oneshot::channel();
        core.pending_calls.lock().unwrap().insert(format!("pending-{tag}"), (entered, released));
        gates.push((tag, pending, release));
    }
    let (watch, stream) = CoreEventStream::channel();
    core.streams.lock().unwrap().insert(format!("stream-{WATCH_TAG}"), stream);
    let (delivered, mut received) = mpsc::unbounded_channel();
    let session = FfiTransport::FfiSession::forWire(
        Arc::new(OperitFlutterBridge { localCore: core, scheduler: scheduler.clone() }),
        Arc::new(move |frames| frames.into_iter().all(|frame| delivered.send(receipt(frame)).is_ok())),
    ).unwrap();
    let scenario = async {
        let mut releases = Vec::new();
        for (tag, pending, release) in gates {
            submit(&session, 0, -tag, operit_link::encodeLink((format!("pending-{tag}"), "test", "wait", CoreValue::Null)).unwrap());
            releases.push((pending, release));
        }
        let mut replies = Vec::new();
        for (pending, release) in releases {
            pending.await.unwrap();
            replies.push(release);
        }
        open(&session, &mut received, WATCH_TAG).await;
        watch.send(event(7)).unwrap();
        let update = received.recv().await.unwrap();
        assert_eq!((update.tag, update.value), (WATCH_TAG, CoreValue::Unsigned(7)));
        let echo = |tag, method| {
            submit(&session, 0, tag, operit_link::encodeLink(("burst", "test", method, CoreValue::Unsigned(tag as u64))).unwrap());
        };
        for tag in 1..=16 {
            scheduler.waitForHostRuntimeDelay(2).await.unwrap();
            echo(tag, "echo");
            assert_eq!(received.recv().await.unwrap().tag, tag);
        }

        const TOTAL: usize = 20_000;
        const WINDOW: usize = 128;
        let started = scheduler.monotonicTimeMillis().unwrap();
        let mut seen = vec![false; TOTAL];
        for index in 0..WINDOW {
            echo(index as i64 + 17, "echo");
        }
        let mut completed = 0;
        let mut resumed = std::collections::BTreeSet::new();
        while completed < TOTAL || resumed.len() < PENDING as usize {
            let reply = received.recv().await.unwrap();
            assert_eq!(reply.kind, 0);
            if reply.tag < 0 {
                assert!(completed >= TOTAL / 2);
                assert!((-PENDING..=-1).contains(&reply.tag));
                assert!(resumed.insert(reply.tag));
                continue;
            }
            let index = usize::try_from(reply.tag - 17).expect("unexpected Call reply");
            assert_eq!(reply.value, CoreValue::Unsigned(reply.tag as u64));
            assert!(!std::mem::replace(&mut seen[index], true), "duplicate Call reply");
            if completed + WINDOW < TOTAL {
                echo((completed + WINDOW) as i64 + 17, "echo");
            }
            completed += 1;
            if completed == TOTAL / 2 {
                for release in replies.drain(..).rev() {
                    release.send(()).unwrap();
                }
            }
        }
        let elapsed = scheduler.monotonicTimeMillis().unwrap() - started;
        println!("Completed {TOTAL} Calls with {WINDOW} outstanding in {elapsed} ms");
    };
    tokio::select! {
        _ = scheduler.waitForHostRuntimeDelay(10_000) => panic!("Call burst stalled"),
        _ = scenario => {},
    }
    session.close();
}

/// Parks a delivery sink, fills its outbox, then checks ordering and recovery.
#[tokio::test]
async fn blocked_delivery_fills_outbox_and_delays_call_and_cancel_replies() {
    let scheduler = Arc::new(NativeHostRuntimeTaskSchedulerHost::new());
    let core = Arc::new(ScriptedCore::default());
    let (values, source) = mpsc::unbounded_channel();
    let source_polls = Arc::new(AtomicUsize::new(0));
    let observed_polls = source_polls.clone();
    let capacity = BridgeTransport::WATCH_BATCH_CAPACITY;
    let (saturation, filled) = oneshot::channel();
    let mut saturated = Some(saturation);
    core.streams.lock().unwrap().insert(
        "stream-1".into(),
        CoreEventStream::fromMappedReceiver(source, move |sequence| {
            if observed_polls.fetch_add(1, Ordering::Relaxed) == capacity {
                let _ = saturated.take().unwrap().send(());
            }
            Some(event(sequence))
        }),
    );
    let (entered, in_sink) = oneshot::channel();
    let (release, released) = blocking::channel();
    let gate = Mutex::new(Some((entered, released)));
    let (delivered, mut received) = mpsc::unbounded_channel();
    let session = FfiTransport::FfiSession::forWire(
        Arc::new(OperitFlutterBridge {
            localCore: core,
            scheduler: scheduler.clone(),
        }),
        Arc::new(move |frames| {
            for frame in frames {
                let received = receipt(frame);
                if received.tag == 100 {
                    let (entered, released) = gate.lock().unwrap().take().unwrap();
                    let _ = entered.send(());
                    let _ = released.recv();
                }
                if delivered.send(received).is_err() {
                    return false;
                }
            }
            true
        }),
    )
    .unwrap();
    let scenario = async {
        open(&session, &mut received, 1).await;
        submit(
            &session,
            0,
            100,
            operit_link::encodeLink(("park", "test", "echo", CoreValue::Null)).unwrap(),
        );
        in_sink.await.unwrap();
        for sequence in 0..(capacity * 2) as u64 {
            values.send(sequence).unwrap();
        }
        filled.await.unwrap();
        submit(
            &session,
            0,
            101,
            operit_link::encodeLink(("healthy", "test", "echo", CoreValue::Unsigned(42))).unwrap(),
        );
        submit(
            &session,
            6,
            102,
            operit_link::encodeLink(("stream-1", 1i64)).unwrap(),
        );
        values.closed().await;
        scheduler.waitForHostRuntimeDelay(250).await.unwrap();
        assert!(matches!(
            received.try_recv(),
            Err(mpsc::error::TryRecvError::Empty)
        ));
        assert_eq!(source_polls.load(Ordering::Relaxed), capacity + 1);
        release.send(()).unwrap();
        assert_eq!(received.recv().await.unwrap().tag, 100);
        for sequence in 0..capacity as u64 {
            let next = received.recv().await.unwrap();
            assert_eq!(
                (next.kind, next.tag, next.value),
                (1, 1, CoreValue::Unsigned(sequence))
            );
        }
        let mut terminal = Vec::new();
        for _ in 0..3 {
            let next = received.recv().await.unwrap();
            terminal.push((next.kind, next.tag, next.value));
        }
        assert!(terminal.contains(&(0, 101, CoreValue::Unsigned(42))));
        assert!(terminal
            .iter()
            .any(|(kind, tag, _)| (*kind, *tag) == (0, 102)));
        assert!(terminal.contains(&(3, 1, CoreValue::Null)));
        assert_eq!(source_polls.load(Ordering::Relaxed), capacity + 1);
        println!("blocked delivery held 250 ms, {capacity} queued Watch events drained before healthy Call and cancellation");
    };
    tokio::select! {
        _ = scheduler.waitForHostRuntimeDelay(10_000) => panic!("Saturated outbox scenario stalled"),
        _ = scenario => {},
    }
    session.close();
}
