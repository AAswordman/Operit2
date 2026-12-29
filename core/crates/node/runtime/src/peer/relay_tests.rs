//! Exercises actual relay sockets through Host networking and the existing pairing engine.
use super::*;
use operit_host_api::HostRuntimeTaskSchedulerHost;
use operit_host_native_common::{NativeHostRuntimeTaskSchedulerHost, NativeHttpHost, NativeTcpHost};
use operit_peer_link::relay_protocol as wire;
use std::future::IntoFuture;

struct EchoRouter(String);
#[async_trait(?Send)]
impl PeerRouter for EchoRouter {
    /// Keeps the two test device identities distinct.
    fn localNodeId(&self) -> String {
        self.0.clone()
    }
    /// Uses the node-local policy projection in the isolated fixture.
    fn nodeLocalControlProjection(&self) -> bool {
        true
    }
    /// Returns a routed payload only after authenticated dispatch reaches this device.
    async fn routedCall(
        &self,
        previous: String,
        request: RoutedCoreRequest<CoreCallRequest>,
    ) -> CoreCallResponse {
        assert_ne!(previous, self.0);
        CoreCallResponse::ok(request.payload.requestId, request.payload.args)
    }
    /// Rejects snapshots outside this pairing and Call scenario.
    async fn routedWatchSnapshot(
        &self,
        _: String,
        _: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEvent, CoreLinkError> {
        unreachable!()
    }
    /// Rejects event streams outside this pairing and Call scenario.
    async fn routedWatch(
        &self,
        _: String,
        _: RoutedCoreRequest<CoreWatchRequest>,
    ) -> Result<CoreEventStream, CoreLinkError> {
        unreachable!()
    }
    /// Rejects inputs outside this pairing and Call scenario.
    async fn routedOpenPush(
        &self,
        _: String,
        _: RoutedCoreRequest<CorePushRequest>,
    ) -> Result<Box<dyn CoreLinkPushSession>, CoreLinkError> {
        unreachable!()
    }
    /// Leaves Space admission to its existing separate protocol.
    fn spaceChannelScope(&self, _: &str) -> Result<Option<String>, CoreLinkError> {
        Ok(None)
    }
}

/// Adds real Host WebSockets to the existing isolated runtime storage fixture.
fn device(node: &str) -> (HostRuntimePeerService, Arc<EchoRouter>) {
    let mut peer = super::single_channel_tests::service();
    let router = Arc::new(EchoRouter(node.into()));
    let state = Arc::get_mut(&mut peer.state).unwrap();
    state.nodeId = node.into();
    state.router = Arc::downgrade(&(router.clone() as Arc<dyn PeerRouter>));
    let host = Arc::get_mut(&mut state.host).unwrap();
    host.webSocketHost = Some(Arc::new(NativeHttpHost::new()));
    host.tcpHost = Some(Arc::new(NativeTcpHost));
    (peer, router)
}

/// Runs a real receiver with no local listening transports, then pairs and reconnects.
#[tokio::test]
async fn relay_pairing_is_end_to_end_single_use_and_reconnects_with_saved_credentials() {
    pairing_scenario(false).await;
}

/// A scanner can enroll from an authenticated reply without storing the
/// deployment token or replacing an independent relay configuration.
#[tokio::test]
async fn paired_enrollment_stores_only_scoped_access_and_a_local_receiver() {
    let (caller, _router) = device("caller");
    let deployment = "private-test-enrollment-deployment";
    let group = wire::digest("discovery-group", "home");
    let grant = wire::RelayEnrollment {
        server: "wss://relay.example.com".into(),
        accessToken: wire::group_access(deployment, &group),
        discoveryToken: "home".into(),
    };
    assert!(!caller.state.store.relayEnrollmentDisabled().unwrap());
    caller.saveRelayEnrollment(grant.clone()).await.unwrap();
    let saved = caller.state.store.relayConfig().unwrap().unwrap();
    assert_eq!(saved.accessToken, grant.accessToken);
    assert_ne!(saved.accessToken, deployment);
    assert_eq!(saved.group().unwrap(), group);
    assert!(wire::valid_id(&saved.receiverKey));
    caller.saveRelayEnrollment(grant.clone()).await.unwrap();
    assert_eq!(caller.state.store.relayConfig().unwrap().unwrap().receiverKey, saved.receiverKey);
    let other = wire::RelayEnrollment { server: "wss://other.example.com".into(), ..grant };
    assert_eq!(caller.saveRelayEnrollment(other).await.unwrap_err().code, "RELAY_ENROLLMENT_CONFLICT");
    caller.configureRelay("", "", "").await.unwrap();
    assert!(caller.state.store.relayEnrollmentDisabled().unwrap());
    assert!(caller.state.store.relayConfig().unwrap().is_none());
}

/// Uses two visual codes to authenticate and reconnect over a native ICE data channel without a relay.
#[tokio::test]
async fn visual_ice_pairs_and_reconnects_without_a_relay() {
    let (mut receiver, _receiver_router) = device("receiver");
    let (mut caller, _caller_router) = device("caller");
    for peer in [&mut receiver, &mut caller] {
        let state = Arc::get_mut(&mut peer.state).unwrap();
        Arc::get_mut(&mut state.host).unwrap().iceHost = Some(Arc::new(operit_host_native_common::NativeIceHost));
    }
    for _ in 0..2 {
        let offer = receiver.prepareIceQr(None, "test-space").await.unwrap();
        let answer = caller.prepareIceQr(Some(offer), "caller-space").await.unwrap();
        let (inbound, outbound) = tokio::join!(receiver.completeIceQr(answer.clone()), caller.completeIceQr(answer));
        assert!(inbound.unwrap().is_none());
        assert_eq!(outbound.unwrap().unwrap().nodeId, "receiver");
        assert!(receiver.hasLiveChannel("caller"));
        assert!(caller.hasLiveChannel("receiver"));
        assert_eq!(receiver.qrJoinConsent("caller").unwrap().unwrap().spaceId, "test-space");
        assert_eq!(caller.pairedPeers().unwrap().len(), 1);
        let reply = caller.call("receiver", RoutedCoreRequest {
            spaceId: "test-space".into(), originNodeId: "caller".into(), targetNodeId: "receiver".into(),
            ttl: 8, routeKind: RoutedCoreRequestKind::Target,
            payload: CoreCallRequest::new("ice-qr-echo", "test", "echo", CoreValue::Bool(true)),
        }).await;
        assert_eq!(reply.result.unwrap(), CoreValue::Bool(true));
        caller.disconnectPeer("receiver").await.unwrap();
        receiver.disconnectPeer("caller").await.unwrap();
    }
}

/// Runs the same authenticated pairing lifecycle with real ICE direct transport enabled.
#[tokio::test]
async fn ice_pairing_is_end_to_end_single_use_and_reconnects_with_saved_credentials() {
    pairing_scenario(true).await;
}

/// Exercises identical invitation, PAKE, session, replay and reconnect semantics on both carriers.
async fn pairing_scenario(ice: bool) {
    let scheduler = NativeHostRuntimeTaskSchedulerHost;
    crate::host_time::withScheduler(&scheduler, std::time::Duration::from_secs(45), async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("ws://{}", listener.local_addr().unwrap());
        let token = wire::digest("test-registration", "relay-pairing");
        let task = tokio::spawn(
            axum::serve(
                listener,
                operit_relay::Relay::new(token.clone()).unwrap().router(),
            )
            .into_future(),
        );
        let (mut receiver, _receiver_router) = device("receiver");
        let (mut caller, _caller_router) = device("caller");
        for peer in [&mut receiver, &mut caller] {
            if ice {
                let state = Arc::get_mut(&mut peer.state).unwrap();
                Arc::get_mut(&mut state.host).unwrap().iceHost = Some(Arc::new(operit_host_native_common::NativeIceHost));
            }
        }
        receiver.configureRelay(&server, &token, "家").await.unwrap();
        caller.configureRelay(&server, &token, "家").await.unwrap();
        let discovered = caller.discoverPeers(1000).await.unwrap();
        assert_eq!(discovered.len(), 1);
        assert_eq!(discovered[0].nodeId, "receiver");
        assert!(discovered[0].address.starts_with("relay+"));
        assert_eq!(
            receiver
                .state
                .listeners
                .lock()
                .await
                .keys()
                .copied()
                .collect::<Vec<_>>(),
            vec![PeerTransport::Relay]
        );
        let addresses = receiver.pairingAddresses().await.unwrap();
        let (id, secret) = receiver.pairingInvitation("test-space").unwrap();
        let target = PeerEndpoint {
            nodeId: "receiver".into(),
            address: addresses[0].clone(),
        };
        let (attacker, _attacker_router) = device("attacker");
        attacker.configureRelay(&server, &token, "家").await.unwrap();
        let wrong = attacker
            .startQrPairing(target.clone(), PeerTransport::Relay, &id)
            .await
            .unwrap();
        assert!(attacker
            .finishPairing(
                &wrong.pairingId,
                &BASE64.encode([2; 32])
            )
            .await
            .is_err());
        assert!(attacker
            .state
            .store
            .pairedPeers("attacker")
            .unwrap()
            .is_empty());
        assert!(receiver.state.invitation.load().is_some());
        attacker.stop().await.unwrap();
        let pending = caller
            .startQrPairing(target.clone(), PeerTransport::Relay, &id)
            .await
            .unwrap();
        let paired = caller
            .finishPairing(&pending.pairingId, &secret)
            .await
            .unwrap();
        assert_eq!(paired.nodeId, "receiver");
        assert!(paired.outbound && !paired.inbound);
        assert!(receiver.state.invitation.load().is_none());
        assert!(caller.discoverPeers(1000).await.unwrap().is_empty());
        assert_eq!(
            receiver.qrJoinConsent("caller").unwrap().unwrap().spaceId,
            "test-space"
        );
        assert!(caller
            .startQrPairing(target.clone(), PeerTransport::Relay, &id)
            .await
            .is_err());
        // The pair stores only device identities; the relay never becomes a paired peer.
        assert_eq!(caller.state.store.pairedPeers("caller").unwrap().len(), 1);
        assert_eq!(
            receiver.state.store.pairedPeers("receiver").unwrap().len(),
            1
        );
        let reply = caller
            .call(
                "receiver",
                RoutedCoreRequest {
                    spaceId: "test-space".into(),
                    originNodeId: "caller".into(),
                    targetNodeId: "receiver".into(),
                    ttl: 8,
                    routeKind: RoutedCoreRequestKind::Target,
                    payload: CoreCallRequest::new(
                        "relay-echo",
                        "test",
                        "echo",
                        CoreValue::String("encrypted round trip".into()),
                    ),
                },
            )
            .await;
        assert_eq!(
            reply.result.unwrap(),
            CoreValue::String("encrypted round trip".into())
        );
        // Closing the authenticated channel forces the ordinary credential handshake on a new pipe.
        caller.stop().await.unwrap();
        for _ in 0..100 {
            if !receiver.hasLiveChannel("caller") {
                break;
            }
            scheduler.waitForHostRuntimeDelay(10).await.unwrap();
        }
        let channel = caller.acquireChannel("receiver").await.unwrap();
        assert!(!channel.isFailed());
        channel.close().await;
        receiver.stop().await.unwrap();
        let saved = receiver.state.store.relayConfig().unwrap().unwrap();
        receiver.startRelayReceiver(&saved).await.unwrap();
        assert_eq!(receiver.pairingAddresses().await.unwrap(), addresses);
        receiver.configureRelay(&server, "", "家").await.unwrap();
        let _ = receiver.pairingInvitation("test-space").unwrap();
        receiver.configureRelay("", "", "家").await.unwrap();
        assert!(receiver.relayServer().unwrap().is_empty());
        assert!(receiver.pairingAddresses().await.is_err());
        caller.stop().await.unwrap();
        receiver.stop().await.unwrap();
        task.abort();
    })
    .await
    .unwrap();
}

