//! Agree on the initial carrier and negotiate optional live ICE upgrades.
#[path = "relay_upgrade.rs"]
mod upgrade;
use super::super::IceBytes;
use super::{wire, ByteConnection, Socket};
use operit_host_api::{HostManager::HostManager, IceSession};
use std::{future::Future, sync::Arc};
use wire::{IceOutcome as Outcome, PathMessage, Response};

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

#[derive(Clone, Copy, PartialEq, Eq)]
enum Gathering {
    Interactive,
    Background,
    SharedPort,
}

/// Creates a candidate session and gathers addresses within the interactive pairing budget.
async fn candidate(
    host: &HostManager,
    urls: Vec<String>,
    offer: Option<String>,
    mode: Gathering,
) -> Option<(Arc<dyn IceSession>, String)> {
    let provider = host.iceHost.as_ref()?;
    let budget = match mode {
        Gathering::Interactive => 3000,
        Gathering::Background => 7000,
        Gathering::SharedPort => 10000,
    };
    let candidate = bounded(host, budget, async {
        let session = if mode == Gathering::SharedPort {
            provider.createMappedSession(urls, offer).await
        } else {
            provider.createSession(urls, offer).await
        }
        .map_err(|e| e.to_string())?;
        let description = if mode != Gathering::Interactive {
            session.gatheredDescription().await
        } else {
            session.localDescription().await
        }
        .map_err(|e| e.to_string())?;
        if description.len() > wire::MAX_SIGNAL_BYTES - 1024 {
            session.close().await;
            return Err("ICE description exceeds limit".into());
        }
        let count = |kind: &str| {
            description
                .lines()
                .filter(|line| line.starts_with("a=candidate:") && line.contains(kind))
                .count()
        };
        operit_host_api::tryLogHostConsole(
            3,
            "PeerPath",
            &format!(
                "ICE candidates host={} mapped={}",
                count(" typ host"),
                count(" typ srflx")
            ),
        );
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
    let mut urls = match socket.response().await? {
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
    // Independent bindings tolerate a lost STUN request without adding third-party servers.
    if urls.len() == 1 {
        urls.push(urls[0].clone());
    }
    let (mut selected, capability) = attempt(host, &socket, urls.clone(), caller, false).await?;
    if selected.is_none() && capability == Capability::Reverse {
        selected = attempt(host, &socket, urls.clone(), !caller, true).await?.0;
    }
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
        })
        .await?;
        socket.close().await;
        operit_host_api::tryLogHostConsole(4, "PeerPath", "Selected direct ICE data channel");
        Ok(Arc::new(IceBytes(session)))
    } else {
        operit_host_api::tryLogHostConsole(4, "PeerPath", "Selected relay data channel");
        if capability == Capability::Upgrade {
            return upgrade::start(host, socket, urls, caller);
        }
        Ok(socket)
    }
}

const CAP: &str = "a=x-operit-reverse-ice:1\r\n";

// Keep CAP last: older clients recognize only that exact suffix.
const UPGRADE: &str = "a=x-operit-upgrade-ice:1\r\n";

#[derive(Clone, Copy, PartialEq, Eq)]
enum Capability {
    Legacy,
    Reverse,
    Upgrade,
}

/// Advertise only capabilities both parties can use in the first round.
fn advertise(
    local: &Option<(Arc<dyn IceSession>, String)>,
    capability: Capability,
) -> Option<String> {
    local.as_ref().map(|(_, s)| match capability {
        Capability::Legacy => s.clone(),
        Capability::Reverse => format!("{}\r\n{CAP}", s.trim_end()),
        Capability::Upgrade => format!("{}\r\n{UPGRADE}{CAP}", s.trim_end()),
    })
}

/// Strip the optional signaling attributes before handing SDP to the Host.
fn unpack(description: &mut Option<String>) -> Capability {
    let Some(raw) = description.as_deref().and_then(|s| s.strip_suffix(CAP)) else {
        return Capability::Legacy;
    };
    if let Some(sdp) = raw.strip_suffix(UPGRADE) {
        *description = Some(sdp.to_owned());
        Capability::Upgrade
    } else {
        *description = Some(raw.to_owned());
        Capability::Reverse
    }
}

