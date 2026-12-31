use std::io::Write;
use std::sync::Arc;
use std::time::Duration;

use operit_host_api::HostManager::HostManager;
use operit_host_native_common::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost, NativeRuntimeStorageHost,
    PosixFileSystemHost,
};
use operit_link::{fromCoreValue, toCoreValue, CoreCallRequest, CoreLinkSharedClient, CoreWatchRequest};
use operit_proxy_local::LocalCoreProxy;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::plugins::toolpkg::{
    ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime, ToolPkgXmlRenderBridge::ToolPkgXmlRenderBridge,
};
use operit_runtime::services::RuntimeHostInteractionService::{
    requestOwnerSystemOperationAsync, RuntimeHostInteractionRequest,
    RuntimeHostInteractionSystemOperationPayload,
};
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use serde_json::json;

/// Supplies a fixed locale and sends notifications through the real owner broker.
struct TestSystemHost;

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

#[operit_host_api::async_trait]
impl operit_host_api::HttpHost for NoNetworkHttpHost {
    /// Declares buffered delivery for tool registration.
    fn imageDelivery(&self) -> operit_host_api::HttpImageDelivery {
        operit_host_api::HttpImageDelivery::Bytes
    }
    /// Rejects unexpected provider requests.
    async fn executeHttpRequest(&self, _: operit_host_api::HttpRequestData) -> operit_host_api::HostResult<operit_host_api::HttpResponseData> {
        panic!("context accounting must not issue HTTP requests")
    }
    /// Rejects unexpected downloads.
    fn downloadFiles(&self, _: operit_host_api::HttpDownloadRequest, _: operit_host_api::HttpDownloadControl, _: operit_host_api::HttpDownloadProgressCallback) -> operit_host_api::HostResult<operit_host_api::HttpDownloadResult> {
        panic!("context accounting must not download files")
    }
}

/// Rejects system operations outside the local rendering fixture.

#[operit_host_api::async_trait]
impl operit_host_api::SystemOperationHost for TestSystemHost {
    /// Keeps registration independent of the workstation's locale.
    fn getSystemLanguageCode(&self) -> operit_host_api::HostResult<String> {
        Ok("en".into())
    }
    /// Mirrors the asynchronous mobile Host call with a short test deadline.
    fn sendNotification(&self, request: operit_host_api::SystemNotificationRequest) -> operit_host_api::SystemNotificationFuture<'_> {
        Box::pin(async move {
            requestOwnerSystemOperationAsync(
                "",
                RuntimeHostInteractionSystemOperationPayload {
                    operation: "send_notification".into(),
                    paramsJson: serde_json::to_string(&request).unwrap(),
                },
                Duration::from_secs(3),
            ).await.map_err(operit_host_api::HostError::new)?;
            Ok(())
        })
    }
    async fn modifySystemSetting(&self, namespace: &str, setting: &str, value: &str) -> operit_host_api::HostResult<operit_host_api::SystemSettingData> { unreachable!() }
    async fn getSystemSetting(&self, namespace: &str, setting: &str) -> operit_host_api::HostResult<operit_host_api::SystemSettingData> { unreachable!() }
    async fn installApp(&self, source: &dyn operit_host_api::FileSource, timing: operit_host_api::AppInstallTiming) -> operit_host_api::HostResult<operit_host_api::AppOperationData> { unreachable!() }
    async fn uninstallApp(&self, packageName: &str) -> operit_host_api::HostResult<operit_host_api::AppOperationData> { unreachable!() }
    async fn listInstalledApps(&self, includeSystemApps: bool) -> operit_host_api::HostResult<operit_host_api::AppListData> { unreachable!() }
    async fn startApp(&self, packageName: &str) -> operit_host_api::HostResult<operit_host_api::AppOperationData> { unreachable!() }
    async fn stopApp(&self, packageName: &str) -> operit_host_api::HostResult<operit_host_api::AppOperationData> { unreachable!() }
    async fn getNotifications(&self, limit: i32, includeOngoing: bool) -> operit_host_api::HostResult<operit_host_api::NotificationData> { unreachable!() }
    async fn getAppUsageTime(&self, packageName: &str, sinceHours: i32, limit: i32, includeSystemApps: bool) -> operit_host_api::HostResult<operit_host_api::AppUsageTimeResultData> { unreachable!() }
    async fn getDeviceLocation(&self, timeout: i32, highAccuracy: bool, includeAddress: bool) -> operit_host_api::HostResult<operit_host_api::LocationData> { unreachable!() }
    async fn getDeviceInfo(&self) -> operit_host_api::HostResult<operit_host_api::DeviceInfoData> { unreachable!() }
    async fn captureScreenshot(&self) -> operit_host_api::HostResult<String> { unreachable!() }
    async fn recognizeText(&self, imagePath: &dyn operit_host_api::FileSource, language: operit_host_api::OCRLanguage, quality: operit_host_api::OCRQuality) -> operit_host_api::HostResult<String> { unreachable!() }
}

