//! Exercises production FFI framing, scheduling, stream ownership and VM delivery.
//! Only the application Core is replaced with a deterministic binary echo source.
#![allow(non_snake_case, dead_code)]

#[path = "../src/BridgeCodec.rs"]
mod BridgeCodec;
#[path = "../src/BridgeTransport.rs"]
mod BridgeTransport;
#[path = "../src/FfiTransport.rs"]
mod FfiTransport;

use async_trait::async_trait;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_host_native_common::DartPort::{DartObject, PostCObject};
use operit_host_native_common::NativeHostRuntimeTaskSchedulerHost;
use operit_link::*;
use serde::Deserialize;
use std::ffi::{c_char, CString};
use std::sync::atomic::{AtomicU32, AtomicUsize, Ordering};
use std::sync::{Arc, Condvar, Mutex, Once, OnceLock};
use tokio::sync::Notify;

mod BridgeExports {
    /// Preserves the original panic message at the production reply boundary.
    pub(crate) fn panic_payload_message(payload: &(dyn std::any::Any + Send)) -> String {
        if let Some(message) = payload.downcast_ref::<String>() {
            message.clone()
        } else if let Some(message) = payload.downcast_ref::<&str>() {
            message.to_string()
        } else {
            "Non-string fixture panic".into()
        }
    }
}

pub struct OperitFlutterBridge {
    localCore: Arc<dyn CoreLinkSharedClient + Send + Sync>,
}

impl OperitFlutterBridge {
    /// Captures the selected source before work enters the production FFI mailbox.
    fn dispatchClient(&self) -> Arc<dyn CoreLinkSharedClient + Send + Sync> {
        self.localCore.clone()
    }
    /// Uses the production multithreaded Host scheduler for requests and delivery.
    fn runtimeTaskScheduler(&self) -> Arc<dyn HostRuntimeTaskSchedulerHost> {
        Arc::new(NativeHostRuntimeTaskSchedulerHost::new())
    }

    /// Replaces application dispatch while retaining the production transport.
    fn prepareCall(&self, request: CoreCallRequest) -> PreparedCall {
        PreparedCall(self.localCore.clone(), request)
    }
}

struct PreparedCall(Arc<dyn CoreLinkSharedClient + Send + Sync>, CoreCallRequest);

impl PreparedCall {
    /// Executes one source call through the same interface as the real Core.
    async fn execute(self) -> CoreCallResponse {
        self.0.call(self.1).await
    }
}

struct ReceiverSource;

static GATES: Mutex<(u32, u32)> = Mutex::new((0, 0));
static RELEASE_BLOCKING: Condvar = Condvar::new();
static RELEASE_ASYNC: Notify = Notify::const_new();
static VM_POST: OnceLock<PostCObject> = OnceLock::new();
static POST_GATE: AtomicU32 = AtomicU32::new(0);
static ACCEPTED_POSTS: AtomicUsize = AtomicUsize::new(0);

/// Installs a controllable wrapper around the actual Dart VM callback.
#[no_mangle]
pub unsafe extern "C" fn ffi_receiver_attach_probe(
    session: *const FfiTransport::FfiSession, post: PostCObject, port: i64,
) -> bool {
    assert!(std::ptr::fn_addr_eq(*VM_POST.get_or_init(|| post), post));
    FfiTransport::ffi_attach(session, monitored_post, port)
}

/// Counts completed VM posts and optionally parks one invocation before posting.
unsafe extern "C" fn monitored_post(port: i64, message: *mut DartObject) -> bool {
    let gate = POST_GATE.swap(0, Ordering::AcqRel);
    if gate != 0 {
        ffi_receiver_block(gate);
    }
    let accepted = VM_POST.get().unwrap()(port, message);
    if accepted {
        ACCEPTED_POSTS.fetch_add(1, Ordering::Relaxed);
    }
    accepted
}

/// Arms the next VM post on a connection configured with the probe.
#[no_mangle]
pub extern "C" fn ffi_receiver_arm_post_gate(gate: u32) {
    POST_GATE.store(gate, Ordering::Release);
}

/// Samples a live session's outstanding bounded outbox slots.
#[no_mangle]
pub unsafe extern "C" fn ffi_receiver_outbox_depth(session: *const FfiTransport::FfiSession) -> usize {
    (*session).outboxDepth()
}

