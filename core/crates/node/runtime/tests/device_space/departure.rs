use operit_util::RuntimeStorageLayout::{RUNTIME_SPACE_DEPARTURES_PATH, RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH};
use super::*;
use crate::NodeSpaceService::{space_departure, peerSpaceSnapshotForPeer};

/// An inbound-only authenticated carrier delivers an exit and its durable acknowledgement.
#[tokio::test]
async fn inbound_only_pairing_delivers_departure_without_business_replication() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, peers) = revocationMesh("inbound-exit", 2, &[(0, 1)]).await;
    let host = routers[0].localNodeId();
    let applicant = routers[1].localNodeId();
    let original = services[0].deviceSpace().unwrap().spaceId;
    peers[1].inboundOnly.lock().unwrap().insert(host.clone());
    assert!(peers[1].outboundPeerNodeIds().unwrap().is_empty());
    let singleton = services[1].leaveDeviceSpace().await.unwrap();
    space_departure::synchronize(&services[1]).await.unwrap();
    assert_eq!(services[1].deviceSpace().unwrap(), singleton);
    assert_eq!(services[0].deviceSpace().unwrap().spaceId, original);
    assert!(!services[0].deviceSpace().unwrap().members.contains(&applicant));
    space_departure::synchronize(&services[1]).await.unwrap();
    assert!(space_departure::pending(&services[1], &host).unwrap().is_empty());
}

/// The listener learns a departed peer's signed exit before it routes scoped business sync.
#[tokio::test]
async fn inbound_only_projection_retires_stale_membership_before_business_sync() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, peers) = revocationMesh("inbound-projection", 2, &[(0, 1)]).await;
    let applicant = routers[1].localNodeId();
    let original = services[0].deviceSpace().unwrap().spaceId;
    peers[0].inboundOnly.lock().unwrap().insert(applicant.clone());
    assert!(peers[0].outboundPeerNodeIds().unwrap().is_empty());
    let singleton = services[1].leaveDeviceSpace().await.unwrap();
    let observer = crate::SpacePersistenceSyncService::SpacePersistenceSyncService::new(
        routers[0].localCore.clone(), routers[0].clone(), routers[0].spaceStore.clone());
    observer.synchronizeOnce().await.unwrap();
    observer.synchronizeOnce().await.unwrap();
    assert_eq!(services[0].deviceSpace().unwrap().spaceId, original);
    assert!(!services[0].deviceSpace().unwrap().members.contains(&applicant));
    assert_eq!(services[1].deviceSpace().unwrap(), singleton);
    assert!(!peers[0].calls.lock().unwrap().iter().any(|(_, method)| method == "syncRequest"));
}

/// An exit remains deliverable after unpairing, and rejoining carries that exit before a new review.
#[tokio::test]
async fn unpair_then_leave_then_rejoin_preserves_the_host_space_and_retires_old_membership() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, peers) = revocationMesh("unpair-exit-rejoin", 2, &[(0, 1)]).await;
    let host = routers[0].localNodeId();
    let applicant = routers[1].localNodeId();
    let original = services[0].deviceSpace().unwrap();
    peers[1].removePairedPeer(&host).await.unwrap();
    let source = services[1].leaveDeviceSpace().await.unwrap();
    assert_ne!(source.spaceId, original.spaceId);
    assert_eq!(space_departure::pending(&services[1], &host).unwrap().len(), 1);
    peers[1].link(&routers[0]);
    peers[0].link(&routers[1]);
    let request = services[1].requestDeviceSpaceJoin(host.clone()).await.unwrap();
    assert_eq!(request.status, SpaceJoinStatus::Pending);
    let pendingHost = services[0].deviceSpace().unwrap();
    assert_eq!(pendingHost.spaceId, original.spaceId);
    assert!(!pendingHost.members.contains(&applicant));
    assert!(!routers[0].networkControlStore.currentState().unwrap().memberNodeIds.contains(&applicant));
    services[0].decideDeviceSpaceJoin(request.requestId.clone(), request.assignmentVersion, true).await.unwrap();
    assert_eq!(services[1].refreshDeviceSpaceJoin(request.requestId).await.unwrap().status, SpaceJoinStatus::Joined);
    assert_eq!(services[0].deviceSpace().unwrap().spaceId, original.spaceId);
    assert_eq!(services[1].deviceSpace().unwrap().spaceId, original.spaceId);
}

