//! Relay connections use Host WebSockets and retain the ordinary end-to-end Link protocol.
use super::{
    stream::{ByteConnection, FramedPeerConnection},
    websocket,
};
use crate::{PeerConnection, PeerEndpoint, PeerListener, PeerTransport};
use async_trait::async_trait;
use operit_host_api::HostManager::HostManager;
use operit_relay_protocol::{self as wire, RelayConfig, RelayInvitation, Request, Response};
use std::sync::Arc;
use tokio::sync::{mpsc, watch, Mutex};
#[path = "relay_path.rs"]
mod path;

struct Socket {
    io: Arc<dyn ByteConnection>,
    pending: Mutex<Vec<u8>>,
}
impl Socket {
    /// Opens a relay socket without using any native networking from shared code.
    async fn open(host: &HostManager, server: &str, maximum: usize) -> Result<Arc<Self>, String> {
        let address = format!("{}{path}", wire::server_url(server)?, path = wire::PATH);
        let io = websocket::open(host, &address, maximum.max(wire::MAX_CONTROL_BYTES)).await?;
        Ok(Arc::new(Self {
            io,
            pending: Mutex::new(Vec::new()),
        }))
    }

    /// Sends one bounded control prelude before business frames start.
    async fn command(&self, command: &Request) -> Result<(), String> {
        self.io.write(&wire::encode(command)?).await
    }

    /// Reads one control response and retains any subsequent business bytes.
    async fn response(&self) -> Result<Response, String> {
        match self.control(wire::MAX_CONTROL_BYTES).await? {
            Response::Error { code } => Err(format!("RELAY_{code}")),
            response => Ok(response),
        }
    }

    /// Retains control read-ahead across framing boundaries and cancelled receives.
    async fn control<T: serde::de::DeserializeOwned>(&self, maximum: usize) -> Result<T, String> {
        let mut pending = self.pending.lock().await;
        loop {
            if pending.len() >= 4 {
                let length = u32::from_be_bytes(pending[..4].try_into().unwrap()) as usize;
                if length > maximum {
                    return Err("Relay control message exceeds limit".into());
                }
                if pending.len() >= length + 4 {
                    let response: T = serde_json::from_slice(&pending[4..length + 4])
                        .map_err(|_| "Invalid relay response")?;
                    pending.drain(..length + 4);
                    return Ok(response);
                }
            }
            let bytes = self.io.read().await?.ok_or("Relay connection closed")?;
            pending.extend_from_slice(&bytes);
        }
    }
}
#[async_trait]
impl ByteConnection for Socket {
    /// Identifies the actual relay carrier after negotiation completes.
    fn usesRelay(&self) -> bool { true }
    /// Writes opaque Link bytes after the relay has acknowledged both endpoints.
    async fn write(&self, bytes: &[u8]) -> Result<(), String> {
        self.io.write(bytes).await
    }
    /// Drains prelude read-ahead before receiving subsequent opaque bytes.
    async fn read(&self) -> Result<Option<Vec<u8>>, String> {
        let mut pending = self.pending.lock().await;
        if !pending.is_empty() {
            return Ok(Some(std::mem::take(&mut *pending)));
        }
        drop(pending);
        self.io.read().await
    }
    /// Releases the Host socket and wakes pending reads.
    async fn close(&self) {
        self.io.close().await;
    }
}

/// Requests a group-scoped credential for an existing WSS deployment.
pub async fn enrollment(host: &HostManager, config: &RelayConfig) -> Result<Option<wire::RelayEnrollment>, String> {
    if !config.server.starts_with("wss://") {
        return Ok(None);
    }
    let socket = Socket::open(host, &config.server, wire::MAX_CONTROL_BYTES).await?;
    let response = async {
        socket.command(&Request::Enrollment {
            version: wire::VERSION, token: config.accessToken.clone(), group: config.group()?,
        }).await?;
        match socket.response().await {
            Ok(Response::Enrollment { token }) => wire::RelayEnrollment::from_config(config, token).map(Some),
            // Existing v3 relays explicitly reject the unknown control command.
            Err(code) if matches!(code.as_str(), "RELAY_INVALID_REQUEST" | "RELAY_ENROLLMENT_UNAVAILABLE") => Ok(None),
            Err(error) => Err(error),
            Ok(_) => Err("Unexpected relay enrollment response".into()),
        }
    }.await;
    socket.close().await;
    response
}

