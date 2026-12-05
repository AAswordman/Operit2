//! Direct Dart transport with one connection-owned Push/Watch session.
//! ABI v6 carries standard Link results and retains encoded source frames.

use crate::BridgeCodec::*;
use crate::BridgeExports;
use crate::BridgeTransport::{
    BridgeStreams, StreamAction, StreamSubmission, WatchDelivery, WATCH_BATCH_CAPACITY,
};
use crate::OperitFlutterBridge;
use futures_util::FutureExt;
use futures_util::{stream::FuturesUnordered, StreamExt};
use operit_host_native_common::DartPort::{recent_post_diagnostics, DartPort, PostCObject};
use operit_host_native_common::SharedBuffer::{
    shared_allocate, shared_data, shared_release, shared_retain, shared_seal, SharedBuffer,
};
use operit_link::{CoreLinkError, CoreLinkSharedClient, CoreLinkOutput};
use std::ffi::{c_char, c_void, CString};
use std::sync::atomic::{AtomicBool, Ordering};
use std::sync::{Arc, OnceLock};
use tokio::sync::mpsc;

pub struct FfiSession {
    bridge: Arc<OperitFlutterBridge>,
    target: OnceLock<Arc<dyn Fn(Vec<NativeFrame>) -> bool + Send + Sync>>,
    outbox: OnceLock<mpsc::Sender<Vec<NativeFrame>>>,
    streams: OnceLock<BridgeStreams>,
    calls: OnceLock<flume::Sender<CallSubmission>>,
    closed: AtomicBool,
}

struct CallSubmission {
    core: Arc<dyn CoreLinkSharedClient + Send + Sync>,
    operation: u32,
    request: i64,
    bytes: Box<[u8]>,
    length: usize,
    buffers: Arc<[operit_link::CoreBytes]>,
}

impl FfiSession {
    /// Hands encoded frames to the nonblocking platform sink without any delivery lock.
    fn postBatch(&self, frames: Vec<NativeFrame>) {
        if self.closed.load(Ordering::Acquire) {
            return;
        }
        let frame_count = frames.len();
        if !self.target.get().expect("FFI session must be connected")(frames) {
            operit_util::AppLogger::AppLogger::w(
                "CoreFfiTransport",
                &format!(
                    "Dart rejected native FFI delivery; closing session pid={} frames={frame_count}",
                    std::process::id(),
                ),
            );
            self.close();
        }
    }

    /// Cancels every source and pending stream operation belonging to this connection.
    pub(crate) fn close(&self) {
        self.closed.store(true, Ordering::Release);
        if let Some(streams) = self.streams.get() {
            streams.close();
        }
    }

    /// Starts one multiplexing owner and one batched delivery task for this Dart connection.
    fn attach(self: &Arc<Self>, post: PostCObject, port: i64) -> bool {
        let port = DartPort::new(post, port);
        self.attachTarget(Arc::new(move |frames| {
            port.sendBatch(frames.into_iter().map(NativeFrame::into_parts).collect())
        }))
    }

