//! Android host assembly for the Flutter bridge.

use std::path::PathBuf;
use std::sync::Arc;

use operit_host_android_native::{
    createRuntimeHostManager, AndroidBluetoothHost, AndroidFileSystemHost, AndroidSystemOperationHost, AndroidTerminalHost, AndroidWebVisitHost,
};
use operit_host_api::HostManager::HostManager;
use operit_host_api::{HostRuntimeTaskSchedulerHost, SystemOperationHost};
use operit_link::LinkDeviceInfo;

use super::{install_owner_media, BridgeStartup, StartupMetadata};
use operit_runtime::services::OwnerViewHosts::OwnerWebVisitHost as FlutterWebVisitBridge;
use crate::FlutterOwnerCapabilities::{
    ownerBluetooth, ownerDeviceInfo, ownerFileOpen, ownerFileShare, ownerGetSystemSetting, ownerLocation,
    ownerModifySystemSetting, ownerNotifications, ownerRecognizeText, ownerScreenshot,
    ownerSendNotification, ownerSystemOperation, ownerSystemVideoRead, FlutterSystemBindings,
    FlutterLocalInferenceHost, FlutterSystemOperationBridge, FlutterTtsSynthesisHost,
};

/// Creates Android hosts and binds operations owned by the Flutter application.
pub(crate) fn create_host_context(startup: &BridgeStartup) -> Result<HostManager, String> {
    let resources: Arc<dyn operit_host_api::BundledResourceHost::BundledResourceHost> = match &startup.metadata {
        StartupMetadata::AndroidPrivileged { applicationPackage, .. } => Arc::new(
            operit_host_native_filesystem::ArchiveBundledResourceHost::new(
                applicationPackage.clone(), "assets/flutter_assets/",
            ),
        ),
        StartupMetadata::AndroidDevice { .. } => Arc::new(operit_host_android_native::AndroidBundledResourceHost),
        _ => return Err("Android startup requires its application resource owner".into()),
    };
    operit_host_api::HostManager::setDefaultBundledResourceHost(resources);
    let module = match &startup.metadata {
        StartupMetadata::AndroidPrivileged {
            language,
            secretRoot,
            ..
        } => Some((language, secretRoot)),
        _ => None,
    };
    let mut context = if let Some((language, secretRoot)) = module {
        operit_host_android_native::createPrivilegedRuntimeHostManager(
            startup.runtimeRoot.clone(),
            startup.workspaceRoot.clone(),
            secretRoot.clone(),
            Arc::new(FlutterWebVisitBridge::new(String::new())),
            Arc::new(AndroidSystemOperationHost::forPrivilegedRuntime(
                language.clone(),
                Arc::new(|namespace, setting| Box::pin(ownerGetSystemSetting(namespace, setting))),
                Arc::new(|namespace, setting, value| Box::pin(ownerModifySystemSetting(namespace, setting, value))),
                Arc::new(|operation, params| Box::pin(ownerSystemOperation::<serde_json::Value>(operation, params))),
            )),
        )
    } else {
        let StartupMetadata::AndroidDevice { archiveRuntimeRoot, .. } = &startup.metadata else {
            return Err("Android startup requires its private archive storage root".to_string());
        };
        createRuntimeHostManager(
            startup.runtimeRoot.clone(),
            startup.workspaceRoot.clone(),
            archiveRuntimeRoot.clone(),
            Arc::new(AndroidWebVisitHost::new()),
            Arc::new(AndroidSystemOperationHost::new(
                Arc::new(|namespace, setting| Box::pin(ownerGetSystemSetting(namespace, setting))),
                Arc::new(|namespace, setting, value| Box::pin(ownerModifySystemSetting(namespace, setting, value))),
                Arc::new(|operation, params| Box::pin(ownerSystemOperation::<serde_json::Value>(operation, params))),
            )),
        )
    };
    let storage = context.runtimeStorageHost.clone().ok_or("Android storage is required")?;
    let terminal = AndroidTerminalHost::new()
        .withManualBashAccess(Arc::new(move || {
            use operit_tools::tools::ToolPermissionSystem::{AiPermissionMode, ToolPermissionSystem};
            matches!(ToolPermissionSystem::withStorage(storage.clone()).committedAiPermissionMode(),
                Ok(AiPermissionMode::Full))
        }))
        .withTermuxLauncher(Arc::new(
            |request| Box::pin(ownerSystemOperation("launch_termux_terminal", request)),
        ));
    context = context.withTerminalHost(Arc::new(terminal));
    context = context.withUiAutomationHost(Arc::new(operit_host_api::UiAutomation::OwnerUiAutomationHost {
        invoke: Arc::new(|operation, parameters| Box::pin(ownerSystemOperation("ui_automation", serde_json::json!({ "operation": operation, "parameters": parameters })))),
        start_video: Arc::new(|session_id, sink| {
            operit_host_native_common::NativeHostRuntimeTaskSchedulerHost::new()
                .scheduleHostRuntimeAsyncTask("android-video-output", Box::new(move || Box::pin(async move {
                    loop {
                        let result = ownerSystemVideoRead(&session_id).await;
                        let failed = result.is_err();
                        if !sink(result).await || failed { break; }
                    }
                })))
        }),
    }));
    context.fileSystemHost = Some(Arc::new(AndroidFileSystemHost::withPresentation(Arc::new(
        |operation, path, title| match operation {
            "openFile" => Box::pin(ownerFileOpen(path)),
            "shareFile" => Box::pin(ownerFileShare(path, title)),
            _ => Box::pin(std::future::ready(Err(operit_host_api::HostError::new("Unsupported file presentation operation")))),
        },
    ))));
    if module.is_some() {
        context = context.withLocalInferenceHost(Arc::new(operit_host_local_inference::NativeLocalInferenceHost::withSpeech(Arc::new(FlutterLocalInferenceHost))));
    }
    let system = context
        .systemOperationHost
        .clone()
        .ok_or_else(|| "Flutter runtime requires its Android system host".to_string())?;
    context.systemOperationHost = Some(Arc::new(FlutterSystemOperationBridge::new(
        system,
        FlutterSystemBindings {
            notificationSender: Arc::new(ownerSendNotification),
            notifications: Arc::new(|limit, ongoing| Box::pin(ownerNotifications(limit, ongoing))),
            location: Arc::new(|timeout, accuracy, address| Box::pin(ownerLocation(timeout, accuracy, address))),
            deviceInfo: Arc::new(|| Box::pin(ownerDeviceInfo())),
            screenshot: Arc::new(|| Box::pin(ownerScreenshot())),
            recognition: Arc::new(|file, language, quality| Box::pin(ownerRecognizeText(file, language, quality))),
        },
    )));
    Ok(install_owner_media(context, true)
        .withBluetoothHost(Arc::new(AndroidBluetoothHost::fromController(Arc::new(
            |command, params| Box::pin(ownerBluetooth(command, params)),
        ))))
        .withTtsSynthesisHost(Arc::new(FlutterTtsSynthesisHost)))
}

