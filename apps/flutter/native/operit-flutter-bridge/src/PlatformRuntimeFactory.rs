//! Common Flutter bridge startup pipeline.
//!
//! This file intentionally contains no target selection. The selected platform
//! is implemented behind `platform_runtime::selected`, while ABI execution is
//! implemented in `PlatformRuntimeExecution.rs`.

use std::path::PathBuf;
use std::sync::Arc;

use operit_proxy_local::LocalCoreProxy;
use operit_runtime::core::application::OperitApplication::OperitApplication;

use crate::FlutterHostAdapters::{
    FlutterBrowserAutomationBridge, FlutterBrowserSessionBridge, FlutterComposeDslWebViewBridge,
};
use crate::{current_time_millis_u64, OperitFlutterBridge};

#[path = "PlatformRuntimeExecution.rs"]
mod execution;
#[path = "platform_runtime/mod.rs"]
mod platform;

pub(crate) use execution::PlatformBridgeState;

/// Carries the startup information required by one selected platform module.
pub(crate) enum StartupMetadata {
    HostProvided,
    AndroidDevice {
        model: String,
        archiveRuntimeRoot: PathBuf,
    },
    AndroidPrivileged {
        model: String,
        language: String,
        secretRoot: PathBuf,
        applicationPackage: PathBuf,
    },
    OpenHarmonyDevice {
        model: String,
        systemLanguageCode: String,
        bundleName: String,
    },
}

/// Carries immutable storage roots and owner-provided startup information.
pub(crate) struct BridgeStartup {
    pub(crate) runtimeRoot: PathBuf,
    pub(crate) workspaceRoot: PathBuf,
    pub(crate) metadata: StartupMetadata,
}

/// Creates one Core tree after the selected platform module has assembled hosts.
pub(crate) fn startBridge(startup: BridgeStartup) -> Result<OperitFlutterBridge, String> {
    if startup.runtimeRoot.as_os_str().is_empty() || startup.workspaceRoot.as_os_str().is_empty() {
        return Err("Runtime and workspace storage roots must be explicit".to_string());
    }
    let mut context = platform::create_host_context(&startup)?;
    let composeDslHost =
        FlutterComposeDslWebViewBridge::new(&context).map_err(|error| error.to_string())?;
    let browserAutomationHost =
        FlutterBrowserAutomationBridge::new(&context).map_err(|error| error.to_string())?;
    context = context
        .withBrowserAutomationHost(Arc::new(browserAutomationHost))
        .withBrowserSessionHost(Arc::new(FlutterBrowserSessionBridge::new()))
        .withComposeDslWebViewHost(Arc::new(composeDslHost))
        .withFloatingWindowHost(Arc::new(crate::FlutterOwnerCapabilities::floatingWindowCommand))
        .withToastHost(Arc::new(
            crate::FlutterOwnerCapabilities::presentFlutterToast,
        ))
        .withClipboardHost(Arc::new(
            crate::FlutterOwnerCapabilities::setFlutterClipboardText,
        ));
    // Desktop gateway attachment: the identity gateway owns the Core, its
    // storage and its listeners, so this bridge never hosts a second Core over
    // the same storage roots. A gateway that is not running yet is started on
    // demand through the installed CLI; desktop startup fails loudly rather
    // than falling back to an embedded Core.
    #[cfg(all(
        unix,
        not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
    ))]
    {
        let client = ensure_identity_gateway_client(&startup.runtimeRoot)?;
        return OperitFlutterBridge::start_gateway_client(client, context);
    }

    // Every other platform keeps hosting its Core in-process: there is no
    // gateway to attach to.
    #[cfg(not(all(
        unix,
        not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
    )))]
    {
        let deviceInfo = platform::startup_device_info(&context, &startup.metadata)?;
        OperitFlutterBridge::start(
            LocalCoreProxy::new(OperitApplication::newWithContext(context)),
            deviceInfo,
        )
    }
}

/// Resolves storage roots through the selected platform host module.
pub(crate) fn default_native_storage_roots() -> Result<(PathBuf, PathBuf), String> {
    platform::default_native_storage_roots()
}

/// Releases registrations owned by the selected platform host module.
pub(crate) fn release_host() {
    platform::release_host();
}

/// Builds one event request shared by blocking and Promise ABI adapters.
pub(crate) fn runtimeEventRequest(
    encoded: &str,
) -> Result<operit_link::CoreCallRequest, operit_link::CoreLinkError> {
    let event: serde_json::Value = serde_json::from_str(encoded).map_err(|error| {
        operit_link::CoreLinkError::internal(format!("Runtime event is invalid JSON: {error}"))
    })?;
    let target = LocalCoreProxy::generatedTargetForSchema("application").ok_or_else(|| {
        operit_link::CoreLinkError::internal("Generated application target is missing")
    })?;
    let args = operit_link::toCoreValue(serde_json::json!({ "event": event }))
        .map_err(|error| operit_link::CoreLinkError::internal(error.to_string()))?;
    Ok(operit_link::CoreCallRequest::new(
        format!("runtime-event-{}", current_time_millis_u64()),
        target,
        "ingestRuntimeEvent",
        args,
    ))
}

/// Encodes the same owner event response for every platform ABI.
pub(crate) fn runtimeEventResponse(
    result: Result<operit_link::CoreValue, operit_link::CoreLinkError>,
) -> String {
    match result {
        Ok(value) => serde_json::json!({ "ok": true, "result": value }).to_string(),
        Err(error) => serde_json::json!({ "ok": false, "error": error.message }).to_string(),
    }
}

#[cfg(test)]
mod event_tests {
    use super::*;