/// Exit delivery must not turn an approved but unfinished join into a migration attempt.
#[tokio::test]
async fn departure_delivery_does_not_apply_an_approved_space_merge() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, peers) = revocationMesh("exit-during-join", 2, &[(0, 1)]).await;
    let target = routers[0].localNodeId();
    let applicant = routers[1].localNodeId();
    services[0].leaveDeviceSpace().await.unwrap();
    services[1].leaveDeviceSpace().await.unwrap();
    let source = services[1].deviceSpace().unwrap();
    let request = services[1].requestDeviceSpaceJoin(target.clone()).await.unwrap();
    services[0].decideDeviceSpaceJoin(request.requestId.clone(), request.assignmentVersion, true)
        .await.unwrap();
    let approved = services[0].deviceSpace().unwrap();
    assert!(approved.members.contains(&applicant));
    assert_ne!(approved.spaceId, source.spaceId);
    assert!(!space_departure::pending(&services[0], &applicant).unwrap().is_empty());
    peers[0].calls.lock().unwrap().clear();
    space_departure::synchronize(&services[0]).await.unwrap();
    assert_eq!(services[0].deviceSpace().unwrap(), approved);
    assert_eq!(services[1].deviceSpace().unwrap(), source);
    assert!(peers[0].calls.lock().unwrap().iter().any(|(_, method)| method == "observeSpaceSnapshot"));
    assert_eq!(services[1].refreshDeviceSpaceJoin(request.requestId).await.unwrap().status,
        SpaceJoinStatus::Joined);
    assert_eq!(services[1].deviceSpace().unwrap().spaceId, approved.spaceId);
}

/// Exit authorization belongs to the device itself; relays carry the resulting
/// control fact, and stale snapshots cannot restore departed membership.
#[tokio::test]
async fn departure_is_self_authored_and_relayed_without_moving_other_members() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, peers) = revocationMesh("self-exit", 4, &[(0,1),(1,2),(2,3)]).await;
    let c = routers[2].localNodeId();
    let b = routers[1].localNodeId();
    let d = routers[3].localNodeId();
    let original = routers[0].spaceStore.space().unwrap();
    let stale = services[2].peerSpaceSnapshot().unwrap();
    let pairings = peers[1].pairedPeers().unwrap();
    let singleton = services[2].leaveDeviceSpace().await.unwrap();
    assert_eq!(singleton.members, vec![c.clone()]);
    assert_ne!(singleton.spaceId, original.spaceId);
    assert_eq!(routers[2].networkControlStore.currentState().unwrap().deviceIdentityIds.get(&c).map(String::as_str), Some("admin"));
    let receipt = peerSpaceSnapshotForPeer(&services[2], &b).await.unwrap();
    assert_eq!(receipt.departures.len(), 1);
    // A different paired sender cannot use the departure channel to impersonate C.
    assert!(space_departure::observe(&services[1], &d, &receipt.departures, &[]).await.is_err());
    assert_eq!(routers[1].spaceStore.space().unwrap(), original);
    services[1].observePeerSpaceSnapshot(&c, receipt).await.unwrap();
    services[3].observePeerSpaceSnapshot(&c, peerSpaceSnapshotForPeer(&services[2], &d).await.unwrap()).await.unwrap();
    services[0].observePeerSpaceSnapshot(&b, services[1].peerSpaceSnapshot().unwrap()).await.unwrap();
    for index in [0,1,3] {
        let space = routers[index].spaceStore.space().unwrap();
        assert_eq!(space.spaceId, original.spaceId);
        assert_eq!(space.members, original.members.iter().filter(|node| **node != c).cloned().collect::<Vec<_>>());
        assert!(!routers[index].networkControlStore.currentState().unwrap().memberNodeIds.contains(&c));
        assert!(routers[index].spaceStore.deviceConnections().unwrap().iter()
            .all(|edge| edge.firstDeviceId != c && edge.secondDeviceId != c));
    }
    assert_eq!(peers[1].pairedPeers().unwrap(), pairings, "voluntary exit must retain the delivery pairing");
    services[1].observePeerSpaceSnapshot(&c, stale).await.unwrap();
    assert!(!routers[1].spaceStore.space().unwrap().members.contains(&c));
}

/// Receipt cleanup requires the neighbor to return the exact operation in its
/// durable log. Reopening the service or receiving an ordinary reply cannot ack it.
#[tokio::test]
async fn departure_survives_reopen_until_the_neighbor_has_the_exact_receipt() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, _) = revocationMesh("exit-retry", 2, &[(0,1)]).await;
    let a = routers[0].localNodeId();
    let c = routers[1].localNodeId();
    let old = services[0].peerSpaceSnapshot().unwrap();
    services[1].leaveDeviceSpace().await.unwrap();
    let receipt = space_departure::pending(&services[1], &a).unwrap();
    assert_eq!(receipt.len(), 1);
    let reopened = RuntimeRemoteLinkService::newWithRouter((*routers[1].localCore).clone(), routers[1].clone());
    assert_eq!(space_departure::pending(&reopened, &a).unwrap(), receipt);
    space_departure::observe(&reopened, &a, &old.departures, &old.controlOperations).await.unwrap();
    assert_eq!(space_departure::pending(&reopened, &a).unwrap(), receipt);
    services[0].observePeerSpaceSnapshot(&c, peerSpaceSnapshotForPeer(&reopened, &a).await.unwrap()).await.unwrap();
    let ack = services[0].peerSpaceSnapshot().unwrap();
    assert!(ack.controlOperations.contains(&receipt[0]));
    reopened.observePeerSpaceSnapshot(&a, ack).await.unwrap();
    assert!(space_departure::pending(&reopened, &a).unwrap().is_empty());
}

