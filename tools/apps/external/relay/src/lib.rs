//! Standalone bounded relay. No CoreNode, Space, device credentials or business dispatch.
mod admin;
mod monitor;
mod path_trace;
use std::net::SocketAddr;
use monitor::{Meter, now};
use serde_json::json;
pub mod stun;
use axum::{
    extract::{ws::{Message, WebSocket, WebSocketUpgrade}, State},
    response::{IntoResponse, Response as HttpResponse}, routing::get, Router,
};
use operit_relay_protocol::{self as wire, Request, Response};
use std::{collections::BTreeMap, path::PathBuf, sync::Arc, time::{Duration, Instant}};
use tokio::sync::{mpsc, oneshot, Mutex, OwnedSemaphorePermit, Semaphore};

const MAX_RECEIVERS: usize = wire::MAX_DEVICES;
const MAX_PENDING: usize = 256;
const MAX_SOCKETS: usize = 1024;
const MAX_GROUPS: usize = 256;
const IO_TIMEOUT: Duration = Duration::from_secs(15);

struct Receiver {
    incoming: mpsc::Sender<String>,
    _lease: oneshot::Sender<()>,
    identity: Option<wire::DeviceIdentity>,
}
struct Tracking {
    source: Option<SocketAddr>,
    id: u64,
}
struct Accepted {
    source: Option<SocketAddr>,
    socket: WebSocket,
    _permit: OwnedSemaphorePermit,
    ice: bool,
}
struct Pending {
    endpoint: String,
    accepted: oneshot::Sender<Accepted>,
}
#[derive(Default)]
struct Registry {
    monitor: monitor::Monitor,
    groups: BTreeMap<String, Group>,
    paused: bool,
}

#[derive(Default)]
struct Group {
    receivers: BTreeMap<String, Receiver>,
    pending: BTreeMap<String, Pending>,
}

/// One isolated relay instance with process-local leases and bounded connections.
#[derive(Clone)]
pub struct Relay {
    monitored: bool,
    access: Arc<RelayAccess>,
    registry: Arc<Mutex<Registry>>,
    sockets: Arc<Semaphore>,
    stunServers: Arc<Vec<String>>,
}

enum RelayAccess {
    Deployment(String),
    Workspaces(PathBuf),
}

impl Relay {
    /// Protects the deployment with one access token; clients choose their own discovery groups.
    pub fn new(token: String) -> Result<Self, String> {
        if !(24..=256).contains(&token.len()) {
            return Err("Server access token must contain 24–256 bytes".into());
        }
        Ok(Self::with_access(RelayAccess::Deployment(token)))
    }

    /// Enables panel-issued credentials scoped to one discovery group each.
    pub fn managed(directory: PathBuf) -> Result<Self, String> {
        if !directory.is_dir() {
            return Err("Managed relay grant directory must exist".into());
        }
        Ok(Self::with_access(RelayAccess::Workspaces(directory)))
    }

    /// Allocates independent in-memory leases for the selected access policy.
    fn with_access(access: RelayAccess) -> Self {
        Self {
            monitored: false,
            access: Arc::new(access),
            registry: Default::default(),
            sockets: Arc::new(Semaphore::new(MAX_SOCKETS)),
            stunServers: Arc::new(Vec::new()),
        }
    }