    #[test]
    fn ownerEventsUseTheGeneratedApplicationIngress() {
        let request = runtimeEventRequest(r#"{"type":"lifecycle","state":"resumed"}"#).unwrap();
        assert_eq!(request.methodName, "ingestRuntimeEvent");
        assert_eq!(
            request.target,
            LocalCoreProxy::generatedTargetForSchema("application").unwrap()
        );
        let args = operit_link::toCoreValue(
            serde_json::json!({"event": {"type":"lifecycle", "state":"resumed"}}),
        )
        .unwrap();
        assert_eq!(request.args, args);
    }

    #[test]
    fn invalidOwnerEventHasTheSameErrorEnvelope() {
        let result = runtimeEventRequest("not json").map(|_| operit_link::CoreValue::Null);
        let response: serde_json::Value =
            serde_json::from_str(&runtimeEventResponse(result)).unwrap();
        assert_eq!(response["ok"], false);
        assert!(response["error"]
            .as_str()
            .unwrap()
            .starts_with("Runtime event is invalid JSON:"));
    }
}

/// Builds the selected platform secret adapter for the independent maintenance boundary.
pub(crate) fn rescue_secret_store(
    root: &std::path::Path,
) -> Result<Option<std::sync::Arc<dyn operit_host_api::HostSecretStore>>, String> {
    platform::rescue_secret_store(root)
}

/// Builds the identity gateway client, starting the gateway when it is not
/// running yet. Dart passes the identity's runtime root (`...
/// /identities/<identityId>`), which names the per-identity control endpoint;
/// a gateway started for another identity is never attached.
#[cfg(all(
    unix,
    not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
))]
fn ensure_identity_gateway_client(
    identity_runtime_root: &std::path::Path,
) -> Result<operit_host_native_common::GatewayControlClient::GatewayCoreLinkClient, String> {
    use operit_host_native_common::GatewayControlClient::{
        gateway_control_probe, gateway_control_socket_path, GatewayCoreLinkClient,
    };
    use std::time::{Duration, Instant};

    let identity_id = identity_runtime_root
        .file_name()
        .map(|name| name.to_string_lossy().into_owned())
        .filter(|identity_id| !identity_id.is_empty())
        .ok_or_else(|| "identity runtime root does not name an identity".to_string())?;
    let socket_path = gateway_control_socket_path(identity_runtime_root);
    if !gateway_control_probe(&socket_path, &identity_id) {
        start_identity_gateway(&identity_id)?;
        let deadline = Instant::now() + Duration::from_secs(20);
        loop {
            if gateway_control_probe(&socket_path, &identity_id) {
                break;
            }
            if Instant::now() >= deadline {
                return Err(format!(
                    "the gateway for identity {identity_id} did not become ready within 20s; check the daemon log under {}",
                    identity_runtime_root.join("daemon").display()
                ));
            }
            std::thread::sleep(Duration::from_millis(200));
        }
    }
    Ok(GatewayCoreLinkClient::new(socket_path, identity_id))
}

/// Launches the installed CLI gateway for one identity and waits until it
/// reports readiness. `OPERIT_ACTIVE_IDENTITY` pins the CLI to this identity
/// even when its stored selection points somewhere else.
#[cfg(all(
    unix,
    not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
))]
fn start_identity_gateway(identity_id: &str) -> Result<(), String> {
    let executable = gateway_executable_path()?;
    let output = std::process::Command::new(&executable)
        .args(["gateway", "start"])
        .env("OPERIT_ACTIVE_IDENTITY", identity_id)
        .stdin(std::process::Stdio::null())
        .output()
        .map_err(|error| {
            format!(
                "cannot launch the identity gateway ({}): {error}",
                executable.display()
            )
        })?;
    if !output.status.success() {
        let detail = [
            String::from_utf8_lossy(&output.stderr).trim().to_string(),
            String::from_utf8_lossy(&output.stdout).trim().to_string(),
        ]
        .into_iter()
        .filter(|text| !text.is_empty())
        .collect::<Vec<_>>()
        .join(" | ");
        return Err(format!(
            "the identity gateway refused to start ({} gateway start): {}",
            executable.display(),
            if detail.is_empty() {
                format!("exit code {:?}", output.status.code())
            } else {
                detail
            }
        ));
    }
    Ok(())
}

/// Locates a gateway-capable CLI executable: an explicit override first, then
/// the documented install location, then the PATH.
#[cfg(all(
    unix,
    not(any(target_os = "android", target_os = "ios", target_env = "ohos"))
))]
fn gateway_executable_path() -> Result<std::path::PathBuf, String> {
    if let Some(executable) = std::env::var_os("OPERIT_GATEWAY_EXECUTABLE") {
        let path = std::path::PathBuf::from(executable);
        if path.is_file() {
            return Ok(path);
        }
        return Err(format!(
            "OPERIT_GATEWAY_EXECUTABLE does not point at a file: {}",
            path.display()
        ));
    }
    if let Some(home) = std::env::var_os("HOME") {
        let installed = std::path::PathBuf::from(home)
            .join(".local")
            .join("bin")
            .join("operit2");
        if installed.is_file() {
            return Ok(installed);
        }
    }
    if let Some(found) = std::env::var_os("PATH").and_then(|paths| {
        std::env::split_paths(&paths)
            .map(|directory| directory.join("operit2"))
            .find(|candidate| candidate.is_file())
    }) {
        return Ok(found);
    }
    Err(
        "no operit2 CLI found to host the identity gateway; install it or set OPERIT_GATEWAY_EXECUTABLE"
            .to_string(),
    )
}

