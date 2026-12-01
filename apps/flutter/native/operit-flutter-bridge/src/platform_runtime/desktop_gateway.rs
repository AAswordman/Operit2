//! Desktop process boundary for one explicitly configured identity gateway.
use super::BridgeStartup;
use operit_host_native_common::GatewayControlClient::{
    gateway_attach, gateway_control_probe, gateway_device_socket_dir,
};
use operit_host_native_common::GatewayLinkClient::{
    gateway_link_socket_path, GatewayCoreLinkClient,
};
use std::path::PathBuf;
use std::sync::Arc;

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
    let socket = gateway_device_socket_dir(&runtime, &workspace).join("control.sock");
    if !gateway_control_probe(&socket, identity) {
        let profile = serde_json::json!({
            "runtimeRoot": runtime, "workspaceRoot": workspace,
            "activeIdentityId": identity,
            "identities": [{"id": identity, "name": identity, "createdAt": 1}],
        });
        let output = std::process::Command::new(&executable)
            .args(["gateway", "start"])
            .env("OPERIT_GATEWAY_PROFILE", profile.to_string())
            .stdin(std::process::Stdio::null())
            .output()
            .map_err(|error| {
                format!(
                    "Cannot start bundled gateway {}: {error}",
                    executable.display()
                )
            })?;
        if !output.status.success() {
            return Err(format!(
                "Identity gateway startup failed: {} {}",
                String::from_utf8_lossy(&output.stderr),
                String::from_utf8_lossy(&output.stdout)
            ));
        }
        if !gateway_control_probe(&socket, identity) {
            return Err(format!(
                "Identity gateway did not expose its configured control endpoint: {}",
                socket.display()
            ));
        }
    }
    Ok(GatewayCoreLinkClient::new(gateway_attach(
        &socket, identity,
    )?))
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
    let roots = bridge
        .gatewayRoots
        .as_ref()
        .ok_or("Runtime is not attached to a gateway")?;
    let initial_runtime = roots
        .0
        .parent()
        .and_then(|path| path.parent())
        .ok_or("Initial runtime base missing")?;
    let initial_workspace = roots
        .1
        .parent()
        .and_then(|path| path.parent())
        .ok_or("Initial workspace base missing")?;
    if runtime_base != initial_runtime || workspace_base != initial_workspace {
        return Err("Live identity switching must retain its configured storage profile".into());
    }
    let client = bridge
        .gatewayClient
        .as_ref()
        .ok_or("Runtime is not attached to a gateway")?;
    let socket = gateway_device_socket_dir(&runtime_base, &workspace_base).join("control.sock");
    let endpoint = gateway_attach(&socket, identity)?;
    client.replace(Arc::new(GatewayCoreLinkClient::new(endpoint)));
    Ok(identity.into())
}

/// Requires an identity root rather than deriving or guessing alternate storage locations.
fn identity_base(root: &std::path::Path, identity: &str) -> Result<PathBuf, String> {
    if root.file_name().and_then(|name| name.to_str()) != Some(identity) {
        return Err("Runtime and workspace roots must belong to the same identity".into());
    }
    let identities = root.parent().ok_or("Identity root has no parent")?;
    if identities.file_name().and_then(|name| name.to_str()) != Some("identities") {
        return Err("Identity roots must be inside their configured identities directory".into());
    }
    identities
        .parent()
        .map(std::path::Path::to_path_buf)
        .ok_or("Identity root has no storage base".into())
}

#[cfg(test)]
mod tests {
    use super::*;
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
