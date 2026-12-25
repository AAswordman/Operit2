//! Native ICE/STUN and SCTP over DTLS. Only this Host owns OS sockets and timers.
#![allow(non_snake_case)]
mod mapping;
mod nat64;
use async_trait::async_trait;
use operit_host_api::{HostError, HostResult, IceHost, IceSession, TcpConnection};
use std::sync::{
    atomic::{AtomicBool, Ordering},
    Arc,
};
use tokio::sync::{mpsc, watch, Mutex, Notify};
use webrtc::{
    api::{setting_engine::SettingEngine, APIBuilder},
    data_channel::{data_channel_init::RTCDataChannelInit, RTCDataChannel},
    ice_transport::ice_server::RTCIceServer,
    peer_connection::{
        configuration::RTCConfiguration, peer_connection_state::RTCPeerConnectionState,
        sdp::session_description::RTCSessionDescription, RTCPeerConnection,
    },
    stats::StatsReportType,
};

#[derive(Default)]
pub struct NativeIceHost;

struct Session {
    binding: Option<mapping::Binding>,
    peer: Arc<RTCPeerConnection>,
    channel: Arc<RTCDataChannel>,
    incoming: Mutex<mpsc::Receiver<Vec<u8>>>,
    state: watch::Sender<u8>,
    drained: Arc<Notify>,
    writer: Mutex<()>,
    gathered: Mutex<mpsc::Receiver<()>>,
    closed: AtomicBool,
    runtime: tokio::runtime::Handle,
}

struct Opening {
    peer: Arc<RTCPeerConnection>,
    runtime: tokio::runtime::Handle,
    armed: bool,
}
impl Drop for Opening {
    /// Closes sockets when setup is cancelled before the stream wrapper exists.
    fn drop(&mut self) {
        if self.armed {
            let peer = self.peer.clone();
            self.runtime.spawn(async move {
                let _ = peer.close().await;
            });
        }
    }
}

impl Drop for Session {
    /// Reclaims ICE sockets even when Core cancels gathering or connection establishment.
    fn drop(&mut self) {
        self.state.send_replace(2);
        if !self.closed.swap(true, Ordering::AcqRel) {
            let peer = self.peer.clone();
            self.runtime.spawn(async move {
                let _ = peer.close().await;
            });
        }
    }
}

#[async_trait]
impl IceHost for NativeIceHost {
    /// Starts a negotiated reliable channel with host and STUN-reflexive candidates.
    async fn createSession(
        &self,
        stunServers: Vec<String>,
        offer: Option<String>,
    ) -> HostResult<Arc<dyn IceSession>> {
        Self::open(stunServers, offer, None, false).await
    }

    /// Try a gateway-assisted, single-port path independently of the ordinary dual-stack rounds.
    async fn createMappedSession(
        &self,
        stunServers: Vec<String>,
        offer: Option<String>,
    ) -> HostResult<Arc<dyn IceSession>> {
        Self::open(stunServers, offer, None, true).await
    }

    /// Keeps native checks alive while the user exchanges visual codes.
    async fn createVisualSession(
        &self,
        stunServers: Vec<String>,
        offer: Option<String>,
        windowMillis: u64,
    ) -> HostResult<Arc<dyn IceSession>> {
        Self::open(
            stunServers,
            offer,
            Some(std::time::Duration::from_millis(windowMillis)),
            false,
        )
        .await
    }
}

