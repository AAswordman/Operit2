//! Real ICE/STUN, path agreement, relay fallback and ordinary Link framing over both paths.
use operit_host_api::{HostManager::HostManager, *};
use operit_host_native_common::{NativeHostRuntimeTaskSchedulerHost, NativeIceHost};
use operit_host_native_http::NativeHttpHost;
use operit_link::*;
use operit_peer_link::*;
use std::{sync::Arc, time::Duration};

struct Server {
    url: String,
    http: tokio::task::JoinHandle<()>,
    stun: tokio::task::JoinHandle<()>,
}
impl Drop for Server {
    /// Cancels both deployment services when the test exits.
    fn drop(&mut self) {
        self.http.abort();
        self.stun.abort();
    }
}

/// Runs a real self-hosted rendezvous and binding responder on the same TCP/UDP port.
async fn server() -> Server {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let address = listener.local_addr().unwrap();
    let udp = tokio::net::UdpSocket::bind(address).await.unwrap();
    let stun = tokio::spawn(async move {
        operit_relay::stun::serve(udp).await.unwrap();
    });
    let http = tokio::spawn(async move {
        axum::serve(
            listener,
            operit_relay::Relay::new(relay_protocol::digest("test", "registration"))
                .unwrap()
                .router(),
        )
        .await
        .unwrap();
    });
    Server {
        url: format!("ws://{address}"),
        http,
        stun,
    }
}

/// Installs production Host networking with a selectable ICE implementation.
fn host(ice: Option<Arc<dyn IceHost>>) -> Arc<HostManager> {
    Arc::new(HostManager {
        webSocketHost: Some(Arc::new(NativeHttpHost::new())),
        iceHost: ice,
        hostRuntimeTaskSchedulerHost: Some(Arc::new(NativeHostRuntimeTaskSchedulerHost)),
        ..Default::default()
    })
}

/// Connects through the ordinary relay coordinate and lets both devices agree on the carrier.
async fn pair(
    server: &Server,
    caller: Arc<HostManager>,
    receiver: Arc<HostManager>,
) -> (
    Arc<dyn PeerConnection>,
    Arc<dyn PeerConnection>,
    Arc<dyn PeerListener>,
) {
    let config = relay_protocol::RelayConfig {
        server: server.url.clone(),
        accessToken: relay_protocol::digest("test", "registration"),
        discoveryToken: "home".into(),
        receiverKey: relay_protocol::digest("test", "receiver"),
    };
    let endpoint = PeerEndpoint {
        nodeId: "receiver".into(),
        address: relay_protocol::endpoint(
            &server.url,
            &relay_protocol::digest("receiver", &config.receiverKey),
        )
        .unwrap(),
    };
    let listener = relay::listen(
        receiver,
        endpoint.clone(),
        config.clone(),
        DEFAULT_MAX_PEER_MESSAGE_BYTES,
        "Receiver".into(),
    )
    .await
    .unwrap();
    let link = HostPeerLink::default();
    let (client, accepted) = tokio::join!(
        link.connectRelay(
            caller,
            PeerEndpoint {
                nodeId: "caller".into(),
                address: String::new()
            },
            endpoint,
            &config
        ),
        listener.accept(),
    );
    (client.unwrap(), accepted.unwrap().unwrap(), listener)
}

/// Uses binary Link values to test fragmentation, reliability and reverse traffic.
async fn transfer(client: &Arc<dyn PeerConnection>, receiver: &Arc<dyn PeerConnection>) {
    let message = PeerMessage::Request(CoreLinkRequest::Call(CoreCallRequest::new(
        "test",
        "$test",
        "echo",
        CoreValue::Bytes(vec![0xa5; 1024 * 1024].into()),
    )));
    let encoded = encodeLink(&message).unwrap();
    let (sent, received) = tokio::join!(client.send(message), receiver.receive());
    sent.unwrap();
    let received = received.unwrap().unwrap();
    assert_eq!(encoded, encodeLink(&received).unwrap());
    let (sent, received) = tokio::join!(receiver.send(received), client.receive());
    sent.unwrap();
    assert_eq!(encoded, encodeLink(received.unwrap().unwrap()).unwrap());
}