/// Requests a relay data path, returning only after its receiving endpoint is ready.
pub(super) async fn connect(
    host: &HostManager,
    source: PeerEndpoint,
    target: PeerEndpoint,
    maximum: usize,
    config: &RelayConfig,
) -> Result<Arc<dyn PeerConnection>, String> {
    let (server, endpoint) = wire::parse_endpoint(&target.address)?;
    if server != wire::server_url(&config.server)? {
        return Err("Relay endpoint does not match the configured server".into());
    }
    dial(host, source, target, maximum, &server, endpoint, &config.accessToken, config.group()?).await
}

/// Opens a pairing carrier without installing a relay configuration on the scanner.
pub(super) async fn connect_invitation(
    host: &HostManager,
    source: PeerEndpoint,
    target: PeerEndpoint,
    maximum: usize,
    invitation: &RelayInvitation,
) -> Result<Arc<dyn PeerConnection>, String> {
    let (server, endpoint) = wire::parse_endpoint(&target.address)?;
    if !server.starts_with("wss://") || !invitation.valid() {
        return Err("Invalid secure relay invitation".into());
    }
    dial(host, source, target, maximum, &server, endpoint, &invitation.token, invitation.group.clone()).await
}

async fn dial(
    host: &HostManager,
    source: PeerEndpoint,
    target: PeerEndpoint,
    maximum: usize,
    server: &str,
    endpoint: String,
    token: &str,
    group: String,
) -> Result<Arc<dyn PeerConnection>, String> {
    let socket = Socket::open(host, server, maximum).await?;
    socket
        .command(&if host.iceHost.is_some() { Request::DialIce {
            version: wire::VERSION, token: token.into(), group, endpoint,
        } } else { Request::Dial {
            version: wire::VERSION,
            token: token.into(),
            group,
            endpoint,
        } })
        .await?;
    let io = path::choose(host, server, socket, true).await?;
    Ok(FramedPeerConnection::new(
        source,
        target,
        PeerTransport::Relay,
        io,
        maximum,
    ))
}

struct Listener {
    incoming: Mutex<mpsc::Receiver<Result<Arc<dyn PeerConnection>, String>>>,
    stop: watch::Sender<bool>,
    done: Mutex<Option<tokio::sync::oneshot::Receiver<()>>>,
}
impl Drop for Listener {
    /// Cancels registration when the runtime releases the relay receiver.
    fn drop(&mut self) {
        self.stop.send_replace(true);
    }
}
#[async_trait]
impl PeerListener for Listener {
    /// Returns logical connections instead of publishing a fake local listening socket.
    async fn accept(&self) -> Result<Option<Arc<dyn PeerConnection>>, String> {
        let mut incoming = self.incoming.lock().await;
        let mut stopped = self.stop.subscribe();
        if *stopped.borrow() {
            return Ok(None);
        }
        tokio::select! {
            _ = stopped.changed() => Ok(None),
            value = incoming.recv() => value.transpose(),
        }
    }
    /// Stops receiving and closes connections that have not yet reached runtime authentication.
    async fn close(&self) {
        self.stop.send_replace(true);
        if let Some(done) = self.done.lock().await.take() {
            let _ = done.await;
        }
        let mut incoming = self.incoming.lock().await;
        incoming.close();
        while let Ok(Ok(connection)) = incoming.try_recv() {
            connection.close().await;
        }
    }
}

/// Registers a receiver using its own private deployment settings, never a pairing credential.
async fn register(
    host: &HostManager,
    config: &RelayConfig,
    maximum: usize,
    identity: &wire::DeviceIdentity,
) -> Result<Arc<Socket>, String> {
    let scheduler = host
        .hostRuntimeTaskSchedulerHost
        .as_ref()
        .ok_or("Host scheduler is not installed")?;
    tokio::select! {
        result = registration(host, config, maximum, identity) => result,
        result = scheduler.waitForHostRuntimeDelay(15000) => {
            result.map_err(|error| error.to_string())?;
            Err("Relay registration timed out".into())
        },
    }
}

/// Performs the bounded registration handshake on a fresh outbound socket.
async fn registration(
    host: &HostManager,
    config: &RelayConfig,
    maximum: usize,
    identity: &wire::DeviceIdentity,
) -> Result<Arc<Socket>, String> {
    let socket = Socket::open(host, &config.server, maximum).await?;
    socket
        .command(&Request::Listen {
            version: wire::VERSION,
            token: config.accessToken.clone(),
            group: config.group()?,
            receiver: config.receiverKey.clone(),
            identity: Some(identity.clone()),
        })
        .await?;
    if !matches!(socket.response().await?, Response::Listening) {
        return Err("Unexpected relay registration response".into());
    }
    Ok(socket)
}

