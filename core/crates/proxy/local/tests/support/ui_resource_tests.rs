use super::*;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_host_api::{
    AppListData, AppOperationData, AppUsageTimeResultData, DeviceInfoData, LocationData,
    NotificationData, OCRLanguage, OCRQuality, SystemNotificationRequest, SystemOperationHost,
    SystemSettingData,
};

/// Supplies a deterministic locale and rejects unrelated system side effects.
struct TestSystemLocale;


#[operit_host_api::async_trait]
impl SystemOperationHost for TestSystemLocale {
    /// Returns the fixed locale used by embedded package registration.
    #[allow(non_snake_case)]
    fn getSystemLanguageCode(&self) -> HostResult<String> {
        Ok("zh-CN".to_string())
    }

    async fn modifySystemSetting(&self, namespace: &str, setting: &str, value: &str) -> HostResult<SystemSettingData> { unreachable!() }
    async fn getSystemSetting(&self, namespace: &str, setting: &str) -> HostResult<SystemSettingData> { unreachable!() }
    async fn installApp(&self, source: &dyn operit_host_api::FileSource, timing: operit_host_api::AppInstallTiming) -> HostResult<AppOperationData> { unreachable!() }
    async fn uninstallApp(&self, packageName: &str) -> HostResult<AppOperationData> { unreachable!() }
    async fn listInstalledApps(&self, includeSystemApps: bool) -> HostResult<AppListData> { unreachable!() }
    async fn startApp(&self, packageName: &str) -> HostResult<AppOperationData> { unreachable!() }
    async fn stopApp(&self, packageName: &str) -> HostResult<AppOperationData> { unreachable!() }
    async fn getNotifications(&self, limit: i32, includeOngoing: bool) -> HostResult<NotificationData> { unreachable!() }
    async fn getAppUsageTime(&self, packageName: &str, sinceHours: i32, limit: i32, includeSystemApps: bool) -> HostResult<AppUsageTimeResultData> { unreachable!() }
    async fn getDeviceLocation(&self, timeout: i32, highAccuracy: bool, includeAddress: bool) -> HostResult<LocationData> { unreachable!() }
    async fn getDeviceInfo(&self) -> HostResult<DeviceInfoData> { unreachable!() }
    async fn captureScreenshot(&self) -> HostResult<String> { unreachable!() }
    async fn recognizeText(&self, imagePath: &dyn operit_host_api::FileSource, language: OCRLanguage, quality: OCRQuality) -> HostResult<String> { unreachable!() }

    /// Rejects notifications outside this fixture's scope.
    fn sendNotification(&self, _: operit_host_api::SystemNotificationRequest) -> operit_host_api::SystemNotificationFuture<'_> {
        panic!("Unexpected host call: sendNotification")
    }

}