/// Distinguish invalid signaling, channel errors and elapsed checks.
async fn readiness(
    host: &HostManager,
    session: &Arc<dyn IceSession>,
    answer: Option<String>,
    capability: Capability,
) -> Outcome {
    let initiator = answer.is_some();
    // Upgrade-capable peers need only a short window for a fast direct path.
    let budget = match (capability, initiator) {
        (Capability::Upgrade, _) => 750,
        (_, true) => 4000,
        (_, false) => 1500,
    };
    bounded(host, budget, async {
        if let Some(sdp) = answer {
            if session.setRemoteDescription(sdp).await.is_err() {
                return Ok(Outcome::InvalidAnswer);
            }
        }
        Ok(match session.waitOpen().await {
            Ok(()) => Outcome::Direct,
            Err(_) if initiator => Outcome::OpenFailed,
            Err(_) => Outcome::ReceiverFailed,
        })
    })
    .await
    .unwrap_or(if initiator {
        Outcome::OpenTimeout
    } else {
        Outcome::ReceiverTimeout
    })
}

/// Both peers acknowledge failure before exchanging roles and opening fresh sockets.
async fn attempt(
    host: &HostManager,
    socket: &Socket,
    urls: Vec<String>,
    initiator: bool,
    second: bool,
) -> Result<(Option<Arc<dyn IceSession>>, Capability), String> {
    let (local, capability, result) = if initiator {
        let local = candidate(host, urls, None, Gathering::Interactive).await;
        send(
            host,
            socket,
            PathMessage::Offer {
                description: advertise(
                    &local,
                    if second {
                        Capability::Legacy
                    } else {
                        Capability::Upgrade
                    },
                ),
            },
        )
        .await?;
        let PathMessage::Answer { mut description } = receive(host, socket, 5000).await? else {
            return Err("Expected ICE answer".into());
        };
        let capability = if second || local.is_none() {
            Capability::Legacy
        } else {
            unpack(&mut description)
        };
        let modern = second || capability != Capability::Legacy;
        let outcome = match (&local, description) {
            (None, _) => Outcome::OfferUnavailable,
            (_, None) => Outcome::AnswerUnavailable,
            (Some((session, _)), Some(sdp)) => readiness(host, session, Some(sdp), capability).await,
        };
        send(
            host,
            socket,
            if modern {
                PathMessage::Verdict { outcome }
            } else {
                PathMessage::Select {
                    direct: outcome == Outcome::Direct,
                }
            },
        )
        .await?;
        let result = match receive(host, socket, 4000).await? {
            PathMessage::Verdict { outcome: reply }
                if modern
                    && (reply == outcome
                        || (outcome == Outcome::Direct
                            && matches!(
                                reply,
                                Outcome::ReceiverFailed | Outcome::ReceiverTimeout
                            ))) =>
            {
                reply
            }
            PathMessage::Selected { direct }
                if !modern && (!direct || outcome == Outcome::Direct) =>
            {
                if !direct && outcome == Outcome::Direct {
                    Outcome::ReceiverFailed
                } else {
                    outcome
                }
            }
            _ => return Err("Invalid ICE path acknowledgement".into()),
        };
        (local, capability, result)
    } else {
        let PathMessage::Offer { mut description } = receive(host, socket, 5000).await? else {
            return Err("Expected ICE offer".into());
        };
        let capability = if second {
            Capability::Legacy
        } else {
            unpack(&mut description)
        };
        let local = match description {
            Some(sdp) => candidate(host, urls, Some(sdp), Gathering::Interactive).await,
            None => None,
        };
        let capability = if local.is_some() {
            capability
        } else {
            Capability::Legacy
        };
        let modern = second || capability != Capability::Legacy;
        send(
            host,
            socket,
            PathMessage::Answer {
                description: advertise(&local, capability),
            },
        )
        .await?;
        let outcome = match receive(host, socket, 7000).await? {
            PathMessage::Verdict { outcome } if modern => outcome,
            PathMessage::Select { direct } if !modern => {
                if direct {
                    Outcome::Direct
                } else {
                    Outcome::OpenFailed
                }
            }
            _ => return Err("Expected ICE path selection".into()),
        };
        let result = match (&local, outcome) {
            (None, _) => Outcome::AnswerUnavailable,
            (Some((session, _)), Outcome::Direct) => readiness(host, session, None, capability).await,
            _ => outcome,
        };
        send(
            host,
            socket,
            if modern {
                PathMessage::Verdict { outcome: result }
            } else {
                PathMessage::Selected {
                    direct: result == Outcome::Direct,
                }
            },
        )
        .await?;
        (local, capability, result)
    };
    operit_host_api::tryLogHostConsole(
        3,
        "PeerPath",
        &format!("ICE reverse={second} outcome={result:?}"),
    );
    if let Some((session, _)) = local {
        if result == Outcome::Direct {
            return Ok((Some(session), capability));
        }
        session.close().await;
    }
    Ok((None, capability))
}
