//! A single agreed carrier is selected before any Link authentication or business bytes.
use super::{wire, ByteConnection, Socket};
use async_trait::async_trait;
use operit_host_api::{HostManager::HostManager, IceSession};
use std::{future::Future, sync::Arc};
use wire::{PathMessage, Response};

struct Direct(Arc<dyn IceSession>);
#[async_trait]
impl ByteConnection for Direct {
    /// Sends ordered reliable bytes through the Host-owned ICE connection.
    async fn write(&self, bytes: &[u8]) -> Result<(), String> {
        self.0.write(bytes).await.map_err(|e| e.to_string())
    }
    /// Preserves the same cancellation-safe byte-stream contract as the relay carrier.
    async fn read(&self) -> Result<Option<Vec<u8>>, String> {
        self.0.read().await.map_err(|e| e.to_string())
    }
    /// Releases all ICE candidates and wakes blocked I/O.
    async fn close(&self) {
        self.0.close().await;
    }
}

/// Applies all negotiation deadlines through the installed platform scheduler.
async fn bounded<T>(
    host: &HostManager,
    millis: u64,
    task: impl Future<Output = Result<T, String>>,
) -> Result<T, String> {
    let scheduler = host
        .hostRuntimeTaskSchedulerHost
        .as_ref()
        .ok_or("Host scheduler is not installed")?;
    tokio::select! {
        biased;
        result = task => result,
        result = scheduler.waitForHostRuntimeDelay(millis) => {
            result.map_err(|e| e.to_string())?;
            Err("ICE negotiation timed out".into())
        }
    }
}

/// Uses deployment STUN origins, or derives the UDP port from the entered rendezvous origin.
fn stun_servers(server: &str, urls: Vec<String>) -> Result<Vec<String>, String> {
    if urls.len() > 4
        || urls
            .iter()
            .any(|url| url.len() > 512 || !(url.starts_with("stun:") || url.starts_with("stuns:")))
    {
        return Err("Invalid STUN configuration".into());
    }
    if !urls.is_empty() {
        return Ok(urls);
    }
    let url = url::Url::parse(server).map_err(|e| e.to_string())?;
    Ok(vec![format!(
        "stun:{}:{}",
        url.host().ok_or("Missing STUN host")?,
        url.port_or_known_default().ok_or("Missing STUN port")?
    )])
}

/// Sends bounded SDP and path decisions over the already-established rendezvous pipe.
async fn send(host: &HostManager, socket: &Socket, message: PathMessage) -> Result<(), String> {
    let bytes = serde_json::to_vec(&message).map_err(|e| e.to_string())?;
    if bytes.len() > wire::MAX_SIGNAL_BYTES {
        return Err("ICE signal exceeds limit".into());
    }
    let mut frame = (bytes.len() as u32).to_be_bytes().to_vec();
    frame.extend(bytes);
    bounded(host, 2000, socket.io.write(&frame)).await
}

/// Reads a complete typed signal while leaving any subsequent Link bytes buffered.
async fn receive(host: &HostManager, socket: &Socket, millis: u64) -> Result<PathMessage, String> {
    bounded(host, millis, socket.control(wire::MAX_SIGNAL_BYTES)).await
}

/// Creates a candidate session and gathers addresses within the interactive pairing budget.
async fn candidate(
    host: &HostManager,
    urls: Vec<String>,
    offer: Option<String>,
) -> Option<(Arc<dyn IceSession>, String)> {
    let provider = host.iceHost.as_ref()?;
    let candidate = bounded(host, 3000, async {
        let session = provider
            .createSession(urls, offer)
            .await
            .map_err(|e| e.to_string())?;
        let description = session
            .localDescription()
            .await
            .map_err(|e| e.to_string())?;
        if description.len() > wire::MAX_SIGNAL_BYTES - 1024 {
            session.close().await;
            return Err("ICE description exceeds limit".into());
        }
        Ok((session, description))
    })
    .await;
    if candidate.is_err() {
        operit_host_api::tryLogHostConsole(3, "PeerPath", "ICE candidate setup did not complete");
    }
    candidate.ok()
}