/// Runs the opt-in real-package latency probe without starting Flutter or creating user data.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "headless real-package latency probe"]
async fn package_ui_headless_latency_probe() {
    use operit_plugin_sdk::toolpkg::ToolPkgPackageService::ToolPkgPackageHost;
    use std::time::Instant;
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = package_test_application();
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let proxy = LocalCoreProxy::new(app);
    let package = "com.operit.character_cards";
    {
        let manager = packages.load_full();
        println!(
            "UI_PROBE packages={:?} issues={:?}",
            ToolPkgPackageHost::toolPkgContainersInternal(&*manager)
                .keys()
                .collect::<Vec<_>>(),
            manager.getToolPkgLoadIssues()
        );
    }
    let runtime = packages.load_full()
        .getToolPkgContainerRuntime(package)
        .expect("real character cards package must load");
    let module = runtime
        .uiModules
        .iter()
        .find(|module| module.screen == "dist/ui/main/index.ui.js")
        .expect("character cards main route must exist");
    let target = LocalCoreProxy::generatedTargetForSchema("application.packageManager").unwrap();
    let mut samples: BTreeMap<&str, Vec<f64>> = BTreeMap::new();
    for iteration in 0..21 {
        for phase in [
            "catalog-copy",
            "one-container",
            "enabled-names",
            "screen-path",
            "script-read",
            "resource-read",
        ] {
            let start = Instant::now();
            match phase {
                "script-read" => {
                    let pending = packages.load_full()
                        .getToolPkgComposeDslScript(package, Some(&module.id));
                    assert!(pending.await.is_some());
                }
                _ => {
                    let manager = packages.load_full();
                    match phase {
                        "catalog-copy" => {
                            std::hint::black_box(ToolPkgPackageHost::toolPkgContainersInternal(
                                &*manager,
                            ));
                        }
                        "one-container" => {
                            assert!(manager.getToolPkgContainerRuntime(package).is_some());
                        }
                        "enabled-names" => {
                            std::hint::black_box(manager.getEnabledPackageNames());
                        }
                        "screen-path" => {
                            assert_eq!(
                                manager
                                    .getToolPkgComposeDslScreenPath(package, Some(&module.id))
                                    .as_deref(),
                                Some(module.screen.as_str())
                            );
                        }
                        "resource-read" => {
                            assert!(ToolPkgPackageHost::readToolPkgResourceBytes(
                                &*manager,
                                &runtime,
                                &module.screen
                            )
                            .is_some());
                        }
                        _ => unreachable!(),
                    }
                }
            }
            let ms = start.elapsed().as_secs_f64() * 1000.0;
            if iteration == 0 {
                println!("UI_PROBE first phase={phase} ms={ms:.3}");
            } else {
                samples.entry(phase).or_default().push(ms);
            }
        }
        let start = Instant::now();
        let response = CoreLinkSharedClient::call(
            &proxy,
            CoreCallRequest::new(
                format!("probe-script-{iteration}"),
                target,
                "getToolPkgComposeDslScript",
                toCoreValue(json!({"containerPackageName": package, "uiModuleId": module.id}))
                    .unwrap(),
            ),
        )
        .await;
        let script: Option<String> = fromCoreValue(response.result.expect("script proxy call must succeed")).unwrap();
        assert!(script.is_some(), "script proxy must return the registered entry");
        if iteration > 0 {
            samples
                .entry("proxy-script")
                .or_default()
                .push(start.elapsed().as_secs_f64() * 1000.0);
        }
    }
    for (phase, mut values) in samples {
        values.sort_by(f64::total_cmp);
        println!(
            "UI_PROBE phase={phase} n={} p50Ms={:.3} p95Ms={:.3}",
            values.len(),
            values[values.len() / 2],
            values[(values.len() * 95).div_ceil(100) - 1]
        );
    }
}

use operit_host_api::{
    FileEntry, FileExistence, FileInfo, FileSystemHost, FindFilesRequest, GrepCodeRequest,
    GrepCodeResult, HostEnvironmentDescriptor,
};
use std::sync::{mpsc, Condvar};
use std::time::{Duration, Instant};

/// Stops one selected host operation until the test explicitly releases it.
struct ResourceGate {
    operation: Mutex<Option<&'static str>>,
    released: Mutex<bool>,
    changed: Condvar,
    entered: mpsc::Sender<()>,
}

impl ResourceGate {
    /// Arms exactly one operation on the real character-card screen resource.
    fn arm(&self, operation: &'static str) {
        *self.released.lock().unwrap() = false;
        *self.operation.lock().unwrap() = Some(operation);
    }

    /// Blocks the selected operation without holding fixture state needed by other requests.
    fn intercept(&self, operation: &str, path: &str) {
        if !std::path::Path::new(path).ends_with("dist/ui/main/index.ui.js") {
            return;
        }
        {
            let mut armed = self.operation.lock().unwrap();
            if *armed != Some(operation) {
                return;
            }
            *armed = None;
        }
        self.entered.send(()).unwrap();
        let released = self.released.lock().unwrap();
        let (released, timeout) = self
            .changed
            .wait_timeout_while(released, Duration::from_secs(15), |released| !*released)
            .unwrap();
        assert!(
            *released && !timeout.timed_out(),
            "resource gate was not released"
        );
    }

