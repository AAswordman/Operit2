//! Live ICE upgrade for peers that negotiated it. Link frames stay on the relay until
//! both peers validate the new channel and drain their last ordered relay writes.
use super::{bounded, candidate, wire, ByteConnection, Gathering, HostManager, IceBytes, Socket};
use async_trait::async_trait;
use bytes::BytesMut;
use serde::{Deserialize, Serialize};
use std::sync::Arc;
use tokio::sync::{mpsc, Mutex, OnceCell};

// Relay frames are limited to about 4 MiB. Reserve the high length bit for signaling.
const SIGNAL: u32 = 1 << 31;

#[derive(Serialize, Deserialize)]
enum Signal {
    Offer(Option<String>),
    Answer(Option<String>),
    Ready(bool),
    Barrier,
}

struct Path {
    relay: Arc<Socket>,
    writer: Mutex<()>,
    direct: OnceCell<IceBytes>,
}

struct Connection {
    path: Arc<Path>,
    incoming: Mutex<mpsc::Receiver<Result<Vec<u8>, String>>>,
}

#[async_trait]
impl ByteConnection for Connection {
    /// Report the committed carrier, not the presence of a candidate.
    fn usesRelay(&self) -> bool {
        self.path.direct.get().is_none()
    }

    /// Serialize the final relay barrier with complete Link writes.
    async fn write(&self, bytes: &[u8]) -> Result<(), String> {
        let _guard = self.path.writer.lock().await;
        match self.path.direct.get() {
            Some(direct) => direct.write(bytes).await,
            None => self.path.relay.write(bytes).await,
        }
    }

    /// Drain every queued relay frame before consuming the first direct byte.
    async fn read(&self) -> Result<Option<Vec<u8>>, String> {
        if let Some(frame) = self.incoming.lock().await.recv().await {
            return frame.map(Some);
        }
        match self.path.direct.get() {
            Some(direct) => direct.read().await,
            None => Ok(None),
        }
    }

    /// Cancel background checks even when no more Link reads are scheduled.
    async fn close(&self) {
        self.path.relay.close().await;
        let _guard = self.path.writer.lock().await;
        if let Some(direct) = self.path.direct.get() {
            direct.close().await;
        }
    }
}

/// Keep the sole relay reader running while candidate gathering and checks are pending.
pub(super) fn start(
    host: &HostManager,
    relay: Arc<Socket>,
    urls: Vec<String>,
    caller: bool,
) -> Result<Arc<dyn ByteConnection>, String> {
    let scheduler = host
        .hostRuntimeTaskSchedulerHost
        .as_ref()
        .ok_or("Missing scheduler")?;
    let host = HostManager {
        iceHost: host.iceHost.clone(),
        hostRuntimeTaskSchedulerHost: Some(scheduler.clone()),
        ..Default::default()
    };
    let path = Arc::new(Path {
        relay,
        writer: Mutex::new(()),
        direct: OnceCell::new(),
    });
    let (frames, incoming) = mpsc::channel(2);
    let connection = Connection {
        path: path.clone(),
        incoming: Mutex::new(incoming),
    };
    scheduler
        .scheduleHostRuntimeAsyncTask(
            "relay-ice-upgrade",
            Box::new(move || {
                Box::pin(async move {
                    let (signals, mut replies) = mpsc::channel(4);
                    let result = tokio::select! {
                        _ = frames.closed() => return,
                        result = forward(&path.relay, &frames, signals) => result,
                        result = path.retry(&host, urls, !caller, &mut replies) => result,
                    };
                    path.relay.close().await;
                    if let Err(error) = result {
                        let _ = frames.send(Err(error)).await;
                    }
                })
            }),
        )
        .map_err(|e| e.to_string())?;
    Ok(Arc::new(connection))
}

/// Host reads may split or coalesce frames, including the last negotiation response.
async fn forward(
    socket: &Socket,
    frames: &mpsc::Sender<Result<Vec<u8>, String>>,
    signals: mpsc::Sender<Signal>,
) -> Result<(), String> {
    let mut buffer = BytesMut::new();
    while let Some(chunk) = socket.read().await? {
        buffer.extend_from_slice(&chunk);
        while buffer.len() >= 4 {
            let header = u32::from_be_bytes(buffer[..4].try_into().unwrap());
            let control = header & SIGNAL != 0;
            let len = (header & !SIGNAL) as usize;
            let limit = if control {
                wire::MAX_SIGNAL_BYTES
            } else {
                wire::MAX_DATA_BYTES - 4
            };
            if len == 0 || len > limit {
                return Err("Invalid relay frame length".into());
            }
            if buffer.len() < 4 + len {
                break;
            }
            let frame = buffer.split_to(4 + len);
            if control {
                let signal =
                    serde_json::from_slice(&frame[4..]).map_err(|_| "Invalid upgrade signal")?;
                let last = matches!(signal, Signal::Barrier);
                signals
                    .try_send(signal)
                    .map_err(|_| "Unexpected upgrade signal")?;
                if last {
                    // The other side cannot write more relay bytes. The direct ack finishes the task.
                    return std::future::pending().await;
                }
            } else if frames.send(Ok(frame.to_vec())).await.is_err() {
                return Ok(());
            }
        }
    }
    Ok(())
}