    /// Attaches a bounded frame sink while sharing the same Call, Watch and Push execution.
    fn attachTarget(
        self: &Arc<Self>,
        target: Arc<dyn Fn(Vec<NativeFrame>) -> bool + Send + Sync>,
    ) -> bool {
        if self.target.set(target).is_err() {
            return false;
        }
        let scheduler = self.bridge.runtimeTaskScheduler();
        let (outbox, mut events) = mpsc::channel(WATCH_BATCH_CAPACITY);
        let streams = match BridgeStreams::start(
            self.bridge.localCore.clone(),
            scheduler.clone(),
            outbox.clone(),
            watchFrames,
        ) {
            Ok(connection) => connection,
            Err(error) => {
                operit_util::AppLogger::AppLogger::e(
                    "CoreFfiTransport",
                    &format!("Unable to start FFI streams: {error}"),
                );
                return false;
            }
        };
        let mut stopped = streams.stopped();
        if self.outbox.set(outbox).is_err() {
            return false;
        }
        if self.streams.set(streams).is_err() {
            return false;
        }
        let (calls, incoming) = flume::bounded::<CallSubmission>(1024);
        if self.calls.set(calls).is_err() {
            return false;
        }
        // Persistent workers share the Host executor; request bursts do not reschedule it per call.
        for _ in 0..4 {
            let incoming = incoming.clone();
            let mut stopped = self.streams.get().unwrap().stopped();
            let outbox = self.outbox.get().unwrap().clone();
            let weak = Arc::downgrade(self);
            let result = scheduler.scheduleHostRuntimeAsyncTask("operit-connection-call", Box::new(move || Box::pin(async move {
                let mut active = FuturesUnordered::<std::pin::Pin<Box<dyn std::future::Future<Output = NativeFrame>>>>::new();
                // D5: the ANR monitor reports this loop holding a poll for up to 92s, but not
                // which segment holds it. Record each segment so one stall names its own cause.
                let mut segment = 0u64;
                let mut previousSegmentEndedAt = operit_host_api::TimeUtils::currentTimeMillis();
                loop {
                    segment = segment.wrapping_add(1);
                    let segmentStartedAt = operit_host_api::TimeUtils::currentTimeMillis();
                    let enterActive = active.len();
                    // D5: a long gap here means this task was not polled at all between
                    // segments, which is distinct from one segment running slowly.
                    operit_util::AppLogger::AppLogger::v_with_level(
                        "CoreFfiTransport",
                        &format!(
                            "ffi.loop.enter segment={segment} active={enterActive} sinceLastSegmentMs={}",
                            segmentStartedAt - previousSegmentEndedAt,
                        ),
                        operit_util::AppLogger::AppLogger::VERBOSE_LEVEL_3,
                    );
                    tokio::select! {
                        biased;
                        _ = stopped.changed() => return,
                        Some(response) = active.next(), if !active.is_empty() => {
                            let polledAt = operit_host_api::TimeUtils::currentTimeMillis();
                            let mut ready = vec![response];
                            while ready.len() < WATCH_BATCH_CAPACITY {
                                match active.next().now_or_never() {
                                    Some(Some(response)) => ready.push(response),
                                    _ => break,
                                }
                            }
                            let drainedAt = operit_host_api::TimeUtils::currentTimeMillis();
                            // D5: `outbox.send` awaits the delivery channel; a full or stalled
                            // outbox holds this poll without any Core call running.
                            let sendResult = outbox.send(ready).await;
                            let sentAt = operit_host_api::TimeUtils::currentTimeMillis();
                            operit_util::AppLogger::AppLogger::v_with_level(
                                "CoreFfiTransport",
                                &format!(
                                    "ffi.loop.delivered segment={segment} drainMs={} sendMs={} active={}",
                                    drainedAt - polledAt,
                                    sentAt - drainedAt,
                                    active.len(),
                                ),
                                operit_util::AppLogger::AppLogger::VERBOSE_LEVEL_3,
                            );
                            if sendResult.is_err() { return; }
                            previousSegmentEndedAt = sentAt;
                        }
                        submission = incoming.recv_async(), if active.len() < 256 => {
                            let receivedAt = operit_host_api::TimeUtils::currentTimeMillis();
                            let Ok(submission) = submission else { return; };
                            let mut submissions = vec![submission];
                            while submissions.len() < (256 - active.len()).min(WATCH_BATCH_CAPACITY) {
                                match incoming.try_recv() {
                                    Ok(submission) => submissions.push(submission),
                                    Err(_) => break,
                                }
                            }
                            for submission in submissions {
                                let Some(session) = weak.upgrade() else { return; };
                                active.push(Box::pin(async move {
                                    let CallSubmission { core, operation, request, bytes, length, buffers } = submission;
                                    let dispatchStartedAt = operit_host_api::TimeUtils::currentTimeMillis();
                                    let frame = std::panic::AssertUnwindSafe(session.dispatch(core, operation, request, &bytes[..length], buffers))
                                        .catch_unwind().await.unwrap_or_else(|payload| NativeFrame::error(
                                            0, request, "FATAL_CORE_PANIC", BridgeExports::panic_payload_message(payload.as_ref()),
                                        ));
                                    let dispatchElapsedMs = operit_host_api::TimeUtils::currentTimeMillis() - dispatchStartedAt;
                                    // D5: one slow Core call is the other way this poll can hold.
                                    if dispatchElapsedMs >= 1_000 {
                                        operit_util::AppLogger::AppLogger::e(
                                            "CoreFfiTransport",
                                            &format!(
                                                "ffi.dispatch.slow operation={operation} request={request} elapsedMs={dispatchElapsedMs}",
                                            ),
                                        );
                                    }
                                    frame
                                }));
                            }
                            let queuedAt = operit_host_api::TimeUtils::currentTimeMillis();
                            operit_util::AppLogger::AppLogger::v_with_level(
                                "CoreFfiTransport",
                                &format!(
                                    "ffi.loop.queued segment={segment} recvMs={} queueMs={} active={}",
                                    receivedAt - segmentStartedAt,
                                    queuedAt - receivedAt,
                                    active.len(),
                                ),
                                operit_util::AppLogger::AppLogger::VERBOSE_LEVEL_3,
                            );
                            previousSegmentEndedAt = queuedAt;
                        }
                    }
                }
            })));
            if let Err(error) = result {
                operit_util::AppLogger::AppLogger::e(
                    "CoreFfiTransport",
                    &format!("Unable to schedule FFI calls: {error}"),
                );
                self.close();
                return false;
            }
        }
        let weak = Arc::downgrade(self);
        let result = scheduler.scheduleHostRuntimePooledTask(
            "operit-ffi-delivery",
            None,
            Box::pin(async move {
                    let mut batch = Vec::with_capacity(WATCH_BATCH_CAPACITY);
                    loop {
                        tokio::select! {
                            biased;
                            _ = stopped.changed() => return,
                            count = events.recv_many(&mut batch, WATCH_BATCH_CAPACITY) => if count == 0 { return; },
                        }
                        let Some(session) = weak.upgrade() else {
                            return;
                        };
                        session.postBatch(batch.drain(..).flatten().collect());
                    }
            }),
        );
        if let Err(error) = result {
            operit_util::AppLogger::AppLogger::e(
                "CoreFfiTransport",
                &format!("Unable to schedule FFI delivery: {error}"),
            );
            self.close();
            return false;
        }
        true
    }

