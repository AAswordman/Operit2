//! Gateway control-socket client shared by the CLI/TUI and the Flutter bridge.
//!
//! The gateway (the identity's Core owner) accepts JSON-line control requests
//! over one host endpoint. This module carries the client half: typed proxy
//! operations (call/watch/push) framed over that channel, independent of the
//! OS transport through an injectable connector. Channel traffic is an
//! AF_UNIX-style local hop measured at tens of microseconds per round trip.

use operit_link::{
    CoreCallRequest, CoreCallResponse, CoreEvent, CoreEventStream, CoreLinkClient, CoreLinkError,
    CoreLinkPushSession, CoreLinkSharedClient, CoreWatchRequest, CorePushRequest, CoreValue,
};
use serde::{Deserialize, Serialize};
use serde::de::DeserializeOwned;
use std::future::Future;
use std::path::{Path, PathBuf};
use std::pin::Pin;
use std::sync::Arc;
use std::time::Duration;
use tokio::io::{AsyncBufReadExt, AsyncWriteExt, BufReader};

pub use super::DaemonHost::ControlStream;

/// Deadline for one control response; watches stay parked for their whole
/// lifetime, so stream reads never time out inside a pump.
pub const CONTROL_READ_TIMEOUT: Duration = Duration::from_secs(3600);

/// Deadline for one control channel connection attempt.
pub const CONTROL_CONNECT_TIMEOUT: Duration = Duration::from_secs(2);