    /// Releases the pending resource operation even during assertion unwinding.
    fn release(&self) {
        *self.released.lock().unwrap() = true;
        self.changed.notify_all();
    }
}

/// Ensures a failed assertion cannot leave the filesystem worker blocked.
struct ReleaseGate(Arc<ResourceGate>);
impl Drop for ReleaseGate {
    /// Opens the gate when its test scope ends.
    fn drop(&mut self) {
        self.0.release();
    }
}

/// Delegates actual filesystem work while allowing deterministic I/O contention.
struct GatedFileSystem {
    inner: PosixFileSystemHost,
    gate: Arc<ResourceGate>,
}

macro_rules! delegate_filesystem {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $result:ty;)*) => {
        $(/// Delegates an uninstrumented operation to the real filesystem host.
        #[allow(non_snake_case)]
        fn $name(&self, $($arg: $ty),*) -> $result {
            self.inner.$name($($arg),*)
        })*
    };
}

#[operit_host_api::async_trait]
impl FileSystemHost for GatedFileSystem {
    /// Delegates file sharing to the underlying host.
    async fn shareFile(&self, path: &str, title: &str) -> HostResult<()> {
        self.inner.shareFile(path, title).await
    }
    /// Delegates file opening to the underlying host.
    async fn openFile(&self, path: &str) -> HostResult<()> {
        self.inner.openFile(path).await
    }
    /// Reads the real file after passing the controlled read gate.
    fn readFileBytes(&self, path: &str) -> HostResult<Vec<u8>> {
        self.gate.intercept("read", path);
        self.inner.readFileBytes(path)
    }
    /// Writes extracted archive bytes after passing the controlled extraction gate.
    fn writeFileBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        self.gate.intercept("write", path);
        self.inner.writeFileBytes(path, content)
    }
    delegate_filesystem! {
        envLabel() -> &str;
        environmentDescriptor() -> HostEnvironmentDescriptor;
        validatePath(path: &str, paramName: &str) -> HostResult<()>;
        listFiles(path: &str) -> HostResult<Vec<FileEntry>>;
        readFile(path: &str) -> HostResult<String>;
        readFileWithLimit(path: &str, maxBytes: usize) -> HostResult<String>;
        writeFile(path: &str, content: &str, append: bool) -> HostResult<()>;
        deleteFile(path: &str, recursive: bool) -> HostResult<()>;
        fileExists(path: &str) -> HostResult<FileExistence>;
        moveFile(source: &str, destination: &str) -> HostResult<()>;
        copyFile(source: &str, destination: &str, recursive: bool) -> HostResult<()>;
        makeDirectory(path: &str, createParents: bool) -> HostResult<()>;
        findFiles(request: FindFilesRequest) -> HostResult<Vec<String>>;
        fileInfo(path: &str) -> HostResult<FileInfo>;
        grepCode(request: GrepCodeRequest) -> HostResult<GrepCodeResult>;
        zipFiles(source: &str, destination: &str) -> HostResult<()>;
        unzipFiles(source: &str, destination: &str) -> HostResult<()>;
    }
}

/// Constructs the production proxy request for package-manager operations.
fn package_request(method: &str, args: Value) -> CoreCallRequest {
    CoreCallRequest::new(
        method,
        LocalCoreProxy::generatedTargetForSchema("application.packageManager").unwrap(),
        method,
        toCoreValue(args).unwrap(),
    )
}

/// Runs a non-Send proxy future on its own thread, matching independently scheduled callers.
fn start_package_call(
    proxy: LocalCoreProxy,
    request: CoreCallRequest,
) -> std::thread::JoinHandle<operit_link::CoreCallResponse> {
    std::thread::spawn(move || {
        tokio::runtime::Builder::new_current_thread()
            .enable_all()
            .build()
            .unwrap()
            .block_on(CoreLinkSharedClient::call(&proxy, request))
    })
}