/// Uses the shared discovery list and ordinary receiver prompt without creating a QR invitation.
#[tokio::test]
async fn relay_discovery_uses_the_existing_manual_pairing_code_and_preserves_space_approval() {
    let scheduler = NativeHostRuntimeTaskSchedulerHost;
    crate::host_time::withScheduler(&scheduler, std::time::Duration::from_secs(30), async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("ws://{}", listener.local_addr().unwrap());
        let token = wire::digest("test-registration", "discovery-pairing");
        let task = tokio::spawn(axum::serve(listener, operit_relay::Relay::new(token.clone()).unwrap().router()).into_future());
        let (receiver, _receiver_router) = device("receiver");
        let (caller, _caller_router) = device("caller");
        receiver.configureRelay(&server, &token, "家").await.unwrap();
        caller.configureRelay(&server, &token, "家").await.unwrap();
        let found = caller.discoverPeers(1000).await.unwrap();
        assert_eq!(found.len(), 1);
        let peer = &found[0];
        let pending = caller.startPairing(PeerEndpoint { nodeId: peer.nodeId.clone(), address: peer.address.clone() }, Some(PeerTransport::Relay)).await.unwrap();
        let prompts = receiver.pairingPrompts().unwrap();
        assert_eq!(prompts.len(), 1);
        assert_eq!(prompts[0].peerNodeId, "caller");
        let wrong = if prompts[0].confirmationCode == "000000" { "111111" } else { "000000" };
        assert!(caller.finishPairing(&pending.pairingId, wrong).await.is_err());
        let pending = caller.startPairing(PeerEndpoint { nodeId: peer.nodeId.clone(), address: peer.address.clone() }, Some(PeerTransport::Relay)).await.unwrap();
        let code = receiver.pairingPrompts().unwrap().into_iter().find(|prompt| prompt.pairingId == pending.pairingId).unwrap().confirmationCode;
        let paired = caller.finishPairing(&pending.pairingId, &code).await.unwrap();
        assert_eq!(paired.nodeId, "receiver");
        assert!(receiver.qrJoinConsent("caller").unwrap().is_none());
        assert!(caller.discoverPeers(1000).await.unwrap().is_empty());
        caller.stop().await.unwrap();
        receiver.stop().await.unwrap();
        task.abort();
    }).await.unwrap();
}