    /// Creates a socket-owned session without creating or transferring a Dart pointer.
    pub(crate) fn forWire(
        bridge: Arc<OperitFlutterBridge>,
        target: Arc<dyn Fn(Vec<NativeFrame>) -> bool + Send + Sync>,
    ) -> Result<Arc<Self>, String> {
        let session = Self::new(bridge);
        if !session.attachTarget(target) {
            return Err("Unable to attach module Link session".into());
        }
        Ok(session)
    }

    /// Allocates one independently owned connection to an existing Core.
    fn new(bridge: Arc<OperitFlutterBridge>) -> Arc<Self> {
        Arc::new(Self {
            bridge,
            target: OnceLock::new(),
            outbox: OnceLock::new(),
            streams: OnceLock::new(),
            calls: OnceLock::new(),
            closed: AtomicBool::new(false),
        })
    }

    /// Preserves stream order before scheduling independent requests on the Host executor.
    pub(crate) fn submitRequest(
        self: &Arc<Self>,
        operation: u32,
        request: i64,
        bytes: Box<[u8]>,
        length: usize,
        buffers: Arc<[operit_link::CoreBytes]>,
    ) {
        let scheduler = self.bridge.runtimeTaskScheduler();
        let outbox = self.outbox.get().expect("FFI outbox attached").clone();
        let result = match operation {
            1 | 2 | 3 | 5 | 6 => {
                let reply = self.submitStream(operation, request, &bytes[..length], buffers);
                scheduler.scheduleHostRuntimePooledTask(
                    "operit-connection-reply",
                    None,
                    Box::pin(async move {
                        let result = match reply {
                            Ok(reply) => reply.await,
                            Err(error) => Err(error),
                        };
                        let _ = outbox
                            .send(vec![NativeFrame::result(0, request, result)])
                            .await;
                    }),
                )
            }
            _ => self
                .calls
                .get()
                .expect("FFI calls attached")
                .try_send(CallSubmission {
                    core: self.bridge.dispatchClient(),
                    operation,
                    request,
                    bytes,
                    length,
                    buffers,
                })
                .map_err(|error| operit_host_api::HostError::new(error.to_string())),
        };
        if let Err(error) = result {
            self.postBatch(vec![NativeFrame::error(
                0,
                request,
                "FFI_SCHEDULE",
                error.to_string(),
            )]);
        }
    }