/// Keeps chat calls and the owner response live while a background notification is pending.
async fn verify_pending_notification(proxy: &LocalCoreProxy, chat: &str) {
    let scheduler = proxy.hostManager().hostRuntimeTaskSchedulerHost.as_ref().unwrap();
    let owner = LocalCoreProxy::generatedTargetForSchema("services.runtimeHostInteractionService").unwrap();
    let mut events = CoreLinkSharedClient::watch(
        proxy,
        CoreWatchRequest::new(
            "owner-events", owner, "ownerHostInteractionEvents",
            toCoreValue(json!({"kinds": ["system_operation"]})).unwrap(),
        ),
    ).await.unwrap();
    let call = |target, method, args| CoreLinkSharedClient::call(
        proxy, CoreCallRequest::new(method, target, method, toCoreValue(args).unwrap()),
    );
    let notify = call(owner, "sendSystemNotification", json!({
        "title": "Chat", "message": "Done", "chatId": "chat-1",
    }));
    let reply = async {
        let event = events.recv().await.expect("notification owner event");
        let request: RuntimeHostInteractionRequest = fromCoreValue(event.value).unwrap();
        let payload = request.systemOperation.unwrap();
        assert_eq!(payload.operation, "send_notification");
        let params: serde_json::Value = serde_json::from_str(&payload.paramsJson).unwrap();
        assert_eq!(params["activation"], json!({"type": "open_chat", "chatId": "chat-1"}));
        call(chat, "switchChat", json!({"chatId": "estimate-chat"}))
            .await.result.expect("chat navigation must complete while the notification is pending");
        call(chat, "splitMarkdownContent", json!({"content": "**ready**"}))
            .await.result.expect("chat call must finish while the notification awaits its reply");
        call(owner, "respondOwnerHostInteraction", json!({
            "requestId": request.requestId,
            "response": {"systemOperation": {"resultJson": r#"{"success":true}"#}},
        })).await.result.expect("notification reply must reenter Core");
    };
    tokio::select! {
        (result, ()) = async { tokio::join!(biased; notify, reply) } => { result.result.unwrap(); }
        _ = scheduler.waitForHostRuntimeDelay(4_000) => panic!("notification blocked owner reply"),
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
    operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storage.clone())
        .initialize().await.expect("test identity must be initialized");
    let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
    hosts.runtimeStorageHost = Some(storage.clone());
    hosts.runtimeSqliteHost = Some(storage);
    hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    hosts.systemOperationHost = Some(Arc::new(TestSystemHost));
    hosts.httpHost = Some(Arc::new(NoNetworkHttpHost));
    hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    let application = OperitApplication::newWithContext(hosts.clone()).await;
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
    assert!(packages.load_full()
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
    let import = packages.load_full()
        .addPackageFileFromExternalStorageResult(&archive.to_string_lossy());
    import.await.unwrap();
    let enable = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.enablePackage("test.slow_xml")).await;
    enable.await;
    let runtimes = packages.load_full()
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
    let provider = models.createProvider("Estimate fixture".into(), "OPENAI".into(), "https://example.invalid/v1".into()).await.unwrap();
    models.createProviderModel(&provider, "estimate-model".into()).await.unwrap();
    operit_runtime::data::preferences::FunctionalConfigManager::FunctionalConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost())
        .setModelForFunction(operit_model::FunctionType::FunctionType::CHAT, provider, "estimate-model".into()).await.unwrap();
    {
        let holder = proxy.chatRuntimeHolder();
        let mut holder = holder.lock().await;
        let core = holder.getCore(operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot::MAIN);
        operit_store::db::AppDatabase::AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await
            .unwrap().chatDao().insertChat(operit_model::ChatEntity::ChatEntity::new(
                "estimate-chat".into(), "Estimate fixture".into(), 1,
            )).await.unwrap();
        core.initializeChatConfiguration().await.unwrap();
        core.chatHistoryDelegate.addMessageToChat(
            operit_model::ChatMessage::ChatMessage::new_with_markdown_timestamp("user".into(), "Two-message fixture".into(), 1),
            Some("estimate-chat".into()),
        ).await;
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
    verify_pending_notification(&proxy, target).await;
}
