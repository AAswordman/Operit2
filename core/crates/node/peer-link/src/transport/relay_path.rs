//! A single agreed carrier is selected before any Link authentication or business bytes.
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
    let (mut selected, reverse) = attempt(host, &socket, urls.clone(), caller, false).await?;
    if reverse {
        // Native ICE binds an independent ephemeral socket per STUN entry.
        // A second mapping also tolerates a lost binding request without
        // disclosing the endpoint to any third-party STUN service.
        if urls.len() == 1 {
            urls.push(urls[0].clone());
        }
        selected = attempt(host, &socket, urls, !caller, true).await?.0;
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
        Ok(socket)
    }
}

const CAP: &str = "a=x-operit-reverse-ice:1\r\n";

/// Exchange a standard optional SDP attribute only in the first round.
fn advertise(local: &Option<(Arc<dyn IceSession>, String)>, enabled: bool) -> Option<String> {
    local.as_ref().map(|(_, s)| {
        if enabled {
            format!("{}\r\n{CAP}", s.trim_end())
        } else {
            s.clone()
        }
    })
}

/// Strip the capability before handing SDP to the host.
fn unpack(description: &mut Option<String>) -> bool {
    let Some(value) = description else {
        return false;
    };
    if let Some(raw) = value.strip_suffix(CAP) {
        *value = raw.to_owned();
        return true;
    }
    false
}

/// Distinguish invalid signaling, channel errors and elapsed checks.
async fn readiness(
    host: &HostManager,
    session: &Arc<dyn IceSession>,
    answer: Option<String>,
) -> Outcome {
    let initiator = answer.is_some();
    bounded(host, if initiator { 4000 } else { 1500 }, async {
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
) -> Result<(Option<Arc<dyn IceSession>>, bool), String> {
    let (local, modern, result) = if initiator {
        let local = candidate(host, urls, None).await;
        send(
            host,
            socket,
            PathMessage::Offer {
                description: advertise(&local, !second),
            },
        )
        .await?;
        let PathMessage::Answer { mut description } = receive(host, socket, 5000).await? else {
            return Err("Expected ICE answer".into());
        };
        let modern = second || (local.is_some() && unpack(&mut description));
        let outcome = match (&local, description) {
            (None, _) => Outcome::OfferUnavailable,
            (_, None) => Outcome::AnswerUnavailable,
            (Some((session, _)), Some(sdp)) => readiness(host, session, Some(sdp)).await,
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
        (local, modern, result)
    } else {
        let PathMessage::Offer { mut description } = receive(host, socket, 5000).await? else {
            return Err("Expected ICE offer".into());
        };
        let supported = second || unpack(&mut description);
        let local = match description {
            Some(sdp) => candidate(host, urls, Some(sdp)).await,
            None => None,
        };
        let modern = second || (supported && local.is_some());
        send(
            host,
            socket,
            PathMessage::Answer {
                description: advertise(&local, modern && !second),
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
            (Some((session, _)), Outcome::Direct) => readiness(host, session, None).await,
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
        (local, modern, result)
    };
    operit_host_api::tryLogHostConsole(
        3,
        "PeerPath",
        &format!("ICE reverse={second} outcome={result:?}"),
    );
    if let Some((session, _)) = local {
        if result == Outcome::Direct {
            return Ok((Some(session), false));
        }
        session.close().await;
    }
    Ok((None, modern && !second))
}
