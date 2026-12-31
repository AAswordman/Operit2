use std::collections::BTreeMap;
use std::sync::{Arc, Mutex};
use std::time::Duration;

static SHARED_CONCURRENCY_TEST_LOCK: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

use operit_host_api::HostManager::HostManager;
use operit_host_api::{
    BrowserSessionCommand, BrowserSessionCommandResult, BrowserSessionHost, BrowserSessionInfo,
    BrowserSessionSnapshot, HostResult, HostRuntimeTaskSchedulerHost, HostSecretStore,
    RuntimeSqliteConnection, RuntimeSqliteHost, RuntimeStorageEntry, RuntimeStorageHost,
};
use operit_host_native_common::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost, NativeRuntimeStorageHost,
    PosixFileSystemHost,
};
use operit_link::{
    fromCoreValue, toCoreValue, CoreCallRequest, CoreEvent, CoreEventKind, CoreEventStream,
    CoreLinkSharedClient, CoreStream, CoreStreamSource, CoreValue, CoreWatchRequest,
    CORE_STREAM_TARGET,
};
use operit_model::ChatMessage::ChatMessage;
use operit_proxy_local::LocalCoreProxy;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::services::RuntimeHostInteractionService::{
    requestOwnerBrowserSessionAsync, RuntimeHostInteractionBrowserSessionPayload,
};
use operit_util::MarkdownRenderStream::MarkdownStreamEvent;
use operit_util::RuntimeStorageLayout::{RUNTIME_ROOT_DIR_PATH, WORKSPACE_DIR_PATH};

use serde_json::{json, Value};

struct OwnerInteractionBrowserHost;

#[derive(Default)]
struct TestSecretStore {
    values: Mutex<BTreeMap<String, Vec<u8>>>,
}

struct TestRuntimeStorageHost {
    inner: NativeRuntimeStorageHost,
}

impl TestRuntimeStorageHost {
    /// Creates a test storage host around the native storage implementation.
    fn new(runtime_root: std::path::PathBuf, workspace_root: std::path::PathBuf) -> Self {
        Self {
            inner: NativeRuntimeStorageHost::new(runtime_root, workspace_root),
        }
    }
}

impl RuntimeStorageHost for TestRuntimeStorageHost {
    /// Exercise the native storage queue even when the caller is a generated proxy test.
    fn submitStorageTask(&self, name: &'static str, task: operit_host_api::HostRuntimePooledTask) -> operit_host_api::HostRuntimeTurnFuture {
        self.inner.submitStorageTask(name, task)
    }

    /// Uses the real transaction journal required by preference initialization.
    fn openTransactionDatabase(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> {
        self.inner.openTransactionDatabase(path)
    }

    /// Delegates durability to the real storage host without rewriting the file.
    fn flushFile(&self, path: &str) -> operit_host_api::HostResult<()> {
        self.inner.flushFile(path)
    }

    /// Provides the same verified streaming publication used to pin the winning file.
    fn openWriteSession(&self, path: &str) -> HostResult<Option<Box<dyn operit_host_api::RuntimeStorageWriteSession>>> {
        self.inner.openWriteSession(path)
    }

    /// Reads native file metadata.
    fn modifiedAt(&self, path: &str) -> HostResult<i64> { self.inner.modifiedAt(path) }
    /// Preserves remote modification times.
    fn setModifiedAt(&self, path: &str, time: i64) -> HostResult<()> { self.inner.setModifiedAt(path, time) }

    /// Returns the physical test runtime root.
    fn runtimeRootDir(&self) -> Option<std::path::PathBuf> {
        self.inner.runtimeRootDir()
    }

    /// Returns the physical test workspace root.
    fn workspaceRootDir(&self) -> Option<std::path::PathBuf> {
        self.inner.workspaceRootDir()
    }

    /// Reads bytes from the mapped test path.
    fn readBytes(&self, path: &str) -> HostResult<Vec<u8>> {
        self.inner.readBytes(path)
    }

    /// Preserves the native bounded-read capability used by persistent chat directories.
    fn readBytesRange(&self, path: &str, offset: u64, length: usize) -> HostResult<Vec<u8>> {
        self.inner.readBytesRange(path, offset, length)
    }

    /// Atomically publishes one complete in-memory test entry.
    fn writeBytesAtomically(&self, path: &str, content: &[u8]) -> operit_host_api::HostResult<()> {
        self.writeBytes(path, content)
    }

    /// Writes bytes to the mapped test path.
    fn writeBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        self.inner.writeBytes(path, content)
    }

    /// Appends bytes to the mapped test path.
    fn appendBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        self.inner.appendBytes(path, content)
    }

    /// Deletes an entry at the mapped test path.
    fn delete(&self, path: &str, recursive: bool) -> HostResult<()> {
        self.inner.delete(path, recursive)
    }

    /// Checks an entry at the mapped test path.
    fn exists(&self, path: &str) -> HostResult<bool> {
        self.inner.exists(path)
    }

    /// Lists entries below the mapped test path.
    fn list(&self, prefix: &str) -> HostResult<Vec<RuntimeStorageEntry>> {
        self.inner.list(prefix)
    }
}

impl RuntimeSqliteHost for TestRuntimeStorageHost {
    /// Share the database host's staging and blob storage for snapshot replay.
    fn runtimeStorage(&self) -> Option<Arc<dyn RuntimeStorageHost>> {
        self.inner.runtimeStorage()
    }

    /// Opens a SQLite database through the native test host.
    fn openSqliteDatabase(&self, path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>> {
        self.inner.openSqliteDatabase(path)
    }
}

impl HostSecretStore for TestSecretStore {
    /// Reads one test secret from process memory.
    fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>> {
        Ok(self
            .values
            .lock()
            .expect("test secret store mutex must remain valid")
            .get(key)
            .cloned())
    }

    /// Writes one test secret into process memory.
    fn writeSecret(&self, key: &str, content: &[u8]) -> HostResult<()> {
        self.values
            .lock()
            .expect("test secret store mutex must remain valid")
            .insert(key.to_string(), content.to_vec());
        Ok(())
    }

    /// Deletes one test secret from process memory.
    fn deleteSecret(&self, key: &str) -> HostResult<()> {
        self.values
            .lock()
            .expect("test secret store mutex must remain valid")
            .remove(key);
        Ok(())
    }
}

#[async_trait::async_trait(?Send)]
impl BrowserSessionHost for OwnerInteractionBrowserHost {
    /// Lists sessions by requesting the runtime owner app through Core interaction.
    async fn listBrowserSessions(&self) -> HostResult<Vec<BrowserSessionInfo>> {
        let response = requestOwnerBrowserSessionAsync(
            RuntimeHostInteractionBrowserSessionPayload {
                commandJson: json!({
                    "action": "list",
                    "sessionId": null,
                    "url": null,
                    "script": null,
                    "payloadJson": "",
                    "userAgent": null,
                    "headers": {}
                })
                .to_string(),
            },
            Duration::from_secs(2),
        )
        .await
        .expect("owner browser response must arrive");
        let result: BrowserSessionCommandResult =
            serde_json::from_str(&response.resultJson).expect("browser result must decode");
        Ok(result.sessions)
    }

    /// Rejects session creation because this test only exercises listing.
    async fn createBrowserSession(
        &self,
        _initialUrl: &str,
        _userAgent: Option<&str>,
        _headers: BTreeMap<String, String>,
    ) -> HostResult<BrowserSessionInfo> {
        panic!("createBrowserSession is not used by this test")
    }

    /// Rejects session updates because this test only exercises listing.
    async fn updateBrowserSession(
        &self,
        _sessionId: &str,
        _userAgent: Option<&str>,
        _headers: BTreeMap<String, String>,
    ) -> HostResult<BrowserSessionInfo> {
        panic!("updateBrowserSession is not used by this test")
    }

    /// Rejects semantic commands because this test only exercises listing.
    async fn submitBrowserCommand(
        &self,
        _command: BrowserSessionCommand,
    ) -> HostResult<BrowserSessionCommandResult> {
        panic!("submitBrowserCommand is not used by this test")
    }

    /// Rejects snapshots because this test only exercises listing.
    async fn getBrowserSessionSnapshot(
        &self,
        _sessionId: &str,
    ) -> HostResult<BrowserSessionSnapshot> {
        panic!("getBrowserSessionSnapshot is not used by this test")
    }

