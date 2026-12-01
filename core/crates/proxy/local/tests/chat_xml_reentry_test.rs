use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use operit_host_api::HostManager::HostManager;
use operit_host_native_common::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost, NativeRuntimeStorageHost,
    PosixFileSystemHost,
};
use operit_link::{fromCoreValue, toCoreValue, CoreCallRequest, CoreLinkSharedClient};
use operit_proxy_local::LocalCoreProxy;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::plugins::toolpkg::{
    ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime, ToolPkgXmlRenderBridge::ToolPkgXmlRenderBridge,
};
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use serde_json::json;

/// Supplies only the locale needed to load this test plugin.
struct TestLocale;

/// Permits tool registration while rejecting model-provider traffic in accounting tests.
struct NoNetworkHttpHost;

impl operit_host_api::HttpStreamHost for NoNetworkHttpHost {
    /// Rejects unexpected provider streams.
    fn openHttpByteStream(&self, _: String, _: operit_host_api::HttpRequestData, _: operit_host_api::HttpStreamOpenedCallback, _: operit_host_api::HttpStreamChunkCallback, _: operit_host_api::HttpStreamClosedCallback) -> operit_host_api::HostResult<()> {
        panic!("context accounting must not open HTTP streams")
    }
    /// Rejects operations on nonexistent streams.
    fn closeHttpByteStream(&self, _: &str) -> operit_host_api::HostResult<()> {
        panic!("context accounting has no HTTP streams")
    }
}

impl operit_host_api::HttpHost for NoNetworkHttpHost {
    /// Declares buffered delivery for tool registration.
    fn imageDelivery(&self) -> operit_host_api::HttpImageDelivery {
        operit_host_api::HttpImageDelivery::Bytes
    }
    /// Rejects unexpected provider requests.
    fn executeHttpRequest(&self, _: operit_host_api::HttpRequestData) -> operit_host_api::HostResult<operit_host_api::HttpResponseData> {
        panic!("context accounting must not issue HTTP requests")
    }
    /// Rejects unexpected downloads.
    fn downloadFiles(&self, _: operit_host_api::HttpDownloadRequest, _: operit_host_api::HttpDownloadControl, _: operit_host_api::HttpDownloadProgressCallback) -> operit_host_api::HostResult<operit_host_api::HttpDownloadResult> {
        panic!("context accounting must not download files")
    }
}

/// Rejects system operations outside the local rendering fixture.
macro_rules! unsupported_system_operations {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $result:ty;)*) => {
        $(/// Rejects a system operation outside this rendering fixture.
        #[allow(non_snake_case, unused_variables)]
        fn $name(&self, $($arg: $ty),*) -> operit_host_api::HostResult<$result> {
            panic!("unexpected system operation: {}", stringify!($name));
        })*
    };
}

impl operit_host_api::SystemOperationHost for TestLocale {
    /// Keeps registration independent of the workstation's locale.
    fn getSystemLanguageCode(&self) -> operit_host_api::HostResult<String> {
        Ok("en".into())
    }
    unsupported_system_operations! {
        sendNotification(request: &operit_host_api::SystemNotificationRequest) -> ();
        modifySystemSetting(namespace: &str, setting: &str, value: &str) -> operit_host_api::SystemSettingData;
        getSystemSetting(namespace: &str, setting: &str) -> operit_host_api::SystemSettingData;
        installApp(source: &dyn operit_host_api::FileSource, timing: operit_host_api::AppInstallTiming) -> operit_host_api::AppOperationData;
        uninstallApp(packageName: &str) -> operit_host_api::AppOperationData;
        listInstalledApps(includeSystemApps: bool) -> operit_host_api::AppListData;
        startApp(packageName: &str) -> operit_host_api::AppOperationData;
        stopApp(packageName: &str) -> operit_host_api::AppOperationData;
        getNotifications(limit: i32, includeOngoing: bool) -> operit_host_api::NotificationData;
        getAppUsageTime(packageName: &str, sinceHours: i32, limit: i32, includeSystemApps: bool) -> operit_host_api::AppUsageTimeResultData;
        getDeviceLocation(timeout: i32, highAccuracy: bool, includeAddress: bool) -> operit_host_api::LocationData;
        getDeviceInfo() -> operit_host_api::DeviceInfoData;
        captureScreenshot() -> String;
        recognizeText(imagePath: &dyn operit_host_api::FileSource, language: operit_host_api::OCRLanguage, quality: operit_host_api::OCRQuality) -> String;
    }
}