/// Uses the Android owner identity supplied before Flutter subscriptions exist.
pub(crate) fn startup_device_info(
    context: &HostManager,
    metadata: &StartupMetadata,
) -> Result<LinkDeviceInfo, String> {
    let model = match metadata {
        StartupMetadata::AndroidDevice { model, .. }
        | StartupMetadata::AndroidPrivileged { model, .. } => model,
        _ => return Err("Android startup requires owner-supplied device identity".to_string()),
    };
    if model.trim().is_empty() {
        return Err("Android startup device model must not be empty".to_string());
    }
    Ok(LinkDeviceInfo {
        platform: context.hostEnvironment.id.clone(),
        model: model.clone(),
        customName: None,
        pairingIncarnation: None,
    })
}

/// Requires Android to receive storage roots from its application owner.
pub(crate) fn default_native_storage_roots() -> Result<(PathBuf, PathBuf), String> {
    Err("The Android owner must supply its application storage roots".to_string())
}

/// Releases Android registrations owned by the host boundary.
pub(crate) fn release_host() {
    crate::PlatformRuntimeAbi::AndroidJni::release_work_presentation();
    operit_host_android_native::clearAndroidHostSecretStoreBridge();
}

impl crate::OperitFlutterBridge {
    /// Starts Android using storage roots and identity supplied by its owner.
    pub(crate) async fn new_with_storage_roots(
        runtimeRoot: PathBuf,
        workspaceRoot: PathBuf,
        archiveRuntimeRoot: PathBuf,
        model: String,
    ) -> Result<Self, String> {
        crate::PlatformRuntimeFactory::startEmbeddedBridge(BridgeStartup {
            runtimeRoot,
            workspaceRoot,
            metadata: StartupMetadata::AndroidDevice { model, archiveRuntimeRoot },
        }).await
    }
}

/// Creates only the platform secret-store adapter without starting Core or owner services.
pub(crate) fn rescue_secret_store(
    default_runtime: &std::path::Path,
) -> Result<Option<std::sync::Arc<dyn operit_host_api::HostSecretStore>>, String> {
    Ok(Some(std::sync::Arc::new(
        operit_host_android_native::AndroidRuntimeStorageHost::new(
            default_runtime.to_path_buf(),
            default_runtime.with_file_name("workspaces"),
        ),
    )))
}