/// Negotiates direct-first transport only when both endpoints explicitly support it.
pub(super) async fn choose(
    host: &HostManager,
    server: &str,
    socket: Arc<Socket>,
    caller: bool,
) -> Result<Arc<dyn ByteConnection>, String> {
    let urls = match socket.response().await? {
        Response::Ready => return Ok(socket),
        Response::Negotiate { stunServers } => {
            operit_host_api::tryLogHostConsole(
                3,
                "PeerPath",
                if caller {
                    "Starting ICE offer"
                } else {
                    "Waiting for ICE offer"
                },
            );
            stun_servers(server, stunServers)?
        }
        _ => return Err("Unexpected relay connection response".into()),
    };
    let selected = if caller {
        offer(host, &socket, urls).await
    } else {
        answer(host, &socket, urls).await
    }?;
    if let Some(session) = selected {
        // Confirm selection on the direct pipe before closing rendezvous. Otherwise
        // a fast receiver can close its relay socket before the dialer consumes Selected.
        bounded(host, 2000, async {
            let marker = b"operit-ice-ready-v1";
            if caller {
                session.write(marker).await.map_err(|e| e.to_string())?;
            }
            let received = session.read().await.map_err(|e| e.to_string())?;
            if received.as_deref() != Some(marker.as_slice()) {
                return Err("Invalid direct path confirmation".into());
            }
            if !caller {
                session.write(marker).await.map_err(|e| e.to_string())?;
            }
            Ok(())
        }).await?;
        socket.close().await;
        operit_host_api::tryLogHostConsole(4, "PeerPath", "Selected direct ICE data channel");
        Ok(Arc::new(Direct(session)))
    } else {
        operit_host_api::tryLogHostConsole(4, "PeerPath", "Selected relay data channel");
        Ok(socket)
    }
}

/// Offers candidates, checks the direct channel, then asks both endpoints to commit one path.
async fn offer(
    host: &HostManager,
    socket: &Socket,
    urls: Vec<String>,
) -> Result<Option<Arc<dyn IceSession>>, String> {
    let local = candidate(host, urls, None).await;
    send(
        host,
        socket,
        PathMessage::Offer {
            description: local.as_ref().map(|(_, s)| s.clone()),
        },
    )
    .await?;
    let remote = match receive(host, socket, 5000).await? {
        PathMessage::Answer { description } => description,
        _ => return Err("Expected ICE answer".into()),
    };
    let direct = match (&local, remote) {
        (Some((session, _)), Some(description)) => bounded(host, 4000, async {
            session
                .setRemoteDescription(description)
                .await
                .map_err(|e| e.to_string())?;
            session.waitOpen().await.map_err(|e| e.to_string())
        })
        .await
        .is_ok(),
        _ => false,
    };
    send(host, socket, PathMessage::Select { direct }).await?;
    let selected = match receive(host, socket, 4000).await? {
        PathMessage::Selected { direct: selected } if !selected || direct => selected,
        _ => return Err("Invalid ICE path acknowledgement".into()),
    };
    if let Some((session, _)) = local {
        if selected {
            return Ok(Some(session));
        }
        session.close().await;
    }
    Ok(None)
}

/// Answers candidates and acknowledges the selected carrier before exposing business I/O.
async fn answer(
    host: &HostManager,
    socket: &Socket,
    urls: Vec<String>,
) -> Result<Option<Arc<dyn IceSession>>, String> {
    let local = match receive(host, socket, 5000).await? {
        PathMessage::Offer {
            description: Some(description),
        } => candidate(host, urls, Some(description)).await,
        PathMessage::Offer { description: None } => None,
        _ => return Err("Expected ICE offer".into()),
    };
    send(
        host,
        socket,
        PathMessage::Answer {
            description: local.as_ref().map(|(_, s)| s.clone()),
        },
    )
    .await?;
    let selected = match receive(host, socket, 7000).await? {
        PathMessage::Select { direct } => direct,
        _ => return Err("Expected ICE path selection".into()),
    };
    let direct = if let Some((session, _)) = &local {
        selected
            && bounded(host, 1500, async {
                session.waitOpen().await.map_err(|e| e.to_string())
            })
            .await
            .is_ok()
    } else {
        false
    };
    send(host, socket, PathMessage::Selected { direct }).await?;
    if let Some((session, _)) = local {
        if direct {
            return Ok(Some(session));
        }
        session.close().await;
    }
    Ok(None)
}