    /// Rejects session closing because this test only exercises listing.
    async fn closeBrowserSession(
        &self,
        _sessionId: &str,
    ) -> HostResult<BrowserSessionCommandResult> {
        panic!("closeBrowserSession is not used by this test")
    }
}

/// Builds an empty successful browser-session command result.
fn browser_result_json() -> String {
    json!({
        "success": true,
        "session": null,
        "sessions": [],
        "resultJson": "",
        "error": null
    })
    .to_string()
}

/// Creates isolated runtime roots and initializes their node identity.
async fn register_test_runtime_roots() -> Arc<TestRuntimeStorageHost> {
    static NEXT_ROOT: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(0);
    let id = NEXT_ROOT.fetch_add(1, std::sync::atomic::Ordering::Relaxed);
    let root = std::env::temp_dir().join(format!(
        "operit-proxy-local-shared-concurrency-{}-{id}",
        std::process::id()
    ));
    let runtime_root = root.join(RUNTIME_ROOT_DIR_PATH);
    let workspace_root = root.join(WORKSPACE_DIR_PATH);
    std::fs::create_dir_all(&runtime_root).expect("test runtime root must be created");
    std::fs::create_dir_all(&workspace_root).expect("test workspace root must be created");

    let storage = Arc::new(TestRuntimeStorageHost::new(runtime_root, workspace_root));
    operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storage.clone())
        .initialize().await.expect("test identity must be initialized");
    storage
}

/// Loads the real configuration provider required by chat creation in stream tests.
async fn proxy_with_loaded_packages(mut hosts: HostManager) -> LocalCoreProxy {
    ui_resource_tests::configure_package_hosts(&mut hosts);
    let app = OperitApplication::newWithContext(hosts.clone()).await;
    let packages = app.packageManager();
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::reloadRegistry(packages.clone())
        .await.expect("embedded test package registry must load");
    assert!(packages.load_full().getToolPkgLoadIssues().is_empty(), "embedded test packages must load");
    LocalCoreProxy::new(app)
}

/// Applies the watch protocol before decoding snapshots and incremental chat updates.
fn apply_chat_message_event(previous: &mut CoreValue, event: CoreEvent) -> Vec<ChatMessage> {
    *previous = match event.kind {
        CoreEventKind::Snapshot | CoreEventKind::Changed => event.value,
        CoreEventKind::Delta => previous.applyIncrementalDelta(&event.value)
            .expect("chat message delta must apply to its previous snapshot"),
        kind => panic!("unexpected chat message event: {kind:?}"),
    };
    fromCoreValue(previous.clone()).expect("chat message snapshot must decode")
}

/// Creates a CoreStream source that emits one Markdown chunk.
fn proxy_test_markdown_stream_source(chat_id: String, text: String) -> Arc<CoreStreamSource> {
    Arc::new(CoreStreamSource::new(move |request| {
        let (sender, receiver) = CoreEventStream::channel();
        let event = MarkdownStreamEvent {
            chatId: chat_id.clone(),
            eventType: "chunk".to_string(),
            value: Some(text.clone()),
            id: None,
            blockId: None,
            inlineId: None,
            parentBlockId: None,
            nodeType: None,
            headerLevel: None,
            xml: None,
        };
        let value = toCoreValue(event).expect("Markdown stream event must encode");
        let _ = sender.send(CoreEvent {
            requestId: Some(request.requestId.clone()),
            target: request.target.clone(),
            propertyName: request.propertyName.clone(),
            kind: CoreEventKind::Changed,
            value,
        });
        let _ = sender.send(CoreEvent {
            requestId: Some(request.requestId),
            target: request.target.clone(),
            propertyName: request.propertyName,
            kind: CoreEventKind::Completed,
            value: CoreValue::Null,
        });
        Ok(receiver)
    }))
}

/// Receives one event from a Core stream within a short test deadline.
async fn receive_proxy_test_event(stream: &mut CoreEventStream) -> CoreEvent {
    tokio::time::timeout(Duration::from_millis(500), stream.recv())
        .await
        .expect("proxy test event must arrive")
        .expect("proxy test stream must stay open")
}

/// Exercises the generated RPC route, including independent per-blob failures.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn generated_proxy_blob_presence_preserves_batch_results() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new().run_until(async {
        use operit_store::RuntimeFileSyncStore::{RuntimeFileSyncReference, RuntimeFileSyncStore};
        use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;

        let storage = register_test_runtime_roots().await;
        let store = RuntimeFileSyncStore::new(storage.clone(), RUNTIME_SYNC_DIR_PATH);
        let present = store.storeBlob(b"sync blob route regression".to_vec()).await.unwrap();
        let missing = RuntimeFileSyncReference { contentHash: "0".repeat(64), size: 0 };
        let invalid = RuntimeFileSyncReference { contentHash: "invalid".into(), size: 0 };
        let wrong_size = RuntimeFileSyncReference { size: present.size + 1, ..present.clone() };

        let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        hosts.runtimeStorageHost = Some(storage.clone());
        hosts.runtimeSqliteHost = Some(storage);
        hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
        hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let proxy = LocalCoreProxy::new(OperitApplication::newWithContext(hosts).await);

        let response = CoreLinkSharedClient::call(&proxy, CoreCallRequest::new(
            "blob-presence", "core/application", "syncBlobExists",
            toCoreValue(json!({"references": [present, missing, invalid, wrong_size]})).unwrap(),
        )).await;
        let presence: Vec<Result<bool, String>> = fromCoreValue(
            response.result.expect("blob presence must be available through generated dispatch"),
        ).unwrap();
        assert_eq!(presence.len(), 4);
        assert_eq!(presence[0], Ok(true));
        assert_eq!(presence[1], Ok(false));
        assert!(presence[2].as_ref().unwrap_err().contains("SHA-256"));
        assert_eq!(presence[3], Ok(true));

        let empty = CoreLinkSharedClient::call(&proxy, CoreCallRequest::new(
            "empty-blob-presence", "core/application", "syncBlobExists",
            toCoreValue(json!({"references": []})).unwrap(),
        )).await;
        let presence: Vec<Result<bool, String>> = fromCoreValue(empty.result.unwrap()).unwrap();
        assert!(presence.is_empty());

        let malformed = CoreLinkSharedClient::call(&proxy, CoreCallRequest::new(
            "invalid-blob-presence", "core/application", "syncBlobExists",
            toCoreValue(json!({"references": {"invalid": true}})).unwrap(),
        )).await;
        assert!(malformed.result.is_err(), "invalid batches must fail without hiding per-blob errors");
    }).await;
}

/// Resets real plugin databases through the application and replays their complete baselines.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn reset_transactions_preserves_plugin_definitions_and_replay() {
    let _guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new().run_until(async {
        use operit_store::{PluginStorage::{self, PluginStorageSession}, SyncOperationStore::SyncClock};
        let peer = register_test_runtime_roots().await;
        let storage = register_test_runtime_roots().await;
        let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        hosts.runtimeStorageHost = Some(storage.clone());
        hosts.runtimeSqliteHost = Some(storage.clone());
        hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
        hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let app = OperitApplication::newWithContext(hosts).await;
        let session = PluginStorageSession::default();
        let call = async |request: Value| {
            serde_json::to_value(session.request(storage.clone(), storage.clone(),
                serde_json::from_value(request).unwrap(), "reset-source").await.unwrap()).unwrap()
        };
        let mut captured = Vec::new();
        for kind in ["objects", "sqlite"] {
            let path = format!("runtime/plugin_data/space/reset_test/{kind}.sqlite");
            let handle = call(json!({"op":"open","path":path,"kind":kind})).await["handle"].as_str().unwrap().to_owned();
            if kind == "objects" {
                call(json!({"op":"commit","handle":handle,"mutations":[{
                    "collection":"keys","key":"one","value":{"name":"preserved"},
                    "deleted":false,"checkVersion":false,"expectedVersion":null
                }]})).await;
            } else {
                call(json!({"op":"define_table","handle":handle,"table":{
                    "name":"records","primaryKey":"id","columns":[
                        {"name":"id","affinity":"text","nullable":false},
                        {"name":"value","affinity":"integer","nullable":false}
                    ]
                }})).await;
                call(json!({"op":"execute","handle":handle,"statement":{
                    "sql":"INSERT INTO records VALUES('one',42)","params":[]
                }})).await;
            }
            captured.push((path.clone(),
                PluginStorage::syncSnapshot(storage.clone(), &path, "reset-source").await.unwrap().data,
                PluginStorage::snapshotDefinition(storage.clone(), &path).await.unwrap()));
        }
        for _ in 0..2 {
            let result = app.syncResetTransactions().await.expect("plugin database definitions must accompany reset baselines");
            assert!(result["owners"].as_u64().unwrap() >= 2);
            let exported = PluginStorage::operationsSince(storage.clone(), &SyncClock::empty(), &[], 100).await.unwrap();
            assert_eq!(exported.len(), captured.len());
            for operation in exported {
                let initialization = operit_store::Transaction::compaction::Initialization::decode(&operation).unwrap().unwrap();
                let (_, data, definition) = captured.iter().find(|(path,_,_)|path == &initialization.data.owner.path).unwrap();
                assert_eq!(&initialization.data, data);
                assert_eq!(initialization.definition.as_ref(), Some(definition));
                PluginStorage::applyOperation(peer.clone(), peer.clone(), operation, &BTreeMap::new()).await.unwrap();
            }
            for (path, data, definition) in &captured {
                assert_eq!(&PluginStorage::syncSnapshot(storage.clone(), path, "reset-source").await.unwrap().data, data);
                assert_eq!(&PluginStorage::syncSnapshot(peer.clone(), path, "reset-peer").await.unwrap().data, data);
                assert_eq!(&PluginStorage::snapshotDefinition(peer.clone(), path).await.unwrap(), definition);
            }
        }
    }).await;
}