/// Opens one control channel for the given endpoint. Unix hosts only need the
/// default connector; other transports inject their own through the client.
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
    /// Typed Link payload for `proxy-*` operations (call/watch/push arguments).
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub payload: Option<serde_json::Value>,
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
    /// Typed Link payload for `proxy-*` operations (responses and acks).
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

    /// Builds a response carrying one typed Link payload.
    pub fn typed(payload: impl serde::Serialize) -> Self {
        match serde_json::to_value(payload) {
            Ok(payload) => Self { payload: Some(payload), ..Self::ok() },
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

/// One watch event frame pushed from the gateway to an attached client.
#[derive(Serialize, Deserialize)]
pub struct ProxyWatchFrame {
    pub kind: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub event: Option<serde_json::Value>,
}

impl ProxyWatchFrame {
    /// Wraps one event with its MessagePack payload envelope.
    pub fn item(event: &CoreEvent) -> Result<Self, String> {
        Ok(Self {
            kind: "item".to_string(),
            event: Some(encode_payload(event)?),
        })
    }
}

/// One input frame sent from an attached client into the gateway's push session.
#[derive(Serialize, Deserialize)]
pub struct ProxyPushFrame {
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub item: Option<serde_json::Value>,
    #[serde(default)]
    pub close: bool,
}

/// Encodes one proxy payload as MessagePack wrapped in the JSON envelope so
/// binary variants (`CoreValue::Bytes`) survive the line framing: plain JSON
/// turns byte fields into number arrays and the receiving MessagePack reader
/// then rejects the mutated shape.
pub fn encode_payload<T: Serialize>(payload: &T) -> Result<serde_json::Value, String> {
    let bytes = rmp_serde::to_vec_named(payload)
        .map_err(|error| format!("proxy payload encode failed: {error}"))?;
    use base64::Engine as _;
    Ok(serde_json::json!({
        "mp": base64::engine::general_purpose::STANDARD.encode(bytes),
    }))
}

/// Decodes one proxy payload encoded by [`encode_payload`], accepting plain
/// JSON payloads from owners that predate the MessagePack envelope.
pub fn decode_payload<T: DeserializeOwned>(payload: &serde_json::Value) -> Result<T, String> {
    if let Some(encoded) = payload.get("mp").and_then(|value| value.as_str()) {
        use base64::Engine as _;
        let bytes = base64::engine::general_purpose::STANDARD
            .decode(encoded)
            .map_err(|error| format!("proxy payload base64 decode failed: {error}"))?;
        return rmp_serde::from_slice(&bytes)
            .map_err(|error| format!("proxy payload decode failed: {error}"));
    }
    serde_json::from_value(payload.clone()).map_err(|error| format!("proxy payload decode failed: {error}"))
}

/// Writes one response frame terminated by a newline.
pub async fn write_control_frame<W>(write_half: &mut W, response: &ControlResponse) -> Result<(), String>
where
    W: tokio::io::AsyncWrite + Unpin,
{
    let mut text = serde_json::to_string(response)
        .map_err(|error| format!("control response serialization failed: {error}"))?;
    text.push('\n');
    write_half
        .write_all(text.as_bytes())
        .await
        .map_err(|error| format!("control response write failed: {error}"))?;
    write_half
        .flush()
        .await
        .map_err(|error| format!("control response flush failed: {error}"))
}

/// Typed Link client that executes calls, watches and pushes against the identity's gateway.
#[derive(Clone)]
pub struct GatewayCoreLinkClient {
    socket_path: PathBuf,
    /// Identity this client claims; stamped on every control request and
    /// checked by the owner before dispatch.
    identity_id: Option<String>,
    connect: GatewayConnector,
}

impl GatewayCoreLinkClient {
    /// Creates a client over the default Unix-socket connector.
    #[cfg(unix)]
    pub fn new(socket_path: PathBuf, identity_id: impl Into<String>) -> Self {
        Self::with_connector(
            socket_path,
            Some(identity_id.into()),
            Arc::new(|path| {
                Box::pin(async move {
                    Ok(Box::new(tokio::net::UnixStream::connect(path).await?) as ControlStream)
                })
            }),
        )
    }

    /// Creates a client with a host-provided channel connector.
    pub fn with_connector(
        socket_path: PathBuf,
        identity_id: Option<String>,
        connect: GatewayConnector,
    ) -> Self {
        Self {
            socket_path,
            identity_id,
            connect,
        }
    }

    /// Returns the endpoint this client attaches to.
    pub fn socket_path(&self) -> &Path {
        &self.socket_path
    }

    /// Reads the owner's supported control protocol version.
    pub async fn protocol_version(&self) -> Result<u32, String> {
        let payload: serde_json::Value = self
            .exchange_payload("protocol", &serde_json::Value::Null)
            .await?;
        serde_json::from_value(payload["controlProtocol"].clone())
            .map_err(|error| format!("invalid protocol payload: {error}"))
    }

    /// Exchanges one typed request/response over a fresh control connection.
    pub async fn exchange_payload<P: serde::Serialize, T: serde::de::DeserializeOwned>(
        &self,
        op: &str,
        payload: &P,
    ) -> Result<T, String> {
        let mut stream = (self.connect)(self.socket_path.clone())
            .await
            .map_err(|error| format!("gateway control connect failed: {error}"))?;
        let mut request = serde_json::to_string(&ControlRequest {
            op: op.to_string(),
            argv: Vec::new(),
            identityId: self.identity_id.clone(),
            payload: Some(encode_payload(payload)?),
        })
        .map_err(|error| error.to_string())?;
        request.push('\n');
        stream
            .write_all(request.as_bytes())
            .await
            .map_err(|error| format!("gateway control write failed: {error}"))?;
        stream
            .flush()
            .await
            .map_err(|error| format!("gateway control flush failed: {error}"))?;
        let mut reader = BufReader::new(stream);
        let mut line = String::new();
        let read = tokio::time::timeout(CONTROL_READ_TIMEOUT, reader.read_line(&mut line))
            .await
            .map_err(|_| "gateway control response timed out".to_string())?
            .map_err(|error| format!("gateway control read failed: {error}"))?;
        if read == 0 {
            return Err("gateway control channel closed without a response".to_string());
        }
        let response: ControlResponse = serde_json::from_str(line.trim())
            .map_err(|error| format!("invalid gateway control response: {error}"))?;
        if !response.ok {
            return Err(response
                .error
                .unwrap_or_else(|| "gateway control command failed".to_string()));
        }
        decode_payload(&response.payload.unwrap_or(serde_json::Value::Null))
            .map_err(|error| format!("invalid gateway control payload: {error}"))
    }

    /// Opens one watch stream connection and waits for its open acknowledgement.
    pub async fn connect_watch(
        &self,
        watch: &CoreWatchRequest,
    ) -> Result<BufReader<ControlStream>, CoreLinkError> {
        Self::open_stream(
            &self.connect,
            &self.socket_path,
            self.identity_id.as_deref(),
            "proxy-watch-open",
            watch,
        )
        .await
    }

    /// Opens one push stream connection and waits for its open acknowledgement.
    pub async fn connect_push(
        &self,
        push: &CorePushRequest,
    ) -> Result<BufReader<ControlStream>, CoreLinkError> {
        Self::open_stream(
            &self.connect,
            &self.socket_path,
            self.identity_id.as_deref(),
            "proxy-push-open",
            push,
        )
        .await
    }

    /// Sends one stream-open request and reads its open acknowledgement,
    /// retaining the reader so bytes buffered past the acknowledgement
    /// (a coalesced snapshot, for example) are not swallowed.
    async fn open_stream(
        connect: &GatewayConnector,
        socket_path: &Path,
        identity_id: Option<&str>,
        op: &str,
        payload: &impl serde::Serialize,
    ) -> Result<BufReader<ControlStream>, CoreLinkError> {
        let mut stream = (connect)(socket_path.to_path_buf())
            .await
            .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error.to_string()))?;
        let mut request = serde_json::to_string(&ControlRequest {
            op: op.to_string(),
            argv: Vec::new(),
            identityId: identity_id.map(|id| id.to_string()),
            payload: Some(encode_payload(payload).map_err(|error| {
                CoreLinkError::new("GATEWAY_TRANSPORT", error)
            })?),
        })
        .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error.to_string()))?;
        request.push('\n');
        let write = async {
            stream.write_all(request.as_bytes()).await?;
            stream.flush().await?;
            Ok::<(), std::io::Error>(())
        };
        if let Err(error) = write.await {
            return Err(CoreLinkError::new("GATEWAY_TRANSPORT", error.to_string()));
        }
        read_stream_open(BufReader::new(stream)).await
    }
}

