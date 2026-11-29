use super::*;
use std::process::Command;

/// Executes the generated routing arms with event-only sources that have no snapshot.
#[test]
fn routed_event_watches_preserve_binary_payload_and_completion() {
    let source = format!(
        "{}\nasync fn open(request: operit_link::CoreWatchRequest) -> Result<operit_link::CoreEventStream, operit_link::CoreLinkError> {{\n{}\nunreachable!()\n}}\n",
        FIXTURE,
        render_routed_watch_dispatch(&[], false),
    );
    let temp = std::env::temp_dir().canonicalize().unwrap();
    let directory = temp.join(format!("operit-routed-watch-{}", std::process::id()));
    std::fs::create_dir(&directory).unwrap();
    let fixture = directory.join("fixture.rs");
    let executable = directory.join(format!("fixture{}", std::env::consts::EXE_SUFFIX));
    std::fs::write(&fixture, source).unwrap();
    let compiled = Command::new("rustc")
        .args(["--edition=2021", "--test", "-Awarnings"])
        .arg(&fixture).arg("-o").arg(&executable).output().unwrap();
    assert!(compiled.status.success(), "{}", String::from_utf8_lossy(&compiled.stderr));
    let tested = Command::new(&executable).output().unwrap();
    assert!(tested.status.success(), "{}\n{}",
        String::from_utf8_lossy(&tested.stdout), String::from_utf8_lossy(&tested.stderr));
    let resolved = directory.canonicalize().unwrap();
    assert_eq!(resolved.parent(), Some(temp.as_path()));
    std::fs::remove_dir_all(resolved).unwrap();
}

const FIXTURE: &str = r#"
#![allow(non_snake_case)]
use std::future::Future;
use std::sync::Arc;
use std::task::{Context, Poll, Wake, Waker};

mod operit_link {
    pub const CORE_INTERNAL_TARGET: &str = "$core.internal";
    #[derive(Debug, PartialEq)]
    pub struct CoreLinkError(pub String);
    pub struct CoreWatchRequest {
        pub requestId: String, pub target: String, pub propertyName: String,
        pub args: (String, Option<String>),
    }
    #[derive(Debug, PartialEq)]
    pub enum Event { Changed(Vec<u8>), Completed }
    pub type CoreEventStream = Vec<Event>;
    pub struct Runtime;
    impl Runtime {
        /// Validates method registration at the canonical annotation route gate.
        pub fn shouldRouteWatch(&self, method: &str, _: &(String, Option<String>)) -> Result<bool, CoreLinkError> {
            match method {
                "terminalPtyOutput" | "browserSessionEvents" | "newSessionEvents" => Ok(true),
                _ => Err(CoreLinkError("UNREGISTERED_ROUTE".into())),
            }
        }
        /// Opens an event source without a snapshot while retaining the session arguments.
        pub async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
            assert_eq!(request.target, CORE_INTERNAL_TARGET);
            assert_eq!(request.requestId, "watch-1");
            assert_eq!(request.args.0, "pty-1");
            assert!(request.args.1.is_none() || request.args.1.as_deref() == Some("node-b"));
            Ok(vec![Event::Changed(vec![0, 0x1b, 0x80, 0xff]), Event::Completed])
        }
    }
    /// Provides the annotation runtime without an OS terminal or application.
    pub fn coreRouteRuntime() -> Option<Runtime> { Some(Runtime) }
}
struct NoopWake;
impl Wake for NoopWake {
    /// Supplies deterministic polling without timers or a task scheduler.
    fn wake(self: Arc<Self>) {}
}
/// Ensures opening an event watch does not wait for an initial snapshot.
fn ready<T>(future: impl Future<Output = T>) -> T {
    let waker = Waker::from(Arc::new(NoopWake));
    match std::pin::pin!(future).poll(&mut Context::from_waker(&waker)) {
        Poll::Ready(value) => value,
        Poll::Pending => panic!("event subscription must not await a snapshot"),
    }
}
/// Creates the local or node-addressed session request used by workspace clients.
fn request(method: &str, node: Option<&str>) -> operit_link::CoreWatchRequest {
    operit_link::CoreWatchRequest {
        requestId: "watch-1".into(), target: "core/test".into(), propertyName: method.into(),
        args: ("pty-1".into(), node.map(str::to_string)),
    }
}
/// Registered session events share one path, including methods added after generation.
#[test]
fn registered_events_preserve_bytes_and_completion() {
    for method in ["terminalPtyOutput", "browserSessionEvents", "newSessionEvents"] {
        for node in [None, Some("node-b")] {
            assert_eq!(ready(open(request(method, node))).unwrap(), vec![
                operit_link::Event::Changed(vec![0, 0x1b, 0x80, 0xff]), operit_link::Event::Completed,
            ]);
        }
    }
}
/// Canonical route errors must reach the client without another dispatch attempt.
#[test]
fn unregistered_route_is_rejected() {
    assert_eq!(ready(open(request("unknown", None))).unwrap_err().0, "UNREGISTERED_ROUTE");
}
"#;