/// Opens a real LAN socket without leaving the receiver's automatic dialer running.
async fn listenLocally(peer: &HostRuntimePeerService) -> String {
    use crate::PeerStateStore::{PeerHostConfig, PeerHostPortMode};
    peer.state.store.saveHostConfig(&PeerHostConfig {
        discovery: None, bindAddress: "127.0.0.1:0".into(), transports: vec![PeerTransport::Tcp],
        discoveryEnabled: false, portMode: PeerHostPortMode::Automatic, updatedAt: 1,
    }).unwrap();
    peer.startListening(&[PeerTransport::Tcp]).await.unwrap();
    peer.stopAvailabilityWorker().await;
    peer.state.store.hostConfig().unwrap().unwrap().bindAddress
}

/// Pairs two real devices through the ordinary receiver-displayed LAN code.
async fn pairLocally(caller: &HostRuntimePeerService, receiver: &HostRuntimePeerService) -> String {
    let address = listenLocally(receiver).await;
    let pending = caller.startPairing(PeerEndpoint {
        nodeId: receiver.state.nodeId.clone(), address: address.clone(),
    }, Some(PeerTransport::Tcp)).await.unwrap();
    let code = receiver.pairingPrompts().unwrap().into_iter()
        .find(|prompt| prompt.pairingId == pending.pairingId).unwrap().confirmationCode;
    caller.finishPairing(&pending.pairingId, &code).await.unwrap();
    caller.acquireChannel(&receiver.state.nodeId).await.unwrap();
    address
}