/// Read the next ordered signaling message without racing the Link reader.
async fn next(replies: &mut mpsc::Receiver<Signal>) -> Result<Signal, String> {
    replies
        .recv()
        .await
        .ok_or_else(|| "ICE signaling closed".into())
}

impl Path {
    /// Each signal is a single WebSocket write, just like a complete Link frame.
    async fn signal(&self, message: Signal) -> Result<(), String> {
        let data = serde_json::to_vec(&message).map_err(|e| e.to_string())?;
        if data.len() > wire::MAX_SIGNAL_BYTES {
            return Err("ICE signal exceeds limit".into());
        }
        let mut frame = (SIGNAL | data.len() as u32).to_be_bytes().to_vec();
        frame.extend(data);
        self.relay.write(&frame).await
    }

    /// Alternate offerers and back off on restrictive networks. Only the caller of each
    /// round runs a timer; the other side waits for its offer without opening sockets.
    async fn retry(
        &self,
        host: &HostManager,
        urls: Vec<String>,
        mut offerer: bool,
        replies: &mut mpsc::Receiver<Signal>,
    ) -> Result<(), String> {
        let scheduler = host
            .hostRuntimeTaskSchedulerHost
            .as_ref()
            .ok_or("Missing scheduler")?;
        use Gathering::{Background, SharedPort};
        // The first round reverses the initial dual-stack check. Then let each endpoint
        // try its gateway mapping against all interfaces on the other side, and finally both.
        let modes = if offerer {
            [Background, Background, SharedPort, SharedPort]
        } else {
            [Background, SharedPort, Background, SharedPort]
        };
        let mut delay = 0;
        let mut round = 0;
        loop {
            let mode = modes[round];
            let (local, answer) = if offerer {
                scheduler
                    .waitForHostRuntimeDelay(delay)
                    .await
                    .map_err(|e| e.to_string())?;
                let local = candidate(host, urls.clone(), None, mode).await;
                self.signal(Signal::Offer(local.as_ref().map(|(_, s)| s.clone())))
                    .await?;
                let Signal::Answer(answer) = next(replies).await? else {
                    return Err("Expected upgrade answer".into());
                };
                (local, answer)
            } else {
                let Signal::Offer(offer) = next(replies).await? else {
                    return Err("Expected upgrade offer".into());
                };
                let local = match offer {
                    Some(sdp) => candidate(host, urls.clone(), Some(sdp), mode).await,
                    None => None,
                };
                self.signal(Signal::Answer(local.as_ref().map(|(_, s)| s.clone())))
                    .await?;
                (local, None)
            };
            let direct = local.map(|(session, _)| IceBytes(session));
            let ready = match &direct {
                Some(channel) if !offerer || answer.is_some() => bounded(host, 12000, async {
                    if let Some(sdp) = answer {
                        channel
                            .0
                            .setRemoteDescription(sdp)
                            .await
                            .map_err(|e| e.to_string())?;
                    }
                    channel.0.waitOpen().await.map_err(|e| e.to_string())?;
                    exchange(channel, b"operit-upgrade-ready-v1").await
                })
                .await
                .is_ok(),
                _ => false,
            };
            self.signal(Signal::Ready(ready)).await?;
            let Signal::Ready(peer_ready) = next(replies).await? else {
                return Err("Expected upgrade readiness".into());
            };
            if let Some(channel) = direct {
                if ready && peer_ready {
                    return self.commit(host, channel, replies).await;
                }
                channel.close().await;
            }
            offerer = !offerer;
            round = (round + 1) % modes.len();
            delay = (delay * 3).clamp(5000, 180000);
        }
    }

    /// After a barrier, never replay uncertain writes. Both directions must drain before
    /// either peer closes its WebSocket, so the final acknowledgement travels over ICE.
    async fn commit(
        &self,
        host: &HostManager,
        channel: IceBytes,
        replies: &mut mpsc::Receiver<Signal>,
    ) -> Result<(), String> {
        let _guard = self.writer.lock().await;
        bounded(host, 8000, async {
            self.signal(Signal::Barrier).await?;
            if !matches!(next(replies).await?, Signal::Barrier) {
                return Err("Missing relay barrier".into());
            }
            exchange(&channel, b"operit-upgrade-drained-v1").await
        })
        .await?;
        self.direct
            .set(channel)
            .map_err(|_| "Duplicate ICE upgrade")?;
        operit_host_api::tryLogHostConsole(
            4,
            "PeerPath",
            "Upgraded relay to direct ICE data channel",
        );
        Ok(())
    }
}

/// Confirm bidirectional ordered delivery on the new channel before publishing it.
async fn exchange(channel: &IceBytes, marker: &[u8]) -> Result<(), String> {
    channel.write(marker).await?;
    if channel.read().await?.as_deref() != Some(marker) {
        return Err("Invalid ICE upgrade confirmation".into());
    }
    Ok(())
}