/// Managed files wait their turn without preventing an earlier preference owner from committing.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn workspace_wait_does_not_hold_up_mixed_or_restarted_delivery() {
    let _guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    use operit_store::{PreferencesDataStore::{PreferencesDataStore, stringPreferencesKey},
        SyncOperationStore::SyncOperationStore, WorkspaceFileSyncStore::WorkspaceFileSyncStore};
    let source = register_test_runtime_roots().await;
    let target = register_test_runtime_roots().await;
    let space = operit_store::CoreSpaceStore::CoreSpaceStore::new(target.clone()).initialize().await.unwrap();
    let sync = "runtime/sync";
    let path = operit_util::RuntimeStorageLayout::API_PREFERENCES_PATH;
    let source_store = PreferencesDataStore::newWithStorage(source.clone(), path);
    let source_log = SyncOperationStore::new(source.clone(), sync);
    let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
    hosts.runtimeStorageHost = Some(target.clone());
    hosts.runtimeSqliteHost = Some(target.clone());
    hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
    hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    let proxy = LocalCoreProxy::new(Box::pin(OperitApplication::newWithContext(hosts)).await);
    for n in 1..=2 {
        let receipt = source_log.receipt().await.unwrap();
        source_store.edit(|values| values.set(&stringPreferencesKey("counter"), json!(n))).await.unwrap();
        source.writeBytes(&format!("workspaces/mixed/{n}.txt"), b"remote").unwrap();
        WorkspaceFileSyncStore::new(source.clone(), sync).inventory().await.scan().await.unwrap();
        let mut page = source_log.operationsSince(&receipt, &[], 100).await.unwrap();
        assert!(page.iter().any(WorkspaceFileSyncStore::owns));
        if n == 2 {
            let (files, others): (Vec<_>, Vec<_>) = page.into_iter().partition(WorkspaceFileSyncStore::owns);
            SyncOperationStore::new(target.clone(), sync).receiveOperations(&files).await.unwrap();
            page = others;
        }
        let inventory = WorkspaceFileSyncStore::new(target.clone(), sync).inventory().await;
        let call = CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("mixed", "core/application",
            "syncApplyOperations", toCoreValue(json!({"operations": page})).unwrap()));
        tokio::pin!(call);
        let committed = async {
            loop {
                if target.exists(path).unwrap() && serde_json::from_slice::<Value>(&target.readBytes(path).unwrap()).unwrap()["counter"] == n { break; }
                tokio::time::sleep(Duration::from_millis(10)).await;
            }
        };
        tokio::select! {
            result = &mut call => panic!("delivery must still await inventory: {:?}", result.result),
            result = tokio::time::timeout(Duration::from_secs(10), committed) => result.unwrap(),
        }
        // The foreground must be able to write and read back while sync still awaits inventory.
        let preferences = LocalCoreProxy::generatedTargetForSchema("preferences.preferenceStorageManager").unwrap();
        let file = operit_util::RuntimeStorageLayout::CHAT_REPLIES_PREFERENCES_PATH.rsplit('/').next().unwrap();
        let foreground = async {
            let set = CoreCallRequest::new("foreground-set", preferences, "setPreference",
                toCoreValue(json!({"fileName":file, "key":"value", "value":n})).unwrap());
            CoreLinkSharedClient::call(&proxy, set).await.result.unwrap();
            let get = CoreCallRequest::new("foreground-get", preferences, "getPreference",
                toCoreValue(json!({"fileName":file, "key":"value"})).unwrap());
            let value: Value = fromCoreValue(CoreLinkSharedClient::call(&proxy, get).await.result.unwrap()).unwrap();
            assert_eq!(value, json!(n));
            let models = LocalCoreProxy::generatedTargetForSchema("preferences.modelConfigManager").unwrap();
            let list = CoreCallRequest::new("foreground-models", models, "getAllModelSummaries", CoreValue::emptyMap());
            let models: Value = fromCoreValue(CoreLinkSharedClient::call(&proxy, list).await.result.unwrap()).unwrap();
            assert!(models.is_array());
            let devices = LocalCoreProxy::generatedTargetForSchema("server.runtimeRemoteLinkService").unwrap();
            let snapshot = CoreCallRequest::new("foreground-devices", devices, "deviceSpace", CoreValue::emptyMap());
            let current: Value = fromCoreValue(CoreLinkSharedClient::call(&proxy, snapshot).await.result.unwrap()).unwrap();
            assert_eq!(current, serde_json::to_value(&space).unwrap());
        };
        tokio::select! {
            result = &mut call => panic!("delivery escaped inventory: {:?}", result.result),
            result = tokio::time::timeout(Duration::from_secs(5), foreground) =>
                result.expect("foreground requests waited for workspace delivery"),
        }
        drop(inventory);
        let result: Value = fromCoreValue(tokio::time::timeout(Duration::from_secs(10), call).await.unwrap().result.unwrap()).unwrap();
        assert_eq!(result["pending"], 0, "{result}");
        assert!(result["applied"].as_u64().unwrap() >= 2, "{result}");
    }
}

/// Skipped full files retry the winner, retaining failures until its blob exists.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn skipped_file_states_recover_without_structured_initialization() {
    let _guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new().run_until(async {
        use operit_store::{RuntimeFileSyncStore::RuntimeFileSyncStore, SyncOperationStore::SyncOperationStore};
        let source = register_test_runtime_roots().await;
        // Ordinary files require their bytes before completion. Mark the earlier state
        // skipped before its successor arrives so neither original can be compacted yet.
        let path = "runtime/extensions/space/recovery.txt";
        let files = RuntimeFileSyncStore::new(source.clone(), "runtime/sync");
        let source_journal = SyncOperationStore::new(source.clone(), "runtime/sync");
        for bytes in [b"superseded".as_slice(), b"second"] {
            files.writeOrdinaryBytes(path, bytes).await.unwrap();
            source.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap()
                .executeBatch("INSERT OR IGNORE INTO journal_work SELECT id,2 FROM originals WHERE domain='runtime_file'").unwrap();
        }
        let originals = source_journal.skippedOperations().await.unwrap();
        assert_eq!(originals.len(), 2);
        let target = register_test_runtime_roots().await;
        let journal = SyncOperationStore::new(target.clone(), "runtime/sync");
        journal.receiveOperations(&originals).await.unwrap();
        target.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap()
            .executeBatch("UPDATE journal_work SET status=2 WHERE id IN (SELECT id FROM originals WHERE domain='runtime_file')").unwrap();
        let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        hosts.runtimeStorageHost = Some(target.clone());
        hosts.runtimeSqliteHost = Some(target.clone());
        hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
        hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let app = OperitApplication::newWithContext(hosts).await;
        let clock = app.syncClock().await.unwrap();
        assert_eq!(clock["pending"], 2);
        assert_eq!(clock["pendingBlobs"].as_array().unwrap().len(), 1);
        assert_eq!(app.syncApplyOperations(json!([])).await.unwrap()["pending"], 2);
        assert_eq!(journal.skippedOperations().await.unwrap().len(), 2);
        // A newer complete state must supersede missing older blobs without a blocked recovery intent.
        files.writeOrdinaryBytes(path, b"winner").await.unwrap();
        let winner = source_journal.operationsSince(&journal.receipt().await.unwrap(), &[], 100).await.unwrap().pop().unwrap();
        journal.receiveOperations(std::slice::from_ref(&winner)).await.unwrap();
        assert_eq!(app.syncClock().await.unwrap()["pendingBlobs"].as_array().unwrap().len(), 1);
        assert_eq!(journal.skippedOperations().await.unwrap().len(), 2, "preference preparation must not skip a healthy file operation");
        let reference = RuntimeFileSyncStore::requiredBlob(&winner).unwrap().unwrap();
        RuntimeFileSyncStore::new(target.clone(), "runtime/sync").writeBlob(&reference, files.readBlob(&reference).await.unwrap()).await.unwrap();
        assert_eq!(app.syncApplyOperations(json!([winner])).await.unwrap()["pending"], 0);
        assert!(journal.skippedOperations().await.unwrap().is_empty());
        assert_eq!(target.readBytes(path).unwrap(), b"winner");
        assert_eq!(source.modifiedAt(path).unwrap(), target.modifiedAt(path).unwrap());
        assert_eq!(app.syncApplyOperations(json!([])).await.unwrap()["applied"], 0);
        assert_eq!(app.syncClock().await.unwrap()["pending"], 0);
        assert!(app.syncConsistency().await.unwrap()["skipped"].as_object().unwrap().is_empty());
    }).await;
}

