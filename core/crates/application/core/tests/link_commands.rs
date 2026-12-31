use operit_core_application::CoreApplication;
use operit_host_api::HostManager::{CoreCommandExecutor, HostManager};
use operit_host_native_common::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost, NativeHttpHost,
    NativeRuntimeStorageHost, NativeTcpHost, PosixFileSystemHost,
};
use operit_link::{CoreCallRequest, CoreLinkSharedClient};
use operit_proxy_local::LocalCoreProxy;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use serde_json::{json, Value};
use std::sync::Arc;

/// Creates an isolated live Core with real Host TCP and the same command executor used by mobile tools.
async fn core(root: &std::path::Path, name: &str) -> CoreApplication {
    let runtime = root.join(name).join("runtime");
    let workspaces = root.join(name).join("workspaces");
    std::fs::create_dir_all(&runtime).unwrap();
    std::fs::create_dir_all(&workspaces).unwrap();
    let storage = Arc::new(NativeRuntimeStorageHost::new(runtime, workspaces));
    let application = OperitApplication::newWithContext(HostManager {
        fileSystemHost: Some(Arc::new(PosixFileSystemHost::new())),
        runtimeStorageHost: Some(storage.clone()),
        runtimeStorageWriteHost: Some(storage.clone()),
        runtimeSqliteHost: Some(storage),
        httpHost: Some(Arc::new(NativeHttpHost::new())),
        tcpHost: Some(Arc::new(NativeTcpHost)),
        hostJavaScriptRuntimeHost: Some(Arc::new(NativeHostJavaScriptRuntimeHost::new())),
        hostRuntimeTaskSchedulerHost: Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new())),
        ..HostManager::default()
    }).await;
    application
        .toolHandler
        .getOrCreatePackageManager().load_full()
        .loadAvailablePackages();
    CoreApplication::startWithLocalClient(
        LocalCoreProxy::new(application),
        operit_link::protocol::LinkDeviceInfo {
            platform: "test".into(),
            model: name.into(),
            customName: None,
            pairingIncarnation: None,
        },
    )
    .await
    .unwrap()
}

/// Executes the application command entry point without starting any CLI process.
async fn command(executor: &CoreCommandExecutor, args: &[&str]) -> Value {
    let args = [
        vec!["--json".into(), "link".into()],
        args.iter().map(|arg| (*arg).to_string()).collect(),
    ]
    .concat();
    let output = executor(args.clone())
        .await
        .unwrap_or_else(|error| panic!("{args:?}: {error}"));
    serde_json::from_str(&output).unwrap()
}