    /// Checks server access before accepting the client's bounded discovery namespace.
    fn authorize(&self, token: &str, group: &str) -> Result<(), &'static str> {
        if !wire::valid_id(group) { return Err("INVALID_GROUP"); }
        let allowed = match self.access.as_ref() {
            RelayAccess::Deployment(expected) => constant_time_equal(token.as_bytes(), expected.as_bytes())
                || wire::verify_group_access(expected, group, token),
            RelayAccess::Workspaces(directory) => {
                std::fs::read(directory.join(group)).is_ok_and(|expected| {
                    let digest = wire::digest("workspace-access", token);
                    constant_time_equal(digest.as_bytes(), &expected)
                })
            }
        };
        allowed.then_some(()).ok_or("REGISTRATION_DENIED")
    }

    /// A short-lived QR grant may only dial the receiver named in its signed scope.
    fn authorize_dial(&self, token: &str, group: &str, endpoint: &str) -> Result<(), &'static str> {
        if wire::is_invitation(token) {
            if let RelayAccess::Deployment(key) = self.access.as_ref() {
                let now = std::time::SystemTime::now().duration_since(std::time::UNIX_EPOCH)
                    .map_err(|_| "REGISTRATION_DENIED")?.as_secs();
                return wire::verify_invitation(key, group, endpoint, token, now)
                    .then_some(()).ok_or("REGISTRATION_DENIED");
            }
        }
        self.authorize(token, group)
    }

    /// Waits for revocation without affecting the standalone relay's data path.
    async fn revoked(&self, token: &str, group: &str) {
        if matches!(self.access.as_ref(), RelayAccess::Deployment(_)) {
            return std::future::pending().await;
        }
        let mut check = tokio::time::interval(Duration::from_secs(1));
        while self.authorize(token, group).is_ok() {
            check.tick().await;
        }
    }

    /// Advertises deployment-owned STUN origins; empty selects the rendezvous origin's UDP port.
    pub fn withStunServers(mut self, urls: Vec<String>) -> Result<Self, String> {
        if urls.len() > 4 || urls.iter().any(|url| url.len() > 512 || !(url.starts_with("stun:") || url.starts_with("stuns:"))) {
            return Err("Expected at most four STUN URLs".into());
        }
        self.stunServers = Arc::new(urls);
        Ok(self)
    }

    /// Exposes only the versioned relay endpoint and a metadata-free health check.
    pub fn router(self) -> Router {
        Router::new()
            .route(wire::PATH, get(upgrade))
            .route("/healthz", get(|| async { "ok" }))
            .with_state(self)
    }

    /// Dispatches one prelude and reports typed failures without logging capabilities.
    async fn serve(&self, mut socket: WebSocket, permit: OwnedSemaphorePermit, source: Option<SocketAddr>) {
        let mut tracking = Tracking { source, id: 0 };
        let request = read_request(&mut socket).await;
        let ice = matches!(&request, Ok(Request::DialIce { .. } | Request::AcceptIce { .. }));
        let action = match &request {
            Ok(Request::Listen { .. }) => "listen",
            Ok(Request::Discover { .. }) => "discover",
            Ok(Request::Enrollment { .. }) => "enrollment",
            Ok(Request::Dial { .. }) => "dial",
            Ok(Request::DialIce { .. }) => "dialIce",
            Ok(Request::Accept { .. }) => "accept",
            Ok(Request::AcceptIce { .. }) => "acceptIce",
            Err(_) => "invalid",
        };
        let result = match request {
            Ok(Request::Listen { version: wire::VERSION, token, group, receiver, identity }) =>
                self.listen(&mut socket, token, group, receiver, identity, &mut tracking).await,
            Ok(Request::Discover { version: wire::VERSION, token, group }) => self.discover(&mut socket, token, group, source).await,
            Ok(Request::Enrollment { version: wire::VERSION, token, group }) =>
                self.enrollment(&mut socket, &token, &group).await,
            Ok(Request::Dial { version: wire::VERSION, token, group, endpoint } |
               Request::DialIce { version: wire::VERSION, token, group, endpoint }) => self.dial(&mut socket, token, group, endpoint, ice, &mut tracking).await,
            Ok(Request::Accept { version, token, group, ticket } | Request::AcceptIce { version, token, group, ticket }) => {
                if version != wire::VERSION { return; }
                if let Err(code) = self.authorize(&token, &group) {
                    Err(code)
                } else {
                    let pending = self.registry.lock().await.groups.get_mut(&group)
                        .and_then(|group| group.pending.remove(&ticket));
                    if let Some(pending) = pending {
                        let _ = pending.accepted.send(Accepted { source, socket, _permit: permit, ice });
                        return;
                    }
                    Err("TICKET_EXPIRED")
                }
            }
            _ => Err("INVALID_REQUEST"),
        };
        if self.monitored {
            let mut all = self.registry.lock().await;
            if tracking.id != 0 {
                all.monitor.close(tracking.id, result.err());
            } else if let Err(code) = result {
                all.monitor.denied += 1;
                all.monitor.event(json!({"at":now(),"kind":"rejected","source":source,"action":action,"reason":code}));
            }
        }
        if let Err(code) = result {
            let _ = send(&mut socket, &Response::Error { code: code.into() }).await;
        }
        let _ = tokio::time::timeout(IO_TIMEOUT, socket.close()).await;
    }

    /// Registers one receiver for the exact lifetime of its outbound control socket.
    async fn listen(&self, socket: &mut WebSocket, token: String, group: String, receiver: String,
                    identity: Option<wire::DeviceIdentity>, tracking: &mut Tracking) -> Result<(), &'static str> {
        self.authorize(&token, &group)?;
        if !wire::valid_id(&receiver) {
            return Err("REGISTRATION_DENIED");
        }
        if identity.as_ref().is_some_and(|device| !wire::valid_device(device)) {
            return Err("INVALID_DEVICE");
        }
        let endpoint = wire::digest("receiver", &receiver);
        let (sender, mut incoming) = mpsc::channel(16);
        let (lease, mut stopped) = oneshot::channel();
        {
            let mut all = self.registry.lock().await;
            if all.paused { return Err("RELAY_PAUSED"); }
            if !all.groups.contains_key(&group) && all.groups.len() >= MAX_GROUPS {
                return Err("RELAY_FULL");
            }
            let registry = all.groups.entry(group.clone()).or_default();
            if !registry.receivers.contains_key(&endpoint) && registry.receivers.len() >= MAX_RECEIVERS {
                return Err("RELAY_FULL");
            }
            registry.receivers.insert(endpoint.clone(), Receiver { incoming: sender, _lease: lease, identity: identity.clone() });
            tracking.id = all.monitor.open(&group, tracking.source, identity.as_ref(), "listen");
        }
        let result = async {
            send(socket, &Response::Listening).await?;
            let mut heartbeat = tokio::time::interval(Duration::from_secs(20));
            let mut last_seen = Instant::now();
            loop {
                tokio::select! {
                    _ = &mut stopped => return Ok(()),
                    _ = self.revoked(&token, &group) => return Err("REGISTRATION_DENIED"),
                    ticket = incoming.recv() => match ticket {
                        Some(ticket) => send(socket, &Response::Incoming { ticket }).await?,
                        None => return Ok(()),
                    },
                    message = socket.recv() => match message {
                        Some(Ok(Message::Ping(bytes))) => { send_message(socket, Message::Pong(bytes)).await?; last_seen = Instant::now(); },
                        Some(Ok(Message::Pong(_))) => last_seen = Instant::now(),
                        None | Some(Ok(Message::Close(_))) => return Ok(()),
                        _ => return Err("INVALID_CONTROL"),
                    },
                    _ = heartbeat.tick() => {
                        if last_seen.elapsed() > Duration::from_secs(60) { return Err("RECEIVER_TIMEOUT"); }
                        send_message(socket, Message::Ping(vec![])).await?;
                    }
                }
            }
        }.await;
        let mut all = self.registry.lock().await;
        let Some(registry) = all.groups.get_mut(&group) else { return result; };
        if !incoming.is_closed() {
            registry.receivers.remove(&endpoint);
            registry.pending.retain(|_, pending| pending.endpoint != endpoint);
        }
        if registry.receivers.is_empty() && registry.pending.is_empty() {
            all.groups.remove(&group);
        }
        result
    }

    /// Allocates a one-use accept ticket and bridges two client-initiated data sockets.
    async fn dial(&self, socket: &mut WebSocket, token: String, group: String, endpoint: String, ice: bool, tracking: &mut Tracking) -> Result<(), &'static str> {
        if !wire::valid_id(&endpoint) {
            return Err("INVALID_ENDPOINT");
        }
        self.authorize_dial(&token, &group, &endpoint)?;
        let ticket = uuid::Uuid::new_v4().simple().to_string();
        let (accepted, waiting) = oneshot::channel();
        {
            let mut all = self.registry.lock().await;
            if all.paused { return Err("RELAY_PAUSED"); }
            let registry = all.groups.get_mut(&group).ok_or("RECEIVER_OFFLINE")?;
            if registry.pending.len() >= MAX_PENDING {
                return Err("RELAY_FULL");
            }
            let receiver = registry.receivers.get(&endpoint).ok_or("RECEIVER_OFFLINE")?;
            receiver.incoming.try_send(ticket.clone()).map_err(|_| "RECEIVER_BUSY")?;
            let identity = receiver.identity.clone();
            registry.pending.insert(ticket.clone(), Pending { endpoint: endpoint.clone(), accepted });
            tracking.id = all.monitor.open(&group, tracking.source, identity.as_ref(), if ice { "dialIce" } else { "dial" });
        }
        let accepted = tokio::time::timeout(IO_TIMEOUT, waiting).await;
        if let Some(registry) = self.registry.lock().await.groups.get_mut(&group) {
            registry.pending.remove(&ticket);
        }
        let mut peer = accepted.map_err(|_| "CONNECT_TIMEOUT")?.map_err(|_| "RECEIVER_OFFLINE")?;
        // Once either endpoint sees Ready, this is an opaque stream. Never inject a control error.
        self.authorize_dial(&token, &group, &endpoint)?;
        let ready = if ice && peer.ice && matches!(self.access.as_ref(), RelayAccess::Deployment(_)) {
            Response::Negotiate { stunServers: self.stunServers.as_ref().clone() }
        } else {
            Response::Ready
        };
        let result = async {
            send(&mut peer.socket, &ready).await?;
            send(socket, &ready).await?;
            let mode = if matches!(ready, Response::Negotiate { .. }) { "ice" } else { "relay" };
            let meter = if self.monitored {
                self.registry.lock().await.monitor.connected(tracking.id, peer.source, mode)
            } else { None };
            tokio::select! {
                result = bridge(socket, &mut peer.socket, meter.as_deref(), self, tracking.id, mode == "ice") => result,
                _ = self.revoked(&token, &group) => Err("REGISTRATION_DENIED"),
            }
        }.await;
        if self.monitored {
            self.registry.lock().await.monitor.close(tracking.id, result.err());
            tracking.id = 0;
        }
        let _ = tokio::time::timeout(IO_TIMEOUT, peer.socket.close()).await;
        Ok(())
    }

    /// Streams a bounded live directory to token holders without exposing receiver secrets.
    async fn discover(&self, socket: &mut WebSocket, token: String, group: String, source: Option<SocketAddr>) -> Result<(), &'static str> {
        self.authorize(&token, &group)?;
        let devices: Vec<_> = self.registry.lock().await.groups.get(&group).into_iter()
            .flat_map(|group| group.receivers.iter())
            .filter_map(|(endpoint, receiver)| receiver.identity.as_ref().map(|identity| wire::DiscoveredDevice {
                identity: identity.clone(), endpoint: endpoint.clone(),
            })).collect();
        if self.monitored {
            self.registry.lock().await.monitor.event(json!({"at":now(),"kind":"discover","source":source,"group":group,"count":devices.len()}));
        }
        for device in devices { send(socket, &Response::Device { device }).await?; }
        send(socket, &Response::Discovered).await
    }

    async fn enrollment(&self, socket: &mut WebSocket, token: &str, group: &str) -> Result<(), &'static str> {
        self.authorize(token, group)?;
        let RelayAccess::Deployment(key) = self.access.as_ref() else { return Err("ENROLLMENT_UNAVAILABLE"); };
        send(socket, &Response::Enrollment { token: wire::group_access(key, group) }).await
    }
}