    /// Decodes and enqueues stream commands in Dart submission order before scheduling replies.
    fn submitStream(
        &self,
        operation: u32,
        request: i64,
        bytes: &[u8],
        buffers: Arc<[operit_link::CoreBytes]>,
    ) -> Result<StreamSubmission, CoreLinkError> {
        if self.closed.load(Ordering::Acquire) {
            return Err(CoreLinkError::new("FFI_CLOSED", "FFI connection is closed"));
        }
        let action = operit_link::codec::withLinkBuffers(buffers, || match operation {
            1 => decode_native_request::<operit_link::CorePushRequest>(bytes).map(StreamAction::OpenPush),
            2 => decode_native_request::<operit_link::CorePushItem>(bytes).map(StreamAction::PushItem),
            3 => std::str::from_utf8(bytes)
                .map_err(|error| CoreLinkError::internal(error.to_string()))
                .map(|id| StreamAction::ClosePush(id.to_string())),
            6 => operit_link::decodeLink::<(String, i64)>(bytes)
                .map(|(id, tag)| StreamAction::CloseWatch { id, tag })
                .map_err(|error| CoreLinkError::internal(error.to_string())),
            5 => decode_native_watch_stream_request(bytes).map(|(id, watch)| {
                StreamAction::OpenWatch {
                    id,
                    request: watch,
                    tag: request,
                }
            }),
            _ => Err(CoreLinkError::new(
                "FFI_OPERATION",
                "Unknown stream operation",
            )),
        })?;
        Ok(self
            .streams
            .get()
            .expect("FFI stream session must be attached")
            .enqueueForClient(action, self.bridge.dispatchClient()))
    }

    /// Executes independent calls and snapshots without blocking the stream owner's mailbox.
    async fn dispatch(
        &self,
        core: Arc<dyn CoreLinkSharedClient + Send + Sync>,
        operation: u32,
        request: i64,
        bytes: &[u8],
        buffers: Arc<[operit_link::CoreBytes]>,
    ) -> NativeFrame {
        if self.closed.load(Ordering::Acquire) {
            return NativeFrame::error(0, request, "FFI_CLOSED", "FFI connection is closed");
        }
        match operation {
            0 => {
                let result = async {
                    let request = operit_link::codec::withLinkBuffers(buffers, || {
                        decode_native_request::<operit_link::CoreCallRequest>(bytes)
                    })?;
                    core.callOutput(request).await
                }
                .await;
                match result {
                    Ok(CoreLinkOutput::Frame(frame)) => NativeFrame::relay_frame(0, request, None, frame),
                    Ok(CoreLinkOutput::Value(value)) => NativeFrame::result(0, request, Ok(value)),
                    Err(error) => NativeFrame::result(0, request, Err::<(), _>(error)),
                }
            }
            4 => {
                let result = async {
                    let request = operit_link::codec::withLinkBuffers(buffers, || {
                        decode_native_request::<operit_link::CoreWatchRequest>(bytes)
                    })?;
                    CoreLinkSharedClient::watchSnapshotOutput(core.as_ref(), request)
                        .await
                }
                .await;
                match result {
                    Ok(CoreLinkOutput::Frame(frame)) => NativeFrame::relay_frame(0, request, None, frame),
                    Ok(CoreLinkOutput::Value(event)) => NativeFrame::result(0, request, Ok(operit_link::CoreLinkWatchResponse::Snapshot(event))),
                    Err(error) => NativeFrame::result(0, request, Err::<(), _>(error)),
                }
            }
            _ => NativeFrame::error(0, request, "FFI_OPERATION", "Unknown FFI operation"),
        }
    }
}

/// Encodes on the individual source task before it enters the shared ready-frame outbox.
fn watchFrames(delivery: WatchDelivery) -> Vec<NativeFrame> {
    match delivery.event {
        Ok(Some(CoreLinkOutput::Value(event))) => vec![NativeFrame::watch(delivery.tag, &delivery.id, event)],
        Ok(Some(CoreLinkOutput::Frame(frame))) => vec![NativeFrame::relay_frame(1, delivery.tag, Some(&delivery.id), frame)],
        Ok(None) => vec![NativeFrame::empty(3, delivery.tag)],
        Err(error) => vec![
            NativeFrame::result(2, delivery.tag, Err::<(), _>(error)),
            NativeFrame::empty(3, delivery.tag),
        ],
    }
}

impl Drop for FfiSession {
    /// Releases the connection's stream owner while preserving the platform Runtime.
    fn drop(&mut self) {
        self.close();
    }
}

