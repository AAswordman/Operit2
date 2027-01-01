use super::*;
use operit_edge_sdk::{
    contract::EDGE_WATCH_PET_OBJECT_ID,
    host::RuntimeStorageHost,
    link::{toCoreValue, CoreCallRequest, CoreCallResponse, RoutedCoreRequest, RoutedCoreRequestKind},
    runtime::{NodeServices::PeerConnectionInfo, NodeSpaceService::SpaceJoinStatus, PeerConnectionCode::ConnectionInvitation},
};
use std::{
    fs,
    sync::atomic::{AtomicU64, Ordering},
    time::{Duration, SystemTime, UNIX_EPOCH},
};

struct Directory(PathBuf);
impl Directory {
    /// Allocates an isolated private node directory for each test instance.
    fn new() -> Self {
        static NEXT: AtomicU64 = AtomicU64::new(0);
        let path = std::env::temp_dir().join(format!(
            "operit-edge-phone-{}-{}-{}",
            std::process::id(),
            SystemTime::now()
                .duration_since(UNIX_EPOCH)
                .unwrap()
                .as_nanos(),
            NEXT.fetch_add(1, Ordering::Relaxed)
        ));
        fs::create_dir(&path).unwrap();
        Self(path)
    }
}
impl Drop for Directory {
    /// Removes only this test's already-resolved private directory.
    fn drop(&mut self) {
        fs::remove_dir_all(&self.0).unwrap();
    }
}

/// Failed storage publication must not change either the active or restarted state.
#[test]
fn failed_publication_preserves_committed_namespace() {
    let directory = Directory::new();
    let storage = storage::PhoneStorage::open(directory.0.clone()).unwrap();
    storage.writeBytes("node/identity", b"original").unwrap();
    fs::create_dir(directory.0.join("node.pending")).unwrap();
    assert!(storage
        .writeBytesAtomically("node/identity", b"replacement")
        .is_err());
    assert_eq!(storage.readBytes("node/identity").unwrap(), b"original");
    let restarted = storage::PhoneStorage::open(directory.0.clone()).unwrap();
    assert_eq!(restarted.readBytes("node/identity").unwrap(), b"original");
}

/// Invalid committed storage must fail startup rather than minting a new node identity.
#[test]
fn corrupt_snapshot_is_not_reset_and_keys_remain_virtual() {
    let directory = Directory::new();
    let storage = storage::PhoneStorage::open(directory.0.clone()).unwrap();
    for path in [
        "../identity",
        "/identity",
        "C:/identity",
        "node/../identity",
        "node\\identity",
    ] {
        assert!(storage.writeBytes(path, b"bad").is_err());
    }
    storage.writeBytes("node/identity", b"valid").unwrap();
    assert_eq!(storage.list("node").unwrap().len(), 1);
    fs::write(directory.0.join("node.json"), b"corrupt").unwrap();
    assert!(storage::PhoneStorage::open(directory.0.clone()).is_err());
    assert_eq!(fs::read(directory.0.join("node.json")).unwrap(), b"corrupt");
}

