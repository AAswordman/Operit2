//! Carries live WebRTC signaling in two connection codes, then runs normal Link authentication.
use super::*;
use base64::engine::general_purpose::URL_SAFE_NO_PAD;
use flate2::{bufread::ZlibDecoder, write::ZlibEncoder, Compression};
use operit_host_api::IceSession;
use std::{
    io::{Read, Write},
    sync::atomic::{AtomicBool, Ordering},
    time::Duration,
};

const PREFIX: &str = "operit://ice/v1/";
const MAX_CODE: usize = 1700;
const MAX_DESCRIPTION: u64 = 16 * 1024;
const LIFETIME: Duration = Duration::from_secs(180);
const STUN: &[&str] = &[
    "stun:stun.cloudflare.com:3478",
    "stun:stun.l.google.com:19302",
];

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Signal {
    id: String,
    node: String,
    name: String,
    sdp: String,
    secret: Option<String>,
}

pub(super) struct Exchange {
    session: Arc<dyn IceSession>,
    invitation: String,
    offer: Option<Signal>,
    code: String,
    claimed: AtomicBool,
}

pub(super) struct Handshake<'a> {
    pub(super) invitation: &'a str,
    pub(super) phase: &'a str,
    pub(super) ready: &'a mut Option<tokio::sync::oneshot::Sender<()>>,
}

/// Returns a consistent invalid-code result without printing credentials or SDP.
fn invalid() -> CoreLinkError {
    CoreLinkError::new(
        "INVALID_CONNECTION_CODE",
        "Invalid cross-network connection code",
    )
}

/// Encodes the offer or answer within a single scannable QR payload.
fn encode(signal: &Signal) -> Result<String, CoreLinkError> {
    let mut compressed = ZlibEncoder::new(Vec::new(), Compression::default());
    let json = serde_json::to_vec(signal).map_err(|_| invalid())?;
    if json.len() as u64 > MAX_DESCRIPTION {
        return Err(invalid());
    }
    compressed.write_all(&json).map_err(|_| invalid())?;
    let payload = URL_SAFE_NO_PAD.encode(compressed.finish().map_err(|_| invalid())?);
    let kind = if signal.secret.is_some() {
        "offer"
    } else {
        "answer"
    };
    let code = format!("{PREFIX}{kind}/{payload}");
    if code.len() > MAX_CODE {
        return Err(error("The ICE description exceeds the QR code capacity"));
    }
    Ok(code)
}

/// Bounds decompression and validates the role and invitation before creating any sockets.
fn decode(code: &str) -> Result<Signal, CoreLinkError> {
    let code = code.trim();
    if code.len() > MAX_CODE {
        return Err(invalid());
    }
    let (kind, payload) = code
        .strip_prefix(PREFIX)
        .and_then(|code| code.split_once('/'))
        .ok_or_else(invalid)?;
    let compressed = URL_SAFE_NO_PAD.decode(payload).map_err(|_| invalid())?;
    let mut decoded = Vec::new();
    ZlibDecoder::new(compressed.as_slice())
        .take(MAX_DESCRIPTION + 1)
        .read_to_end(&mut decoded)
        .map_err(|_| invalid())?;
    if decoded.len() as u64 > MAX_DESCRIPTION {
        return Err(invalid());
    }
    let signal: Signal = serde_json::from_slice(&decoded).map_err(|_| invalid())?;
    let valid_role = match (&signal.secret, kind) {
        (Some(secret), "offer") => URL_SAFE_NO_PAD
            .decode(secret)
            .is_ok_and(|value| value.len() == 32),
        (None, "answer") => true,
        _ => false,
    };
    if !valid_role
        || uuid::Uuid::parse_str(&signal.id).map_or(true, |id| id.is_nil())
        || signal.node.is_empty()
        || signal.node.len() > 160
        || signal
            .node
            .chars()
            .any(|ch| ch.is_whitespace() || ch.is_control())
        || signal.name.len() > 256
        || signal.name.chars().any(char::is_control)
        || signal.sdp.is_empty()
    {
        return Err(invalid());
    }
    Ok(signal)
}

/// Inspects a visual code without gathering candidates or changing pairing state.
pub(crate) fn inspect(
    code: &str,
    local: &str,
) -> Option<Result<PeerConnectionInfo, CoreLinkError>> {
    code.trim().starts_with("operit://ice/").then(|| {
        let signal = decode(code)?;
        if signal.node == local {
            return Err(CoreLinkError::new(
                "CONNECTION_CODE_SELF",
                "This connection code belongs to this device",
            ));
        }
        Ok(PeerConnectionInfo {
            version: 4,
            nodeId: signal.node,
            displayName: signal.name,
            addresses: Vec::new(),
        })
    })
}