/// Proves extraction and session I/O release the manager, including closure during resource loading.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn blocked_ui_resources_do_not_block_engines_or_resurrect_closed_sessions() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let storage = register_test_runtime_roots();
    let (entered, entering) = mpsc::channel();
    let gate = Arc::new(ResourceGate {
        operation: Mutex::new(None),
        released: Mutex::new(false),
        changed: Condvar::new(),
        entered,
    });
    let _release = ReleaseGate(gate.clone());
    let mut hosts = HostManager::withFileSystemHost(Arc::new(GatedFileSystem {
        inner: PosixFileSystemHost::new(),
        gate: gate.clone(),
    }));
    hosts.runtimeStorageHost = Some(storage.clone());
    hosts.runtimeSqliteHost = Some(storage);
    hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
    hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    configure_package_hosts(&mut hosts);
    let app = OperitApplication::newWithContext(hosts);
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let package = "com.operit.character_cards";
    let runtime = packages.load_full()
        .getToolPkgContainerRuntime(package)
        .unwrap();
    let module = runtime
        .uiModules
        .iter()
        .find(|module| module.screen == "dist/ui/main/index.ui.js")
        .unwrap();
    let proxy = LocalCoreProxy::new(app);

    gate.arm("write");
    let script = start_package_call(
        proxy.clone(),
        package_request(
            "getToolPkgComposeDslScript",
            json!({
                "containerPackageName": package, "uiModuleId": module.id,
            }),
        ),
    );
    entering
        .recv_timeout(Duration::from_secs(10))
        .expect("cold script load must reach archive extraction");
    assert!(
        futures_util::FutureExt::now_or_never(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |_| ())).is_some(),
        "archive extraction must release the package manager"
    );
    let started = Instant::now();
    let acquired = tokio::time::timeout(
        Duration::from_secs(5),
        CoreLinkSharedClient::call(
            &proxy,
            package_request(
                "acquireToolPkgExecutionEngine",
                json!({"contextKey": "blocked-resources", "containerPackageName": package}),
            ),
        ),
    )
    .await
    .expect("engine acquisition must finish while extraction is blocked");
    assert!(acquired.result.is_ok(), "{:?}", acquired.result);
    println!(
        "UI_CONTENTION acquireWhileExtractionBlockedMs={:.3}",
        started.elapsed().as_secs_f64() * 1000.0
    );
    gate.release();
    let result = script.join().unwrap().result.unwrap();
    let script: Option<String> = fromCoreValue(result).unwrap();
    let expected = {
        let manager = packages.load_full();
        operit_plugin_sdk::toolpkg::ToolPkgPackageService::ToolPkgPackageService::new(&*manager)
            .getToolPkgComposeDslScript(package, Some(&module.id))
    };
    assert_eq!(
        script, expected,
        "owned resource reads must preserve script bytes and export binding"
    );
    assert!(script.is_some());

    gate.arm("read");
    let session = start_package_call(
        proxy.clone(),
        package_request(
            "openComposeDslSession",
            json!({
                "contextKey": "blocked-resources", "containerPackageName": package,
            }),
        ),
    );
    entering
        .recv_timeout(Duration::from_secs(10))
        .expect("session must reach cold resource snapshot loading");
    assert!(
        futures_util::FutureExt::now_or_never(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |_| ())).is_some(),
        "session resource loading must release the package manager"
    );
    let started = Instant::now();
    let acquired = CoreLinkSharedClient::call(
        &proxy,
        package_request(
            "acquireToolPkgExecutionEngine",
            json!({
                "contextKey": "other-page", "containerPackageName": package,
            }),
        ),
    )
    .await;
    assert!(acquired.result.is_ok(), "{:?}", acquired.result);
    println!(
        "UI_CONTENTION acquireWhileSessionReadBlockedMs={:.3}",
        started.elapsed().as_secs_f64() * 1000.0
    );
    let released = CoreLinkSharedClient::call(
        &proxy,
        package_request(
            "releaseToolPkgExecutionEngine",
            json!({
                "contextKey": "blocked-resources", "containerPackageName": package,
            }),
        ),
    )
    .await;
    assert!(released.result.is_ok());
    gate.release();
    assert!(
        session.join().unwrap().result.is_err(),
        "closing a context during I/O must prevent session publication"
    );

    // A captured open must not attach to a replacement engine with the same key.
    let stale_open = packages.load_full()
        .openComposeDslSession("other-page", package);
    let args = json!({"contextKey": "other-page", "containerPackageName": package});
    assert!(CoreLinkSharedClient::call(
        &proxy,
        package_request("releaseToolPkgExecutionEngine", args.clone())
    )
    .await
    .result
    .is_ok());
    assert!(CoreLinkSharedClient::call(
        &proxy,
        package_request("acquireToolPkgExecutionEngine", args.clone())
    )
    .await
    .result
    .is_ok());
    assert!(
        stale_open.await.is_err(),
        "stale opens must not attach to a replacement owner"
    );
    let first = CoreLinkSharedClient::call(
        &proxy,
        package_request("openComposeDslSession", args.clone()),
    )
    .await
    .result
    .unwrap();
    let reopened = CoreLinkSharedClient::call(
        &proxy,
        package_request("openComposeDslSession", args.clone()),
    )
    .await
    .result
    .unwrap();
    assert_eq!(
        first, reopened,
        "the same live context must retain its session identity"
    );
    assert!(CoreLinkSharedClient::call(
        &proxy,
        package_request("releaseToolPkgExecutionEngine", args)
    )
    .await
    .result
    .is_ok());
}