/// Actual TCP pairing must remain separate from admission and survive a restart.
#[tokio::test(flavor = "current_thread")]
async fn real_tcp_pairing_admission_expression_and_restart() {
    let first_directory = Directory::new();
    let second_directory = Directory::new();
    let first = PhoneNode::start(
        first_directory.0.clone(),
        "Old phone".into(),
        "127.0.0.1:0".into(),
        false,
    )
    .await
    .unwrap();
    let second = PhoneNode::start(
        second_directory.0.clone(),
        "Controller".into(),
        "127.0.0.1:0".into(),
        false,
    )
    .await
    .unwrap();
    let original_id = first.device.node_id.clone();
    let original_space = first.status().await.unwrap()["spaceId"].clone();
    let paired = first
        .execute(Command::StartPairing {
            address: second.status().await.unwrap()["address"].as_str().unwrap().into(),
        })
        .await
        .unwrap();
    let pairing_id = paired["pairing"]["pairingId"].as_str().unwrap().to_owned();
    let prompt = second
        .device
        .services
        .peers()
        .pairingPrompts()
        .unwrap()
        .into_iter()
        .find(|p| p.pairingId == pairing_id)
        .unwrap();
    assert!(first
        .execute(Command::FinishPairing {
            id: pairing_id.clone(),
            code: "00000x".into()
        })
        .await
        .is_err());
    first
        .execute(Command::FinishPairing {
            id: pairing_id,
            code: prompt.confirmationCode,
        })
        .await
        .unwrap();
    assert_eq!(first.status().await.unwrap()["spaceId"], original_space);
    assert_eq!(
        first.status().await.unwrap()["peers"].as_array().unwrap().len(),
        1
    );
    assert!(first.status().await.unwrap()["pendingPairing"].is_null());
    let request = first
        .device
        .space
        .requestDeviceSpaceJoin(second.device.node_id.clone())
        .await
        .unwrap();
    assert_eq!(request.status, SpaceJoinStatus::Pending);
    let incoming = second
        .device
        .space
        .incomingDeviceSpaceJoins()
        .await
        .unwrap();
    let approval = incoming
        .iter()
        .find(|r| r.requestId == request.requestId)
        .unwrap();
    second
        .device
        .space
        .decideDeviceSpaceJoin(approval.requestId.clone(), approval.assignmentVersion, true)
        .await
        .unwrap();
    let joined = tokio::time::timeout(Duration::from_secs(20), async {
        loop {
            let result = first
                .device
                .space
                .refreshDeviceSpaceJoin(request.requestId.clone())
                .await
                .unwrap();
            if result.status == SpaceJoinStatus::Joined {
                break result;
            }
            tokio::time::sleep(Duration::from_millis(20)).await;
        }
    })
    .await
    .unwrap();
    assert_eq!(joined.status, SpaceJoinStatus::Joined);
    assert_eq!(
        first.status().await.unwrap()["spaceId"],
        second.status().await.unwrap()["spaceId"]
    );
    let response = first
        .device
        .services
        .peers()
        .call(
            &second.device.node_id,
            operit_edge_sdk::link::RoutedCoreRequest {
                spaceId: first.status().await.unwrap()["spaceId"].as_str().unwrap().into(),
                originNodeId: first.device.node_id.clone(),
                targetNodeId: second.device.node_id.clone(),
                ttl: 0,
                routeKind: operit_edge_sdk::link::RoutedCoreRequestKind::Target,
                payload: operit_edge_sdk::link::CoreCallRequest::new(
                    "phone-face-test",
                    "edge.robotFace",
                    "setExpression",
                    operit_edge_sdk::link::toCoreValue(RobotFaceExpressionRequest {
                        expression: "speaking".into(),
                    })
                    .unwrap(),
                ),
            },
        )
        .await;
    response.result.unwrap();
    assert_eq!(second.status().await.unwrap()["expression"], "speaking");
    first
        .execute(Command::Expression {
            expression: "listening".into(),
        })
        .await
        .unwrap();
    assert_eq!(first.status().await.unwrap()["expression"], "listening");
    assert!(first
        .execute(Command::Expression {
            expression: "unregistered".into()
        })
        .await
        .is_err());
    first.execute(Command::Stop).await.unwrap();
    drop(first);
    let restarted = PhoneNode::start(
        first_directory.0.clone(),
        "Old phone".into(),
        "127.0.0.1:0".into(),
        false,
    )
    .await
    .unwrap();
    assert_eq!(restarted.device.node_id, original_id);
    assert_eq!(
        restarted.status().await.unwrap()["peers"]
            .as_array()
            .unwrap()
            .len(),
        1
    );
    assert_eq!(
        restarted.status().await.unwrap()["spaceId"],
        second.status().await.unwrap()["spaceId"]
    );
    restarted.execute(Command::Stop).await.unwrap();
    second.execute(Command::Stop).await.unwrap();
}