impl NativeIceHost {
    /// Configures and opens the same reliable channel for both signaling mechanisms.
    async fn open(
        stunServers: Vec<String>,
        offer: Option<String>,
        visualWindow: Option<std::time::Duration>,
        mapped: bool,
    ) -> HostResult<Arc<dyn IceSession>> {
        let mut settings = SettingEngine::default();
        settings.set_include_loopback_candidate(true);
        // A verified reflexive pair must be eligible inside the 750 ms direct window.
        // Host pairs still have priority; do not wait another 500/1000 ms for nomination.
        settings.set_srflx_acceptance_min_wait(Some(std::time::Duration::ZERO));
        settings.set_prflx_acceptance_min_wait(Some(std::time::Duration::ZERO));
        if let Some(window) = visualWindow {
            settings.set_ice_timeouts(None, Some(window), None);
        }
        let binding = if mapped {
            mapping::Binding::gather(&stunServers, &mut settings).await
        } else {
            None
        };
        let api = APIBuilder::new().with_setting_engine(settings).build();
        let peer = Arc::new(
            api.new_peer_connection(RTCConfiguration {
                ice_servers: stunServers
                    .into_iter()
                    .map(|url| RTCIceServer {
                        urls: vec![url],
                        ..Default::default()
                    })
                    .collect(),
                ..Default::default()
            })
            .await
            .map_err(failure)?,
        );
        let runtime = tokio::runtime::Handle::current();
        let mut opening = Opening {
            peer: peer.clone(),
            runtime: runtime.clone(),
            armed: true,
        };
        let channel = peer
            .create_data_channel(
                "operit-link",
                Some(RTCDataChannelInit {
                    negotiated: Some(0),
                    ordered: Some(true),
                    ..Default::default()
                }),
            )
            .await
            .map_err(failure)?;
        let (messages, incoming) = mpsc::channel(128);
        let (state, _) = watch::channel(0);
        let session = Arc::new(Session {
            binding,
            peer: peer.clone(),
            channel: channel.clone(),
            incoming: Mutex::new(incoming),
            state: state.clone(),
            drained: Arc::new(Notify::new()),
            writer: Mutex::new(()),
            gathered: Mutex::new(peer.gathering_complete_promise().await),
            closed: AtomicBool::new(false),
            runtime,
        });
        opening.armed = false;
        let opened = state.clone();
        channel.on_open(Box::new(move || {
            opened.send_if_modified(|value| {
                if *value == 0 {
                    *value = 1;
                    true
                } else {
                    false
                }
            });
            Box::pin(async {})
        }));
        let ended = state.clone();
        channel.on_close(Box::new(move || {
            ended.send_replace(2);
            Box::pin(async {})
        }));
        let failed = state.clone();
        channel.on_error(Box::new(move |_| {
            failed.send_replace(2);
            Box::pin(async {})
        }));
        let failed = state.clone();
        channel.on_message(Box::new(move |message| {
            let messages = messages.clone();
            let failed = failed.clone();
            Box::pin(async move {
                if message.is_string || message.data.len() > 16384 {
                    failed.send_replace(2);
                    return;
                }
                let mut stopped = failed.subscribe();
                if *stopped.borrow() == 2 { return; }
                tokio::select! {
                    result = messages.send(message.data.to_vec()) => { if result.is_err() { failed.send_replace(2); } },
                    _ = stopped.wait_for(|state| *state == 2) => {},
                }
            })
        }));
        let drained = session.drained.clone();
        channel.set_buffered_amount_low_threshold(0).await;
        channel
            .on_buffered_amount_low(Box::new(move || {
                drained.notify_one();
                Box::pin(async {})
            }))
            .await;
        peer.on_peer_connection_state_change(Box::new(move |value| {
            if matches!(
                value,
                RTCPeerConnectionState::Failed | RTCPeerConnectionState::Closed
            ) {
                state.send_replace(2);
            }
            Box::pin(async {})
        }));
        let local = match offer {
            Some(offer) => {
                peer.set_remote_description(
                    RTCSessionDescription::offer(nat64::remoteCandidates(offer).await)
                        .map_err(failure)?,
                )
                .await
                .map_err(failure)?;
                peer.create_answer(None).await.map_err(failure)?
            }
            None => peer.create_offer(None).await.map_err(failure)?,
        };
        peer.set_local_description(local).await.map_err(failure)?;
        Ok(session)
    }
}

impl Session {
    /// Read a single SDP snapshot within the caller's gathering budget.
    async fn description(&self, millis: u64) -> HostResult<String> {
        let mut gathered = self.gathered.lock().await;
        let _ = tokio::time::timeout(std::time::Duration::from_millis(millis), gathered.recv()).await;
        self.peer
            .local_description()
            .await
            .map(|s| s.sdp)
            .ok_or_else(|| HostError::new("Missing local ICE description"))
    }
}