/// Provides the required HTTP capability while rejecting network use in resource tests.
struct NoNetworkHttpHost;
#[operit_host_api::async_trait]
impl operit_host_api::HttpHost for NoNetworkHttpHost {
    /// Declares buffered image delivery for tool registration.
    fn imageDelivery(&self) -> operit_host_api::HttpImageDelivery {
        operit_host_api::HttpImageDelivery::Bytes
    }
    /// Rejects unexpected network requests.
    async fn executeHttpRequest(
        &self,
        _: operit_host_api::HttpRequestData,
    ) -> HostResult<operit_host_api::HttpResponseData> {
        panic!("headless resource tests must not issue HTTP requests")
    }
    /// Rejects unexpected network downloads.
    fn downloadFiles(
        &self,
        _: operit_host_api::HttpDownloadRequest,
        _: operit_host_api::HttpDownloadControl,
        _: operit_host_api::HttpDownloadProgressCallback,
    ) -> HostResult<operit_host_api::HttpDownloadResult> {
        panic!("headless resource tests must not download files")
    }
}
impl operit_host_api::HttpStreamHost for NoNetworkHttpHost {
    /// Rejects unexpected network streams.
    fn openHttpByteStream(
        &self,
        _: String,
        _: operit_host_api::HttpRequestData,
        _: operit_host_api::HttpStreamOpenedCallback,
        _: operit_host_api::HttpStreamChunkCallback,
        _: operit_host_api::HttpStreamClosedCallback,
    ) -> HostResult<()> {
        panic!("headless resource tests must not open HTTP streams")
    }
    /// Rejects unexpected network stream operations.
    fn closeHttpByteStream(&self, _: &str) -> HostResult<()> {
        panic!("headless resource tests do not own HTTP streams")
    }
}

/// Creates real package hosts with isolated storage and explicit registration ownership.
pub(super) fn package_test_application() -> (Arc<TestRuntimeStorageHost>, OperitApplication) {
    let storage = register_test_runtime_roots();
    let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
    hosts.runtimeStorageHost = Some(storage.clone());
    hosts.runtimeSqliteHost = Some(storage.clone());
    hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
    hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    configure_package_hosts(&mut hosts);
    let app = OperitApplication::newWithContext(hosts);
    (storage, app)
}

/// Supplies locale and tool-registration capabilities required by real package loading.
pub(super) fn configure_package_hosts(hosts: &mut HostManager) {
    hosts.systemOperationHost = Some(Arc::new(TestSystemLocale));
    hosts.httpHost = Some(Arc::new(NoNetworkHttpHost));
}