/// Upper bound on one control frame. A peer that streams more than this is
/// treated as broken rather than allowed to grow the client's buffer.
const MAX_CONTROL_BYTES: usize = 16 * 1024 * 1024;

/// Reads one complete, bounded control response without discarding subsequent
/// frames.
async fn read_control_response<S: tokio::io::AsyncBufRead + Unpin>(
    reader: &mut S,
) -> Result<ControlResponse, String> {
    let mut frame = Vec::new();
    loop {
        let buffer = reader.fill_buf().await.map_err(|error| error.to_string())?;
        if buffer.is_empty() {
            return Err("control channel closed without a response".to_string());
        }
        let end = buffer.iter().position(|byte| *byte == b'\n');
        let consumed = end.map_or(buffer.len(), |end| end + 1);
        if frame.len().saturating_add(consumed) > MAX_CONTROL_BYTES {
            return Err("control response exceeds the control frame limit".to_string());
        }
        frame.extend_from_slice(&buffer[..consumed]);
        reader.consume(consumed);
        if end.is_some() {
            return serde_json::from_slice(&frame)
                .map_err(|error| format!("invalid control response: {error}"));
        }
    }
}

/// Reads the stream-open acknowledgement and returns the reader so bytes it
/// buffered past the acknowledgement (a coalesced snapshot, for example) are
/// still available to the stream consumer.
async fn read_stream_open<S: tokio::io::AsyncRead + Unpin>(
    mut reader: BufReader<S>,
) -> Result<BufReader<S>, CoreLinkError> {
    let response = tokio::time::timeout(Duration::from_secs(30), read_control_response(&mut reader))
        .await
        .map_err(|_| CoreLinkError::new("GATEWAY_TRANSPORT", "stream open timed out"))?
        .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error))?;
    if !response.ok {
        return Err(CoreLinkError::new(
            "GATEWAY_TRANSPORT",
            response.error.unwrap_or_else(|| "stream was refused".to_string()),
        ));
    }
    // A success response alone is not an open acknowledgement: the owner must
    // say the stream is open before any following frame is treated as data.
    if response.payload != Some(serde_json::json!({ "kind": "open" })) {
        return Err(CoreLinkError::new(
            "GATEWAY_TRANSPORT",
            "invalid stream open acknowledgement",
        ));
    }
    Ok(reader)
}