/// Proves actual UDP ICE carries Link data after a successful coordinated selection.
#[tokio::test]
async fn direct_ice_preserves_large_bidirectional_link_messages() {
    tokio::time::timeout(Duration::from_secs(25), async {
        let server = server().await;
        let (caller, receiver, listener) = pair(
            &server,
            host(Some(Arc::new(NativeIceHost))),
            host(Some(Arc::new(NativeIceHost))),
        )
        .await;
        assert!(!caller.usesRelay());
        assert!(!receiver.usesRelay());
        transfer(&caller, &receiver).await;
        caller.close().await;
        receiver.close().await;
        listener.close().await;
    })
    .await
    .unwrap();
}

struct BlockedIce;
#[async_trait::async_trait]
impl IceHost for BlockedIce {
    /// Models a platform/network where UDP session creation is rejected.
    async fn createSession(
        &self,
        _: Vec<String>,
        _: Option<String>,
    ) -> HostResult<Arc<dyn IceSession>> {
        Err(HostError::new("UDP blocked"))
    }
}

/// Both ICE-capable endpoints still agree on a relay path when direct setup fails.
#[tokio::test]
async fn rejected_direct_setup_uses_existing_relay_without_losing_link_bytes() {
    tokio::time::timeout(Duration::from_secs(10), async {
        let server = server().await;
        let (caller, receiver, listener) = pair(
            &server,
            host(Some(Arc::new(BlockedIce))),
            host(Some(Arc::new(NativeIceHost))),
        )
        .await;
        assert!(caller.usesRelay());
        assert!(receiver.usesRelay());
        transfer(&caller, &receiver).await;
        caller.close().await;
        receiver.close().await;
        listener.close().await;
    })
    .await
    .unwrap();
}

/// A relay-only device receives ordinary Link bytes without any SDP prelude.
#[tokio::test]
async fn mixed_capabilities_keep_the_relay_protocol_compatible() {
    let server = server().await;
    let (caller, receiver, listener) =
        pair(&server, host(Some(Arc::new(NativeIceHost))), host(None)).await;
    assert!(caller.usesRelay());
    assert!(receiver.usesRelay());
    transfer(&caller, &receiver).await;
    caller.close().await;
    receiver.close().await;
    listener.close().await;
}

struct StalledIce;
struct StalledSession(Arc<dyn IceSession>);
#[async_trait::async_trait]
impl IceHost for StalledIce {
    /// Supplies real candidates while modeling a connectivity check that never completes.
    async fn createSession(
        &self,
        urls: Vec<String>,
        offer: Option<String>,
    ) -> HostResult<Arc<dyn IceSession>> {
        Ok(Arc::new(StalledSession(
            NativeIceHost.createSession(urls, offer).await?,
        )))
    }
}
#[async_trait::async_trait]
impl IceSession for StalledSession {
    /// Preserves real SDP so setup reaches the connectivity deadline.
    async fn localDescription(&self) -> HostResult<String> {
        self.0.localDescription().await
    }
    /// Installs the answer on the underlying real session.
    async fn setRemoteDescription(&self, value: String) -> HostResult<()> {
        self.0.setRemoteDescription(value).await
    }
    /// Models a network whose direct connectivity checks never become ready.
    async fn waitOpen(&self) -> HostResult<()> {
        std::future::pending().await
    }
}
#[async_trait::async_trait]
impl TcpConnection for StalledSession {
    /// Delegates byte writes to the actual data channel.
    async fn write(&self, bytes: &[u8]) -> HostResult<()> {
        self.0.write(bytes).await
    }
    /// Delegates cancellation-safe reads to the actual data channel.
    async fn read(&self) -> HostResult<Option<Vec<u8>>> {
        self.0.read().await
    }
    /// Ensures timed-out attempts release their OS resources.
    async fn close(&self) {
        self.0.close().await;
    }
}

/// A timeout after SDP exchange selects relay even when the receiver's direct channel is ready.
#[tokio::test]
async fn stalled_connectivity_checks_commit_relay_on_both_sides() {
    tokio::time::timeout(Duration::from_secs(3), async {
        let server = server().await;
        let (caller, receiver, listener) = pair(
            &server,
            host(Some(Arc::new(StalledIce))),
            host(Some(Arc::new(NativeIceHost))),
        )
        .await;
        assert!(caller.usesRelay());
        assert!(receiver.usesRelay());
        transfer(&caller, &receiver).await;
        caller.close().await;
        receiver.close().await;
        listener.close().await;
    })
    .await
    .unwrap();
}

