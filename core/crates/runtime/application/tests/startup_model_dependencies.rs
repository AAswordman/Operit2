//! Startup and plain chat must not wait for unrelated owner or recognition services.
#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::sync::{
    atomic::{AtomicBool, AtomicUsize, Ordering},
    Arc,
};

use operit_host_api::HostManager::HostManager;
use operit_host_api::*;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::FunctionType::FunctionType;
use operit_providers::chat::EnhancedAIService::{EnhancedAIService, SendMessageOptions};
use operit_providers::runtime_support::{ChatConfigurationResult, ChatParticipantProfile};
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::data::preferences::FunctionalConfigManager::{
    FunctionModelBinding, FunctionalConfigManager,
};
use operit_runtime::data::preferences::ModelConfigManager::{ModelConfigError, ModelConfigManager};
use operit_runtime::CORE_VERSION;
use operit_util::GithubReleaseUtil::FullUpdateTarget;
use sha2::{Digest, Sha256};
use tokio::sync::mpsc;

/// Serves only release metadata and the manifest for a patch-only update.
struct UpdateHttp {
    responses: BTreeMap<String, Vec<u8>>,
    enabled: AtomicBool,
}
impl UpdateHttp {
    /// Stages one direct patch from the running version to the fixture release.
    fn new(version: &str, target: &FullUpdateTarget) -> Self {
        let asset = target.assetNameForVersion(version).unwrap();
        let baseHash = "0".repeat(64);
        let patch = format!("{asset}.from-{baseHash}.patch.gz");
        let manifestName = format!("{asset}.update.json");
        let releaseUrl = format!("https://github.com/AAswordman/Operit2-nightly/releases/download/v{version}");
        let manifestUrl = format!("{releaseUrl}/{manifestName}");
        let manifest = serde_json::to_vec(&serde_json::json!({
            "schema": 1, "version": version, "assetName": asset, "sha256": "1".repeat(64),
            "size": 200, "patches": [{
                "baseVersion": CORE_VERSION, "baseSha256": baseHash, "baseSize": 200,
                "assetName": patch, "sha256": "2".repeat(64), "size": 100
            }]
        })).unwrap();
        let releases = serde_json::to_vec(&serde_json::json!([{
            "tag_name": format!("v{version}"), "html_url": releaseUrl,
            "draft": false, "prerelease": false,
            "assets": [
                {"name": manifestName, "browser_download_url": manifestUrl,
                 "digest": format!("sha256:{:x}", Sha256::digest(&manifest))},
                {"name": patch, "browser_download_url": format!("{releaseUrl}/{patch}")}
            ]
        }])).unwrap();
        let releaseApi = |repository| {
            format!("https://api.github.com/repos/AAswordman/{repository}/releases?page=1&per_page=30")
        };
        Self {
            responses: BTreeMap::from([
                (releaseApi("Operit2"), b"[]".to_vec()),
                (releaseApi("Operit2-nightly"), releases),
                (manifestUrl, manifest),
            ]),
            enabled: AtomicBool::new(false),
        }
    }
}
impl HttpStreamHost for UpdateHttp {
    /// Rejects opening a network stream.
    fn openHttpByteStream(
        &self,
        _: String,
        _: HttpRequestData,
        _: HttpStreamOpenedCallback,
        _: HttpStreamChunkCallback,
        _: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("unexpected HTTP stream")
    }
    /// Delivers an exact fixture response without opening a network connection.
    fn openHttpResponseStream(
        &self,
        _: String,
        request: HttpRequestData,
        head: HttpStreamResponseCallback,
        bytes: HttpStreamChunkCallback,
        closed: HttpStreamClosedCallback,
    ) -> HostResult<()> {
        assert!(self.enabled.load(Ordering::SeqCst), "unexpected HTTP outside update operations");
        assert_eq!(request.method, "GET");
        let body = self.responses.get(&request.url)
            .unwrap_or_else(|| panic!("unexpected HTTP request: {}", request.url));
        head(HttpResponseHead {
            statusCode: 200,
            finalUrl: request.url,
            statusMessage: "OK".into(),
            headers: vec![("Content-Length".into(), body.len().to_string())],
        });
        bytes(body.clone());
        closed(Ok(()));
        Ok(())
    }
    /// Releases the in-memory response stream.
    fn closeHttpByteStream(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
}
#[operit_host_api::async_trait]
impl HttpHost for UpdateHttp {
    /// Declares host-owned byte delivery.
    fn imageDelivery(&self) -> HttpImageDelivery {
        HttpImageDelivery::Bytes
    }
    /// Rejects buffered network requests.
    async fn executeHttpRequest(&self, _: HttpRequestData) -> HostResult<HttpResponseData> {
        panic!("unexpected HTTP request")
    }
    /// Rejects network downloads.
    fn downloadFiles(
        &self,
        _: HttpDownloadRequest,
        _: HttpDownloadControl,
        _: HttpDownloadProgressCallback,
    ) -> HostResult<HttpDownloadResult> {
        panic!("unexpected HTTP download")
    }
}

/// Runs finite worker tasks and queues async startup work for inspection without polling it.
struct StartupScheduler(mpsc::UnboundedSender<(String, HostRuntimeAsyncTask)>);
impl HostRuntimeTaskSchedulerHost for StartupScheduler {
    /// Supplies a deterministic clock.
    fn monotonicTimeMillis(&self) -> HostResult<u64> {
        Ok(0)
    }
    /// Executes update preparation on a worker while its caller awaits the result.
    fn scheduleHostRuntimeTask(&self, _: &str, task: HostRuntimeTask) -> HostResult<()> {
        tokio::task::spawn_blocking(task);
        Ok(())
    }
    /// Keeps submitted async work alive without running plugin loading.
    fn scheduleHostRuntimeAsyncTask(&self, name: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        self.0.send((name.into(), task))
            .map_err(|_| HostError::new("startup task queue receiver dropped"))
    }
    /// Keeps cooperative work queued while startup completes.
    fn scheduleHostRuntimeCooperativeAsyncTask(
        &self,
        name: &str,
        task: HostRuntimeAsyncTask,
    ) -> HostResult<()> {
        self.scheduleHostRuntimeAsyncTask(name, task)
    }
    /// Leaves timers unexecuted while startup completes.
    fn scheduleDelayedHostRuntimeTask(
        &self,
        _: &str,
        _: u64,
        _: HostRuntimeTask,
    ) -> HostResult<()> {
        Ok(())
    }
    /// Rejects unplanned waits.
    fn waitForHostRuntimeDelay(&self, _: u64) -> HostRuntimeTurnFuture {
        panic!("unexpected delay")
    }
}

/// Rejects JS execution because auxiliary packages must not be needed for these operations.
struct UnusedJavaScript;
impl HostJavaScriptRuntimeHost for UnusedJavaScript {
    /// Rejects constructing an engine.
    fn createHostJavaScriptRuntime(&self) -> HostResult<Box<dyn HostJavaScriptRuntime>> {
        panic!("unexpected JS")
    }
    /// Rejects constructing an engine state.
    fn createHostJavaScriptRuntimeState(
        &self,
        _: &str,
        _: HostJavaScriptRuntimeStateKind,
        _: HostJavaScriptRuntimeStateFactory,
    ) -> HostResult<HostJavaScriptRuntimeStateHandle> {
        panic!("unexpected JS")
    }
    /// Rejects executing an engine state.
    fn executeHostJavaScriptRuntimeStateTask(
        &self,
        _: HostJavaScriptRuntimeStateHandle,
        _: HostJavaScriptExecutionInterrupt,
        _: HostJavaScriptRuntimeStateTask,
    ) -> HostResult<HostJavaScriptRuntimeStateOutput> {
        panic!("unexpected JS")
    }
    /// Rejects enqueueing an engine task.
    fn enqueueHostJavaScriptRuntimeStateTask(
        &self,
        _: HostJavaScriptRuntimeStateHandle,
        _: HostJavaScriptExecutionInterrupt,
        _: HostJavaScriptRuntimeStateAsyncTask,
    ) -> HostResult<()> {
        panic!("unexpected JS")
    }
    /// Rejects executing an asynchronous engine task.
    fn executeHostJavaScriptRuntimeStateAsyncTask(
        &self,
        _: HostJavaScriptRuntimeStateHandle,
        _: HostJavaScriptExecutionInterrupt,
        _: HostJavaScriptRuntimeStateAsyncTask,
    ) -> HostJavaScriptRuntimeStateOutputFuture {
        panic!("unexpected JS")
    }
    /// Rejects destroying an engine state.
    fn destroyHostJavaScriptRuntimeState(
        &self,
        _: HostJavaScriptRuntimeStateHandle,
    ) -> HostResult<()> {
        panic!("unexpected JS")
    }
}

/// Counts owner package queries and rejects all unrelated system operations.
struct OwnerSystem(AtomicUsize);
#[operit_host_api::async_trait]
impl SystemOperationHost for OwnerSystem {
    /// Models Android's package query crossing an owner interaction boundary.
    async fn applicationUpdateBase(&self) -> HostResult<ApplicationUpdateBase> {
        self.0.fetch_add(1, Ordering::SeqCst);
        Err(HostError::new("owner package query"))
    }
    /// Models Android's local cache policy for the installed APK.
    fn retainsApplicationUpdatePackages(&self) -> bool {
        false
    }
    /// Enables updater cleanup for this application.
    fn applicationUpdateTarget(&self) -> HostResult<Option<ApplicationUpdateTarget>> {
        Ok(Some(ApplicationUpdateTarget {
            installTiming: AppInstallTiming::Immediate,
            arch: "x86_64".into(),
            package: ApplicationUpdatePackage::AndroidApk,
        }))
    }
    /// Supplies the startup locale without owner interaction.
    fn getSystemLanguageCode(&self) -> HostResult<String> {
        Ok("en".into())
    }
    /// Rejects notifications.
    fn sendNotification(&self, _: SystemNotificationRequest) -> operit_host_api::SystemNotificationFuture<'_> {
        panic!("unexpected system operation")
    }
    /// Rejects settings writes.
    async fn modifySystemSetting(&self, _: &str, _: &str, _: &str) -> HostResult<SystemSettingData> {
        panic!("unexpected system operation")
    }
    /// Rejects settings reads.
    async fn getSystemSetting(&self, _: &str, _: &str) -> HostResult<SystemSettingData> {
        panic!("unexpected system operation")
    }
    /// Rejects installation.
    async fn installApp(&self, _: &dyn FileSource, _: AppInstallTiming) -> HostResult<AppOperationData> {
        panic!("unexpected system operation")
    }
    /// Rejects uninstallation.
    async fn uninstallApp(&self, _: &str) -> HostResult<AppOperationData> {
        panic!("unexpected system operation")
    }
    /// Rejects package listing.
    async fn listInstalledApps(&self, _: bool) -> HostResult<AppListData> {
        panic!("unexpected system operation")
    }
    /// Rejects application launch.
    async fn startApp(&self, _: &str) -> HostResult<AppOperationData> {
        panic!("unexpected system operation")
    }
    /// Rejects application termination.
    async fn stopApp(&self, _: &str) -> HostResult<AppOperationData> {
        panic!("unexpected system operation")
    }
    /// Rejects notification reads.
    async fn getNotifications(&self, _: i32, _: bool) -> HostResult<NotificationData> {
        panic!("unexpected system operation")
    }
    /// Rejects usage reads.
    async fn getAppUsageTime(
        &self,
        _: &str,
        _: i32,
        _: i32,
        _: bool,
    ) -> HostResult<AppUsageTimeResultData> {
        panic!("unexpected system operation")
    }
    /// Rejects location reads.
    async fn getDeviceLocation(&self, _: i32, _: bool, _: bool) -> HostResult<LocationData> {
        panic!("unexpected system operation")
    }
    /// Rejects device information reads.
    async fn getDeviceInfo(&self) -> HostResult<DeviceInfoData> {
        panic!("unexpected system operation")
    }
    /// Rejects screenshot capture.
    async fn captureScreenshot(&self) -> HostResult<String> {
        panic!("unexpected system operation")
    }
    /// Rejects OCR.
    async fn recognizeText(
        &self,
        _: &dyn FileSource,
        _: OCRLanguage,
        _: OCRQuality,
    ) -> HostResult<String> {
        panic!("unexpected system operation")
    }
}