impl HostRuntimePeerService {
    /// Gathers a complete bounded offer or answer and keeps its sockets alive while the code is visible.
    pub(super) async fn prepareVisualIce(
        &self,
        code: Option<String>,
        space: &str,
    ) -> Result<String, CoreLinkError> {
        let offer = code.as_deref().map(decode).transpose()?;
        if offer
            .as_ref()
            .is_some_and(|offer| offer.node == self.state.nodeId || offer.secret.is_none())
        {
            return Err(invalid());
        }
        let host = self.state.host.iceHost.as_ref().ok_or_else(|| {
            CoreLinkError::new("PAIRING_QR_UNAVAILABLE", "This Host does not support ICE")
        })?;
        let (session, sdp) = self
            .timeout(Duration::from_secs(8), async {
                let session = host
                    .createVisualSession(
                        STUN.iter().map(|url| (*url).into()).collect(),
                        offer.as_ref().map(|offer| offer.sdp.clone()),
                        LIFETIME.as_millis() as u64,
                    )
                    .await?;
                let sdp = session.localDescription().await?;
                Ok::<_, operit_host_api::HostError>((session, sdp))
            })
            .await
            .and_then(|value| value)
            .map_err(|failure| error(failure.to_string()))?;
        let (id, secret) = match &offer {
            Some(offer) => (offer.id.clone(), None),
            None => {
                let (id, secret) = self.pairingInvitation(space)?;
                (id, Some(secret))
            }
        };
        let name = self
            .state
            .store
            .announcedDeviceInfo(&self.state.info)
            .displayName();
        let local = Signal {
            id,
            node: self.state.nodeId.clone(),
            name,
            sdp,
            secret,
        };
        let code = encode(&local)?;
        let exchange = Arc::new(Exchange {
            session,
            invitation: local.id,
            offer,
            code: code.clone(),
            claimed: AtomicBool::new(false),
        });
        let scheduler = self
            .state
            .host
            .hostRuntimeTaskSchedulerHost
            .clone()
            .ok_or_else(|| error("Host scheduler is not installed"))?;
        let weakState = Arc::downgrade(&self.state);
        let weakExchange = Arc::downgrade(&exchange);
        let mut slot = self.state.iceQr.lock().await;
        let timer = scheduler.clone();
        scheduler
            .scheduleHostRuntimeAsyncTask(
                "peer-ice-qr-expiry",
                Box::new(move || {
                    Box::pin(async move {
                        let _ = timer
                            .waitForHostRuntimeDelay(LIFETIME.as_millis() as u64)
                            .await;
                        if let (Some(state), Some(exchange)) =
                            (weakState.upgrade(), weakExchange.upgrade())
                        {
                            HostRuntimePeerService { state }
                                .releaseVisualIce(&exchange, true)
                                .await;
                        }
                    })
                }),
            )
            .map_err(|failure| error(failure.to_string()))?;
        let previous = slot.replace(exchange);
        drop(slot);
        if let Some(previous) = previous {
            previous.session.close().await;
        }
        Ok(code)
    }

    /// Removes exactly this exchange and optionally closes its sockets.
    async fn releaseVisualIce(&self, exchange: &Arc<Exchange>, close: bool) {
        let mut slot = self.state.iceQr.lock().await;
        if slot
            .as_ref()
            .is_some_and(|current| Arc::ptr_eq(current, exchange))
        {
            slot.take();
            drop(slot);
            if close {
                exchange.session.close().await;
            }
        }
    }

    /// Cancels only the exchange owned by the closing UI.
    pub(super) async fn cancelVisualIce(&self, code: String) -> Result<(), CoreLinkError> {
        let exchange = self
            .state
            .iceQr
            .lock()
            .await
            .as_ref()
            .filter(|current| current.code == code)
            .cloned();
        if let Some(exchange) = exchange {
            self.releaseVisualIce(&exchange, true).await;
        }
        Ok(())
    }

    /// Claims a visual exchange once and connects the offerer or pairing initiator.
    pub(super) async fn completeVisualIce(
        &self,
        code: String,
    ) -> Result<Option<PairedPeer>, CoreLinkError> {
        let answer = decode(&code)?;
        let exchange = self
            .state
            .iceQr
            .lock()
            .await
            .as_ref()
            .cloned()
            .ok_or_else(|| error("The cross-network code has expired"))?;
        let localAnswer = exchange.offer.is_some();
        if answer.secret.is_some()
            || answer.id != exchange.invitation
            || (localAnswer && exchange.code != code.trim())
            || (!localAnswer && answer.node == self.state.nodeId)
            || exchange.claimed.swap(true, Ordering::AcqRel)
        {
            return Err(invalid());
        }
        let result = self.openVisualIce(&exchange, answer).await;
        self.releaseVisualIce(&exchange, result.is_err()).await;
        result
    }