/// Even the last administrator can leave locally. The old Space is not given
/// a replacement administrator or silently migrated to another device.
#[tokio::test]
async fn departure_of_the_last_admin_does_not_promote_or_move_other_devices() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, _) = revocationMesh("admin-exit", 2, &[(0,1)]).await;
    let admin = routers[0].localNodeId();
    let other = routers[1].localNodeId();
    let original = routers[1].spaceStore.space().unwrap().spaceId;
    services[0].leaveDeviceSpace().await.unwrap();
    services[1].observePeerSpaceSnapshot(&admin, peerSpaceSnapshotForPeer(&services[0], &other).await.unwrap()).await.unwrap();
    let state = routers[1].networkControlStore.currentState().unwrap();
    assert_eq!(state.spaceId, original);
    assert_eq!(state.memberNodeIds, BTreeSet::from([other.clone()]));
    assert_eq!(state.deviceIdentityIds.get(&other).map(String::as_str), Some("user"));
}

/// Persisting the old-Space command and switching the local member record are
/// separate writes. Recovery finishes a crash between them exactly once.
#[tokio::test]
async fn departure_recovers_a_crash_before_the_local_space_switch() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, _) = revocationMesh("exit-interrupted", 2, &[(0,1)]).await;
    let a = routers[0].localNodeId();
    let original = services[1].deviceSpace().unwrap();
    let operation = routers[1].networkControlStore.leaveCurrentSpace().await.unwrap().unwrap();
    assert_eq!(services[1].deviceSpace().unwrap(), original);
    let reopened = RuntimeRemoteLinkService::newWithRouter((*routers[1].localCore).clone(), routers[1].clone());
    crate::NodeSpaceService::space_join::recoverLocalDeparture(&reopened).await.unwrap();
    let recovered = reopened.deviceSpace().unwrap();
    assert_ne!(recovered.spaceId, original.spaceId);
    assert_eq!(space_departure::pending(&reopened, &a).unwrap(), vec![operation]);
    crate::NodeSpaceService::space_join::recoverLocalDeparture(&reopened).await.unwrap();
    assert_eq!(reopened.deviceSpace().unwrap(), recovered);
}

/// Malformed old application state must not veto an explicit local departure.
#[tokio::test]
async fn departure_discards_corrupt_approval_records_and_missing_local_profile() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, _) = revocationMesh("exit-corrupt", 2, &[(0,1)]).await;
    let local = routers[1].localNodeId();
    let storage = routers[1].localCore.runtimeStorageHost();
    let original = services[1].deviceSpace().unwrap();
    for path in [
        crate::NodeSpaceService::space_join::INBOUND,
        crate::NodeSpaceService::space_join::OUTBOUND,
        crate::NodeSpaceService::space_join::INBOX,
        crate::NodeSpaceService::space_join::RESULTS,
        RUNTIME_SPACE_DEPARTURES_PATH,
    ] {
        storage.writeBytes(path, b"invalid JSON").unwrap();
    }
    operit_store::PreferencesDataStore::CoreNodeStateStore::newWithStorage(storage.clone(),
        format!("{RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH}/{local}.preferences.json")).delete().await.unwrap();
    let fresh = services[1].leaveDeviceSpace().await.unwrap();
    assert_ne!(fresh.spaceId, original.spaceId);
    assert_eq!(fresh.members, vec![local.clone()]);
    assert_eq!(routers[1].networkControlStore.currentState().unwrap().memberNodeIds, BTreeSet::from([local.clone()]));
    assert_eq!(services[1].deviceSpaceTopology().unwrap().devices.len(), 1);
    for path in [crate::NodeSpaceService::space_join::INBOUND, crate::NodeSpaceService::space_join::OUTBOUND,
        crate::NodeSpaceService::space_join::INBOX, crate::NodeSpaceService::space_join::RESULTS] {
        assert!(!storage.exists(path).unwrap());
    }
    assert_eq!(RuntimeRemoteLinkService::newWithRouter((*routers[1].localCore).clone(), routers[1].clone()).deviceSpace().unwrap(), fresh);
}

/// A missing remote profile changes only that device's presentation.
#[tokio::test]
async fn topology_keeps_other_members_when_one_profile_is_missing() {
    let _guard = routeTestGlobalLock().lock().await;
    installTestRuntimeScheduler();
    let (routers, services, _) = revocationMesh("profile-missing", 3, &[(0,1),(1,2)]).await;
    let missing = routers[1].localNodeId();
    let before = services[0].deviceSpaceTopology().unwrap();
    operit_store::PreferencesDataStore::CoreNodeStateStore::newWithStorage(routers[0].localCore.runtimeStorageHost(),
        format!("{RUNTIME_SPACE_DEVICE_PROFILES_DIR_PATH}/{missing}.preferences.json")).delete().await.unwrap();
    let after = services[0].deviceSpaceTopology().unwrap();
    assert_eq!(after.devices.len(), before.devices.len());
    assert_eq!(after.devices.iter().find(|device| device.deviceId == missing).unwrap().deviceName, missing);
    for device in before.devices.iter().filter(|device| device.deviceId != missing) {
        assert_eq!(after.devices.iter().find(|other| other.deviceId == device.deviceId).unwrap(), device);
    }
}