/// Receiver-side ICE failure also selects relay after the caller has already allocated candidates.
#[tokio::test]
async fn receiver_ice_failure_is_acknowledged_before_relay_link_framing() {
    tokio::time::timeout(Duration::from_secs(10), async {
        let server = server().await;
        let (caller, receiver, listener) = pair(
            &server,
            host(Some(Arc::new(NativeIceHost))),
            host(Some(Arc::new(BlockedIce))),
        )
        .await;
        assert!(caller.usesRelay());
        assert!(receiver.usesRelay());
        transfer(&caller, &receiver).await;
        caller.close().await;
        receiver.close().await;
        listener.close().await;
    })
    .await
    .unwrap();
}

/// Receiver readiness can veto direct selection without letting either side emit direct Link bytes.
#[tokio::test]
async fn receiver_readiness_timeout_commits_relay_even_after_caller_is_ready() {
    tokio::time::timeout(Duration::from_secs(15), async {
        let server = server().await;
        let (caller, receiver, listener) = pair(
            &server,
            host(Some(Arc::new(NativeIceHost))),
            host(Some(Arc::new(StalledIce))),
        )
        .await;
        assert!(caller.usesRelay());
        assert!(receiver.usesRelay());
        transfer(&caller, &receiver).await;
        caller.close().await;
        receiver.close().await;
        listener.close().await;
    })
    .await
    .unwrap();
}

struct ReverseOnly;
#[async_trait::async_trait]
impl IceHost for ReverseOnly {
    /// Only the initial controlling role stalls.
    async fn createSession(
        &self,
        urls: Vec<String>,
        offer: Option<String>,
    ) -> HostResult<Arc<dyn IceSession>> {
        if offer.is_none() {
            StalledIce.createSession(urls, offer).await
        } else {
            assert_eq!(urls.len(), 2);
            let session = NativeIceHost.createSession(urls, offer).await?;
            Ok(session)
        }
    }
}

/// Exercise the second channel with actual Link frames.
#[tokio::test]
async fn reverse_round_upgrades_a_live_relay() {
    tokio::time::timeout(Duration::from_secs(20), async {
        let server = server().await;
        let (a, b, listener) = pair(
            &server,
            host(Some(Arc::new(ReverseOnly))),
            host(Some(Arc::new(NativeIceHost))),
        )
        .await;
        while a.usesRelay() || b.usesRelay() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        transfer(&a, &b).await;
        a.close().await;
        b.close().await;
        listener.close().await;
    })
    .await
    .unwrap();
}

/// With no signaled answer candidates the caller must learn the source from an ICE check.
#[tokio::test]
async fn peer_reflexive_path_opens_inside_the_direct_window() {
    let caller = NativeIceHost.createSession(vec![], None).await.unwrap();
    let offer = caller.localDescription().await.unwrap();
    let receiver = NativeIceHost
        .createSession(vec![], Some(offer))
        .await
        .unwrap();
    let answer = receiver.localDescription().await.unwrap();
    let answer: String = answer
        .split_inclusive('\n')
        .filter(|line| !line.starts_with("a=candidate:"))
        .collect();
    tokio::time::timeout(Duration::from_millis(750), async {
        caller.setRemoteDescription(answer).await.unwrap();
        caller.waitOpen().await.unwrap();
    })
    .await
    .expect("peer-reflexive nomination missed the direct window");
    caller.close().await;
    receiver.close().await;
}

/// Ensure the second binding actually yields distinct socket candidates.
#[tokio::test]
async fn parallel_bindings_have_distinct_mapped_ports() {
    let server = server().await;
    let url = url::Url::parse(&server.url).unwrap();
    let stun = format!("stun:127.0.0.1:{}", url.port().unwrap());
    let session = NativeIceHost
        .createSession(vec![stun.clone(), stun], None)
        .await
        .unwrap();
    let sdp = session.localDescription().await.unwrap();
    session.close().await;
    let ports: std::collections::HashSet<_> = sdp
        .lines()
        .filter(|line| line.starts_with("a=candidate:") && line.contains(" typ srflx"))
        .filter_map(|line| line.split_whitespace().nth(5))
        .collect();
    assert!(ports.len() >= 2, "mapped port count {}", ports.len());
}