/// Builds a valid native chat execution descriptor for the selected chat model.
fn configuration(binding: &FunctionModelBinding) -> ChatConfigurationResult {
    let profile: ChatParticipantProfile = serde_json::from_value(serde_json::json!({
        "id":"model:chat", "name":binding.modelId, "avatarUri":null,
        "introPrompt":"", "userPreferencesText":"", "openingStatement":"",
        "modelBinding":{"providerId":binding.providerId,"modelId":binding.modelId}, "ttsConfigId":"voice",
        "toolAccess":{"enabled":false,"allowedBuiltinTools":[],"allowedPackages":[],"allowedSkills":[],"allowedMcpServers":[]},
        "resources":[]
    })).unwrap();
    ChatConfigurationResult {
        contextKey: "model:chat".into(),
        historyPolicy: operit_providers::runtime_support::ChatHistoryPolicy {
            isolateParticipants: false,
            labelUserMessages: false,
        },
        executionData: serde_json::json!({"schemaVersion":1,"contextKey":"model:chat",
            "profile":profile,"participants":[profile]})
        .as_object()
        .unwrap()
        .clone(),
        profile: profile.clone(),
        participants: vec![profile],
        extensionOwner: "host.chat.model".into(),
    }
}

/// Reproduces both regressions with production startup, preferences and chat runtime construction.
#[tokio::test]
async fn startup_and_plain_chat_do_not_require_owner_or_missing_auxiliary_models() {
    let root = std::env::temp_dir().join(format!(
        "operit-startup-dependencies-{}",
        uuid::Uuid::new_v4()
    ));
    let storage = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    let owner = Arc::new(OwnerSystem(AtomicUsize::new(0)));
    let updateVersion = "99.0.0";
    let target = FullUpdateTarget::app("android", "x86_64").unwrap();
    let currentAsset = target.assetNameForVersion(CORE_VERSION).unwrap();
    let (family, extension) = currentAsset.split_once(&format!("-{CORE_VERSION}.")).unwrap();
    let cachedPackage = format!("runtime/application_update_bases/{family}.{extension}/{currentAsset}");
    storage.writeBytes(&cachedPackage, b"previously downloaded APK").unwrap();
    let http = Arc::new(UpdateHttp::new(updateVersion, &target));
    let (scheduler, mut taskQueue) = mpsc::unbounded_channel();
    let mut tasks = Vec::new();
    let mut context = HostManager::withFileSystemHost(Arc::new(
        operit_host_native_filesystem::PosixFileSystemHost::new(),
    ))
    .withRuntimeStorageHost(storage.clone())
    .withHttpHost(http.clone())
    .withHostRuntimeTaskSchedulerHost(Arc::new(StartupScheduler(scheduler)))
    .withHostJavaScriptRuntimeHost(Arc::new(UnusedJavaScript));
    context.runtimeSqliteHost = Some(storage.clone());
    context.systemOperationHost = Some(owner.clone());
    let mut application = OperitApplication::newWithContext(context).await;
    while let Ok(task) = taskQueue.try_recv() {
        tasks.push(task);
    }
    assert!(!tasks.iter().any(|(name, _)| name == "scheduled-chat-messages"));
    application.onCreate().await.unwrap();
    while let Ok(task) = taskQueue.try_recv() {
        tasks.push(task);
    }
    assert!(tasks.iter().position(|(name, _)| name == "operit-plugin-startup").unwrap()
        < tasks.iter().position(|(name, _)| name == "scheduled-chat-messages").unwrap());
    assert!(application.initialized());
    assert_eq!(
        owner.0.load(Ordering::SeqCst),
        0,
        "startup must not query the owner before Core connects"
    );
    assert!(storage.exists(&cachedPackage).unwrap());
    http.enabled.store(true, Ordering::SeqCst);
    let update = application.checkApplicationUpdate().await.unwrap().unwrap();
    assert_eq!(update.version, updateVersion);
    assert!(!storage.exists(&cachedPackage).unwrap(), "update check must clean the cache");
    assert_eq!(owner.0.load(Ordering::SeqCst), 0, "update check must stay owner-free");

    application.selectApplicationUpdateSource(Some("direct".into())).unwrap();
    assert_eq!(
        application.planApplicationUpdate(update.version).await.unwrap_err(),
        "owner package query"
    );
    assert_eq!(
        owner.0.load(Ordering::SeqCst),
        1,
        "incremental update planning must query the owner exactly once"
    );
    http.enabled.store(false, Ordering::SeqCst);

    let functions = FunctionalConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
    let mut bindings = functions
        .functionModelBindingFlow().await
        .unwrap()
        .first()
        .unwrap();
    let chat = bindings[&FunctionType::CHAT].clone();
    let missing = FunctionModelBinding::new("removed-provider".into(), "removed-model".into());
    for role in [
        FunctionType::IMAGE_RECOGNITION,
        FunctionType::AUDIO_RECOGNITION,
        FunctionType::VIDEO_RECOGNITION,
    ] {
        bindings.insert(role, missing.clone());
    }
    functions
        .saveFunctionModelBinding(bindings.clone()).await
        .unwrap();
    let mut service = EnhancedAIService::new(
        application.toolHandler.clone(),
        application.providerRuntimeContext.clone(),
    );
    let runtime = service
        .createSendMessageRuntime(&SendMessageOptions::new(), configuration(&chat)).await
        .unwrap();
    assert_eq!(runtime.modelConfig.providerId, chat.providerId);
    assert!(
        !runtime.hasImageRecognition
            && !runtime.hasAudioRecognition
            && !runtime.hasVideoRecognition
    );
    assert!(matches!(
        ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost()).getResolvedModelConfig(&missing.providerId, &missing.modelId).await,
        Err(ModelConfigError::ProviderNotFound(_))
    ));

    let models = ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
    let mut provider = models.getProviderProfile(&chat.providerId).await.unwrap();
    let model = provider
        .models
        .iter_mut()
        .find(|model| model.id == chat.modelId)
        .unwrap();
    model.capabilitiesOverride.directImage = Some(true);
    model.capabilitiesOverride.directAudio = Some(true);
    model.capabilitiesOverride.directVideo = Some(false);
    models.updateProviderProfile(provider).await.unwrap();
    for role in [
        FunctionType::IMAGE_RECOGNITION,
        FunctionType::AUDIO_RECOGNITION,
        FunctionType::VIDEO_RECOGNITION,
    ] {
        bindings.insert(role, chat.clone());
    }
    functions
        .saveFunctionModelBinding(bindings.clone()).await
        .unwrap();
    let runtime = service
        .createSendMessageRuntime(&SendMessageOptions::new(), configuration(&chat)).await
        .unwrap();
    assert!(runtime.hasImageRecognition && runtime.hasAudioRecognition);
    assert!(!runtime.hasVideoRecognition);
    for role in [
        FunctionType::IMAGE_RECOGNITION,
        FunctionType::AUDIO_RECOGNITION,
        FunctionType::VIDEO_RECOGNITION,
    ] {
        bindings.insert(
            role,
            FunctionModelBinding::new(chat.providerId.clone(), "removed-model".into()),
        );
    }
    functions.saveFunctionModelBinding(bindings).await.unwrap();
    let runtime = service
        .createSendMessageRuntime(&SendMessageOptions::new(), configuration(&chat)).await
        .unwrap();
    assert!(
        !runtime.hasImageRecognition
            && !runtime.hasAudioRecognition
            && !runtime.hasVideoRecognition
    );
    assert!(matches!(
        models.getResolvedModelConfig(&chat.providerId, "removed-model").await,
        Err(ModelConfigError::ModelNotFound(_))
    ));
    assert!(
        service
            .createSendMessageRuntime(&SendMessageOptions::new(), configuration(&missing)).await
            .is_err(),
        "a missing selected chat model must still fail explicitly"
    );
}