/// Bounds upgraded sockets before starting any registration or allocation work.
async fn upgrade(State(relay): State<Relay>, peer: Option<axum::extract::ConnectInfo<SocketAddr>>, upgrade: WebSocketUpgrade) -> HttpResponse {
    let Ok(permit) = relay.sockets.clone().try_acquire_owned() else {
        return axum::http::StatusCode::SERVICE_UNAVAILABLE.into_response();
    };
    upgrade
        .max_message_size(wire::MAX_DATA_BYTES)
        .max_frame_size(wire::MAX_DATA_BYTES)
        .on_upgrade(move |socket| async move {
            relay.serve(socket, permit, peer.map(|address| address.0)).await;
        })
}

/// Reads a bounded length-prefixed prelude before accepting arbitrary data frames.
async fn read_request(socket: &mut WebSocket) -> Result<Request, &'static str> {
    tokio::time::timeout(IO_TIMEOUT, async {
        let Some(Ok(Message::Binary(bytes))) = socket.recv().await else {
            return Err("INVALID_REQUEST");
        };
        if bytes.len() < 4 || bytes.len() > wire::MAX_CONTROL_BYTES + 4 {
            return Err("INVALID_REQUEST");
        }
        let length = u32::from_be_bytes(bytes[..4].try_into().unwrap()) as usize;
        if length != bytes.len() - 4 {
            return Err("INVALID_REQUEST");
        }
        serde_json::from_slice(&bytes[4..]).map_err(|_| "INVALID_REQUEST")
    })
    .await
    .map_err(|_| "REQUEST_TIMEOUT")?
}