/// Creates a retained ABI-v6 connection from the live runtime owned by the platform host.
#[no_mangle]
pub unsafe extern "C" fn operit_flutter_bridge_ffi_connect(
    handle: *const OperitFlutterBridge,
) -> *mut c_char {
    assert!(!handle.is_null(), "FFI requires a live host runtime");
    Arc::increment_strong_count(handle);
    let session = FfiSession::new(Arc::from_raw(handle));
    connectionDescriptor(
        Arc::into_raw(session) as usize,
        ffi_attach as *const () as usize,
        ffi_submit as *const () as usize,
        ffi_release as *const () as usize,
    )
}

/// Describes only function pointers and allocations that belong to this process.
pub(crate) fn connectionDescriptor(
    session: usize,
    attach: usize,
    submit: usize,
    release: usize,
) -> *mut c_char {
    let descriptor = serde_json::json!({
        "version": 6,
        // Pointer addresses must remain strings across JSON's numeric precision boundary.
        "session": session.to_string(),
        "attach": attach.to_string(),
        "submit": submit.to_string(),
        "allocate": (ffi_allocate as *const () as usize).to_string(),
        "bufferAllocate": (shared_allocate as *const () as usize).to_string(),
        "bufferData": (shared_data as *const () as usize).to_string(),
        "bufferSeal": (shared_seal as *const () as usize).to_string(),
        "bufferRelease": (shared_release as *const () as usize).to_string(),
        "bufferRetain": (shared_retain as *const () as usize).to_string(),
        "free": (ffi_free as *const () as usize).to_string(),
        "release": release.to_string(),
        "reportFailure": (ffi_report_failure as *const () as usize).to_string(),
    });
    CString::new(descriptor.to_string())
        .expect("FFI descriptor JSON")
        .into_raw()
}

/// Records the original Dart receiver failure without scheduling work on the failed session.
unsafe extern "C" fn ffi_report_failure(bytes: *const u8, length: usize) {
    let message = String::from_utf8_lossy(std::slice::from_raw_parts(bytes, length));
    let port = message.split_whitespace().find_map(|field| {
        field
            .strip_prefix("nativePort=")
            .and_then(|value| value.parse().ok())
    });
    let history = recent_post_diagnostics(port);
    // Separate records keep the malformed frame and its neighbors visible in Android logcat.
    for line in message.lines() {
        operit_util::AppLogger::AppLogger::e(
            "CoreFfiTransport",
            &format!("pid={} {line}", std::process::id()),
        );
    }
    for line in history {
        operit_util::AppLogger::AppLogger::e(
            "CoreFfiTransport",
            &format!("pid={} {line}", std::process::id()),
        );
    }
}

/// Installs the VM port and initializes this connection's shared stream owner exactly once.
unsafe extern "C" fn ffi_attach(pointer: *const FfiSession, post: PostCObject, port: i64) -> bool {
    Arc::increment_strong_count(pointer);
    Arc::from_raw(pointer).attach(post, port)
}

/// Allocates request storage that Dart completely initializes before submitting it.
unsafe extern "C" fn ffi_allocate(length: usize) -> *mut u8 {
    Box::into_raw(Box::<[u8]>::new_uninit_slice(length)).cast::<u8>()
}

/// Releases exactly one buffer allocated by the connection's allocator.
unsafe extern "C" fn ffi_free(pointer: *mut u8, length: usize) {
    drop(Box::from_raw(std::ptr::slice_from_raw_parts_mut(
        pointer.cast::<std::mem::MaybeUninit<u8>>(),
        length,
    )));
}

/// Preserves stream ingress order while executing calls and awaiting replies on the Host scheduler.
unsafe extern "C" fn ffi_submit(
    pointer: *const FfiSession,
    operation: u32,
    request: i64,
    bytes: *mut u8,
    length: usize,
    handles: *const *const SharedBuffer,
    handle_count: usize,
) {
    Arc::increment_strong_count(pointer);
    let session = Arc::from_raw(pointer);
    let width = std::mem::size_of::<usize>();
    let allocation_length = (length + width - 1) / width * width + handle_count * width;
    let bytes = Box::from_raw(std::ptr::slice_from_raw_parts_mut(bytes, allocation_length));
    let buffers: Arc<[operit_link::CoreBytes]> = (0..handle_count)
        .map(|index| SharedBuffer::retain(*handles.add(index)))
        .collect();
    session.submitRequest(operation, request, bytes, length, buffers);
}

/// Detaches Dart and cancels all streams without destroying the platform runtime.
unsafe extern "C" fn ffi_release(pointer: *mut c_void) {
    let session = Arc::from_raw(pointer.cast::<FfiSession>());
    session.close();
}