/// Proves application commands pair real Cores, preserve membership direction and enforce approval versions.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn application_commands_pair_and_admit_a_server_without_cli_or_second_core() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let root =
                std::env::temp_dir().join(format!("operit-link-commands-{}", uuid::Uuid::new_v4()));
            let phone = core(&root, "phone").await;
            let server = core(&root, "server").await;
            let phone_id = phone.localNodeId();
            let server_id = server.localNodeId();
            let phone_exec = phone
                .localClient()
                .hostManager()
                .coreCommandExecutor
                .clone()
                .unwrap();
            let server_exec = server
                .localClient()
                .hostManager()
                .coreCommandExecutor
                .clone()
                .unwrap();
            let original_space = command(&phone_exec, &["space", "show"]).await;
            let renamed = command(&phone_exec, &["space", "device-name", "  My Phone  "]).await;
            assert_eq!(renamed["deviceName"], "My Phone");
            assert_eq!(command(&phone_exec, &["space", "show"]).await["spaceName"], original_space["spaceName"]);
            let (phone_topology, server_topology) = tokio::join!(
                command(&phone_exec, &["space", "topology"]),
                command(&server_exec, &["space", "topology"]),
            );
            assert_eq!(phone_topology["currentDeviceId"], phone_id);
            assert_eq!(phone_topology["devices"][0]["deviceName"], "My Phone");
            assert_eq!(phone_topology["devices"][0]["model"], "phone");
            assert_eq!(server_topology["currentDeviceId"], server_id);
            let (text, structured) = tokio::join!(
                phone_exec(vec!["link".into(), "space".into(), "show".into()]),
                command(&server_exec, &["space", "show"]),
            );
            assert!(text.unwrap().starts_with("Device space: "));
            assert_ne!(structured["spaceId"], original_space["spaceId"]);
            let config = json!({"bindAddress":"127.0.0.1:0", "transports":["tcp"],
            "discoveryEnabled":false, "discovery":null, "portMode":"automatic", "updatedAt":1});
            let listener = command(&server_exec, &["host", "set", &config.to_string()]).await;
            let address = listener["bindAddress"].as_str().unwrap();
            let pending = command(&phone_exec, &["pair-start", &server_id, address]).await;
            assert_eq!(pending["peerNodeId"], server_id);
            let prompts = command(&server_exec, &["prompts"]).await;
            let prompt = prompts
                .as_array()
                .unwrap()
                .iter()
                .find(|prompt| prompt["pairingId"] == pending["pairingId"])
                .unwrap();
            assert_eq!(prompt["peerNodeId"], phone_id);
            assert_eq!(prompt["displayName"], "My Phone");
            let paired = command(
                &phone_exec,
                &[
                    "pair-finish",
                    pending["pairingId"].as_str().unwrap(),
                    prompt["confirmationCode"].as_str().unwrap(),
                ],
            )
            .await;
            assert_eq!(paired["nodeId"], server_id);
            let port = address.parse::<std::net::SocketAddr>().unwrap().port();
            let domain = format!("tcp://localhost:{port}");
            assert_eq!(
                command(&phone_exec, &["endpoint-set", &server_id, &domain]).await["updated"],
                true
            );
            assert_eq!(
                command(&phone_exec, &["connect", &server_id]).await["connected"],
                true
            );
            assert_ne!(
                command(&server_exec, &["space", "show"]).await["spaceId"],
                original_space["spaceId"]
            );
            let join = command(&server_exec, &["space", "join", &phone_id]).await;
            let request_id = join["requestId"].as_str().unwrap();
            let incoming = command(&phone_exec, &["space", "requests", "incoming"]).await;
            let request = incoming
                .as_array()
                .unwrap()
                .iter()
                .find(|request| request["requestId"] == request_id)
                .unwrap();
            assert_eq!(request["applicantDeviceId"], server_id);
            assert_eq!(request["canApprove"], true);
            let version = request["assignmentVersion"].as_u64().unwrap();
            let stale = phone_exec(vec![
                "--json".into(),
                "link".into(),
                "space".into(),
                "approve".into(),
                request_id.into(),
                (version + 1).to_string(),
            ])
            .await;
            assert!(
                stale.is_err(),
                "stale approval must be rejected by the existing Core service"
            );
            command(
                &phone_exec,
                &["space", "approve", request_id, &version.to_string()],
            )
            .await;
            let receipt = command(&server_exec, &["space", "refresh", request_id]).await;
            assert_eq!(receipt["status"], "joined");
            let server_space = command(&server_exec, &["space", "show"]).await;
            assert_eq!(server_space["spaceId"], original_space["spaceId"]);
            assert!(server_space["members"]
                .as_array()
                .unwrap()
                .contains(&json!(phone_id)));
            assert!(server_space["members"]
                .as_array()
                .unwrap()
                .contains(&json!(server_id)));
            // The generated App command route observes the same state as execute_cli_command's executor.
            let response = phone
                .localClient()
                .call(CoreCallRequest::new(
                    "shared-link-state",
                    "core/application",
                    "runCoreCommand",
                    operit_link::toCoreValue(json!({"args":["--json","link","space","show"]}))
                        .unwrap(),
                ))
                .await;
            let output: operit_command_core::CoreCommandOutput =
                operit_link::fromCoreValue(response.result.unwrap()).unwrap();
            assert_eq!(
                serde_json::from_str::<Value>(&output.stdout).unwrap()["spaceId"],
                server_space["spaceId"]
            );
            server.accessServices().stopListening().await.unwrap();
            phone.shutdown().await;
            server.shutdown().await;
            assert!(
                phone_exec(vec!["--json".into(), "link".into(), "peers".into()])
                    .await
                    .is_err(),
                "commands must not retain a stopped Core"
            );
            // Process-global storage and logging keep this isolated temp root open until process exit.
        })
        .await;
}
