//! Desktop process boundary for one explicitly configured identity gateway.
use super::{BridgeStartup, selected::gateway_host};
use operit_host_native_common::GatewayControlClient::{
    gateway_attach, gateway_control_probe, gateway_device_socket_dir, gateway_shutdown_request,
};
use operit_host_native_common::GatewayLinkClient::{
    GatewayCoreLinkClient,
};
use std::path::{Path, PathBuf};
use std::sync::Arc;

/// Connects the Chrome native host to the already running desktop identity.
#[cfg(any(windows, all(target_os = "linux", not(target_env = "ohos"))))]
pub(crate) fn chrome_ticket(runtime: &Path, workspace: &Path, identity: String, automatic: bool) -> Result<String, String> {
    use operit_host_native_common::GatewayControlClient::{management_request, ControlRequest};
    let response = management_request(&control_endpoint(runtime, workspace), ControlRequest {
        op: "moss-chrome-ticket".into(),
        argv: if automatic { vec!["automatic".into()] } else { Vec::new() },
        identityId: Some(identity),
    }, &connector()).map_err(|error| format!("请先打开 Operit 桌面端并等待它就绪。{error}"))?;
    if let Some(error) = response.error {
        return Err(error);
    }
    response.payload.as_ref().filter(|_| response.ok)
        .and_then(|payload| payload["ticket"].as_str()).map(str::to_owned)
        .ok_or_else(|| "桌面端未返回有效的浏览器连接信息，请更新 Operit。".into())
}

/// Starts the bundled gateway against the exact roots selected by the App.
pub(super) fn connect(
    startup: &BridgeStartup,
    executable: PathBuf,
) -> Result<GatewayCoreLinkClient, String> {
    let identity = startup
        .runtimeRoot
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Identity runtime root must name an identity")?;
    let runtime = identity_base(&startup.runtimeRoot, identity)?;
    let workspace = identity_base(&startup.workspaceRoot, identity)?;
    let directory = gateway_device_socket_dir(runtime, workspace);
    let socket = control_endpoint(runtime, workspace);
    let connector = connector();
    let running = gateway_control_probe(&socket, identity, &connector);
    #[cfg(windows)]
    let restart = running && gateway_host::gateway_needs_elevation(&socket, &connector)?;
    #[cfg(not(windows))]
    let restart = false;
    if !running || restart {
        let profile = serde_json::json!({
            "runtimeRoot": runtime, "workspaceRoot": workspace,
            "activeIdentityId": identity,
            "identities": [{"id": identity, "name": identity, "createdAt": 1}],
        });
        let mut command = std::process::Command::new(&executable);
        gateway_host::configure_hidden_command(&mut command);
        gateway_host::ensure_private_dir(&directory).map_err(|error| error.to_string())?;
        let log_path = directory.join(format!("app-start-{}.log", std::process::id()));
        let log = gateway_host::private_open_options().create(true).truncate(true).write(true)
            .open(&log_path).map_err(|error| error.to_string())?;
        let status = command
            .args(["gateway", if restart { "restart" } else { "start" }])
            .env("OPERIT_GATEWAY_PROFILE", profile.to_string())
            .stdin(std::process::Stdio::null())
            .stderr(log.try_clone().map_err(|error| error.to_string())?)
            .stdout(log)
            .status()
            .map_err(|error| {
                format!(
                    "Cannot start bundled gateway {}: {error}",
                    executable.display()
                )
            })?;
        if !status.success() {
            return Err(format!(
                "Identity gateway startup failed ({status}): {}",
                std::fs::read_to_string(&log_path).map_err(|error| error.to_string())?,
            ));
        }
        std::fs::remove_file(log_path).map_err(|error| error.to_string())?;
        if !gateway_control_probe(&socket, identity, &connector) {
            return Err(format!(
                "Identity gateway did not expose its configured control endpoint: {}",
                socket.display()
            ));
        }
        #[cfg(windows)]
        if gateway_host::gateway_needs_elevation(&socket, &connector)? {
            return Err("The Windows gateway did not start with administrator privileges".into());
        }
    }
    connected_client(gateway_attach(&socket, identity, &connector)?, connector)
}