/// Accepts a one-use server ticket before handing the connection to normal pairing.
async fn accept_ticket(
    host: &HostManager,
    source: PeerEndpoint,
    config: &RelayConfig,
    ticket: String,
    maximum: usize,
) -> Result<Arc<dyn PeerConnection>, String> {
    let socket = Socket::open(host, &config.server, maximum).await?;
    socket
        .command(&if host.iceHost.is_some() { Request::AcceptIce {
            version: wire::VERSION, token: config.accessToken.clone(), group: config.group()?, ticket,
        } } else { Request::Accept {
            version: wire::VERSION,
            token: config.accessToken.clone(),
            group: config.group()?,
            ticket,
        } })
        .await?;
    let io = path::choose(host, &config.server, socket, false).await?;
    Ok(FramedPeerConnection::new(
        source,
        PeerEndpoint {
            nodeId: String::new(),
            address: String::new(),
        },
        PeerTransport::Relay,
        io,
        maximum,
    ))
}

/// Starts a client-initiated listener and renews its registration after connection loss.
pub async fn listen(
    host: Arc<HostManager>,
    source: PeerEndpoint,
    config: RelayConfig,
    maximum: usize,
    displayName: String,
) -> Result<Arc<dyn PeerListener>, String> {
    let scheduler = host
        .hostRuntimeTaskSchedulerHost
        .clone()
        .ok_or("Host scheduler is not installed")?;
    let identity = wire::DeviceIdentity { nodeId: source.nodeId.clone(), displayName };
    let socket = register(&host, &config, maximum, &identity).await?;
    let (incoming, receiver) = mpsc::channel(16);
    let (stop, mut stopped) = watch::channel(false);
    let (finished, done) = tokio::sync::oneshot::channel();
    let tasks = scheduler.clone();
    scheduler.scheduleHostRuntimeAsyncTask("relay-listener", Box::new(move || Box::pin(async move {
        let _finished = finished;
        let mut control = socket;
        loop {
            let response = tokio::select! {
                _ = stopped.changed() => { control.close().await; break; },
                response = control.response() => response,
            };
            match response {
                Ok(Response::Incoming { ticket }) => {
                    if *stopped.borrow() { control.close().await; break; }
                    let (host, source, config, incoming) = (host.clone(), source.clone(), config.clone(), incoming.clone());
                    let mut cancelled = stopped.clone();
                    let scheduled = tasks.scheduleHostRuntimeAsyncTask("relay-accept", Box::new(move || Box::pin(async move {
                        if *cancelled.borrow() { return; }
                        let result = tokio::select! {
                            _ = cancelled.changed() => return,
                            result = accept_ticket(&host, source, &config, ticket, maximum) => result,
                            _ = host.hostRuntimeTaskSchedulerHost.as_ref().unwrap().waitForHostRuntimeDelay(25000) => return,
                        };
                        if let Ok(connection) = result {
                            if let Err(failure) = incoming.try_send(Ok(connection)) {
                                if let Ok(connection) = failure.into_inner() { connection.close().await; }
                            }
                        }
                    })));
                    if scheduled.is_err() { break; }
                }
                _ => {
                    control.close().await;
                    let mut delay = 250;
                    loop {
                        tokio::select! {
                            _ = stopped.changed() => return,
                            _ = tasks.waitForHostRuntimeDelay(delay) => {},
                        }
                        let renewed = tokio::select! {
                            _ = stopped.changed() => return,
                            result = register(&host, &config, maximum, &identity) => result,
                        };
                        if let Ok(socket) = renewed { control = socket; break; }
                        delay = (delay * 2).min(3000);
                    }
                }
            }
        }
    }))).map_err(|error| error.to_string())?;
    Ok(Arc::new(Listener {
        incoming: Mutex::new(receiver),
        stop,
        done: Mutex::new(Some(done)),
    }))
}

/// Reads live token-scoped candidates; pairing still authenticates each selected device.
pub async fn discover(host: &HostManager, config: &RelayConfig) -> Result<Vec<wire::DiscoveredDevice>, String> {
    let socket = Socket::open(host, &config.server, wire::MAX_CONTROL_BYTES * wire::MAX_DEVICES).await?;
    let result = async {
        socket.command(&Request::Discover { version: wire::VERSION, token: config.accessToken.clone(), group: config.group()? }).await?;
        let mut devices = Vec::new();
        loop {
            match socket.response().await? {
                Response::Device { device } if devices.len() < wire::MAX_DEVICES => {
                    if !wire::valid_id(&device.endpoint) || !wire::valid_device(&device.identity) {
                        return Err("Invalid relay discovery identity".into());
                    }
                    devices.push(device);
                }
                Response::Discovered => return Ok(devices),
                _ => return Err("Unexpected relay discovery response".into()),
            }
        }
    }.await;
    socket.close().await;
    result
}