#[async_trait]
impl IceSession for Session {
    /// Keeps gathered host candidates usable even when a configured STUN origin is unreachable.
    async fn localDescription(&self) -> HostResult<String> {
        self.description(1500).await
    }
    /// Background negotiation can afford the full native STUN timeout.
    async fn gatheredDescription(&self) -> HostResult<String> {
        let sdp = self.description(5100).await?;
        Ok(match &self.binding {
            Some(binding) => binding.advertise(sdp),
            None => sdp,
        })
    }
    /// Applies a peer answer containing its own ICE candidates and DTLS fingerprint.
    async fn setRemoteDescription(&self, description: String) -> HostResult<()> {
        self.peer
            .set_remote_description(
                RTCSessionDescription::answer(nat64::remoteCandidates(description).await)
                    .map_err(failure)?,
            )
            .await
            .map_err(failure)
    }
    /// Wakes on either an open reliable channel or terminal ICE/DTLS failure.
    async fn waitOpen(&self) -> HostResult<()> {
        let mut state = self.state.subscribe();
        loop {
            let current = *state.borrow_and_update();
            match current {
                1 => {
                    let stats = self.peer.get_stats().await;
                    for report in stats.reports.values() {
                        if let StatsReportType::CandidatePair(pair) = report {
                            if let (
                                true,
                                Some(StatsReportType::LocalCandidate(local)),
                                Some(StatsReportType::RemoteCandidate(remote)),
                            ) = (
                                pair.nominated,
                                stats.reports.get(&pair.local_candidate_id),
                                stats.reports.get(&pair.remote_candidate_id),
                            ) {
                                operit_host_api::tryLogHostConsole(
                                    1,
                                    "PeerPath",
                                    &format!(
                                        "ICE nominated {} → {}",
                                        local.network_type, remote.network_type
                                    ),
                                );
                            }
                        }
                    }
                    return Ok(());
                }
                2 => return Err(HostError::new("ICE channel closed")),
                _ => {}
            }
            state.changed().await.map_err(failure)?;
        }
    }
}

#[async_trait]
impl TcpConnection for Session {
    /// Splits frames below browser SCTP limits and bounds the SCTP output queue.
    async fn write(&self, bytes: &[u8]) -> HostResult<()> {
        let _writer = self.writer.lock().await;
        for chunk in bytes.chunks(16384) {
            while self.channel.buffered_amount().await > 256 * 1024 {
                tokio::time::timeout(std::time::Duration::from_secs(15), self.drained.notified())
                    .await
                    .map_err(failure)?;
                if *self.state.borrow() == 2 {
                    return Err(HostError::new("ICE channel closed"));
                }
            }
            if *self.state.borrow() != 1 {
                return Err(HostError::new("ICE channel is not open"));
            }
            self.channel
                .send(&bytes::Bytes::copy_from_slice(chunk))
                .await
                .map_err(failure)?;
        }
        Ok(())
    }
    /// Keeps messages in a bounded queue across cancelled reads.
    async fn read(&self) -> HostResult<Option<Vec<u8>>> {
        let mut incoming = self.incoming.lock().await;
        let mut state = self.state.subscribe();
        loop {
            if let Ok(bytes) = incoming.try_recv() {
                return Ok(Some(bytes));
            }
            if *state.borrow_and_update() == 2 {
                return Ok(None);
            }
            tokio::select! {
                value = incoming.recv() => return Ok(value),
                _ = state.changed() => {},
            }
        }
    }
    /// Closes the peer connection and wakes blocked readers.
    async fn close(&self) {
        let _writer = self.writer.lock().await;
        // Pairing closes immediately after its final reply. SCTP send only queues bytes;
        // wait for their acknowledgement before tearing down the DTLS association.
        let _ = tokio::time::timeout(std::time::Duration::from_secs(2), async {
            while *self.state.borrow() == 1 && self.channel.buffered_amount().await != 0 {
                self.drained.notified().await;
            }
        })
        .await;
        self.state.send_replace(2);
        self.drained.notify_waiters();
        if !self.closed.swap(true, Ordering::AcqRel) {
            let _ = self.peer.close().await;
        }
    }
}

/// Converts provider errors without logging SDP or endpoint capabilities.
fn failure(error: impl std::fmt::Display) -> HostError {
    HostError::new(error.to_string())
}