/// Verifies unrelated generated watches never wait for a resolved holder lock.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn preferences_watch_bypasses_unrelated_resolved_holder() {
    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new().run_until(preferences_watch_scenario()).await;
}

/// Construct the complete proxy scenario outside the LocalSet poll frame.
fn preferences_watch_scenario() -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>> {
    Box::pin(async {
        let storage_host = register_test_runtime_roots().await;
        let mut host_manager =
            HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        host_manager.runtimeStorageHost = Some(storage_host.clone());
        host_manager.runtimeSqliteHost = Some(storage_host);
        host_manager.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
        host_manager.hostJavaScriptRuntimeHost =
            Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        host_manager.hostRuntimeTaskSchedulerHost =
            Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let application = Box::pin(OperitApplication::newWithContext(host_manager)).await;
        let holder = application.chatRuntimeHolder.clone();
        let proxy = LocalCoreProxy::new(application);
        let _holderGuard = holder.lock().await;
        let tts_config_manager_id =
            LocalCoreProxy::generatedTargetForSchema("preferences.ttsConfigManager")
                .expect("TTS config manager object id must be generated");

        let event = tokio::time::timeout(
            Duration::from_millis(500),
            CoreLinkSharedClient::watchSnapshot(
                &proxy,
                CoreWatchRequest::new(
                    "preferences-watch",
                    tts_config_manager_id,
                    "ttsConfigListFlow",
                    toCoreValue(json!({})).unwrap(),
                ),
            ),
        )
        .await
        .expect("preferences watch must not wait for the chat runtime holder")
        .expect("preferences watch snapshot must succeed");
        let value: Value = fromCoreValue(event.value).expect("watch value must decode");
        assert!(value.is_array());
    })
}

/// Verifies an owner response can enter Core while the originating Core call is waiting.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_core_accepts_nested_owner_response() {
    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new()
        .run_until(async {
            let storage_host = register_test_runtime_roots().await;
            let mut host_manager =
                HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()))
                    .withBrowserSessionHost(Arc::new(OwnerInteractionBrowserHost));
            host_manager.runtimeStorageHost = Some(storage_host.clone());
            host_manager.runtimeSqliteHost = Some(storage_host);
            host_manager.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
            host_manager.hostJavaScriptRuntimeHost =
                Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
            host_manager.hostRuntimeTaskSchedulerHost =
                Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
            let proxy = Arc::new(LocalCoreProxy::new(OperitApplication::newWithContext(
                host_manager,
            ).await));
            let runtime_host_interaction_service_id =
                LocalCoreProxy::generatedTargetForSchema("services.runtimeHostInteractionService")
                    .expect("runtime host interaction service object id must be generated");
            let runtime_browser_service_id =
                LocalCoreProxy::generatedTargetForSchema("services.runtimeBrowserService")
                    .expect("runtime browser service object id must be generated");
            let mut owner_events = CoreLinkSharedClient::watch(
                proxy.as_ref(),
                CoreWatchRequest::new(
                    "owner-events",
                    runtime_host_interaction_service_id,
                    "ownerHostInteractionEvents",
                    toCoreValue(json!({"kinds": ["browser_session"]})).unwrap(),
                ),
            )
            .await
            .expect("owner event stream must open");

            let list_proxy = proxy.clone();
            let (list_result_sender, list_result_receiver) = tokio::sync::oneshot::channel();
            let list_thread = std::thread::spawn(move || {
                let scheduler = NativeHostRuntimeTaskSchedulerHost::new();
                let (response_sender, response_receiver) = std::sync::mpsc::channel();
                scheduler
                    .scheduleHostRuntimeAsyncTask(
                        "shared-concurrency-list-call",
                        Box::new(move || {
                            Box::pin(async move {
                                let response = CoreLinkSharedClient::call(
                                    list_proxy.as_ref(),
                                    CoreCallRequest::new(
                                        "list-browser-sessions",
                                        runtime_browser_service_id,
                                        "listBrowserSessions",
                                        toCoreValue(json!({})).unwrap(),
                                    ),
                                )
                                .await;
                                let _ = response_sender.send(response);
                            })
                        }),
                    )
                    .expect("list call runtime task must be scheduled");
                let response = response_receiver
                    .recv()
                    .expect("list call response must be delivered");
                let _ = list_result_sender.send(response);
            });

            let owner_event = tokio::time::timeout(Duration::from_millis(500), owner_events.recv())
                .await
                .expect("owner request must be published without waiting for the list timeout")
                .expect("owner event stream must remain open");
            let owner_request_value: Value = fromCoreValue(owner_event.value).unwrap();
            let owner_request = owner_request_value
                .as_object()
                .expect("owner request must be an object");
            let owner_request_id = owner_request
                .get("requestId")
                .and_then(Value::as_str)
                .expect("owner request id must be present");

            let response = CoreLinkSharedClient::call(
                proxy.as_ref(),
                CoreCallRequest::new(
                    "respond-owner",
                    runtime_host_interaction_service_id,
                    "respondOwnerHostInteraction",
                    toCoreValue(json!({
                        "requestId": owner_request_id,
                        "response": {
                            "browserAutomation": null,
                            "browserSession": {"resultJson": browser_result_json()},
                            "webVisit": null,
                            "composeWebViewController": null,
                            "systemCaptureScreenshot": null,
                            "systemLanguageCode": null,
                            "systemRecognizeText": null,
                            "audioPlay": null,
                            "musicPlayback": null,
                            "bluetooth": null,
                            "ttsSynthesis": null,
                            "ttsPlayback": null
                        }
                    }))
                    .unwrap(),
                ),
            )
            .await;
            assert!(
                response.result.is_ok(),
                "owner response call failed: {response:?}"
            );

            let list_response =
                tokio::time::timeout(Duration::from_millis(500), list_result_receiver)
                    .await
                    .expect("browser list call must complete after the owner response")
                    .expect("browser list thread must return its response");
            list_thread
                .join()
                .expect("browser list thread must not panic");
            assert!(
                list_response.result.is_ok(),
                "browser list call failed: {list_response:?}"
            );
        })
        .await;
}

/// Verifies Flutter-style LocalCoreProxy watches open the local chat Flow.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn generated_proxy_chat_messages_flow_opens_local_flow() {
    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new()
        .run_until(async {
            let storage_host = register_test_runtime_roots().await;
            let mut host_manager =
                HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
            host_manager.runtimeStorageHost = Some(storage_host.clone());
            host_manager.runtimeSqliteHost = Some(storage_host);
            host_manager.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
            host_manager.hostJavaScriptRuntimeHost =
                Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
            host_manager.hostRuntimeTaskSchedulerHost =
                Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
            let proxy = LocalCoreProxy::new(OperitApplication::newWithContext(host_manager).await);
            let chat_object_id = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain")
                .expect("chatRuntimeHolderMain object id must be generated");
            let mut messages_stream = CoreLinkSharedClient::watch(
                &proxy,
                CoreWatchRequest::new(
                    "proxy-chat-messages-flow-local",
                    chat_object_id,
                    "chatMessagesFlow",
                    toCoreValue(json!({ "chatId": "proxy-chat-local" })).unwrap(),
                ),
            )
            .await
            .expect("proxy chatMessagesFlow watch must open locally");
            let messages_event = receive_proxy_test_event(&mut messages_stream).await;
            let messages: Vec<ChatMessage> =
                fromCoreValue(messages_event.value).expect("proxy chat messages must decode");
            assert!(messages.is_empty());
        })
        .await;
}

/// A plugin inspecting another chat must leave the live and persisted foreground selection intact.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_show_reads_latest_messages_without_switching_the_main_chat() {
    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new().run_until(async {
        let storage = register_test_runtime_roots().await;
        let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        hosts.runtimeStorageHost = Some(storage.clone());
        hosts.runtimeSqliteHost = Some(storage);
        hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let proxy = proxy_with_loaded_packages(hosts).await;
        let holder = proxy.chatRuntimeHolder();
        let target = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain").unwrap();
        let mut history = holder.lock().await.coreForTarget(target).unwrap().chatHistoryDelegate.clone_for_core();
        let manager = history.chatHistoryManager.clone();
        let create = async |title: &str| {
            let draft = manager.newChatDraft(title.into(), Default::default(), None, None).await.unwrap();
            manager.commitChatDraft(draft, None).await.unwrap().id
        };
        let old = create("Older chat").await;
        history.openChatHistory(old.clone(), true).await.unwrap();
        let active = create("Foreground chat").await;
        history.openChatHistory(active.clone(), true).await.unwrap();
        manager.addMessage(old.clone(), ChatMessage::new_with_markdown("user".into(), "new content".into())).await.unwrap();

        let exec = proxy.hostManager().coreCommandExecutor.clone().unwrap();
        let output = exec(vec!["chat".into(), "show".into(), old.clone(), "--json".into()]).await.unwrap();
        let shown: Value = serde_json::from_str(&output).unwrap();
        assert_eq!(shown["chat"]["id"], old);
        assert_eq!(shown["messages"][0]["parts"][0]["content"], "new content");
        assert_eq!(history.currentChatIdFlow.value().as_ref(), Some(&active));
        assert_eq!(manager.currentChatIdFlow().unwrap(), Some(active));
    }).await;
}