/// Writes a control reply with the shared framing contract.
async fn send(socket: &mut WebSocket, response: &Response) -> Result<(), &'static str> {
    let bytes = wire::encode(response).map_err(|_| "CONTROL_TOO_LARGE")?;
    send_message(socket, Message::Binary(bytes)).await
}

/// Limits write stalls to bound resources held by slow or disconnected consumers.
async fn send_message(socket: &mut WebSocket, message: Message) -> Result<(), &'static str> {
    tokio::time::timeout(IO_TIMEOUT, socket.send(message))
        .await
        .map_err(|_| "WRITE_TIMEOUT")?
        .map_err(|_| "CONNECTION_CLOSED")
}

/// Forwards binary bytes in order; WebSocket heartbeat frames terminate at each hop.
async fn bridge(left: &mut WebSocket, right: &mut WebSocket, meter: Option<&Meter>, relay: &Relay, id: u64, ice: bool) -> Result<(), &'static str> {
    let mut trace = path_trace::Trace::new(ice && meter.is_some());
    let period = Duration::from_secs(20);
    let mut heartbeat = tokio::time::interval_at(tokio::time::Instant::now() + period, period);
    let (mut left_seen, mut right_seen) = (Instant::now(), Instant::now());
    loop {
        tokio::select! {
            _ = heartbeat.tick() => {
                if left_seen.elapsed() > Duration::from_secs(60) || right_seen.elapsed() > Duration::from_secs(60) { return Err("DATA_TIMEOUT"); }
                send_message(left, Message::Ping(vec![])).await?;
                send_message(right, Message::Ping(vec![])).await?;
            },
            message = left.recv() => match message {
                Some(Ok(Message::Binary(bytes))) => { left_seen = Instant::now(); let size = bytes.len() as u64;
                    let decision = trace.observe(true, &bytes);
                    send_message(right, Message::Binary(bytes)).await?;
                    if let Some((code, done)) = decision {
                        relay.registry.lock().await.monitor.decision(id, code, done);
                    }
                    if let Some(meter) = meter { meter.outbound.fetch_add(size, std::sync::atomic::Ordering::Relaxed); } },
                Some(Ok(Message::Ping(bytes))) => { left_seen = Instant::now(); send_message(left, Message::Pong(bytes)).await?; },
                Some(Ok(Message::Pong(_))) => left_seen = Instant::now(),
                None | Some(Ok(Message::Close(_))) => return Ok(()),
                _ => return Err("INVALID_DATA"),
            },
            message = right.recv() => match message {
                Some(Ok(Message::Binary(bytes))) => { right_seen = Instant::now(); let size = bytes.len() as u64;
                    let decision = trace.observe(false, &bytes);
                    send_message(left, Message::Binary(bytes)).await?;
                    if let Some((code, done)) = decision {
                        relay.registry.lock().await.monitor.decision(id, code, done);
                    }
                    if let Some(meter) = meter { meter.inbound.fetch_add(size, std::sync::atomic::Ordering::Relaxed); } },
                Some(Ok(Message::Ping(bytes))) => { right_seen = Instant::now(); send_message(right, Message::Pong(bytes)).await?; },
                Some(Ok(Message::Pong(_))) => right_seen = Instant::now(),
                None | Some(Ok(Message::Close(_))) => return Ok(()),
                _ => return Err("INVALID_DATA"),
            },
        }
    }
}

/// Compares deployment tokens without leaking the first differing byte.
fn constant_time_equal(left: &[u8], right: &[u8]) -> bool {
    if left.len() != right.len() {
        return false;
    }
    left.iter()
        .zip(right)
        .fold(0u8, |difference, (a, b)| difference | (a ^ b))
        == 0
}