/// Waits on the same Host clock and cancellation deadline as production peer tasks.
async fn waitForRoute(mut ready: impl FnMut() -> bool) {
    let scheduler = NativeHostRuntimeTaskSchedulerHost;
    crate::host_time::withScheduler(&scheduler, std::time::Duration::from_secs(30), async {
        while !ready() { scheduler.waitForHostRuntimeDelay(20).await.unwrap(); }
    }).await.expect("automatic authenticated route correction completed");
}

/// Keeps identity and credentials while background discovery repairs routes in both directions.
#[tokio::test]
async fn paired_lan_device_automatically_reconnects_through_relay_and_back_to_lan() {
    let scheduler = NativeHostRuntimeTaskSchedulerHost;
    crate::host_time::withScheduler(&scheduler, std::time::Duration::from_secs(60), async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("ws://{}", listener.local_addr().unwrap());
        let token = wire::digest("test-registration", "automatic-route-correction");
        let task = tokio::spawn(axum::serve(listener, operit_relay::Relay::new(token.clone()).unwrap().router()).into_future());
        let (receiver, _receiver_router) = device("receiver");
        let (caller, _caller_router) = device("caller");
        let local = pairLocally(&caller, &receiver).await;
        let original = caller.outbound("receiver").unwrap();
        let localChannel = caller.acquireChannel("receiver").await.unwrap();
        receiver.configureRelay(&server, &token, "家").await.unwrap();
        caller.configureRelay(&server, &token, "家").await.unwrap();
        caller.startAvailabilityWorker().unwrap();
        // No manual scan or Add device action: the ordinary worker finds the already paired node.
        waitForRoute(|| caller.relayDiscoveryPeers().iter().any(|peer| peer.nodeId == "receiver")).await;
        assert!(Arc::ptr_eq(&localChannel, &caller.acquireChannel("receiver").await.unwrap()));
        assert_eq!(caller.outbound("receiver").unwrap().endpoint, local);
        let relay = caller.relayDiscoveryPeers().into_iter().find(|peer| peer.nodeId == "receiver").unwrap().address;
        let listening = receiver.state.listeners.lock().await.remove(&PeerTransport::Tcp).unwrap();
        listening.close().await;
        receiver.disconnectPeer("caller").await.unwrap();
        waitForRoute(|| caller.hasLiveChannel("receiver") && caller.outbound("receiver").unwrap().endpoint == relay).await;
        let saved = caller.outbound("receiver").unwrap();
        assert_eq!(saved.transport, "relay");
        assert_eq!(saved.sessionId, original.sessionId);
        assert_eq!(saved.sessionSecret, original.sessionSecret);
        assert_eq!(caller.pairedPeers().unwrap().len(), 1);
        assert!(receiver.pairingPrompts().unwrap().is_empty());
        assert!(caller.discoverPeers(1000).await.unwrap().is_empty());

        // The same paired identity can also move from a saved relay coordinate to a LAN announcement.
        let newLocal = listenLocally(&receiver).await;
        caller.configureRelay("", "", "家").await.unwrap();
        receiver.configureRelay("", "", "家").await.unwrap();
        assert!(caller.relayDiscoveryPeers().is_empty());
        let socket: std::net::SocketAddr = newLocal.parse().unwrap();
        caller.rememberDiscoveryRecords(&[operit_host_api::ServiceDiscovery::DiscoveredService {
            fullName: "receiver._operit-link._tcp.local.".into(), hostname: "receiver.local.".into(),
            addresses: vec![socket.ip()], port: socket.port(),
            properties: [("nodeId".into(), "receiver".into()), ("displayName".into(), "Receiver".into()),
                ("transports".into(), "tcp".into())].into(),
        }]);
        receiver.disconnectPeer("caller").await.unwrap();
        waitForRoute(|| caller.hasLiveChannel("receiver") && caller.outbound("receiver").unwrap().endpoint == newLocal).await;
        let saved = caller.outbound("receiver").unwrap();
        assert_eq!(saved.transport, "tcp");
        assert_eq!(saved.sessionId, original.sessionId);
        assert_eq!(saved.sessionSecret, original.sessionSecret);
        assert_eq!(caller.pairedPeers().unwrap().len(), 1);
        assert!(receiver.pairingPrompts().unwrap().is_empty());
        caller.stop().await.unwrap();
        receiver.stop().await.unwrap();
        task.abort();
    }).await.unwrap();
}

