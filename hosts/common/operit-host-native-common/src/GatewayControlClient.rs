//! Gateway process management only. Core data uses the standard binary Link endpoint.

use serde::{Deserialize, Serialize};
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;

pub use super::DaemonHost::ControlStream;

/// Control version requiring the dedicated standard CoreLink endpoint.
pub const CONTROL_PROTOCOL_VERSION: u32 = 4;
/// Deadline for one command or Link response; parked watches have no read deadline.
pub const CONTROL_READ_TIMEOUT: Duration = Duration::from_secs(3600);
/// Deadline for connecting to one host endpoint.
pub const CONTROL_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);
/// Opens the platform-selected local byte stream without interpreting Link messages.
pub type GatewayConnector = Arc<
    dyn Fn(PathBuf) -> Pin<Box<dyn Future<Output = std::io::Result<ControlStream>> + Send>>
        + Send
        + Sync,
>;

/// One typed request carried over a control connection.
#[derive(Serialize, Deserialize)]
pub struct ControlRequest {
    pub op: String,
    #[serde(default)]
    pub argv: Vec<String>,
    /// Identity the request targets. The owner rejects requests naming a
    /// different identity so a stale or shared endpoint can never silently
    /// serve another identity's Core.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub identityId: Option<String>,
}

/// One typed response carried over a control connection.
#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct ControlResponse {
    pub ok: bool,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stdout: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub stderr: Option<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub status: Option<GatewayStatus>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub error: Option<String>,
    /// Management capability metadata; CoreLink data never uses this channel.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
}

impl ControlResponse {
    /// Builds a successful response without an output payload.
    pub fn ok() -> Self {
        Self {
            ok: true,
            stdout: None,
            stderr: None,
            status: None,
            error: None,
            payload: None,
        }
    }

    /// Builds a response containing the command output.
    pub fn output(stdout: String, stderr: String) -> Self {
        Self {
            ok: true,
            stdout: Some(stdout),
            stderr: Some(stderr),
            status: None,
            error: None,
            payload: None,
        }
    }

    /// Builds a response containing process-management capability metadata.
    pub fn typed(payload: impl serde::Serialize) -> Self {
        match serde_json::to_value(payload) {
            Ok(payload) => Self {
                payload: Some(payload),
                ..Self::ok()
            },
            Err(error) => Self::error(format!("control payload serialization failed: {error}")),
        }
    }

    /// Builds a response containing the live owner status.
    pub fn status(status: GatewayStatus) -> Self {
        Self {
            ok: true,
            stdout: None,
            stderr: None,
            status: Some(status),
            error: None,
            payload: None,
        }
    }

    /// Builds a failed response with its original error.
    pub fn error(error: impl Into<String>) -> Self {
        Self {
            ok: false,
            stdout: None,
            stderr: None,
            status: None,
            error: Some(error.into()),
            payload: None,
        }
    }
}

/// One snapshot of the gateway owner, shared by status queries and responses.
#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct GatewayStatus {
    pub pid: u32,
    /// `gateway`, `tui`, `listen`, `session`, `qr`, or a short-lived `cli` owner.
    pub mode: String,
    /// `starting` until Core startup and socket binding complete, then `ready`.
    pub state: String,
    pub identity_id: String,
    pub identity_name: String,
    pub started_at: u64,
    pub socket: String,
    pub log_path: String,
    pub output_log: String,
    pub version: String,
    /// Runtime-only counter for commands routed through the control channel.
    #[serde(default)]
    pub commands: u64,
}

/// Runtime directory shared by every identity's control endpoint. Each
/// identity owns its own socket so parallel identities on one device never
/// bind, probe, or serve each other's Core.
pub fn gateway_control_socket_dir(identity_id: &str) -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .join("operit2")
        .join("identities")
        .join(identity_id)
}

/// The identity's gateway control endpoint, derived from its runtime root
/// (which Dart passes as `.../identities/<identityId>`).
pub fn gateway_control_socket_path(identity_runtime_root: &Path) -> PathBuf {
    let identity_id = identity_runtime_root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .unwrap_or_default();
    gateway_control_socket_dir(&identity_id).join("control.sock")
}

/// Probes one control endpoint synchronously for this identity's gateway
/// owner.
///
/// Used by process owners that must decide their transport before any async
/// runtime exists. Only the protocol version exchange is performed, with the
/// claimed identity checked against the owner's.
#[cfg(unix)]
pub fn gateway_control_probe(socket_path: &Path, identity_id: &str) -> bool {
    let probe = || -> Option<bool> {
        use std::io::{BufRead as _, Write as _};

        let mut stream = std::os::unix::net::UnixStream::connect(socket_path).ok()?;
        stream.set_read_timeout(Some(Duration::from_secs(2))).ok()?;
        let request = serde_json::to_string(&ControlRequest {
            op: "protocol".to_string(),
            argv: Vec::new(),
            identityId: Some(identity_id.to_string()),
        })
        .ok()?;
        let _ = stream.write_all(format!("{request}\n").as_bytes());
        let mut line = String::new();
        std::io::BufReader::new(stream).read_line(&mut line).ok()?;
        let response: ControlResponse = serde_json::from_str(line.trim()).ok()?;
        if !response.ok {
            return Some(false);
        }
        let payload = response.payload.as_ref()?;
        Some(
            payload["controlProtocol"].as_u64().unwrap_or(0) >= CONTROL_PROTOCOL_VERSION as u64
                && payload["identityId"].as_str() == Some(identity_id),
        )
    };
    probe().unwrap_or(false)
}