#[async_trait::async_trait(?Send)]
impl CoreLinkClient for GatewayCoreLinkClient {
    async fn call(&mut self, request: CoreCallRequest) -> CoreCallResponse {
        match self.exchange_payload("proxy-call", &request).await {
            Ok(response) => response,
            Err(error) => CoreCallResponse::err(
                request.requestId,
                CoreLinkError::new("GATEWAY_TRANSPORT", error),
            ),
        }
    }

    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &mut self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        self.exchange_payload("proxy-watch-snapshot", &request)
            .await
            .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error))
    }

    async fn watch(&mut self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        let reader = self.connect_watch(&request).await?;
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel::<CoreEvent>();
        let (cancel_sender, cancel_receiver) = tokio::sync::watch::channel(false);
        tokio::task::spawn(pump_gateway_watch(reader, sender, cancel_receiver));
        Ok(CoreEventStream::new(receiver).withOnClose(move || {
            let _ = cancel_sender.send(true);
        }))
    }

    #[allow(non_snake_case)]
    async fn openPush(
        &mut self,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        Ok(Box::new(GatewayPushSession {
            stream: self.connect_push(&request).await?,
        }))
    }
}

/// Pumps watch frames from the gateway into the consumer's event stream.
async fn pump_gateway_watch<S: tokio::io::AsyncRead + tokio::io::AsyncWrite + Unpin>(
    mut reader: BufReader<S>,
    sender: tokio::sync::mpsc::UnboundedSender<CoreEvent>,
    mut cancel_receiver: tokio::sync::watch::Receiver<bool>,
) {
    loop {
        tokio::select! {
            biased;
            _ = cancel_receiver.changed() => {
                let close = "{\"op\":\"proxy-watch-close\"}\n";
                let _ = reader.get_mut().write_all(close.as_bytes()).await;
                let _ = reader.get_mut().flush().await;
                return;
            }
            response = read_control_response(&mut reader) => match response {
                Ok(response) if !response.ok => {
                    operit_util::AppLogger::AppLogger::e(
                        "GatewayWatchPump",
                        &format!("gateway watch frame reported an error: {:?}", response.error),
                    );
                    return;
                }
                Ok(response) => {
                    let raw = response.payload.unwrap_or(serde_json::Value::Null);
                    let event = match serde_json::from_value::<ProxyWatchFrame>(raw.clone()) {
                        Ok(ProxyWatchFrame { event: Some(event), .. }) => match decode_payload(&event) {
                            Ok(event) => event,
                            Err(error) => {
                                operit_util::AppLogger::AppLogger::e(
                                    "GatewayWatchPump",
                                    &format!(
                                        "gateway watch event decode failed: {error} rawPrefix={}",
                                        raw.to_string().chars().take(160).collect::<String>()
                                    ),
                                );
                                return;
                            }
                        },
                        Ok(_) => {
                            operit_util::AppLogger::AppLogger::i(
                                "GatewayWatchPump",
                                "gateway watch frame carried no event; closing",
                            );
                            return;
                        }
                        Err(error) => {
                            operit_util::AppLogger::AppLogger::e(
                                "GatewayWatchPump",
                                &format!(
                                    "gateway watch frame parse failed: {error} rawPrefix={}",
                                    raw.to_string().chars().take(160).collect::<String>()
                                ),
                            );
                            return;
                        }
                    };
                    if sender.send(event).is_err() {
                        return;
                    }
                }
                Err(error) => {
                    operit_util::AppLogger::AppLogger::w(
                        "GatewayWatchPump",
                        &format!("gateway watch stream read failed: {error}"),
                    );
                    return;
                }
            }
        }
    }
}

/// One client-owned push session carried by a dedicated gateway connection.
pub struct GatewayPushSession {
    stream: BufReader<ControlStream>,
}

/// Maps a push acknowledgement payload into a link result.
fn push_ack_result(payload: serde_json::Value) -> Result<(), CoreLinkError> {
    if payload["ok"].as_bool().unwrap_or(false) {
        Ok(())
    } else {
        Err(CoreLinkError::new(
            "GATEWAY_TRANSPORT",
            payload["error"]
                .as_str()
                .unwrap_or("push operation failed")
                .to_string(),
        ))
    }
}