    /// Runs the ordinary pairing protocol over a visually established data channel.
    async fn openVisualIce(
        &self,
        exchange: &Exchange,
        answer: Signal,
    ) -> Result<Option<PairedPeer>, CoreLinkError> {
        let remote = exchange.offer.as_ref().unwrap_or(&answer);
        let raw = self.state.link.connectIce(
            PeerEndpoint {
                nodeId: self.state.nodeId.clone(),
                address: String::new(),
            },
            PeerEndpoint {
                nodeId: remote.node.clone(),
                address: String::new(),
            },
            exchange.session.clone(),
        ).map_err(error)?;
        let invitation = exchange.invitation.clone();
        let deadline = if exchange.offer.is_some() {
            LIFETIME
        } else {
            Duration::from_secs(25)
        };
        self.timeout(deadline, async {
            if exchange.offer.is_none() {
                exchange
                    .session
                    .setRemoteDescription(answer.sdp.clone())
                    .await?;
            }
            exchange.session.waitOpen().await
        })
        .await
        .and_then(|result| result)
        .map_err(|failure| CoreLinkError::new("PAIRING_TIMEOUT", failure.to_string()))?;
        if let Some(offer) = &exchange.offer {
            let secret = offer.secret.as_deref().ok_or_else(invalid)?;
            return self
                .timeout(
                    Duration::from_secs(30),
                    self.pairVisualIce(raw, &invitation, secret),
                )
                .await
                .map_err(|failure| error(failure.to_string()))?
                .map(Some);
        }
        let scheduler = self
            .state
            .host
            .hostRuntimeTaskSchedulerHost
            .as_ref()
            .ok_or_else(|| error("Host scheduler is not installed"))?;
        let service = self.clone();
        let (ready, received) = tokio::sync::oneshot::channel();
        scheduler
            .scheduleHostRuntimeAsyncTask(
                "peer-ice-qr-inbound",
                Box::new(move || {
                    Box::pin(async move {
                        let mut ready = Some(ready);
                        for phase in ["start", "finish", "session"] {
                            let qr = Handshake {
                                invitation: &invitation,
                                phase,
                                ready: &mut ready,
                            };
                            if service.serveHandshake(raw.clone(), Some(qr)).await.is_err()
                                || ready.is_none()
                            {
                                break;
                            }
                        }
                        raw.close().await;
                    })
                }),
            )
            .map_err(|failure| error(failure.to_string()))?;
        self.timeout(Duration::from_secs(30), received)
            .await
            .map_err(|failure| error(failure.to_string()))?
            .map_err(|_| error("Visual peer authentication ended before opening the channel"))?;
        Ok(None)
    }

    /// Keeps one ICE stream through start, PAKE confirmation and the authenticated session.
    async fn pairVisualIce(
        &self,
        raw: Arc<dyn PeerConnection>,
        invitation: &str,
        code: &str,
    ) -> Result<PairedPeer, CoreLinkError> {
        let node = raw.target().nodeId.clone();
        let lock = self.connectionLock(&node);
        let _lock = lock.lock().await;
        let permit = self.reserveConnection()?;
        if self.hasLiveChannel(&node) {
            return Err(error("A connection to this device is already active"));
        }
        self.requirePeerConnectionAllowed(&node)?;
        let peer = if self.hasPairing(&node, PairingDirection::Outbound)? {
            self.pairedPeers()?
                .into_iter()
                .find(|peer| peer.nodeId == node)
                .ok_or_else(|| error("Pairing was removed"))?
        } else {
            let (_, id, info, root, node) = self
                .handshake(raw.clone(), "start", "", None, None, Some(invitation))
                .await?;
            self.savePendingOutbound(
                id.clone(),
                node,
                info,
                root,
                String::new(),
                PeerTransport::Ice,
                Some(invitation),
                None,
            )?;
            let pending = self.beginPairingConfirmation(&id, code)?;
            let secret = match self.confirmPairing(&raw, &id, code, &pending.root, false).await {
                Ok((secret, _)) => secret,
                Err(failure) => {
                    self.cancelPairing(&id).await?;
                    return Err(failure);
                }
            };
            self.commitPairingConfirmation(&id, pending, secret)?
        };
        let record = self.outbound(&node)?;
        let secret = BASE64
            .decode(&record.sessionSecret)
            .map_err(|_| error("Invalid stored credential"))?;
        let (channel, _, _, _, _) = self
            .handshake(
                raw.clone(),
                "session",
                &record.sessionId,
                Some(&secret),
                None,
                None,
            )
            .await?;
        self.track(&node, &raw);
        self.startPeerChannel(
            &node,
            channel,
            record.sessionId,
            dispatch::Authorization::Outbound,
            permit,
        )
        .await?;
        Ok(peer)
    }
}