/// Verifies explicit parents survive creation/list projection without cloning source messages or selection.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn child_chat_creation_preserves_parent_without_cloning_history() {
    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new().run_until(async {
        let storage = register_test_runtime_roots().await;
        let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        hosts.runtimeStorageHost = Some(storage.clone());
        hosts.runtimeSqliteHost = Some(storage);
        hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
        hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let proxy = proxy_with_loaded_packages(hosts).await;
        let holder = proxy.chatRuntimeHolder();
        let mut holder = holder.lock().await;
        let target = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain").unwrap();
        let core = holder.coreForTarget(target).unwrap();
        let parent = core.createNewChat(true, None, None, None, None).await.unwrap();
        core.chatHistoryDelegate.addMessageToChat(
            ChatMessage::new_with_markdown("user".into(), "parent history must stay in its conversation".into()),
            Some(parent.clone()),
        ).await;
        let child = core.createNewChat(false, Some(parent.clone()), Some(parent.clone()), None, None).await.unwrap();
        assert_ne!(child, parent);
        assert_eq!(core.currentChatIdFlow().await.unwrap().value(), Some(parent.clone()));
        let stored = core.chatHistoryDelegate.chatHistoryManager.loadChatHistory(child.clone()).await.unwrap().unwrap();
        assert_eq!(stored.parentChatId, Some(parent.clone()));
        assert!(!stored.messages.iter().any(|message| message.parts.iter().any(|part| part.content == "parent history must stay in its conversation")));
        let summaries = core.chatHistoryListItemsFlow().value();
        assert_eq!(summaries.iter().find(|chat| chat.id == child).unwrap().parentChatId, Some(parent.clone()));
        let before = summaries.len();
        let error = core.createNewChat(false, Some(parent), Some("absent-parent".into()), None, None).await.unwrap_err();
        assert_eq!(error, "Parent chat does not exist: absent-parent");
        assert_eq!(core.chatHistoryListItemsFlow().value().len(), before);
        let empty = core.createNewChat(true, None, None, None, None).await.unwrap();
        let selectedChild = core.createNewChat(true, Some(empty.clone()), Some(empty.clone()), None, None).await.unwrap();
        assert_ne!(selectedChild, empty, "An explicit child cannot reuse its empty source");
        let selected = core.chatHistoryDelegate.chatHistoryManager.loadChatHistory(selectedChild).await.unwrap().unwrap();
        assert_eq!(selected.parentChatId, Some(empty));
    }).await;
}

/// A persisted model choice must not prevent an empty chat from being created after its package is removed.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_creation_survives_removing_its_model_provider_package() {
    use operit_model::FunctionType::FunctionType;
    use operit_model::ModelConfigData::{ApiProviderType, ModelProfile, ProviderProfile};
    use operit_runtime::data::preferences::FunctionalConfigManager::FunctionalConfigManager;
    use operit_runtime::data::preferences::ModelConfigManager::ModelConfigManager;
    use operit_store::ExtensionStore::ExtensionStore;

    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new().run_until(async {
        let storage = register_test_runtime_roots().await;
        let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        hosts.runtimeStorageHost = Some(storage.clone());
        hosts.runtimeSqliteHost = Some(storage.clone());
        hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
        hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
        let proxy = proxy_with_loaded_packages(hosts).await;
        let packages = ExtensionStore::new(storage.clone());
        let package = "com.example.removed-provider";
        let file_name = "provider.toolpkg";
        let root = ExtensionStore::root("package", "device").unwrap();
        operit_host_api::RuntimeStorageHost::writeBytes(&*storage, &format!("{root}/{file_name}"), b"fixture").unwrap();
        packages.registerDevice("package", package, file_name, json!({
            "members": [package], "builtin": false, "enabledNames": [], "disabledNames": [],
            "subpackageStates": {}, "order": 0, "installationId": "0123456789abcdef0123456789abcdef",
        })).await.unwrap();
        let mut profile = ProviderProfile::new(
            "removed-provider".into(), "Removed Provider".into(), ApiProviderType::OTHER, "https://example.test/v1".into(),
        );
        profile.providerTypeId = format!("toolpkg:{package}:chat");
        profile.models.push(ModelProfile::new("removed-model".into()));
        let models = ModelConfigManager::withStorage(storage.clone());
        models.importAllProvidersFromBackupContent(&serde_json::to_string(&[&profile]).unwrap()).await.unwrap();
        let bindings = FunctionalConfigManager::withStorage(storage.clone());
        bindings.setModelForFunction(FunctionType::CHAT, profile.id.clone(), "removed-model".into()).await.unwrap();
        packages.delete("package", package, storage.clone()).await.unwrap();
        assert!(!models.getProviderIds().unwrap().contains(&profile.id));

        let holder = proxy.chatRuntimeHolder();
        let mut holder = holder.lock().await;
        let target = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain").unwrap();
        let core = holder.coreForTarget(target).unwrap();
        let chat = core.createNewChat(true, None, None, None, None).await.unwrap();
        assert_eq!(core.currentChatIdFlow().await.unwrap().value(), Some(chat.clone()));
        assert!(core.chatConfiguration(chat).await.unwrap().participants.is_empty());
    }).await;
}

/// Verifies a generated chat proxy instance resolves to an isolated detached slot.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn generated_proxy_chat_instance_uses_detached_runtime_slot() {
    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new()
        .run_until(async {
            let storage_host = register_test_runtime_roots().await;
            let mut host_manager =
                HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
            host_manager.runtimeStorageHost = Some(storage_host.clone());
            host_manager.runtimeSqliteHost = Some(storage_host);
            host_manager.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
            host_manager.hostJavaScriptRuntimeHost =
                Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
            host_manager.hostRuntimeTaskSchedulerHost =
                Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
            let proxy = proxy_with_loaded_packages(host_manager).await;
            let chat_object_id = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain")
                .expect("chatRuntimeHolderMain object id must be generated");
            let detached_slot_id = "window-slot-a";

            let (main_chat_id, detached_chat_id) = {
                let holder = proxy.chatRuntimeHolder();
                let mut holder = holder.lock().await;
                let main_core = holder
                    .coreForTarget(chat_object_id)
                    .expect("chat runtime holder main core must exist");
                main_core
                    .createNewChat(true, None, None, None, None)
                    .await
                    .expect("test chat creation must succeed");
                let main_chat_id = main_core
                    .currentChatIdFlow()
                    .await
                    .expect("main runtime current chat flow must be available")
                    .value()
                    .expect("main runtime must select its new chat");
                main_core.chatHistoryDelegate.addMessageToChat(
                    ChatMessage::new_with_markdown("user".to_string(), "main".to_string()),
                    Some(main_chat_id.clone()),
                ).await;
                let detached_core = holder
                    .coreForInstanceId(detached_slot_id.to_string())
                    .expect("detached runtime core must exist");
                detached_core
                    .createNewChat(true, None, None, None, None)
                    .await
                    .expect("test chat creation must succeed");
                let detached_chat_id = detached_core
                    .currentChatIdFlow()
                    .await
                    .expect("detached runtime current chat flow must be available")
                    .value()
                    .expect("detached runtime must select its new chat");
                (main_chat_id, detached_chat_id)
            };
            assert_ne!(main_chat_id, detached_chat_id);

            let event = CoreLinkSharedClient::watchSnapshot(
                &proxy,
                CoreWatchRequest::new(
                    "detached-chat-current-id",
                    chat_object_id,
                    "currentChatIdFlow",
                    toCoreValue(json!({ "__core_instance_id": detached_slot_id })).unwrap(),
                ),
            )
            .await
            .expect("detached chat runtime snapshot must succeed");
            let current_chat_id: Option<String> =
                fromCoreValue(event.value).expect("detached chat id must decode");
            assert_eq!(current_chat_id.as_deref(), Some(detached_chat_id.as_str()));

            let response = CoreLinkSharedClient::call(
                &proxy,
                CoreCallRequest::new(
                    "detached-chat-switch",
                    chat_object_id,
                    "switchChatLocal",
                    toCoreValue(json!({
                        "__core_instance_id": detached_slot_id,
                        "chatId": main_chat_id,
                    }))
                    .unwrap(),
                ),
            )
            .await;
            response
                .result
                .expect("detached chat runtime call must succeed");

            let event = CoreLinkSharedClient::watchSnapshot(
                &proxy,
                CoreWatchRequest::new(
                    "detached-chat-switched-id",
                    chat_object_id,
                    "currentChatIdFlow",
                    toCoreValue(json!({ "__core_instance_id": detached_slot_id })).unwrap(),
                ),
            )
            .await
            .expect("detached chat runtime snapshot after call must succeed");
            let current_chat_id: Option<String> =
                fromCoreValue(event.value).expect("detached chat id after call must decode");
            assert_eq!(current_chat_id.as_deref(), Some(main_chat_id.as_str()));
        })
        .await;
}