#[async_trait::async_trait]
impl CoreLinkPushSession for GatewayPushSession {
    async fn send(&mut self, value: CoreValue) -> Result<(), CoreLinkError> {
        let frame = serde_json::to_string(&ProxyPushFrame {
            item: Some(encode_payload(&value).map_err(|error| {
                CoreLinkError::new("GATEWAY_TRANSPORT", error)
            })?),
            close: false,
        })
        .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error.to_string()))?;
        let mut text = frame;
        text.push('\n');
        self.stream
            .get_mut()
            .write_all(text.as_bytes())
            .await
            .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error.to_string()))?;
        self.stream
            .get_mut()
            .flush()
            .await
            .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error.to_string()))?;
        let response = read_control_response(&mut self.stream)
            .await
            .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error))?;
        if !response.ok {
            return Err(CoreLinkError::new(
                "GATEWAY_TRANSPORT",
                response.error.unwrap_or_else(|| "push send failed".to_string()),
            ));
        }
        push_ack_result(response.payload.unwrap_or(serde_json::Value::Null))
    }

    async fn close(mut self: Box<Self>) -> Result<(), CoreLinkError> {
        let frame = serde_json::to_string(&ProxyPushFrame {
            item: None,
            close: true,
        })
        .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error.to_string()))?;
        let mut text = frame;
        text.push('\n');
        self.stream
            .get_mut()
            .write_all(text.as_bytes())
            .await
            .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error.to_string()))?;
        self.stream
            .get_mut()
            .flush()
            .await
            .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error.to_string()))?;
        let response = match read_control_response(&mut self.stream).await {
            Ok(response) => response,
            // The gateway closed without acknowledging the close frame, which
            // is the ordinary end of a push session.
            Err(_) => return Ok(()),
        };
        if !response.ok {
            return Err(CoreLinkError::new(
                "GATEWAY_TRANSPORT",
                response
                    .error
                    .unwrap_or_else(|| "push close failed".to_string()),
            ));
        }
        push_ack_result(response.payload.unwrap_or(serde_json::Value::Null))
    }
}

#[async_trait::async_trait(?Send)]
impl CoreLinkSharedClient for GatewayCoreLinkClient {
    async fn call(&self, request: CoreCallRequest) -> CoreCallResponse {
        match self.exchange_payload("proxy-call", &request).await {
            Ok(response) => response,
            Err(error) => CoreCallResponse::err(
                request.requestId,
                CoreLinkError::new("GATEWAY_TRANSPORT", error),
            ),
        }
    }

    #[allow(non_snake_case)]
    async fn watchSnapshot(
        &self,
        request: CoreWatchRequest,
    ) -> Result<CoreEvent, CoreLinkError> {
        self.exchange_payload("proxy-watch-snapshot", &request)
            .await
            .map_err(|error| CoreLinkError::new("GATEWAY_TRANSPORT", error))
    }

    async fn watch(&self, request: CoreWatchRequest) -> Result<CoreEventStream, CoreLinkError> {
        let reader = self.connect_watch(&request).await?;
        let (sender, receiver) = tokio::sync::mpsc::unbounded_channel::<CoreEvent>();
        let (cancel_sender, cancel_receiver) = tokio::sync::watch::channel(false);
        tokio::task::spawn(pump_gateway_watch(reader, sender, cancel_receiver));
        Ok(CoreEventStream::new(receiver).withOnClose(move || {
            let _ = cancel_sender.send(true);
        }))
    }

    #[allow(non_snake_case)]
    async fn openPush(
        &self,
        request: CorePushRequest,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        Ok(Box::new(GatewayPushSession {
            stream: self.connect_push(&request).await?,
        }))
    }
}

/// Device-level runtime directory shared by every gateway control endpoint on
/// this machine. One gateway process serves every identity through one socket;
/// requests carry their identity id, so a single endpoint stays unambiguous.
pub fn gateway_control_socket_dir() -> PathBuf {
    std::env::var_os("XDG_RUNTIME_DIR")
        .map(PathBuf::from)
        .filter(|path| path.is_dir())
        .unwrap_or_else(std::env::temp_dir)
        .join("operit2")
}

/// The device gateway control endpoint. Identity scoping happens per request
/// through `ControlRequest::identityId`, not through the socket path.
pub fn gateway_control_socket_path() -> PathBuf {
    gateway_control_socket_dir().join("control.sock")
}