/// Sends the real small character-card request through the production IPC dispatcher.
fn character_preferences_request() -> operit_plugin_sdk::javascript::JsToolPkgIpcRequest {
    operit_plugin_sdk::javascript::JsToolPkgIpcRequest {
        dependency_caller: None,
        package_target: "com.operit.character_cards".into(),
        caller_context_key: "ipc-resource-test".into(),
        target_context_key: None,
        target_runtime: Some("main".into()),
        channel: "character-memory.request".into(),
        payload: json!({"action": "readGlobalMemoryPreferences"}),
    }
}

/// Creates a canonical registry whose startup has been scheduled but has not published a catalog.
fn public_api_startup_fixture() -> (
    LocalCoreProxy,
    Arc<arc_swap::ArcSwap<RuntimePackageManager>>,
) {
    let (storage, app) = package_test_application();
    let packages = app.packageManager();
    assert!(packages.load_full().claimInitialPackageRegistryLoad().unwrap());
    (LocalCoreProxy::new(app), packages)
}

/// Covers the discovery and invocation requests issued by chat UI during startup.
fn public_api_startup_requests() -> Vec<CoreCallRequest> {
    let package = "com.operit.character_cards";
    let invocation = json!({
        "packageName": package, "methodName": "chat.sidebar.prepare", "payload": {"chats": []},
    });
    let mut timed = invocation.clone();
    timed["timeoutMillis"] = json!(10_000);
    vec![
        package_request("getToolPkgPublicApiOwners", json!({"apiName": "chat.sidebar.prepare"})),
        package_request("getToolPkgPublicApis", json!({"packageName": package})),
        package_request("invokeToolPkgPublicApi", invocation),
        package_request("invokeToolPkgPublicApiWithTimeoutMillis", timed),
    ]
}

/// Chat discovery and invocation wait without holding proxy locks, then read the newly published catalog.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn public_api_startup_waits_for_canonical_publication() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (proxy, packages) = public_api_startup_fixture();
    let mut pending = public_api_startup_requests().into_iter()
        .map(|request| Box::pin(CoreLinkSharedClient::call(&proxy, request)))
        .collect::<Vec<_>>();
    for call in &mut pending {
        assert!(tokio::time::timeout(Duration::from_millis(20), call).await.is_err(),
            "chat API calls must wait while startup is scheduled");
    }
    assert!(futures_util::FutureExt::now_or_never(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |_| ())).is_some(), "startup must retain access to the canonical registry");
    let app_target = LocalCoreProxy::generatedTargetForSchema("application").unwrap();
    assert!(tokio::time::timeout(Duration::from_secs(2), CoreLinkSharedClient::call(
        &proxy, CoreCallRequest::new("startup-version", app_target, "coreVersion", toCoreValue(json!({})).unwrap()),
    )).await.expect("waiting chat calls must release the application lock").result.is_ok());

    let readiness = packages.load_full().packageRegistryReadiness();
    readiness.begin_scan();
    for call in &mut pending {
        assert!(tokio::time::timeout(Duration::from_millis(20), call).await.is_err(),
            "chat API calls must wait until the scan publishes its catalog");
    }
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    for (index, call) in pending.into_iter().enumerate() {
        let response = tokio::time::timeout(Duration::from_secs(10), call).await.unwrap();
        let value: Value = fromCoreValue(response.result.unwrap()).unwrap();
        match index {
            0 => assert!(value.as_array().unwrap().iter().any(|owner|
                owner["containerPackageName"] == "com.operit.character_cards"
                    && owner["apiName"] == "chat.sidebar.prepare")),
            1 => assert!(value.as_array().unwrap().iter().any(|name| name == "chat.sidebar.prepare")),
            _ => assert_eq!(value["entries"][0]["entryId"], "sidebar-characters"),
        }
    }
}

/// A real startup failure reaches all pending chat API requests with its original error.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn public_api_startup_propagates_failure_to_waiters() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (proxy, packages) = public_api_startup_fixture();
    let mut pending = public_api_startup_requests().into_iter()
        .map(|request| Box::pin(CoreLinkSharedClient::call(&proxy, request)))
        .collect::<Vec<_>>();
    for call in &mut pending {
        assert!(tokio::time::timeout(Duration::from_millis(20), call).await.is_err());
    }
    packages.load_full().failPackageRegistryLoad("original registry startup failure".into());
    for call in pending {
        let response = tokio::time::timeout(Duration::from_secs(2), call).await.unwrap();
        assert_eq!(response.result.unwrap_err().message, "original registry startup failure");
    }
}