#[tokio::test]
async fn opening_a_paired_peer_refreshes_the_relay_without_waiting_for_background_discovery() {
    let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
    let server = format!("ws://{}", listener.local_addr().unwrap());
    let token = wire::digest("test-registration", "foreground-route");
    let task = tokio::spawn(
        axum::serve(listener, operit_relay::Relay::new(token.clone()).unwrap().router()).into_future(),
    );
    let (receiver, _receiver_router) = device("receiver");
    let (caller, _caller_router) = device("caller");
    pairLocally(&caller, &receiver).await;
    let original = caller.outbound("receiver").unwrap();
    receiver.configureRelay(&server, &token, "home").await.unwrap();
    caller.configureRelay(&server, &token, "home").await.unwrap();
    receiver.stopAvailabilityWorker().await;
    caller.stopAvailabilityWorker().await;
    let lan = receiver.state.listeners.lock().await.remove(&PeerTransport::Tcp).unwrap();
    lan.close().await;
    receiver.disconnectPeer("caller").await.unwrap();
    waitForRoute(|| !caller.hasLiveChannel("receiver")).await;
    assert!(caller.relayDiscoveryPeers().is_empty());

    caller.connectPeer("receiver").await.unwrap();

    let resumed = caller.outbound("receiver").unwrap();
    assert_eq!(resumed.transport, "relay");
    assert_eq!(resumed.sessionId, original.sessionId);
    assert!(receiver.pairingPrompts().unwrap().is_empty());
    caller.stop().await.unwrap();
    receiver.stop().await.unwrap();
    task.abort();
}