/// A slow real XML plugin must permit model reads and Markdown parsing through the same holder.
#[tokio::test(flavor = "current_thread")]
async fn pending_xml_plugin_releases_chat_holder() {
    let root = std::env::temp_dir().join(format!("operit-chat-xml-reentry-{}", std::process::id()));
    std::fs::create_dir_all(&root).unwrap();
    let storage = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
    hosts.runtimeStorageHost = Some(storage.clone());
    hosts.runtimeSqliteHost = Some(storage);
    hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    hosts.systemOperationHost = Some(Arc::new(TestLocale));
    hosts.httpHost = Some(Arc::new(NoNetworkHttpHost));
    hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    let application = OperitApplication::newWithContext(hosts.clone());
    let promptHookLists =
        operit_runtime::plugins::toolpkg::ToolPkgPromptHookBridge::ToolPkgPromptHookBridge::register(
            &application.providerRuntimeContext.prompt_hooks(),
            ToolPkgBridgeRuntime::new(application.aiToolHandler(), hosts.clone()),
        );
    ToolPkgXmlRenderBridge::register(ToolPkgBridgeRuntime::new(
        application.aiToolHandler(),
        hosts,
    ));
    let packages = application.packageManager();
    assert!(packages
        .lock()
        .unwrap()
        .claimInitialPackageRegistryLoad()
        .unwrap());
    RuntimePackageManager::reloadRegistry(packages.clone())
        .await
        .unwrap();

    let archive = root.join("slow-xml.toolpkg");
    let mut zip = zip::ZipWriter::new(std::fs::File::create(&archive).unwrap());
    let options = zip::write::SimpleFileOptions::default();
    zip.start_file("manifest.json", options).unwrap();
    zip.write_all(br#"{"schema_version":1,"toolpkg_id":"test.slow_xml","version":"1.0.0","api_version":"2.0.0","main":"main.js","enabled_by_default":true}"#).unwrap();
    zip.start_file("main.js", options).unwrap();
    zip.write_all(
        br#"
        /** Holds the render open while unrelated chat calls run. */
        async function slowXml() {
            await new Promise(function(resolve) { setTimeout(resolve, 500); });
            return 'XML ready';
        }
        exports.slowXml = slowXml;
        /** Delays cold context accounting through the production estimate pipeline. */
        exports.slowEstimate = async function(event) {
            if (event.eventPayload.stage === 'before_send_to_model') {
                await new Promise(function(resolve) { setTimeout(resolve, 500); });
            }
            return null;
        };
        /** Publishes the exported hook through the real registration contract. */
        exports.registerToolPkg = function() {
            ToolPkg.registerXmlRenderPlugin({id:'slow', tag:'slow', function:slowXml});
            ToolPkg.registerPromptEstimateFinalizeHook({id:'slow-estimate', function:exports.slowEstimate});
            return true;
        };
    "#,
    )
    .unwrap();
    zip.finish().unwrap();
    let import = packages
        .lock()
        .unwrap()
        .addPackageFileFromExternalStorageResult(&archive.to_string_lossy());
    import.await.unwrap();
    let enable = packages.lock().unwrap().enablePackage("test.slow_xml");
    enable.await;
    let runtimes = packages
        .lock()
        .unwrap()
        .getEnabledToolPkgContainerRuntimes();
    assert!(runtimes
        .iter()
        .any(|runtime| runtime.packageName == "test.slow_xml"
            && !runtime.xmlRenderPlugins.is_empty()));
    ToolPkgXmlRenderBridge::syncToolPkgRegistrations(&application.aiToolHandler(), &runtimes);
    operit_runtime::plugins::toolpkg::ToolPkgPromptHookBridge::ToolPkgPromptHookBridge::syncToolPkgRegistrations(&promptHookLists, &runtimes);

    let proxy = LocalCoreProxy::new(application);
    let target = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain").unwrap();
    let mut render = Box::pin(CoreLinkSharedClient::call(
        &proxy,
        CoreCallRequest::new(
            "xml",
            target,
            "renderToolPkgXml",
            toCoreValue(json!({"tagName":"slow", "xmlContent":"<slow/>", "chatId":null})).unwrap(),
        ),
    ));
    std::future::poll_fn(|context| {
        assert!(std::future::Future::poll(render.as_mut(), context).is_pending());
        std::task::Poll::Ready(())
    })
    .await;
    assert!(
        proxy.chatRuntimeHolder().try_lock().is_ok(),
        "a pending XML hook must release the chat holder"
    );
    let waiting = std::time::Instant::now();
    for (method, args) in [
        ("chatModelBinding", json!({"chatId":"missing"})),
        ("splitMarkdownContent", json!({"content":"**body ready**"})),
    ] {
        // The missing-chat error is intentional: completion proves the binding read can acquire the holder.
        let result = tokio::time::timeout(
            Duration::from_millis(200),
            CoreLinkSharedClient::call(
                &proxy,
                CoreCallRequest::new(method, target, method, toCoreValue(args).unwrap()),
            ),
        )
        .await
        .expect("XML rendering must not serialize unrelated chat reads");
        eprintln!(
            "XML_REENTRY {method} completedAtMs={}",
            waiting.elapsed().as_millis()
        );
        if method == "splitMarkdownContent" {
            assert!(result.result.is_ok());
        }
    }
    let result = tokio::time::timeout(Duration::from_secs(5), render)
        .await
        .unwrap();
    let rendered: serde_json::Value = fromCoreValue(result.result.unwrap()).unwrap();
    assert_eq!(rendered["text"], "XML ready");
    eprintln!(
        "XML_REENTRY pluginCompletedAtMs={}",
        waiting.elapsed().as_millis()
    );

    // Cold top-bar accounting must not hold navigation, model reads or body projection.
    let models = operit_runtime::data::preferences::ModelConfigManager::ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
    let provider = models.createProvider("Estimate fixture".into(), "OPENAI".into(), "https://example.invalid/v1".into()).unwrap();
    models.createProviderModel(&provider, "estimate-model".into()).unwrap();
    operit_runtime::data::preferences::FunctionalConfigManager::FunctionalConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost())
        .setModelForFunction(operit_model::FunctionType::FunctionType::CHAT, provider, "estimate-model".into()).unwrap();
    {
        let holder = proxy.chatRuntimeHolder();
        let mut holder = holder.lock().await;
        let core = holder.getCore(operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot::MAIN);
        operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default())
            .unwrap().chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new(
                "estimate-chat".into(), "Estimate fixture".into(), 1,
            )).unwrap();
        core.initializeChatConfiguration().await.unwrap();
        core.chatHistoryDelegate.addMessageToChat(
            operit_model::ChatMessage::ChatMessage::new_with_markdown_timestamp("user".into(), "Two-message fixture".into(), 1),
            Some("estimate-chat".into()),
        );
    }
    let mut estimate = Box::pin(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new(
        "estimate", target, "chatInputMenuSummary", toCoreValue(json!({"chatId":"estimate-chat"})).unwrap(),
    )));
    let estimateStarted = std::time::Instant::now();
    std::future::poll_fn(|context| {
        assert!(std::future::Future::poll(estimate.as_mut(), context).is_pending(), "the fixture must reach asynchronous estimation");
        std::task::Poll::Ready(())
    }).await;
    assert!(proxy.chatRuntimeHolder().try_lock().is_ok(), "cold context estimation must release the chat holder");
    for (method, args) in [
        ("chatModelBinding", json!({"chatId":"estimate-chat"})),
        ("splitMarkdownContent", json!({"content":"**body ready during accounting**"})),
        ("projectMessagesForDisplay", json!({"chatId":"estimate-chat", "messages":[]})),
        ("switchChat", json!({"chatId":"estimate-chat"})),
    ] {
        let result = tokio::time::timeout(Duration::from_millis(200), CoreLinkSharedClient::call(
            &proxy, CoreCallRequest::new(method, target, method, toCoreValue(args).unwrap()),
        )).await.expect("cold context accounting must not block chat interaction");
        assert!(result.result.is_ok(), "{method}: {:?}", result.result);
        eprintln!("CONTEXT_REENTRY {method} completedAtMs={}", estimateStarted.elapsed().as_millis());
    }
    let result = tokio::time::timeout(Duration::from_secs(10), estimate).await.unwrap();
    let summary: serde_json::Value = fromCoreValue(result.result.unwrap()).unwrap();
    assert!(summary["breakdown"].is_object(), "the test must finish actual cold context estimation: {summary}");
    assert!(estimateStarted.elapsed() >= Duration::from_millis(500), "the estimate hook must actually delay completion");
    eprintln!("CONTEXT_REENTRY estimateCompletedAtMs={}", estimateStarted.elapsed().as_millis());

    CoreLinkSharedClient::call(&proxy, CoreCallRequest::new(
        "reopen", target, "switchChat", toCoreValue(json!({"chatId":"estimate-chat"})).unwrap(),
    )).await.result.unwrap();
    let reopened = tokio::time::timeout(Duration::from_millis(200), CoreLinkSharedClient::call(
        &proxy, CoreCallRequest::new("cached-summary", target, "chatInputMenuSummary", toCoreValue(json!({"chatId":"estimate-chat"})).unwrap()),
    )).await.expect("navigation must preserve the completed context cache");
    let reopened: serde_json::Value = fromCoreValue(reopened.result.unwrap()).unwrap();
    assert_eq!(reopened["breakdown"], summary["breakdown"]);
    assert_eq!(reopened["currentWindowSize"], summary["currentWindowSize"]);
}