/// Verifies a live local chat Flow can expose a newly inserted embedded message stream.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_chat_messages_flow_update_opens_embedded_stream() {
    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new()
        .run_until(async {
            let storage_host = register_test_runtime_roots().await;
            let mut host_manager =
                HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
            host_manager.runtimeStorageHost = Some(storage_host.clone());
            host_manager.runtimeSqliteHost = Some(storage_host);
            host_manager.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
            host_manager.hostJavaScriptRuntimeHost =
                Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
            host_manager.hostRuntimeTaskSchedulerHost =
                Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
            let proxy = proxy_with_loaded_packages(host_manager).await;
            let chat_object_id = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain")
                .expect("chatRuntimeHolderMain object id must be generated");
            let chat_id = {
                let holder = proxy.chatRuntimeHolder();
                let mut holder = holder.lock().await;
                let core = holder
                    .coreForTarget(chat_object_id)
                    .expect("chat runtime holder main core must exist");
                core.createNewChat(true, None, None, None, None)
                    .await
                    .expect("test chat creation must succeed");
                core.chatHistoryDelegate
                    .currentChatIdFlow()
                    .value()
                    .expect("test chat must become current")
            };
            let mut messages_stream = CoreLinkSharedClient::watch(
                &proxy,
                CoreWatchRequest::new(
                    "proxy-local-live-chat-messages-flow",
                    chat_object_id,
                    "chatMessagesFlow",
                    toCoreValue(json!({ "chatId": chat_id.clone() })).unwrap(),
                ),
            )
            .await
            .expect("local proxy chatMessagesFlow watch must open");
            let initial_event = receive_proxy_test_event(&mut messages_stream).await;
            let mut message_value = CoreValue::Null;
            let initial_messages = apply_chat_message_event(&mut message_value, initial_event);
            assert!(initial_messages.is_empty());

            let stream_id = "proxy-local-live-chat-message-stream";
            let source = proxy_test_markdown_stream_source(
                chat_id.clone(),
                "hello from local live Flow".to_string(),
            );
            let mut message = ChatMessage::new("ai".to_string());
            message.contentStream =
                Some(CoreStream::fromSourceWithId(stream_id.to_string(), source));
            {
                let holder = proxy.chatRuntimeHolder();
                let mut holder = holder.lock().await;
                let core = holder
                    .coreForTarget(chat_object_id)
                    .expect("chat runtime holder main core must exist");
                core.chatHistoryDelegate
                    .addMessageToChat(message, Some(chat_id.clone())).await;
            }

            let updated_event = receive_proxy_test_event(&mut messages_stream).await;
            let updated_messages = apply_chat_message_event(&mut message_value, updated_event);
            let stream = updated_messages
                .iter()
                .find_map(|message| message.contentStream.clone())
                .expect("updated local message must carry a content stream");
            let mut content_stream = CoreLinkSharedClient::watch(
                &proxy,
                CoreWatchRequest::new(
                    "proxy-local-live-chat-content-stream",
                    CORE_STREAM_TARGET,
                    "openCoreStream",
                    stream.descriptor.args.clone(),
                ),
            )
            .await
            .expect("updated local embedded content stream must open");
            let chunk = receive_proxy_test_event(&mut content_stream).await;
            let event: MarkdownStreamEvent =
                fromCoreValue(chunk.value).expect("local Markdown event must decode");
            assert_eq!(event.eventType, "chunk");
            assert_eq!(event.value, Some("hello from local live Flow".to_string()));

            let mut completed_message = updated_messages
                .first()
                .expect("first local message must exist")
                .clone();
            completed_message.contentStream = None;
            {
                let holder = proxy.chatRuntimeHolder();
                let mut holder = holder.lock().await;
                let core = holder
                    .coreForTarget(chat_object_id)
                    .expect("chat runtime holder main core must exist");
                core.chatHistoryDelegate
                    .addMessageToChat(completed_message, Some(chat_id.clone())).await;
            }
            let completed_event = receive_proxy_test_event(&mut messages_stream).await;
            let completed_messages = apply_chat_message_event(&mut message_value, completed_event);
            assert!(completed_messages
                .iter()
                .all(|message| message.contentStream.is_none()));

            let second_stream_id = "proxy-local-live-chat-message-stream-second";
            let second_source = proxy_test_markdown_stream_source(
                chat_id.clone(),
                "hello from second local live Flow".to_string(),
            );
            let mut second_message = ChatMessage::new("ai".to_string());
            second_message.contentStream = Some(CoreStream::fromSourceWithId(
                second_stream_id.to_string(),
                second_source,
            ));
            {
                let holder = proxy.chatRuntimeHolder();
                let mut holder = holder.lock().await;
                let core = holder
                    .coreForTarget(chat_object_id)
                    .expect("chat runtime holder main core must exist");
                core.chatHistoryDelegate
                    .addMessageToChat(second_message, Some(chat_id.clone())).await;
            }
            let second_event = receive_proxy_test_event(&mut messages_stream).await;
            let second_messages = apply_chat_message_event(&mut message_value, second_event);
            let second_stream = second_messages
                .iter()
                .find_map(|message| message.contentStream.clone())
                .expect("second local message must carry a content stream");
            let mut second_content_stream = CoreLinkSharedClient::watch(
                &proxy,
                CoreWatchRequest::new(
                    "proxy-local-live-chat-content-stream-second",
                    CORE_STREAM_TARGET,
                    "openCoreStream",
                    second_stream.descriptor.args.clone(),
                ),
            )
            .await
            .expect("second local embedded content stream must open");
            let second_chunk = receive_proxy_test_event(&mut second_content_stream).await;
            let second_event: MarkdownStreamEvent =
                fromCoreValue(second_chunk.value).expect("second Markdown event must decode");
            assert_eq!(second_event.eventType, "chunk");
            assert_eq!(
                second_event.value,
                Some("hello from second local live Flow".to_string())
            );
        })
        .await;
}

/// Verifies live chat Flow stream sources stay attached during an outer async call capture.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn local_chat_messages_flow_update_inside_async_capture_opens_embedded_stream_immediately() {
    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new()
        .run_until(async {
            let storage_host = register_test_runtime_roots().await;
            let mut host_manager =
                HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
            host_manager.runtimeStorageHost = Some(storage_host.clone());
            host_manager.runtimeSqliteHost = Some(storage_host);
            host_manager.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
            host_manager.hostJavaScriptRuntimeHost =
                Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
            host_manager.hostRuntimeTaskSchedulerHost =
                Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
            let proxy = proxy_with_loaded_packages(host_manager).await;
            let chat_object_id = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain")
                .expect("chatRuntimeHolderMain object id must be generated");
            let chat_id = {
                let holder = proxy.chatRuntimeHolder();
                let mut holder = holder.lock().await;
                let core = holder
                    .coreForTarget(chat_object_id)
                    .expect("chat runtime holder main core must exist");
                core.createNewChat(true, None, None, None, None)
                    .await
                    .expect("test chat creation must succeed");
                core.chatHistoryDelegate
                    .currentChatIdFlow()
                    .value()
                    .expect("test chat must become current")
            };
            let mut messages_stream = CoreLinkSharedClient::watch(
                &proxy,
                CoreWatchRequest::new(
                    "proxy-local-live-chat-messages-flow-nested-capture",
                    chat_object_id,
                    "chatMessagesFlow",
                    toCoreValue(json!({ "chatId": chat_id.clone() })).unwrap(),
                ),
            )
            .await
            .expect("local proxy chatMessagesFlow watch must open");
            let initial_event = receive_proxy_test_event(&mut messages_stream).await;
            let initial_messages: Vec<ChatMessage> = fromCoreValue(initial_event.value)
                .expect("initial local chat messages must decode");
            assert!(initial_messages.is_empty());

            let stream_id = "proxy-local-live-chat-message-stream-nested-capture";
            let source = proxy_test_markdown_stream_source(
                chat_id.clone(),
                "hello while outer capture is active".to_string(),
            );
            let mut message = ChatMessage::new("ai".to_string());
            message.contentStream =
                Some(CoreStream::fromSourceWithId(stream_id.to_string(), source));

            let ((), outer_attachments) = operit_link::withCoreStreamCapture(async {
                {
                    let holder = proxy.chatRuntimeHolder();
                    let mut holder = holder.lock().await;
                    let core = holder
                        .coreForTarget(chat_object_id)
                        .expect("chat runtime holder main core must exist");
                    core.chatHistoryDelegate
                        .addMessageToChat(message, Some(chat_id.clone())).await;
                }

                let updated_event = receive_proxy_test_event(&mut messages_stream).await;
                let updated_messages: Vec<ChatMessage> = fromCoreValue(updated_event.value)
                    .expect("updated local chat messages must decode");
                let stream = updated_messages
                    .iter()
                    .find_map(|message| message.contentStream.clone())
                    .expect("updated local message must carry a content stream");
                let mut content_stream = CoreLinkSharedClient::watch(
                    &proxy,
                    CoreWatchRequest::new(
                        "proxy-local-live-chat-content-stream-nested-capture",
                        CORE_STREAM_TARGET,
                        "openCoreStream",
                        stream.descriptor.args.clone(),
                    ),
                )
                .await
                .expect("embedded content stream must open before outer capture is adopted");
                let chunk = receive_proxy_test_event(&mut content_stream).await;
                let event: MarkdownStreamEvent =
                    fromCoreValue(chunk.value).expect("Markdown event must decode");
                assert_eq!(event.eventType, "chunk");
                assert_eq!(
                    event.value,
                    Some("hello while outer capture is active".to_string())
                );
            })
            .await;

            assert_eq!(outer_attachments.len(), 1);
        })
        .await;
}