/// Establishes the frontend's existing Link connection before returning from admission.
fn connected_client(
    endpoint: PathBuf,
    connector: operit_host_native_common::GatewayControlClient::GatewayConnector,
) -> Result<GatewayCoreLinkClient, String> {
    operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new()
        .runNetworkTask("operit-gateway-connect", move || async move {
            let client = GatewayCoreLinkClient::with_connector(endpoint, connector);
            client.connect().await.map_err(|error| operit_host_api::HostError::new(error.to_string()))?;
            Ok(client)
        })
        .map_err(|error| error.to_string())
}

/// Admits another identity within the same explicit storage profile before switching dispatch.
pub(super) fn switch_identity(
    bridge: &crate::OperitFlutterBridge,
    runtime: &std::path::Path,
    workspace: &std::path::Path,
) -> Result<String, String> {
    let identity = runtime
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Identity runtime root must name an identity")?;
    let runtime_base = identity_base(runtime, identity)?;
    let workspace_base = identity_base(workspace, identity)?;
    let (initial_runtime, initial_workspace) = attached_profile_roots(bridge)?;
    if runtime_base != initial_runtime || workspace_base != initial_workspace {
        return Err("Live identity switching must retain its configured storage profile".into());
    }
    operit_host_data_rescue::bootstrap::check_identity(runtime, workspace)?;
    let client = bridge
        .gatewayClient
        .as_ref()
        .ok_or("Runtime is not attached to a gateway")?;
    let socket = control_endpoint(runtime_base, workspace_base);
    let connector = connector();
    let endpoint = gateway_attach(&socket, identity, &connector)?;
    client.replace(Arc::new(connected_client(endpoint, connector)?));
    Ok(identity.into())
}

/// Asks the attached identity's device gateway to shut down. Plain frontend
/// exits leave the gateway running for other frontends; this is the explicit
/// full-stop path for tray exits and update installation. Shutdown errors
/// propagate so callers never mistake an unresponsive gateway for a stopped one.
pub(super) fn stop_gateway(bridge: &crate::OperitFlutterBridge) -> Result<(), String> {
    let (runtime, workspace) = attached_profile_roots(bridge)?;
    gateway_shutdown_request(&control_endpoint(runtime, workspace), &connector())
}

/// Resolves both attached roots through the same identity ownership validation.
fn attached_profile_roots(bridge: &crate::OperitFlutterBridge) -> Result<(&Path, &Path), String> {
    let (runtime, workspace) = bridge
        .gatewayRoots
        .as_ref()
        .ok_or("Runtime is not attached to a gateway")?;
    let identity = runtime
        .file_name()
        .and_then(|name| name.to_str())
        .ok_or("Identity runtime root must name an identity")?;
    Ok((
        identity_base(runtime, identity)?,
        identity_base(workspace, identity)?,
    ))
}

/// Names the device control endpoint from its complete storage profile.
fn control_endpoint(runtime: &Path, workspace: &Path) -> PathBuf {
    gateway_host::control_endpoint(&gateway_device_socket_dir(runtime, workspace), "")
}