/// Counts messages accepted by the VM on probe connections.
#[no_mangle]
pub extern "C" fn ffi_receiver_accepted_posts() -> usize {
    ACCEPTED_POSTS.load(Ordering::Relaxed)
}

/// Holds a real worker or isolate until the test releases this gate.
#[no_mangle]
pub extern "C" fn ffi_receiver_block(gate: u32) {
    let mut gates = GATES.lock().unwrap();
    gates.0 |= gate;
    drop(RELEASE_BLOCKING.wait_while(gates, |state| state.1 & gate == 0).unwrap());
}

/// Holds one request without holding its executor worker.
async fn wait_for_release(gate: u32) {
    GATES.lock().unwrap().0 |= gate;
    loop {
        let notification = RELEASE_ASYNC.notified();
        tokio::pin!(notification);
        notification.as_mut().enable();
        if GATES.lock().unwrap().1 & gate != 0 {
            return;
        }
        notification.await;
    }
}

/// Reports the gates actually reached by requests or the Dart receiver.
#[no_mangle]
pub extern "C" fn ffi_receiver_entered() -> u32 {
    GATES.lock().unwrap().0
}

/// Releases the selected gates, including requests that reach them during cleanup.
#[no_mangle]
pub extern "C" fn ffi_receiver_release(gates: u32) {
    GATES.lock().unwrap().1 |= gates;
    RELEASE_BLOCKING.notify_all();
    RELEASE_ASYNC.notify_waiters();
}

/// Occupies cooperative workers independently of the Call queue under test.
#[no_mangle]
pub extern "C" fn ffi_receiver_block_workers(mut gates: u32) -> bool {
    let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
    while gates != 0 {
        let gate = 1 << gates.trailing_zeros();
        gates &= !gate;
        if scheduler.scheduleHostRuntimePooledTask(
            "ffi-receiver-fixture-blocker", None, Box::pin(async move { ffi_receiver_block(gate) }),
        ).is_err() {
            return false;
        }
    }
    true
}

struct OrderedPush(u64);

#[async_trait]
impl CoreLinkPushSession for OrderedPush {
    /// Checks that each input reaches Core once and in order.
    async fn send(&mut self, value: CoreValue) -> Result<(), CoreLinkError> {
        if value != CoreValue::Unsigned(self.0) {
            return Err(CoreLinkError::internal("Unexpected fixture Push value"));
        }
        self.0 += 1;
        Ok(())
    }

    /// Accepts completion after all ordered values were delivered.
    async fn close(self: Box<Self>) -> Result<(), CoreLinkError> {
        Ok(())
    }
}

#[derive(Deserialize)]
struct WatchInput {
    count: usize,
    seed: usize,
    size: usize,
    gate: Option<u32>,
}

/// Builds recognizable binary aliases, slices and zero-length allocations.
fn value(seed: usize, size: usize) -> CoreValue {
    let bytes = CoreBytes::from(vec![(seed % 251) as u8; size]);
    let slice = bytes.slice(size / 2..);
    CoreValue::List(vec![
        CoreValue::Unsigned(seed as u64),
        CoreValue::Bytes(bytes.clone()),
        CoreValue::Bytes(bytes),
        CoreValue::Bytes(slice),
        CoreValue::Bytes(CoreBytes::new()),
    ])
}