/// Verifies concurrent Application child calls use the same shared services.
#[tokio::test(flavor = "multi_thread", worker_threads = 4)]
async fn shared_core_handles_concurrent_application_child_access() {
    let _testGuard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    tokio::task::LocalSet::new()
        .run_until(async {
            let storage_host = register_test_runtime_roots().await;
            let mut host_manager =
                HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
            host_manager.runtimeStorageHost = Some(storage_host.clone());
            host_manager.runtimeSqliteHost = Some(storage_host);
            host_manager.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
            host_manager.hostJavaScriptRuntimeHost =
                Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
            host_manager.hostRuntimeTaskSchedulerHost =
                Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
            let proxy = Arc::new(LocalCoreProxy::new(OperitApplication::newWithContext(
                host_manager,
            ).await));
            let package_manager_id =
                LocalCoreProxy::generatedTargetForSchema("application.packageManager")
                    .expect("package manager object id must be generated");
            let barrier = Arc::new(tokio::sync::Barrier::new(16));
            let mut calls = Vec::with_capacity(16);

            for index in 0..16 {
                let call_proxy = proxy.clone();
                let call_barrier = barrier.clone();
                calls.push(tokio::task::spawn_local(async move {
                    call_barrier.wait().await;
                    let (method_name, args) = if index % 2 == 0 {
                        (
                            "getToolPkgUiRoutes",
                            json!({"runtime": "compose_dsl", "useEnglish": false}),
                        )
                    } else {
                        ("getToolPkgNavigationEntries", json!({"useEnglish": false}))
                    };
                    CoreLinkSharedClient::call(
                        call_proxy.as_ref(),
                        CoreCallRequest::new(
                            format!("application-child-{index}"),
                            package_manager_id,
                            method_name,
                            toCoreValue(args).unwrap(),
                        ),
                    )
                    .await
                }));
            }

            for call in calls {
                let response = call.await.expect("application child call must not panic");
                assert!(
                    response.result.is_ok(),
                    "application child call failed: {response:?}"
                );
            }
        })
        .await;
}

/// A generated command call waits for startup without retaining either manager or application locks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owned_package_call_releases_locks_while_registry_is_loading() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let storage_host = register_test_runtime_roots().await;
    let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
    hosts.runtimeStorageHost = Some(storage_host.clone());
    hosts.runtimeSqliteHost = Some(storage_host);
    hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
    hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    let application = OperitApplication::newWithContext(hosts).await;
    let manager = application.packageManager();
    let readiness = manager.load_full().packageRegistryReadiness();
    assert!(readiness.claim_initial_load().unwrap());
    let proxy = LocalCoreProxy::new(application);
    let target = LocalCoreProxy::generatedTargetForSchema("application.packageManager").unwrap();
    let request = CoreCallRequest::new("owned-command", target, "executeToolPkgCoreCommand",
        toCoreValue(json!({"commandName": "test-command", "args": [], "jsonMode": false})).unwrap());
    let mut pending = Box::pin(CoreLinkSharedClient::call(&proxy, request));
    std::future::poll_fn(|context| {
        assert!(std::future::Future::poll(pending.as_mut(), context).is_pending());
        std::task::Poll::Ready(())
    }).await;
    assert!(futures_util::FutureExt::now_or_never(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&manager, |_| ())).is_some(), "startup must be able to acquire the canonical manager");
    let unrelated = CoreLinkSharedClient::call(&proxy, CoreCallRequest::new(
        "owned-unrelated", target, "getToolPkgUiRoutes",
        toCoreValue(json!({"runtime": "compose_dsl", "useEnglish": false})).unwrap()));
    let response = tokio::time::timeout(Duration::from_secs(2), unrelated).await.unwrap();
    assert!(response.result.is_ok(), "another application child call must remain available");
    readiness.fail("original startup error".into());
    let response = tokio::time::timeout(Duration::from_secs(2), pending).await.unwrap();
    assert_eq!(response.result.unwrap_err().message, "original startup error");
}

/// A Core command waiting on startup must not prevent unrelated application child access.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn owned_core_command_releases_application_while_registry_is_loading() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let storage_host = register_test_runtime_roots().await;
    let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
    hosts.runtimeStorageHost = Some(storage_host.clone());
    hosts.runtimeSqliteHost = Some(storage_host);
    hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
    hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    ui_resource_tests::configure_package_hosts(&mut hosts);
    let application = OperitApplication::newWithContext(hosts).await;
    let readiness = application.packageManager().load_full().packageRegistryReadiness();
    assert!(readiness.claim_initial_load().unwrap());
    let proxy = LocalCoreProxy::new(application);
    let app_target = LocalCoreProxy::generatedTargetForSchema("application").unwrap();
    let request = CoreCallRequest::new("owned-core-command", app_target, "runCoreCommand",
        toCoreValue(json!({"args": ["--json"]})).unwrap());
    let mut pending = Box::pin(CoreLinkSharedClient::call(&proxy, request));
    assert!(tokio::time::timeout(Duration::from_millis(100), &mut pending).await.is_err());
    let scheduler = operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost();
    let stream_request = CoreWatchRequest::new("owned-command-stream", app_target,
        "runCoreCommandStream", toCoreValue(json!({"args": ["--json"]})).unwrap());
    let mut command_stream = tokio::select! {
        stream = CoreLinkSharedClient::watch(&proxy, stream_request) => stream.unwrap(),
        _ = scheduler.waitForHostRuntimeDelay(2000) => panic!("opening a command stream must not await registry readiness"),
    };
    let unrelated = CoreLinkSharedClient::call(&proxy, CoreCallRequest::new(
        "owned-core-unrelated", app_target, "coreVersion", toCoreValue(json!({})).unwrap()));
    let response = tokio::time::timeout(Duration::from_secs(2), unrelated).await;
    readiness.fail("core command startup error".into());
    let command = tokio::time::timeout(Duration::from_secs(2), pending).await.unwrap();
    assert!(response.expect("Core command must release the application lock").result.is_ok());
    assert_eq!(command.result.unwrap_err().message, "core command startup error");
    let event = tokio::select! {
        event = command_stream.recv() => event.expect("a failed command must publish a terminal event"),
        _ = scheduler.waitForHostRuntimeDelay(2000) => panic!("command stream must retain the startup failure"),
    };
    assert_eq!(event.kind, CoreEventKind::Completed);
    assert_eq!(fromCoreValue::<operit_command_core::progress::CoreCommandEvent>(event.value).unwrap(),
        operit_command_core::progress::CoreCommandEvent::Failed { error: "core command startup error".into() });
    assert!(command_stream.recv().await.is_none());
    for method in ["getExtensionCatalogSnapshot", "checkExtensionCatalogUpdates"] {
        let response = tokio::time::timeout(Duration::from_secs(2), CoreLinkSharedClient::call(
            &proxy, CoreCallRequest::new(method, app_target, method, toCoreValue(json!({})).unwrap()),
        )).await.expect("catalog I/O must complete through its detached host task");
        assert!(response.result.is_ok(), "{method}: {response:?}");
    }
}

/// Covers the local-proxy to annotation-route boundary used by Flutter chat pages.
mod annotated_route_tests {
    use super::*;
    use operit_link::{CoreCallResponse, CoreLinkError, CoreRouteRuntime, CORE_INTERNAL_TARGET};
    use std::future::Future;
    use std::pin::Pin;
    use std::sync::atomic::{AtomicUsize, Ordering};

    /// Validates requests against the production Space route catalog.
    #[derive(Default)]
    struct AnnotatedRouteRuntime {
        closed_watches: Arc<AtomicUsize>,
    }