/// The legacy per-identity control endpoint used by standalone core owners
/// (`link listen` and pre-multi-identity binaries).
pub fn legacy_identity_control_socket_path(identity_id: &str) -> PathBuf {
    gateway_control_socket_dir()
        .join("identities")
        .join(identity_id)
        .join("control.sock")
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
            payload: None,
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
            payload["controlProtocol"].as_u64().unwrap_or(0) >= 2
                && payload["identityId"].as_str() == Some(identity_id),
        )
    };
    probe().unwrap_or(false)
}

#[cfg(all(test, feature = "gateway-client", unix))]
mod payload_codec_tests {
    use super::*;
    use operit_link::{CoreEvent, CoreEventKind, CoreRequestId};

    /// A coalesced acknowledgement, snapshot and delta all reach the watch
    /// consumer in order: the acknowledgement read must retain any frames the
    /// gateway wrote together with it.
    #[tokio::test]
    async fn gateway_watch_preserves_frames_buffered_with_open_ack() {
        let snapshot = CoreEvent {
            requestId: Some(CoreRequestId::new("watch")),
            target: "chat".into(),
            propertyName: "chatStateFlow".into(),
            kind: operit_link::CoreEventKind::Snapshot,
            value: CoreValue::String("initial".into()),
        };
        let mut delta = snapshot.clone();
        delta.kind = operit_link::CoreEventKind::Delta;
        delta.value = CoreValue::String("changed".into());
        let mut packet = Vec::new();
        write_control_frame(&mut packet, &ControlResponse::typed(
            serde_json::json!({"kind": "open"}),
        )).await.unwrap();
        for event in [&snapshot, &delta] {
            write_control_frame(&mut packet, &ControlResponse::typed(
                ProxyWatchFrame::item(event).expect("watch frame encodes"),
            )).await.unwrap();
        }
        let (mut server, client) = tokio::io::duplex(packet.len() * 2);
        server.write_all(&packet).await.unwrap();
        let reader = read_stream_open(BufReader::new(client)).await.unwrap();
        assert!(!reader.buffer().is_empty(), "the ack read must also buffer the following frames");
        let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel();
        let (cancel, cancelled) = tokio::sync::watch::channel(false);
        let pump = tokio::spawn(pump_gateway_watch(reader, sender, cancelled));
        for expected in [snapshot, delta] {
            let event = tokio::time::timeout(Duration::from_secs(1), receiver.recv()).await.unwrap();
            assert_eq!(event, Some(expected));
        }
        cancel.send(true).unwrap();
        pump.await.unwrap();
        assert!(receiver.recv().await.is_none());
        let mut close = String::new();
        BufReader::new(server).read_line(&mut close).await.unwrap();
        assert_eq!(close, "{\"op\":\"proxy-watch-close\"}\n");
    }

    /// A successful control response is not a stream-open acknowledgement by itself.
    #[tokio::test]
    async fn gateway_stream_open_rejects_missing_or_invalid_ack() {
        for bytes in [b"{\"ok\":true}\n".as_slice(), b"{\"ok\":true,\"payload\":{\"kind\":\"closed\"}}\n", b""] {
            assert!(read_stream_open(BufReader::new(bytes)).await.is_err());
        }
    }

    /// A compose/chat event with binary, map and list fields must survive the
    /// MessagePack payload envelope unchanged.
    #[test]
    fn payload_envelope_round_trips_binary_events() {
        let event = CoreEvent {
            requestId: Some(CoreRequestId("req-1".to_string())),
            target: "$core.internal".to_string(),
            propertyName: "chatMessagesFlow".to_string(),
            kind: CoreEventKind::Snapshot,
            value: operit_link::CoreValue::Map([
                ("messages".to_string(), operit_link::CoreValue::List(vec![
                    operit_link::CoreValue::Bytes(bytes::Bytes::from_static(&[0u8, 1, 2, 200, 201, 202])),
                ])),
                ("body".to_string(), operit_link::CoreValue::Bytes(
                    bytes::Bytes::from((0..40).collect::<Vec<u8>>()))),
                ("title".to_string(), operit_link::CoreValue::String("标题".to_string())),
            ].into_iter().collect()),
        };
        let envelope = encode_payload(&event).expect("encode");
        let decoded: CoreEvent = decode_payload(&envelope).expect("decode");
        assert_eq!(decoded, event);
    }
}