/// Preserves a running plugin across canonical installation-setting changes and rescans.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn public_api_and_ipc_preserve_the_engine_after_installation_settings_change() {
    use operit_store::ExtensionStore::ExtensionStore;
    use operit_tools::tools::ToolJsRuntime::invokeToolPkgIpc;
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = package_test_application();
    let packages = app.packageManager();
    let handler = app.aiToolHandler();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let package = "com.operit.character_cards";
    let context = format!("toolpkg_main:{package}");
    let proxy = LocalCoreProxy::new(app);
    let request = || package_request("invokeToolPkgPublicApi", json!({
        "packageName": package, "methodName": "chat.sidebar.prepare", "payload": {"chats": []},
    }));
    let result = CoreLinkSharedClient::call(&proxy, request()).await.result.unwrap();
    let result: Value = fromCoreValue(result).unwrap();
    assert_eq!(result["entries"][0]["entryId"], "sidebar-characters");
    let engine = packages.load_full().getToolPkgExecutionEngine(&context, package).unwrap();
    let expected = invokeToolPkgIpc(&handler, character_preferences_request()).await.unwrap();
    let store = ExtensionStore::new(storage);
    let mut record = store.record("package", package).unwrap();
    record.settings["order"] = json!(9);
    store.setSettings("package", package, record.settings).unwrap();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let current = packages.load_full().getToolPkgExecutionEngine(&context, package).unwrap();
    assert!(Arc::ptr_eq(&engine, &current), "Settings changes must retain the running plugin realm");
    assert_eq!(store.record("package", package).unwrap().settings["order"], 9);
    assert_eq!(invokeToolPkgIpc(&handler, character_preferences_request()).await.unwrap(), expected);
    assert!(CoreLinkSharedClient::call(&proxy, request()).await.result.is_ok());
    let mut missing = character_preferences_request();
    missing.target_context_key = Some("toolpkg_xml_render:missing".into());
    missing.target_runtime = Some("ui".into());
    assert!(invokeToolPkgIpc(&handler, missing).await.is_err());
    let mut invalid_caller = character_preferences_request();
    invalid_caller.dependency_caller = Some(package.into());
    assert!(invokeToolPkgIpc(&handler, invalid_caller).await.is_err());
}

/// Keeps a real default-enabled bundled subpackage disabled across catalog reloads and container toggles.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bundled_subpackage_toggle_preserves_explicit_state() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = package_test_application();
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let mut manager = packages.load_full();
    let container = "com.operit.plan_mode_bundle";
    let child = "plan_mode_tools";
    assert!(manager.isPackageEnabled(child));
    assert!(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setToolPkgSubpackageEnabled(child, false)).await, "default-enabled child must accept disablement");
    assert!(!manager.isPackageEnabled(child));
    assert!(!manager.getToolPkgContainerDetails(container, false).unwrap().subpackages[0].enabled);
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let mut manager = packages.load_full();
    assert!(!manager.isPackageEnabled(child), "catalog reload must retain explicit disablement");
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.disablePackage(container)).await;
    let enabled = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.enablePackage(container)).await;
    drop(manager);
    enabled.await;
    let mut manager = packages.load_full();
    assert!(!manager.isPackageEnabled(child), "container activation must retain child preference");
    assert!(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setToolPkgSubpackageEnabled(child, true)).await);
    assert!(manager.isPackageEnabled(child));
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.disablePackage(container)).await;
    assert!(!manager.isPackageEnabled(child), "a disabled container cannot expose its child");
    assert!(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setToolPkgSubpackageEnabled(child, true)).await);
    assert!(!manager.isPackageEnabled(child), "editing a child must not enable its container");
    let enabled = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.enablePackage(container)).await;
    drop(manager);
    enabled.await;
    let manager = packages.load_full();
    assert!(manager.isPackageEnabled(child));
}