    impl CoreRouteRuntime for AnnotatedRouteRuntime {
        /// Selects the annotated methods exercised by this regression test.
        fn shouldRoute(&self, method: &str, _args: &CoreValue) -> Result<bool, CoreLinkError> {
            Ok(matches!(
                method,
                "cancelMessage" | "chatMessagesFlow" | "chatStateFlow"
            ))
        }

        /// Checks the routed call address and returns its arguments unchanged.
        fn call(
            &self,
            request: CoreCallRequest,
        ) -> Pin<Box<dyn Future<Output = CoreCallResponse>>> {
            Box::pin(async move {
                let route = operit_node_runtime::generated_space_call_route(&request)
                    .expect("proxy calls must use the annotation route namespace");
                assert_eq!(request.target, CORE_INTERNAL_TARGET);
                assert_eq!(route.bindingKey(&request.args).unwrap(), "proxy-route-chat");
                CoreCallResponse::ok(request.requestId, request.args)
            })
        }

        /// Checks the routed watch address and records when its consumer closes it.
        fn watch(
            &self,
            request: CoreWatchRequest,
        ) -> Pin<Box<dyn Future<Output = Result<CoreEventStream, CoreLinkError>>>> {
            let closed_watches = self.closed_watches.clone();
            Box::pin(async move {
                if request.target == CORE_STREAM_TARGET {
                    let args = operit_rslink_runtime::object_args(request.args.clone())?;
                    assert_eq!(
                        args.get(operit_link::CORE_ROUTE_STREAM_SOURCE_METHOD_ARGUMENT),
                        Some(&CoreValue::String("chatMessagesFlow".into()))
                    );
                    assert_eq!(args.get(operit_link::CORE_ROUTE_STREAM_SOURCE_ARGS_ARGUMENT).unwrap().clone(), toCoreValue(json!({"chatId":"proxy-route-chat", "__core_instance_id":"detached-route-slot"})).unwrap());
                    let (sender, stream) = CoreEventStream::channel();
                    sender
                        .send(CoreEvent {
                            requestId: Some(request.requestId),
                            target: request.target.clone(),
                            propertyName: request.propertyName,
                            kind: CoreEventKind::Changed,
                            value: CoreValue::String("remote content".into()),
                        })
                        .unwrap();
                    return Ok(stream);
                }
                let route = operit_node_runtime::generated_space_watch_route(&request)
                    .expect("proxy watches must use the annotation route namespace");
                assert_eq!(request.target, CORE_INTERNAL_TARGET);
                assert_eq!(route.bindingKey(&request.args).unwrap(), "proxy-route-chat");
                let (sender, stream) = CoreEventStream::channel();
                sender
                    .send(CoreEvent {
                        requestId: Some(request.requestId),
                        target: request.target.clone(),
                        propertyName: request.propertyName,
                        kind: CoreEventKind::Snapshot,
                        value: {
                            let mut message = ChatMessage::new("ai".into());
                            message.contentStream = Some(CoreStream::fromSourceWithId(
                                "remote-stream".into(),
                                Arc::new(CoreStreamSource::new(|_| {
                                    panic!("remote source must be reopened through routing")
                                })),
                            ));
                            toCoreValue(vec![message]).unwrap()
                        },
                    })
                    .expect("new watch must accept its snapshot");
                Ok(stream.withOnClose(move || {
                    drop(sender);
                    closed_watches.fetch_add(1, Ordering::SeqCst);
                }))
            })
        }
    }

    /// Restores the global route registration even when an assertion panics.
    struct RouteRuntimeScope(Option<Arc<dyn CoreRouteRuntime>>);

    impl RouteRuntimeScope {
        /// Installs the test runtime and saves the exact previous registration.
        fn new(runtime: Arc<dyn CoreRouteRuntime>) -> Self {
            let previous = operit_link::coreRouteRuntime();
            operit_link::installCoreRouteRuntime(runtime);
            Self(previous)
        }
    }

    impl Drop for RouteRuntimeScope {
        /// Restores the registration owned by the surrounding test environment.
        fn drop(&mut self) {
            match self.0.take() {
                Some(runtime) => operit_link::installCoreRouteRuntime(runtime),
                None => operit_link::clearCoreRouteRuntime(),
            }
        }
    }

    /// Opens a wire-only content descriptor through the receiving proxy's registered source.
    async fn assert_remote_content_opens(proxy: &LocalCoreProxy, value: CoreValue) {
        let messages: Vec<ChatMessage> = fromCoreValue(value).unwrap();
        let descriptor = &messages[0].contentStream.as_ref().unwrap().descriptor;
        let mut content = CoreLinkSharedClient::watch(
            proxy,
            CoreWatchRequest::new(
                "remote-content-probe",
                &descriptor.target,
                &descriptor.propertyName,
                descriptor.args.clone(),
            ),
        )
        .await
        .expect("remote source must be registered before the message is visible");
        assert_eq!(
            receive_proxy_test_event(&mut content).await.value,
            CoreValue::String("remote content".into())
        );
    }

    /// Verifies calls, snapshots, and reopened chat watches register embedded sources.
    #[tokio::test(flavor = "multi_thread", worker_threads = 2)]
    async fn generated_proxy_routes_chat_watches_after_reopening() {
        let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
        tokio::task::LocalSet::new()
            .run_until(async {
                let storage_host = register_test_runtime_roots().await;
                let mut host_manager =
                    HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
                host_manager.runtimeStorageHost = Some(storage_host.clone());
                host_manager.runtimeSqliteHost = Some(storage_host);
                host_manager.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
                host_manager.hostJavaScriptRuntimeHost =
                    Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
                host_manager.hostRuntimeTaskSchedulerHost =
                    Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
                let proxy = LocalCoreProxy::new(OperitApplication::newWithContext(host_manager).await);
                let object_id = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain")
                    .expect("chat proxy object must be registered");
                assert_ne!(object_id, CORE_INTERNAL_TARGET);
                let runtime = Arc::new(AnnotatedRouteRuntime::default());
                let _route_scope = RouteRuntimeScope::new(runtime.clone());
                let args = toCoreValue(json!({
                    "chatId": "proxy-route-chat", "__core_instance_id": "detached-route-slot"
                }))
                .unwrap();

                for generation in 0..3 {
                    let mut streams = Vec::new();
                    for property in ["chatMessagesFlow"] {
                        let request = CoreWatchRequest::new(
                            format!("proxy-route-{generation}-{property}"),
                            object_id,
                            property,
                            args.clone(),
                        );
                        let mut stream = CoreLinkSharedClient::watch(&proxy, request.clone())
                            .await
                            .expect("routed chat watch must open");
                        let event = receive_proxy_test_event(&mut stream).await;
                        assert_eq!(event.requestId, Some(request.requestId));
                        assert_eq!(event.propertyName, property);
                        assert_eq!(event.kind, CoreEventKind::Snapshot);
                        assert_remote_content_opens(&proxy, event.value).await;
                        streams.push(stream);
                    }
                    drop(streams);
                    tokio::time::timeout(Duration::from_secs(2), async {
                        while runtime.closed_watches.load(Ordering::SeqCst) != generation + 1 {
                            tokio::task::yield_now().await;
                        }
                    })
                    .await
                    .expect("dropping proxy watch must close the upstream watch");
                    assert_eq!(
                        runtime.closed_watches.load(Ordering::SeqCst),
                        generation + 1
                    );
                }

                for property in ["chatMessagesFlow"] {
                    let request = CoreWatchRequest::new(
                        format!("proxy-snapshot-{property}"),
                        object_id,
                        property,
                        args.clone(),
                    );
                    let event = CoreLinkSharedClient::watchSnapshot(&proxy, request.clone())
                        .await
                        .expect("routed chat snapshot must resolve");
                    assert_eq!(event.requestId, Some(request.requestId));
                    assert_eq!(event.propertyName, property);
                    assert_remote_content_opens(&proxy, event.value).await;
                }
                assert_eq!(runtime.closed_watches.load(Ordering::SeqCst), 4);

                let request = CoreCallRequest::new(
                    "proxy-routed-call",
                    object_id,
                    "cancelMessage",
                    args.clone(),
                );
                let response = CoreLinkSharedClient::call(&proxy, request.clone()).await;
                assert_eq!(response.requestId, request.requestId);
                assert_eq!(response.result.expect("annotated call must resolve"), args);
            })
            .await;
    }
}

#[path = "support/ui_resource_tests.rs"]
mod ui_resource_tests;

#[path = "support/failed_package_tests.rs"]
mod failed_package_tests;

#[path = "support/chat_compaction_tests.rs"]
mod chat_compaction_tests;

#[path = "support/relative_terminal_tests.rs"]
mod relative_terminal_tests;

#[path = "support/market_update_tests.rs"]
mod market_update_tests;

#[path = "support/font_storage_stream_tests.rs"]
mod font_storage_stream_tests;
