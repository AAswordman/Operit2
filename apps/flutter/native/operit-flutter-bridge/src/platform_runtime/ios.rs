//! iOS host assembly for the Flutter bridge.

use std::path::PathBuf;
use std::sync::Arc;

use operit_host_api::HostManager::HostManager;
use operit_host_api::SystemOperationHost;
use operit_host_ios_native::{
    createRuntimeHostManager, IosBluetoothHost, IosFileSystemHost, IosManagedRuntimeHost,
    IosRuntimeStorageHost, IosTerminalHost,
};
use operit_link::LinkDeviceInfo;

use super::{install_owner_media, BridgeStartup, StartupMetadata};
use operit_runtime::services::OwnerViewHosts::OwnerWebVisitHost as FlutterWebVisitBridge;
use crate::FlutterOwnerCapabilities::{
    ownerBluetooth, ownerFileOpen, ownerLocation, ownerRecognizeText, ownerScreenshot,
    ownerSendNotification, FlutterSystemBindings, FlutterSystemOperationBridge,
};

/// Creates iOS hosts around one retained terminal and managed runtime instance.
pub(crate) fn create_host_context(startup: &BridgeStartup) -> Result<HostManager, String> {
    operit_host_api::HostManager::setDefaultBundledResourceHost(Arc::new(
        operit_host_native_filesystem::DirectoryBundledResourceHost::besideExecutable(
            "Frameworks/App.framework/flutter_assets",
        ).map_err(|error| error.to_string())?,
    ));
    let terminal = Arc::new(IosTerminalHost::new());
    let managed = Arc::new(IosManagedRuntimeHost::new(terminal.clone()));
    let mut context = createRuntimeHostManager(
        startup.runtimeRoot.clone(),
        startup.workspaceRoot.clone(),
        Arc::new(FlutterWebVisitBridge::new(String::new())),
        managed,
    )
    .withTerminalHost(terminal);
    context = context.withLocalInferenceHost(Arc::new(
        operit_host_local_inference::NativeLocalInferenceHost::withSpeech(Arc::new(
            crate::FlutterOwnerCapabilities::FlutterLocalInferenceHost,
        )),
    ));
    context.fileSystemHost = Some(Arc::new(IosFileSystemHost::fromFileOpener(Arc::new(
        |path| Box::pin(ownerFileOpen(path)),
    ))));
    let system = context
        .systemOperationHost
        .clone()
        .ok_or_else(|| "Flutter runtime requires its iOS system host".to_string())?;
    let notifications = system.clone();
    let device_info = system.clone();
    context.systemOperationHost = Some(Arc::new(FlutterSystemOperationBridge::new(
        system,
        FlutterSystemBindings {
            notificationSender: Arc::new(ownerSendNotification),
            notifications: Arc::new(move |limit, ongoing| {
                let notifications = notifications.clone();
                Box::pin(async move { notifications.getNotifications(limit, ongoing).await })
            }),
            location: Arc::new(|timeout, accuracy, address| Box::pin(ownerLocation(timeout, accuracy, address))),
            deviceInfo: Arc::new(move || {
                let device_info = device_info.clone();
                Box::pin(async move { device_info.getDeviceInfo().await })
            }),
            screenshot: Arc::new(|| Box::pin(ownerScreenshot())),
            recognition: Arc::new(|file, language, quality| Box::pin(ownerRecognizeText(file, language, quality))),
        },
    )));
    Ok(
        install_owner_media(context, true).withBluetoothHost(Arc::new(
            IosBluetoothHost::fromController(Arc::new(|command, params| Box::pin(ownerBluetooth(command, params)))),
        )),
    )
}

/// Reads iOS identity through the selected system host.
pub(crate) fn startup_device_info(
    context: &HostManager,
    _metadata: &StartupMetadata,
) -> Result<LinkDeviceInfo, String> {
    Ok(LinkDeviceInfo {
        platform: context.hostEnvironment.id.clone(),
        model: operit_host_ios_native::IosSystemOperationHost::readDeviceInfo()
            .map_err(|error| error.to_string())?
            .model,
    customName: None,
    pairingIncarnation: None,
})
}

/// Resolves iOS storage roots from the native storage host.
pub(crate) fn default_native_storage_roots() -> Result<(PathBuf, PathBuf), String> {
    Ok((
        IosRuntimeStorageHost::defaultRuntimeRoot(),
        IosRuntimeStorageHost::defaultWorkspaceRoot(),
    ))
}

/// iOS has no process-global bridge registration to release here.
pub(crate) fn release_host() {}

impl crate::OperitFlutterBridge {
    /// Starts iOS using its native storage roots.
    pub(crate) async fn new() -> Result<Self, String> {
        let (runtimeRoot, workspaceRoot) = default_native_storage_roots()?;
        Self::new_with_storage_roots(runtimeRoot, workspaceRoot).await
    }

    /// Starts iOS with explicit storage roots.
    pub(crate) async fn new_with_storage_roots(
        runtimeRoot: PathBuf,
        workspaceRoot: PathBuf,
    ) -> Result<Self, String> {
        crate::PlatformRuntimeFactory::startEmbeddedBridge(BridgeStartup {
            runtimeRoot,
            workspaceRoot,
            metadata: StartupMetadata::HostProvided,
        })
        .await
    }
}

/// Creates only the platform secret-store adapter without starting Core or owner services.
pub(crate) fn rescue_secret_store(default_runtime: &std::path::Path) -> Result<Option<std::sync::Arc<dyn operit_host_api::HostSecretStore>>, String> {
    Ok(Some(std::sync::Arc::new(operit_host_ios_native::IosRuntimeStorageHost::new(
        default_runtime.to_path_buf(), default_runtime.with_file_name("workspaces"),
    ))))
}