#[async_trait(?Send)]
impl CoreLinkSharedClient for ReceiverSource {
    /// Produces out-of-order normal replies and ordinary business errors.
    async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
        tokio::task::yield_now().await;
        match request.methodName.as_str() {
            "block" => ffi_receiver_block(fromCoreValue(request.args.clone()).unwrap()),
            "suspend" => wait_for_release(fromCoreValue(request.args.clone()).unwrap()).await,
            _ => {}
        }
        if request.methodName == "error" {
            return CoreCallResponse::err(
                request.requestId,
                CoreLinkError::new("FIXTURE_ERROR", "Ordinary source failure"),
            );
        }
        CoreCallResponse::ok(request.requestId, request.args)
    }

    /// Encodes snapshot replies through the production event serializer.
    async fn watchSnapshot(&self, request: CoreWatchRequest) -> Result<CoreEvent, CoreLinkError> {
        Ok(CoreEvent {
            requestId: Some(request.requestId),
            target: request.target,
            propertyName: request.propertyName,
            kind: CoreEventKind::Snapshot,
            value: request.args,
        })
    }

    /// Opens one ordered input sink for the mixed traffic tests.
    async fn openPush(
        &self,
        _: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        Ok(Box::new(OrderedPush(0)))
    }

    /// Interleaves finite binary sources with slow openings and cancellation.
    async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        if request.propertyName == "slow" {
            NativeHostRuntimeTaskSchedulerHost::new().waitForHostRuntimeDelay(5).await
                .map_err(|error| CoreLinkError::internal(error.to_string()))?;
        }
        if request.propertyName == "error" {
            return Err(CoreLinkError::new(
                "FIXTURE_ERROR",
                "Ordinary watch failure",
            ));
        }
        if request.propertyName == "panic" {
            panic!("Watch opening panicked");
        }
        let input: WatchInput = fromCoreValue(request.args)
            .map_err(|error| CoreLinkError::internal(error.to_string()))?;
        if let Some(gate) = input.gate {
            wait_for_release(gate).await;
        }
        let (sender, stream) = CoreEventStream::channel();
        // Fill a bounded test burst before returning so early completion may race the reply.
        for index in 0..input.count {
            sender
                .send(CoreEvent {
                    requestId: Some(request.requestId.clone()),
                    target: request.target.clone(),
                    propertyName: request.propertyName.clone(),
                    kind: if index + 1 == input.count {
                        CoreEventKind::Completed
                    } else {
                        CoreEventKind::Changed
                    },
                    value: value(input.seed + index, input.size),
                })
                .map_err(|error| CoreLinkError::internal(error.to_string()))?;
        }
        Ok(stream)
    }
}

/// Opens an independent production ABI-v6 session without booting application services.
#[no_mangle]
pub unsafe extern "C" fn ffi_receiver_connect() -> *mut c_char {
    static LOG_SINK: Once = Once::new();
    LOG_SINK.call_once(|| {
        operit_host_api::setHostLogSink(Arc::new(|tag, message| eprintln!("{tag}: {message}")));
    });
    let bridge = Arc::new(OperitFlutterBridge {
        localCore: Arc::new(ReceiverSource),
    });
    FfiTransport::operit_flutter_bridge_ffi_connect(Arc::as_ptr(&bridge))
}

/// Releases only the setup descriptor after Dart has read its function table.
#[no_mangle]
pub unsafe extern "C" fn ffi_receiver_free_descriptor(pointer: *mut c_char) {
    drop(CString::from_raw(pointer));
}

/// Binds the real native logger to an isolated VFS root for persistence assertions.
#[no_mangle]
pub unsafe extern "C" fn ffi_receiver_configure_logs(root: *const c_char) {
    let root = std::path::PathBuf::from(std::ffi::CStr::from_ptr(root).to_str().unwrap());
    let filesystem = operit_vfs::VisualFileSystem::VisualFileSystem::builtinOnly(
        Arc::new(operit_host_native_filesystem::PosixFileSystemHost::new()),
        root.clone(),
        root.join("workspace"),
    );
    operit_util::AppLogger::AppLogger::configure_log_files(
        Arc::new(filesystem),
        "/app/data/ffi.log".into(),
        "/app/data/packages.log".into(),
    )
    .unwrap();
}

/// Connects the production App FFI session to a real identity gateway for end-to-end benchmarks.
#[cfg(unix)]
#[no_mangle]
pub unsafe extern "C" fn ffi_gateway_connect(
    socket: *const c_char,
    identity: *const c_char,
) -> *mut c_char {
    let socket = std::ffi::CStr::from_ptr(socket).to_str().unwrap();
    let identity = std::ffi::CStr::from_ptr(identity).to_str().unwrap();
    let connector: operit_host_native_common::GatewayControlClient::GatewayConnector = Arc::new(|path| Box::pin(async move {
        Ok(Box::new(tokio::net::UnixStream::connect(path).await?) as operit_host_native_common::DaemonHost::ControlStream)
    }));
    assert!(operit_host_native_common::GatewayControlClient::gateway_control_probe(
        std::path::Path::new(socket), identity, &connector,
    ), "Gateway must support standard Link for the requested identity");
    let client = operit_host_native_common::GatewayLinkClient::GatewayCoreLinkClient::with_connector(
        operit_host_native_common::GatewayControlClient::gateway_attach(std::path::Path::new(socket), identity, &connector).expect("Gateway benchmark admission must succeed"), connector,
    );
    let bridge = Arc::new(OperitFlutterBridge {
        localCore: Arc::new(client),
    });
    FfiTransport::operit_flutter_bridge_ffi_connect(Arc::as_ptr(&bridge))
}
