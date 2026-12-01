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

/// Namespaces endpoints by their complete storage ownership rather than identity names alone.
fn endpoint_namespace(parts: &[&Path]) -> PathBuf {
    use sha2::{Digest, Sha256};
    let mut digest = Sha256::new();
    for part in parts {
        let bytes = part.as_os_str().as_encoded_bytes();
        digest.update((bytes.len() as u64).to_be_bytes());
        digest.update(bytes);
    }
    let key = format!("{:x}", digest.finalize());
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .join("operit2")
        .join(&key[..20])
}

/// Returns the one gateway directory for the explicitly selected storage profile.
pub fn gateway_device_socket_dir(runtime_base: &Path, workspace_base: &Path) -> PathBuf {
    endpoint_namespace(&[runtime_base, workspace_base]).join("device")
}

/// Returns an identity's binary and standalone management endpoint directory.
pub fn gateway_identity_socket_dir(identity_runtime_root: &Path) -> PathBuf {
    endpoint_namespace(&[identity_runtime_root]).join("identity")
}

/// Returns the identity's standalone management endpoint.
pub fn gateway_control_socket_path(identity_runtime_root: &Path) -> PathBuf {
    gateway_identity_socket_dir(identity_runtime_root).join("control.sock")
}

#[cfg(test)]
mod endpoint_tests {
    use super::*;

    /// Identical identity names in separate storage profiles must never share an endpoint.
    #[test]
    fn gatewayEndpointNamespacesIncludeTheirStorageOwnership() {
        assert_ne!(
            gateway_identity_socket_dir(Path::new("/a/identities/identity-one")),
            gateway_identity_socket_dir(Path::new("/b/identities/identity-one"))
        );
        assert_ne!(
            gateway_device_socket_dir(Path::new("/runtime"), Path::new("/work-a")),
            gateway_device_socket_dir(Path::new("/runtime"), Path::new("/work-b"))
        );
        assert_eq!(
            gateway_device_socket_dir(Path::new("/runtime"), Path::new("/work-a")),
            gateway_device_socket_dir(Path::new("/runtime"), Path::new("/work-a"))
        );
    }
}

/// Runs a bounded management exchange over the caller's platform Host transport.
fn management_request(socket: &Path, request: ControlRequest, connector: &GatewayConnector) -> Result<ControlResponse, String> {
    std::thread::scope(|scope| scope.spawn(|| {
        let runtime = tokio::runtime::Builder::new_current_thread().enable_all().build()
            .map_err(|error| error.to_string())?;
        runtime.block_on(async {
            use tokio::io::{AsyncBufReadExt, AsyncReadExt, AsyncWriteExt};
            let exchange = async {
                let mut stream = tokio::time::timeout(CONTROL_CONNECT_TIMEOUT, connector(socket.to_owned()))
                    .await.map_err(|_| "Gateway connection timed out".to_string())?
                    .map_err(|error| error.to_string())?;
                let mut encoded = serde_json::to_vec(&request).map_err(|error| error.to_string())?;
                encoded.push(b'\n');
                stream.write_all(&encoded).await.map_err(|error| error.to_string())?;
                let mut response = String::new();
                tokio::io::BufReader::new(stream).take(65536).read_line(&mut response).await
                    .map_err(|error| error.to_string())?;
                serde_json::from_str(&response).map_err(|error| error.to_string())
            };
            let deadline = if request.op == "attach" { Duration::from_secs(60) } else { CONTROL_CONNECT_TIMEOUT };
            tokio::time::timeout(deadline, exchange).await.map_err(|_| "Gateway management response timed out".to_string())?
        })
    }).join().map_err(|_| "Gateway management worker panicked".to_string())?)
}

/// Admits an identity before the client starts sending standard binary Link frames.
pub fn gateway_attach(socket: &Path, identity: &str, connector: &GatewayConnector) -> Result<PathBuf, String> {
    let response = management_request(socket, ControlRequest {
        op: "attach".into(), argv: Vec::new(), identityId: Some(identity.into()),
    }, connector)?;
    if !response.ok {
        return Err(response.error.ok_or("Gateway admission failed without an error")?);
    }
    let metadata = response.payload.ok_or("Gateway admission omitted its metadata")?;
    if metadata["controlProtocol"].as_u64() != Some(CONTROL_PROTOCOL_VERSION as u64)
        || metadata["identityId"].as_str() != Some(identity) {
        return Err("Gateway admission identity or protocol mismatch".into());
    }
    Ok(PathBuf::from(metadata["linkEndpoint"].as_str().ok_or("Gateway admission omitted its Link endpoint")?))
}

/// Probes the configured owner through the same carrier used for admission and Link.
pub fn gateway_control_probe(socket: &Path, identity: &str, connector: &GatewayConnector) -> bool {
    management_request(socket, ControlRequest {
        op: "protocol".into(), argv: Vec::new(), identityId: Some(identity.into()),
    }, connector).is_ok_and(|response| response.ok && response.payload.is_some_and(|payload|
        payload["controlProtocol"].as_u64() == Some(CONTROL_PROTOCOL_VERSION as u64)
            && payload["identityId"].as_str() == Some(identity)))
}