/// Sends a configuration write via the same authenticated channel used by the plugin.
async fn configure_pet(controller: &PhoneNode, watch: &PhoneNode, config: &Value) -> CoreCallResponse {
    controller.device.services.peers().call(
        &watch.device.node_id,
        RoutedCoreRequest {
            spaceId: controller.status().await.unwrap()["spaceId"].as_str().unwrap().into(),
            originNodeId: controller.device.node_id.clone(),
            targetNodeId: watch.device.node_id.clone(),
            ttl: 0,
            routeKind: RoutedCoreRequestKind::Target,
            payload: CoreCallRequest::new("watch-config", EDGE_WATCH_PET_OBJECT_ID, "setConfig", toCoreValue(config).unwrap()),
        },
    ).await
}

/// A standard invitation admits the watch to the issuer's Space before configuration can be written.
#[tokio::test(flavor = "current_thread")]
async fn standard_space_invitation_and_watch_configuration() {
    let watch_directory = Directory::new();
    let controller_directory = Directory::new();
    let watch = PhoneNode::start(watch_directory.0.clone(), "Watch".into(), "127.0.0.1:0".into(), false).await.unwrap();
    let controller = PhoneNode::start(controller_directory.0.clone(), "Controller".into(), "127.0.0.1:0".into(), false).await.unwrap();
    let initial_space = watch.status().await.unwrap()["spaceId"].clone();
    let controller_status = controller.status().await.unwrap();
    let controller_space = controller_status["spaceId"].as_str().unwrap();
    let (invitation_id, secret) = controller.device.services.peers().pairingInvitation(controller_space).await.unwrap();
    let code = PeerConnectionCode::encode(&ConnectionInvitation {
        info: PeerConnectionInfo {
            version: PeerConnectionCode::VERSION,
            nodeId: controller.device.node_id.clone(),
            displayName: "Controller".into(),
            addresses: vec!["tcp://192.0.2.10:18080".into()],
        },
        invitationId: invitation_id,
        secret,
    }).unwrap();
    let info = watch.execute(Command::InspectInvitation { code: code.clone() }).await.unwrap();
    assert_eq!(info["nodeId"], controller.device.node_id);
    assert_eq!(watch.status().await.unwrap()["peers"].as_array().unwrap().len(), 0);
    let mut invitation = pairing::decode_invitation(&code, &watch.device.node_id).unwrap();
    invitation.info.addresses = vec![format!("tcp://{}", controller_status["address"].as_str().unwrap())];
    let paired = pairing::pair_invitation(watch.device.services.peers().as_ref(), invitation).await.unwrap();
    assert_eq!(paired.nodeId, controller.device.node_id);
    assert_eq!(watch.status().await.unwrap()["spaceId"], initial_space);

    let config = json!({"version": 1, "accent": "peach", "haptics": false, "keepAwake": true});
    let error = configure_pet(&watch, &controller, &config).await.result.unwrap_err();
    assert_eq!(error.code, "EDGE_WATCH_SPACE_REQUIRED");
    let error = configure_pet(&controller, &watch, &config).await.result.unwrap_err();
    assert_eq!(error.code, "EDGE_WATCH_SPACE_REQUIRED");
    let mut request = watch.device.space.requestDeviceSpaceJoin(paired.nodeId).await.unwrap();
    tokio::time::timeout(Duration::from_secs(5), async {
        while request.status != SpaceJoinStatus::Joined {
            tokio::time::sleep(Duration::from_millis(20)).await;
            request = watch.device.space.refreshDeviceSpaceJoin(request.requestId.clone()).await.unwrap();
        }
    }).await.unwrap();
    assert_eq!(watch.status().await.unwrap()["spaceId"], controller_space);
    assert_eq!(controller.status().await.unwrap()["spaceId"], controller_space);
    configure_pet(&controller, &watch, &config).await.result.unwrap();
    assert_eq!(watch.status().await.unwrap()["pet"], config);

    watch.execute(Command::Stop).await.unwrap();
    drop(watch);
    let restarted = PhoneNode::start(watch_directory.0.clone(), "Watch".into(), "127.0.0.1:0".into(), false).await.unwrap();
    assert_eq!(restarted.status().await.unwrap()["pet"], config);
    restarted.execute(Command::Stop).await.unwrap();
    controller.execute(Command::Stop).await.unwrap();
}
