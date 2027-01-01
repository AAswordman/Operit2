//! Common Flutter bridge startup pipeline.
//!
//! This file intentionally contains no target selection. The selected platform
//! is implemented behind `platform_runtime::selected`, while ABI execution is
//! implemented in `PlatformRuntimeExecution.rs`.

use std::path::PathBuf;
use operit_proxy_local::LocalCoreProxy;

use crate::{current_time_millis_u64, OperitFlutterBridge};

#[path = "PlatformRuntimeExecution.rs"]
mod execution;
#[path = "platform_runtime/mod.rs"]
mod platform;

pub(crate) use execution::PlatformBridgeState;

/// Carries the startup information required by one selected platform module.
#[derive(Clone)]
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
        filesDir: PathBuf,
    },
}

/// Carries immutable storage roots and owner-provided startup information.
pub(crate) struct BridgeStartup {
    pub(crate) runtimeRoot: PathBuf,
    pub(crate) workspaceRoot: PathBuf,
    pub(crate) metadata: StartupMetadata,
}

/// Creates one Core tree after the selected platform module has assembled hosts.
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub(crate) fn startBridge(startup: BridgeStartup) -> Result<OperitFlutterBridge, String> {
    if startup.runtimeRoot.as_os_str().is_empty() || startup.workspaceRoot.as_os_str().is_empty() {
        return Err("Runtime and workspace storage roots must be explicit".to_string());
    }
    platform::start_core(startup)
}

/// Assembles and initializes an embedded Core before publishing its bridge.
#[cfg(not(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos")))))]
pub(crate) async fn startEmbeddedBridge(startup: BridgeStartup) -> Result<OperitFlutterBridge, String> {
    if startup.runtimeRoot.as_os_str().is_empty() || startup.workspaceRoot.as_os_str().is_empty() {
        return Err("Runtime and workspace storage roots must be explicit".to_string());
    }
    platform::start_core(startup).await
}

/// Submits an embedded lifecycle operation to the native Host scheduler.
#[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
pub(crate) fn scheduleEmbeddedOperation<F>(
    name: &'static str,
    task: impl FnOnce() -> F + Send + 'static,
) -> Result<(), String>
where
    F: std::future::Future<Output = ()> + 'static,
{
    use operit_host_api::HostRuntimeTaskSchedulerHost;
    operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new()
        .scheduleHostRuntimeAsyncTask(name, Box::new(move || Box::pin(task())))
        .map_err(|error| error.to_string())
}

/// Applies an identity change after the embedded replacement is initialized.
#[cfg(any(target_os = "android", target_os = "ios", target_env = "ohos"))]
pub(crate) async fn switch_embedded_identity(
    bridge: &OperitFlutterBridge,
    runtime: &std::path::Path,
    workspace: &std::path::Path,
) -> Result<String, String> {
    platform::switch_embedded_identity(bridge, runtime, workspace).await
}

/// Releases registrations owned by the selected platform host module.
pub(crate) fn release_host() {
    platform::release_host();
}

/// Applies an identity change through the selected platform Host contract.
#[cfg(any(windows, target_os = "macos", all(target_os = "linux", not(target_env = "ohos"))))]
pub(crate) fn switch_identity(
    bridge: &OperitFlutterBridge,
    runtime: &std::path::Path,
    workspace: &std::path::Path,
) -> Result<String, String> {
    platform::switch_identity(bridge, runtime, workspace)
}

/// Asks the selected platform's gateway to shut down (explicit full stop).
pub(crate) fn stop_gateway(bridge: &OperitFlutterBridge) -> Result<(), String> {
    platform::stop_gateway(bridge)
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