/// A relay directory's claimed node ID cannot overwrite a pairing without its existing secret.
#[tokio::test]
async fn discovered_relay_impostor_cannot_redirect_an_existing_lan_pairing() {
    let scheduler = NativeHostRuntimeTaskSchedulerHost;
    crate::host_time::withScheduler(&scheduler, std::time::Duration::from_secs(45), async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("ws://{}", listener.local_addr().unwrap());
        let token = wire::digest("test-registration", "impostor-route-correction");
        let task = tokio::spawn(axum::serve(listener, operit_relay::Relay::new(token.clone()).unwrap().router()).into_future());
        let (receiver, _receiver_router) = device("receiver");
        let (caller, _caller_router) = device("caller");
        pairLocally(&caller, &receiver).await;
        let original = caller.outbound("receiver").unwrap();
        receiver.stop().await.unwrap();
        caller.disconnectPeer("receiver").await.unwrap();
        let (impostor, _impostor_router) = device("receiver");
        impostor.state.store.putRecord(RUNTIME_LINK_ACCESS_INBOUND_SESSIONS_PATH, &original.sessionId, &StoredInbound {
            qrJoinConsent: None, deviceId: "caller".into(), deviceInfo: caller.state.info.clone(),
            pairingServiceVersion: PAIRING_SERVICE_VERSION, sessionSecret: BASE64.encode([9; 32]),
        }).unwrap();
        impostor.configureRelay(&server, &token, "家").await.unwrap();
        caller.configureRelay(&server, &token, "家").await.unwrap();
        caller.refreshDiscovery(1000, false).await.scan.unwrap();
        assert_eq!(caller.relayDiscoveryPeers().iter().filter(|peer| peer.nodeId == "receiver").count(), 1);
        assert!(caller.acquireChannel("receiver").await.is_err());
        let saved = caller.outbound("receiver").unwrap();
        assert_eq!(saved.endpoint, original.endpoint);
        assert_eq!(saved.transport, original.transport);
        assert_eq!(saved.sessionId, original.sessionId);
        assert_eq!(saved.sessionSecret, original.sessionSecret);
        assert!(!caller.hasLiveChannel("receiver"));
        assert!(impostor.pairingPrompts().unwrap().is_empty());
        caller.stop().await.unwrap();
        impostor.stop().await.unwrap();
        task.abort();
    }).await.unwrap();
}