/// Requires an identity root rather than deriving or guessing alternate storage locations.
fn identity_base<'a>(root: &'a Path, identity: &str) -> Result<&'a Path, String> {
    if root.file_name().and_then(|name| name.to_str()) != Some(identity) {
        return Err("Runtime and workspace roots must belong to the same identity".into());
    }
    let identities = root.parent().ok_or("Identity root has no parent")?;
    if identities.file_name().and_then(|name| name.to_str()) != Some("identities") {
        return Err("Identity roots must be inside their configured identities directory".into());
    }
    identities
        .parent()
        .ok_or("Identity root has no storage base".into())
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Exercises a real bundled gateway, isolated identities, and persistent concurrent Link calls.
    #[tokio::test]
    #[ignore = "requires OPERIT_GATEWAY_TEST_EXECUTABLE pointing to a built App launcher"]
    async fn desktop_gateway_owns_core_in_another_process() {
        use operit_link::{CoreCallRequest, CoreLinkSharedClient};
        let executable = PathBuf::from(std::env::var_os("OPERIT_GATEWAY_TEST_EXECUTABLE").expect("built launcher"));
        let root = std::env::temp_dir().join(format!("operit-gateway-process-{}", uuid::Uuid::new_v4()));
        let startup = BridgeStartup {
            runtimeRoot: root.join("runtime/identities/identity-first"),
            workspaceRoot: root.join("workspaces/identities/identity-first"),
            metadata: super::super::StartupMetadata::HostProvided,
        };
        let profile = serde_json::json!({"runtimeRoot": root.join("runtime"), "workspaceRoot": root.join("workspaces"),
            "activeIdentityId": "identity-first", "identities": [{"id": "identity-first", "name": "first", "createdAt": 1}]});
        let command = |verb| {
            let mut command = std::process::Command::new(&executable);
            gateway_host::configure_hidden_command(&mut command);
            command.args(["gateway", verb, "--json"]).env("OPERIT_GATEWAY_PROFILE", profile.to_string()).output().unwrap()
        };
        let client = connect(&startup, executable.clone()).unwrap();
        let bridge = crate::OperitFlutterBridge::start_gateway_client(client, (startup.runtimeRoot, startup.workspaceRoot)).unwrap();
        assert!(bridge.localCoreProxy.is_none());
        assert!(bridge.coreApplication.lock().unwrap().is_none());
        let request = |id: String, method, args| CoreCallRequest::new(id,
            operit_proxy_local::LocalCoreProxy::generatedTargetForSchema("permissions.toolPermissionSystem").unwrap(), method, operit_link::toCoreValue(args).unwrap());
        let first = bridge.dispatchClient();
        #[cfg(windows)]
        for (method, args) in [
            ("deviceSurfaceCapabilities", serde_json::json!({"targetNodeId":null})),
            ("listDeviceSurfaces", serde_json::json!({"targetNodeId":null})),
            ("captureDeviceFrame", serde_json::json!({"windowId":null,"maxWidth":640,"quality":50,"targetNodeId":null})),
        ] {
            let result = first.call(CoreCallRequest::new(method,
                operit_proxy_local::LocalCoreProxy::generatedTargetForSchema("services.runtimeDeviceSurfaceService").unwrap(),
                method, operit_link::toCoreValue(args).unwrap())).await.result;
            assert!(result.is_ok(), "{method}: {result:?}");
            println!("gateway device capability verified: {method}");
        }
        #[cfg(windows)]
        {
            let mut input = first.openPush(operit_link::CorePushRequest::new("device-input",
                operit_proxy_local::LocalCoreProxy::generatedTargetForSchema("services.runtimeDeviceSurfaceService").unwrap(),
                "submitDeviceInputs").withArgs(operit_link::toCoreValue(serde_json::json!({"windowId":null,"targetNodeId":null})).unwrap())).await.unwrap();
            input.send(operit_link::CoreValue::Bytes(operit_link::encodeLink([serde_json::json!({"type":"release"})]).unwrap().into())).await.unwrap();
            input.close().await.unwrap();
        }
        first.call(request("write".into(), "saveAiPermissionMode", serde_json::json!({"mode":"Full"}))).await.result.unwrap();
        let expected = first.call(request("read".into(), "getAiPermissionMode", serde_json::json!({}))).await.result.unwrap();
        // A new identity must be registered before the gateway can initialize its database.
        let mut registry = profile.clone();
        registry["confirmed"] = true.into();
        registry["updatedAt"] = 1.into();
        let link = root.join("client/link");
        std::fs::create_dir_all(&link).unwrap();
        std::fs::write(link.join("local_runtime_storage.json"), registry.to_string()).unwrap();
        registry["identities"].as_array_mut().unwrap().push(serde_json::json!({
            "id": "identity-second", "name": "second", "createdAt": 2
        }));
        operit_host_data_rescue::bootstrap::write(&root.join("runtime"), &registry.to_string()).unwrap();
        switch_identity(&bridge, &root.join("runtime/identities/identity-second"), &root.join("workspaces/identities/identity-second")).unwrap();
        let second = bridge.dispatchClient();
        assert_ne!(second.call(request("second".into(), "getAiPermissionMode", serde_json::json!({}))).await.result.unwrap(), expected);
        assert_eq!(first.call(request("captured".into(), "getAiPermissionMode", serde_json::json!({}))).await.result.unwrap(), expected);
        let mut batches = Vec::new();
        for batch in 0..10 {
            let requests = (0..100).map(|id| request(format!("batch-{batch}-{id}"), "getAiPermissionMode", serde_json::json!({}))).collect::<Vec<_>>();
            let started = std::time::Instant::now();
            for response in futures_util::future::join_all(requests.into_iter().map(|request| second.call(request))).await { response.result.unwrap(); }
            batches.push(started.elapsed().as_micros());
        }
        let status = command("status");
        assert!(status.status.success(), "{}", String::from_utf8_lossy(&status.stderr));
        let status: serde_json::Value = serde_json::from_slice(&status.stdout).unwrap();
        assert_ne!(status["status"]["pid"].as_u64().unwrap(), std::process::id() as u64);
        println!("gateway process={}, frontend process={}, 100-call batches(us)={batches:?}", status["status"]["pid"], std::process::id());
        let other_frontend = connected_client(
            gateway_attach(&gateway_host::control_endpoint(&gateway_device_socket_dir(&root.join("runtime"), &root.join("workspaces")), ""), "identity-first", &connector()).unwrap(),
            connector(),
        ).unwrap();
        drop((first, second, bridge));
        tokio::time::sleep(std::time::Duration::from_millis(1500)).await;
        let still_used: serde_json::Value = serde_json::from_slice(&command("status").stdout).unwrap();
        assert_eq!(still_used["running"], true, "Another idle frontend must retain Core");
        // Frontends detach for many transient reasons; the gateway must keep
        // serving whatever attaches next instead of stopping on its own.
        drop(other_frontend);
        tokio::time::sleep(std::time::Duration::from_millis(2500)).await;
        let survived: serde_json::Value = serde_json::from_slice(&command("status").stdout).unwrap();
        assert_eq!(survived["running"], true, "The last frontend must not stop the gateway");
        // Reconnecting must reach the same surviving gateway process.
        let restarted = connect(&BridgeStartup {
            runtimeRoot: root.join("runtime/identities/identity-first"),
            workspaceRoot: root.join("workspaces/identities/identity-first"),
            metadata: super::super::StartupMetadata::HostProvided,
        }, executable.clone()).unwrap();
        drop(restarted);
        // The explicit stop command remains the only lifecycle exit.
        let stopped = command("stop");
        assert!(stopped.status.success(), "{}", String::from_utf8_lossy(&stopped.stderr));
        tokio::time::timeout(std::time::Duration::from_secs(15), async {
            loop {
                let status: serde_json::Value = serde_json::from_slice(&command("status").stdout).unwrap();
                if status["running"] == false { break; }
                tokio::time::sleep(std::time::Duration::from_millis(100)).await;
            }
        }).await.expect("Explicit gateway stop must shut the gateway down");
        std::fs::remove_dir_all(root).unwrap();
    }
    /// Keeps custom runtime and workspace bases intact and rejects another identity's root.
    #[test]
    fn gateway_roots_require_exact_identity_ownership() {
        assert_eq!(
            identity_base(
                std::path::Path::new("/custom/runtime/identities/identity-a"),
                "identity-a"
            )
            .unwrap(),
            PathBuf::from("/custom/runtime")
        );
        assert!(identity_base(
            std::path::Path::new("/custom/workspaces/identities/identity-b"),
            "identity-a"
        )
        .is_err());
        assert!(identity_base(
            std::path::Path::new("/custom/runtime/identity-a"),
            "identity-a"
        )
        .is_err());
    }
}

/// Uses the existing platform daemon byte stream for every Link operation.
fn connector() -> operit_host_native_common::GatewayControlClient::GatewayConnector {
    Arc::new(|path| Box::pin(async move { gateway_host::connect(&path).await }))
}