/// Force two failed initiations, then allow a real direct channel on the live Link.
struct RecoveringIce(std::sync::atomic::AtomicUsize);

#[async_trait::async_trait]
impl IceHost for RecoveringIce {
    /// The first two sessions supply valid SDP but never report ready.
    async fn createSession(
        &self,
        urls: Vec<String>,
        offer: Option<String>,
    ) -> HostResult<Arc<dyn IceSession>> {
        if self.0.fetch_add(1, std::sync::atomic::Ordering::Relaxed) < 2 {
            StalledIce.createSession(urls, offer).await
        } else {
            NativeIceHost.createSession(urls, offer).await
        }
    }

    /// The first mixed round pairs a mapped caller with an ordinary dual-stack receiver.
    async fn createMappedSession(
        &self,
        urls: Vec<String>,
        offer: Option<String>,
    ) -> HostResult<Arc<dyn IceSession>> {
        assert!(offer.is_none());
        assert!(self.0.load(std::sync::atomic::Ordering::Relaxed) >= 2);
        NativeIceHost.createMappedSession(urls, offer).await
    }
}

/// A relay Link must remain usable during retries and preserve queued bytes at cutover.
#[tokio::test]
async fn live_relay_upgrades_without_reconnecting() {
    tokio::time::timeout(Duration::from_secs(35), async {
        let server = server().await;
        let (a, b, listener) = pair(
            &server,
            host(Some(Arc::new(RecoveringIce(Default::default())))),
            host(Some(Arc::new(RecoveringIce(Default::default())))),
        )
        .await;
        assert!(a.usesRelay() && b.usesRelay());
        transfer(&a, &b).await;
        let message = PeerMessage::Request(CoreLinkRequest::Call(CoreCallRequest::new(
            "before",
            "$test",
            "echo",
            CoreValue::Bool(true),
        )));
        let expected = encodeLink(&message).unwrap();
        a.send(message).await.unwrap();
        while a.usesRelay() || b.usesRelay() {
            tokio::time::sleep(Duration::from_millis(50)).await;
        }
        assert_eq!(
            encodeLink(b.receive().await.unwrap().unwrap()).unwrap(),
            expected
        );
        transfer(&a, &b).await;
        a.close().await;
        b.close().await;
        listener.close().await;
    })
    .await
    .unwrap();
}

/// Two STUN responders see the very same port that subsequently carries the ICE session.
#[tokio::test]
async fn mapped_ice_preserves_the_observed_port_across_targets() {
    let mut servers = Vec::new();
    let mut responders = Vec::new();
    // Neither responder replies until both requests have arrived.
    let received = Arc::new(tokio::sync::Barrier::new(2));
    for _ in 0..2 {
        let udp = tokio::net::UdpSocket::bind("127.0.0.1:0").await.unwrap();
        servers.push(format!("stun:{}", udp.local_addr().unwrap()));
        let received = received.clone();
        responders.push(tokio::spawn(async move {
            let mut buf = [0; 1200];
            let (n, peer) = udp.recv_from(&mut buf).await.unwrap();
            received.wait().await;
            let reply = operit_relay::stun::binding_response(&buf[..n], peer).unwrap();
            udp.send_to(&reply, peer).await.unwrap();
            peer.port()
        }));
    }
    let session = NativeIceHost
        .createMappedSession(servers, None)
        .await
        .unwrap();
    let sdp = session.gatheredDescription().await.unwrap();
    let ports: Vec<_> = sdp
        .lines()
        .filter(|line| line.starts_with("a=candidate:") && line.contains(" typ srflx"))
        .map(|line| {
            line.split_whitespace()
                .nth(5)
                .unwrap()
                .parse::<u16>()
                .unwrap()
        })
        .collect();
    assert_eq!(ports.len(), 1);
    for response in responders {
        assert_eq!(
            tokio::time::timeout(Duration::from_secs(2), response)
                .await
                .unwrap()
                .unwrap(),
            ports[0]
        );
    }
    session.close().await;
}