/// Scope changes and a fresh live snapshot remove old relay route hints from automatic correction.
#[tokio::test]
async fn relay_route_hints_are_scoped_to_configuration_and_drop_departed_devices() {
    let scheduler = NativeHostRuntimeTaskSchedulerHost;
    crate::host_time::withScheduler(&scheduler, std::time::Duration::from_secs(20), async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("ws://{}", listener.local_addr().unwrap());
        let token = wire::digest("test-registration", "discovery-snapshot");
        let task = tokio::spawn(axum::serve(listener, operit_relay::Relay::new(token.clone()).unwrap().router()).into_future());
        let (receiver, _receiver_router) = device("receiver");
        let (caller, _caller_router) = device("caller");
        receiver.configureRelay(&server, &token, "家").await.unwrap();
        caller.configureRelay(&server, &token, "家").await.unwrap();
        caller.refreshDiscovery(1000, false).await.scan.unwrap();
        assert!(caller.discoveredPeerEndpoints("receiver").iter().any(|(_, transport)| *transport == PeerTransport::Relay));
        let config = caller.state.store.relayConfig().unwrap().unwrap();
        for changed in [
            wire::RelayConfig { server: "ws://127.0.0.1:1".into(), ..config.clone() },
            wire::RelayConfig { accessToken: wire::digest("test-registration", "other-group"), ..config.clone() },
            wire::RelayConfig { receiverKey: wire::digest("receiver-key", "other-identity"), ..config.clone() },
            wire::RelayConfig { discoveryToken: "other-group".into(), ..config.clone() },
        ] {
            caller.state.store.saveRelayConfig(&Some(changed)).unwrap();
            assert!(caller.discoveredPeerEndpoints("receiver").is_empty());
            caller.state.store.saveRelayConfig(&Some(config.clone())).unwrap();
            caller.refreshDiscovery(1000, false).await.scan.unwrap();
        }
        receiver.stop().await.unwrap();
        // Closing reception invalidates its server-side lease before the next complete snapshot.
        loop {
            caller.refreshDiscovery(1000, false).await.scan.unwrap();
            if caller.discoveredPeerEndpoints("receiver").is_empty() { break; }
            scheduler.waitForHostRuntimeDelay(20).await.unwrap();
        }
        caller.stop().await.unwrap();
        task.abort();
    }).await.unwrap();
}

/// Keeps runtime discovery and QR/manual pairing within the saved relay token's group.
#[tokio::test]
async fn relay_groups_isolate_runtime_discovery_and_pairing_without_extra_user_input() {
    let scheduler = NativeHostRuntimeTaskSchedulerHost;
    crate::host_time::withScheduler(&scheduler, std::time::Duration::from_secs(30), async {
        let listener = tokio::net::TcpListener::bind("127.0.0.1:0").await.unwrap();
        let server = format!("ws://{}", listener.local_addr().unwrap());
        let token = wire::digest("group", "family");
        let foreign = wire::digest("group", "another-family");
        let task = tokio::spawn(axum::serve(listener,
            operit_relay::Relay::new(token.clone()).unwrap().router()).into_future());
        let (receiver, _receiver_router) = device("receiver");
        let (caller, _caller_router) = device("caller");
        let (outsider, _outsider_router) = device("outsider");
        receiver.configureRelay(&server, &token, "家").await.unwrap();
        caller.configureRelay(&server, &token, "家").await.unwrap();
        outsider.configureRelay(&server, &token, &foreign).await.unwrap();
        let found = caller.discoverPeers(1000).await.unwrap();
        assert_eq!(found.len(), 1);
        assert_eq!(found[0].nodeId, "receiver");
        assert!(outsider.discoverPeers(1000).await.unwrap().is_empty());
        let target = PeerEndpoint { nodeId: "receiver".into(), address: found[0].address.clone() };
        let (invitation, _) = receiver.pairingInvitation("test-space").unwrap();
        assert!(outsider.startQrPairing(target.clone(), PeerTransport::Relay, &invitation).await.is_err());
        assert!(outsider.startPairing(target.clone(), Some(PeerTransport::Relay)).await.is_err());
        assert!(receiver.pairingPrompts().unwrap().is_empty());
        let pending = caller.startPairing(target, Some(PeerTransport::Relay)).await.unwrap();
        let code = receiver.pairingPrompts().unwrap().into_iter()
            .find(|prompt| prompt.pairingId == pending.pairingId).unwrap().confirmationCode;
        caller.finishPairing(&pending.pairingId, &code).await.unwrap();
        assert!(!caller.acquireChannel("receiver").await.unwrap().isFailed());
        assert!(outsider.pairedPeers().unwrap().is_empty());
        caller.stop().await.unwrap();
        receiver.stop().await.unwrap();
        outsider.stop().await.unwrap();
        task.abort();
    }).await.unwrap();
}
