use std::sync::{Arc, Mutex};
use std::time::{SystemTime, UNIX_EPOCH};

use operit_host_api::HostManager::HostManager;
use operit_host_api::RuntimeStorageHost;
use operit_host_native_common::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost, NativeRuntimeStorageHost, NativeHttpHost,
    PosixFileSystemHost,
};
use operit_link::{fromCoreValue, toCoreValue, CoreCallRequest, CoreLinkSharedClient};
use operit_proxy_local::LocalCoreProxy;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::services::WorkspaceService::WorkspaceFileEntry;
use operit_tools::runtime_support::{CoreNodeToolRuntime, RuntimeCoreNodeRouteState, RuntimeCoreNodeStatus};
use operit_tools::tools::DeviceTools::{DeviceToolRuntime, result_to_js, tool_from_request};
use operit_tools::tools::defaultTool::standard::StandardFileSystemTools::StandardFileSystemTools;
use operit_plugin_sdk::javascript::{JsExecutionCompletion, JsToolCallRequest, JsToolCallResult};
use serde_json::json;

/// Checks the native file handed to the desktop clipboard without replacing user data.
struct TestClipboard(std::path::PathBuf);
impl operit_host_api::ClipboardHost for TestClipboard {
    /// File actions must not write plain text.
    fn setClipboardText(&self, _: &str) -> operit_host_api::HostOperationFuture<'_, String> {
        panic!("unexpected text write")
    }

    /// Confirms the resolved source and move request.
    fn setClipboardFilePath(&self, path: String, cut: bool) -> operit_host_api::HostOperationFuture<'_, i64> {
        assert_eq!(std::path::Path::new(&path), self.0.as_path());
        assert!(cut);
        Box::pin(std::future::ready(Ok(42)))
    }
}

/// Supplies mutable reachability through the production node-routing interface.
struct RouteState(Mutex<RuntimeCoreNodeRouteState>);
impl CoreNodeToolRuntime for RouteState {
    /// Returns the same device-space snapshot to workspace and ordinary file calls.
    fn coreNodeRouteState(&self) -> Result<RuntimeCoreNodeRouteState, String> {
        Ok(self.0.lock().unwrap().clone())
    }
}

/// Replaces only network transport; file operations run on a separate real VFS.
struct RemoteFiles {
    tools: StandardFileSystemTools,
    requests: Arc<Mutex<Vec<JsToolCallRequest>>>,
}
impl DeviceToolRuntime for RemoteFiles {
    /// Executes target-local paths after the existing file router selects the owner.
    fn dispatch(&self, request: JsToolCallRequest) -> JsExecutionCompletion<JsToolCallResult> {
        assert_eq!(request.device.as_ref().unwrap().node_id, "core-remote");
        self.requests.lock().unwrap().push(request.clone());
        let tools = self.tools.clone();
        Box::pin(async move {
            let tool = tool_from_request(&request);
            let result = match tool.name.as_str() {
                "list_files" => tools.listFiles(&tool).await,
                "file_exists" => tools.fileExists(&tool).await,
                "file_info" => tools.fileInfo(&tool).await,
                "read_file_binary" => tools.dispatchBinaryRead(&tool).await,
                "write_file_binary" => tools.writeFileBinary(&tool).await,
                "copy_file" => tools.copyFile(&tool).await,
                "move_file" => tools.moveFile(&tool).await,
                "delete_file" => tools.deleteFile(&tool).await,
                "__fs_transfer_begin" => tools.fsTransferBegin(&tool),
                "__fs_transfer_chunk" => tools.fsTransferChunk(&tool),
                "__fs_transfer_commit" => tools.fsTransferCommit(&tool),
                "__fs_read_chunk" => tools.fsReadChunk(&tool),
                "open_file" => operit_tools::ConversationMarkupManager::ToolResult {
                    toolName: tool.name.clone(), success: true, error: None,
                    result: operit_tools::tools::ToolResultDataClasses::ToolResultData::FileOperationData(
                        operit_tools::tools::ToolResultDataClasses::FileOperationData {
                            operation: "open".into(), successful: true, details: "test opener".into(),
                            path: tool.parameters.iter().find(|parameter| parameter.name == "path").unwrap().value.clone(),
                        },
                    ),
                },
                other => panic!("unexpected remote file operation: {other}"),
            };
            result_to_js(result)
        })
    }
}

/// Describes an executable test device without coupling it to chat bindings.
fn device(node: &str) -> RuntimeCoreNodeStatus {
    RuntimeCoreNodeStatus {
        nodeId: node.into(), displayName: node.into(), userName: String::new(),
        platform: "test".into(), model: "test".into(), reachable: true, canExecute: true,
        relayHops: None, relayPath: None,
    }
}

/// Releases application-owned database handles before the parent removes test storage.
#[test]
fn workspace_file_actions_use_the_generated_bridge_and_preserve_existing_data() {
    let root = std::env::temp_dir().join(format!("operit-file-actions-{}-{}", std::process::id(),
        SystemTime::now().duration_since(UNIX_EPOCH).unwrap().as_nanos()));
    let output = std::process::Command::new(std::env::current_exe().unwrap())
        .args(["--exact", "workspace_file_actions_worker", "--ignored", "--nocapture"])
        // The debug proxy and application share the LocalSet stack, as in workspace_binding_test.
        .env("RUST_MIN_STACK", (32 * 1024 * 1024).to_string())
        .env("OPERIT_WORKSPACE_FILE_ACTIONS_ROOT", &root).output().unwrap();
    assert!(output.status.success(), "workspace worker failed:\n{}\n{}",
        String::from_utf8_lossy(&output.stdout), String::from_utf8_lossy(&output.stderr));
    let resolved = root.canonicalize().unwrap();
    assert_eq!(resolved.parent(), Some(std::env::temp_dir().canonicalize().unwrap().as_path()));
    std::fs::remove_dir_all(resolved).unwrap();
}

/// Runs generated workspace calls and two real filesystems in an isolated application process.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
#[ignore = "Executed by the parent with an isolated storage directory"]
async fn workspace_file_actions_worker() {
    let root = std::path::PathBuf::from(std::env::var_os("OPERIT_WORKSPACE_FILE_ACTIONS_ROOT").unwrap());
    tokio::task::LocalSet::new().run_until(workspace_file_actions(root)).await;
}

/// Allocates the scenario separately so its construction frame ends before LocalSet polls it.
fn workspace_file_actions(root: std::path::PathBuf) -> std::pin::Pin<Box<dyn std::future::Future<Output = ()>>> {
    Box::pin(async move {
        let runtime_root = root.join("runtime");
        let workspace_root = root.join("workspaces");
        let project = workspace_root.join("project");
        std::fs::create_dir_all(&runtime_root).unwrap();
        std::fs::create_dir_all(project.join("src/nested")).unwrap();
        std::fs::write(project.join("src/nested/data.bin"), [0, 255, 1, 128]).unwrap();
        std::fs::write(project.join("report.txt"), "original").unwrap();
        std::fs::write(project.join("existing.txt"), "keep me").unwrap();
        let storage = Arc::new(NativeRuntimeStorageHost::new(runtime_root.clone(), workspace_root));
        let local_node = operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(storage.clone())
            .initialize().await.unwrap().nodeId;
        let context = HostManager {
            clipboardHost: Some(Arc::new(TestClipboard(project.join("report.txt")))),
            httpHost: Some(Arc::new(NativeHttpHost::new())),
            fileSystemHost: Some(Arc::new(PosixFileSystemHost::new())),
            runtimeStorageHost: Some(storage.clone()),
            runtimeSqliteHost: Some(storage.clone()),
            hostJavaScriptRuntimeHost: Some(Arc::new(NativeHostJavaScriptRuntimeHost::new())),
            hostRuntimeTaskSchedulerHost: Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new())),
            ..HostManager::default()
        };
        // Observe the same VFS used by file tools before any application route is installed.
        let files = context.vfs().unwrap();
        let observer = operit_runtime::services::WorkspaceService::WorkspaceFileObserver::getInstance(&context);
        let file_events = observer.fileChangesFlow("/operitapp/workspaces/project".into(), None);
        assert_eq!(file_events.value().revision, 0);
        files.writeFile("/operitapp/workspaces/project/watched.txt", "changed", false).unwrap();
        assert_eq!(file_events.value().revision, 1);
        files.writeFile("/operitapp/data/unrelated.txt", "unrelated", false).unwrap();
        assert_eq!(file_events.value().revision, 1);
        files.deleteFile("/operitapp/workspaces/project/watched.txt", false).unwrap();
        assert_eq!(file_events.value().revision, 2);
        assert!(file_events.value().error.is_none());
        drop(file_events);
        let application = OperitApplication::newWithContext(context.clone()).await;
        let handler = application.aiToolHandler();
        let proxy = LocalCoreProxy::new(application);
        let routes = Arc::new(RouteState(Mutex::new(RuntimeCoreNodeRouteState {
            currentNodeId: local_node.clone(), nodes: vec![device(&local_node), device("core-remote"), device("core-chat")],
        })));
        proxy.bindCoreNodeToolRuntime(routes.clone()).unwrap();
        let chat_target = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain").unwrap();
        let service = LocalCoreProxy::generatedTargetForSchema("application.workspaceService").unwrap();
        let chat_id = {
            let holder = proxy.chatRuntimeHolder();
            let mut holder = holder.lock().await;
            let core = holder.coreForTarget(chat_target).unwrap();
            let manager = &core.chatHistoryDelegate.chatHistoryManager;
            let draft = manager.newChatDraft("File actions".into(), Default::default(), None, None).await.unwrap();
            let chat = manager.commitChatDraft(draft, None).await.unwrap();
            core.chatHistoryDelegate.currentChatIdFlow.set_value(Some(chat.id.clone()));
            chat.id
        };
        macro_rules! mutate {
            ($operation:expr, $path:expr, $destination:expr) => {
                CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("file-action", service,
                    "mutateWorkspaceFile", toCoreValue(json!({"chatId": chat_id,
                        "operation": $operation, "relativePath": $path,
                        "destinationPath": $destination})).unwrap())).await.result
            };
        }
        // The same generated route used when Flutter opens a chat must activate
        // small received files in Core, while a plain estimate stays read-only.
        let sync_root = operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
        let source_storage = Arc::new(NativeRuntimeStorageHost::new(
            root.join("sync-source/runtime"), root.join("sync-source/workspaces")));
        let source_sync = operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(
            source_storage.clone(), sync_root);
        let target_sync = operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(
            storage.clone(), sync_root);
        // Workspace management must persist discovery before removing an entire directory.
        let removed_file = "workspaces/unbound-sync/nested/report.txt";
        storage.writeBytes(removed_file, b"delete with workspace").unwrap();
        target_sync.inventory().await.scan().await.unwrap();
        let removed_count: i32 = fromCoreValue(CoreLinkSharedClient::call(&proxy,
            CoreCallRequest::new("delete-unbound", service, "deleteUnboundWorkspaces",
                toCoreValue(json!({"workspaceNames": ["unbound-sync"]})).unwrap()))
            .await.result.unwrap()).unwrap();
        assert_eq!(removed_count, 1);
        assert!(!storage.exists("workspaces/unbound-sync").unwrap());
        let dirty: Vec<String> = serde_json::from_slice(&storage.readBytes(
            &format!("{sync_root}/workspace_dirty.json")).unwrap()).unwrap();
        assert!(dirty.iter().any(|scope| scope == "workspaces/unbound-sync"));
        target_sync.inventory().await.scan().await.unwrap();
        let tombstones = operit_store::SyncOperationStore::SyncOperationStore::new(storage.clone(), sync_root)
            .operationsSince(&operit_store::SyncOperationStore::SyncClock::empty(),
                &[operit_store::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN.into()], 1000).await.unwrap();
        assert!(tombstones.iter().any(|operation| operation.entityId == removed_file && operation.operation == "delete"));
        let attachment = format!("runtime/data/chat_attachments/{chat_id}/received.txt");
        source_storage.writeBytes(&attachment, b"synced attachment").unwrap();
        source_sync.inventory().await.scan().await.unwrap();
        let operations = operit_store::SyncOperationStore::SyncOperationStore::new(source_storage.clone(), sync_root)
            .operationsSince(&operit_store::SyncOperationStore::SyncClock::empty(),
                &[operit_store::RuntimeFileSyncStore::RUNTIME_FILE_SYNC_DOMAIN.into()], 100).await.unwrap();
        for operation in operations {
            target_sync.inventory().await.applyOperation(&operation, false).await.unwrap();
        }
        let estimate: operit_store::WorkspaceFileSyncStore::WorkspaceDownloadSummary = fromCoreValue(
            CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("estimate-download", service,
                "chatDownloadSummary", toCoreValue(json!({"chatId": chat_id})).unwrap())).await.result.unwrap()).unwrap();
        assert!(estimate.requiresActivation);
        assert_eq!(estimate.downloadBytes, 17);
        assert!(target_sync.deferredBlobs().await.unwrap().is_empty());
        let prepared: operit_store::WorkspaceFileSyncStore::WorkspaceDownloadSummary = fromCoreValue(
            CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("prepare-download", service,
                "prepareChatFileDownload", toCoreValue(json!({"chatId": chat_id})).unwrap())).await.result.unwrap()).unwrap();
        assert!(!prepared.requiresActivation);
        assert_eq!(prepared.downloadBytes, 17);
        assert!(target_sync.subscribedRoots().unwrap().contains(&format!("runtime/data/chat_attachments/{chat_id}")));
        let references = target_sync.deferredBlobs().await.unwrap();
        assert_eq!(references.len(), 1);
        for reference in references {
            let bytes = operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::new(source_storage.clone(), sync_root)
                .readBlob(&reference).await.unwrap();
            operit_store::RuntimeFileSyncStore::RuntimeFileSyncStore::new(storage.clone(), sync_root)
                .writeBlob(&reference, bytes.clone()).await.unwrap();
        }
        target_sync.inventory().await.scan().await.unwrap();
        assert_eq!(storage.readBytes(&attachment).unwrap(), b"synced attachment");

        // Unbound chat output files use the same operations and cannot escape their base.
        CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("write-output", service,
            "writeWorkspaceTextFile", toCoreValue(json!({"chatId": chat_id,
                "relativePath": "output.txt", "content": "output"})).unwrap())).await.result.unwrap();
        mutate!("copy", "output.txt", "copy.txt").unwrap();
        mutate!("move", "copy.txt", "moved.txt").unwrap();
        mutate!("delete", "moved.txt", None::<String>).unwrap();
        assert!(mutate!("delete", "../output.txt", None::<String>).is_err());
        assert!(mutate!("delete", "", None::<String>).is_err());

        let folder_name = {
            let holder = proxy.chatRuntimeHolder();
            let mut holder = holder.lock().await;
            let core = holder.coreForTarget(chat_target).unwrap();
            let manager = &core.chatHistoryDelegate.chatHistoryManager;
            let workspace = manager.createWorkspace("Project".into(), vec![
                operit_model::Workspace::WorkspaceFolder {
                    name: "project".into(), path: "/operitapp/workspaces/project".into(),
                },
            ]).await.unwrap();
            manager.updateChatWorkspaceId(chat_id.clone(), Some(workspace.id)).await.unwrap();
            "project".to_string()
        };
        let path = |child: &str| format!("{folder_name}/{child}");
        let revision: i64 = fromCoreValue(CoreLinkSharedClient::call(&proxy,
            CoreCallRequest::new("clipboard-write", service, "copyWorkspaceFileToClipboard",
                toCoreValue(json!({"chatId": chat_id, "relativePath": path("report.txt"), "cut": true})).unwrap()))
            .await.result.unwrap()).unwrap();
        assert_eq!(revision, 42);
        for cut in [false, true] {
            let name = if cut { "move-in.txt" } else { "copy-in.txt" };
            let source = root.join(name);
            std::fs::write(&source, "transfer").unwrap();
            CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("clipboard-paste", service,
                "pasteWorkspaceFiles", toCoreValue(json!({"chatId": chat_id, "relativePath": folder_name,
                    "paths": [source], "cut": cut})).unwrap())).await.result.unwrap();
            assert_eq!(source.exists(), !cut);
            assert_eq!(std::fs::read_to_string(project.join(name)).unwrap(), "transfer");
        }
        mutate!("createDirectory", path("created"), None::<String>).unwrap();
        mutate!("createFile", path("created/empty.txt"), None::<String>).unwrap();
        assert!(project.join("created").is_dir());
        assert_eq!(std::fs::read(project.join("created/empty.txt")).unwrap(), b"");
        assert!(mutate!("createFile", path("existing.txt"), None::<String>).is_err());
        assert_eq!(std::fs::read_to_string(project.join("existing.txt")).unwrap(), "keep me");
        assert!(mutate!("createDirectory", folder_name.clone(), None::<String>).is_err());
        mutate!("copy", path("report.txt"), path("copy.txt")).unwrap();
        assert_eq!(std::fs::read_to_string(project.join("copy.txt")).unwrap(), "original");
        mutate!("move", path("copy.txt"), path("renamed.txt")).unwrap();
        assert!(!project.join("copy.txt").exists());
        assert!(mutate!("move", path("report.txt"), path("existing.txt")).is_err());
        assert_eq!(std::fs::read_to_string(project.join("existing.txt")).unwrap(), "keep me");
        assert_eq!(std::fs::read_to_string(project.join("report.txt")).unwrap(), "original");
        assert!(mutate!("copy", path("src"), path("src/nested/child")).is_err());
        assert!(mutate!("move", path("src"), path("src")).is_err());
        assert!(mutate!("delete", folder_name.clone(), None::<String>).is_err());
        assert!(mutate!("move", folder_name.clone(), path("renamed-root")).is_err());
        assert!(mutate!("delete", path("../existing.txt"), None::<String>).is_err());
        assert!(mutate!("unsupported", path("report.txt"), None::<String>).is_err());
        assert!(mutate!("delete", path("missing.txt"), None::<String>).is_err());
        mutate!("copy", path("src"), path("src-copy")).unwrap();
        assert_eq!(std::fs::read(project.join("src-copy/nested/data.bin")).unwrap(), [0, 255, 1, 128]);
        mutate!("move", path("src-copy"), path("src-moved")).unwrap();
        assert!(!project.join("src-copy").exists());
        mutate!("delete", path("src-moved"), None::<String>).unwrap();
        assert!(!project.join("src-moved").exists());
        mutate!("delete", path("renamed.txt"), None::<String>).unwrap();
        assert!(!project.join("renamed.txt").exists());
        assert!(project.join("src/nested/data.bin").exists());

        let source = format!("operit-mount:{}", json!({
            "namespace": "/virtual/local/folders", "backend": "native",
            "root": project, "name": "mounted-project",
        }));
        CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("bind-mount", chat_target,
            "bindChatToWorkspace", toCoreValue(json!({"chatId": chat_id, "workspace": source})).unwrap()))
            .await.result.unwrap();
        let roots: Vec<WorkspaceFileEntry> = fromCoreValue(CoreLinkSharedClient::call(&proxy,
            CoreCallRequest::new("mount-roots", service, "listWorkspaceFiles",
                toCoreValue(json!({"chatId": chat_id, "relativePath": ""})).unwrap()))
            .await.result.unwrap()).unwrap();
        let mounted = roots.iter().find(|entry| entry.name == "mounted-project").unwrap();
        assert!(mounted.path.starts_with(&format!("{local_node}://virtual/local/folders/")));
        let picker_entries: Vec<WorkspaceFileEntry> = fromCoreValue(CoreLinkSharedClient::call(&proxy,
            CoreCallRequest::new("mount-picker", service, "listWorkspaceBindingDirectories",
                toCoreValue(json!({"path": mounted.path})).unwrap()))
            .await.result.unwrap()).unwrap();
        let src = picker_entries.iter().position(|entry| entry.name == "src").unwrap();
        assert!(picker_entries[..=src].iter().all(|entry| entry.isDirectory));
        let existing = picker_entries.iter().find(|entry| entry.name == "existing.txt").unwrap();
        assert!(!existing.isDirectory);
        assert_eq!(existing.path, format!("{}/existing.txt", mounted.path));

        let remote_project = root.join("remote-project");
        std::fs::create_dir_all(remote_project.join("src")).unwrap();
        std::fs::write(remote_project.join("report.txt"), "remote content").unwrap();
        std::fs::write(remote_project.join("src/remote.txt"), "remote nested").unwrap();
        let remote_storage = Arc::new(NativeRuntimeStorageHost::new(root.join("remote-runtime"), root.join("remote-workspaces")));
        let mut mount = operit_vfs::MountRegistry::MountRegistry::withStorage(context.runtimeStorageHost.clone().unwrap())
            .list().unwrap().into_iter().find(|mount| mount.name == "mounted-project").unwrap();
        mount.root = remote_project.to_string_lossy().into_owned();
        operit_host_api::RuntimeStorageHost::writeBytesAtomically(remote_storage.as_ref(), "runtime/config/vfs_mounts.json",
            &serde_json::to_vec(&json!({"version": 1, "mounts": [mount]})).unwrap()).unwrap();
        let remote_context = HostManager { runtimeStorageHost: Some(remote_storage.clone()), ..context.clone() };
        let remote_tools = StandardFileSystemTools::new(remote_context.vfs().unwrap(), context.httpHost.clone().unwrap(),
            None, remote_storage, handler.runtimeSupport());
        let requests = Arc::new(Mutex::new(Vec::new()));
        proxy.bindDeviceToolRuntime(Arc::new(RemoteFiles { tools: remote_tools, requests: requests.clone() })).unwrap();
        let (_, mount_path) = operit_vfs::VfsPath::splitNodePath(&mounted.path).unwrap();
        let remote_address = operit_vfs::VfsPath::nodePath("core-remote", mount_path);
        CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("bind-remote", chat_target,
            "bindChatToWorkspace", toCoreValue(json!({"chatId": chat_id, "workspace": remote_address})).unwrap()))
            .await.result.unwrap();
        let remote_name = mount_path.rsplit('/').next().unwrap();
        let remote_path = |child: &str| format!("{remote_name}/{child}");
        let bindings = operit_store::CoreNodeBindingStore::CoreNodeBindingStore::new(storage.clone()).await.unwrap();
        bindings.compareAndSet(&chat_id, &local_node, "core-chat").await.unwrap();

        let entries: Vec<WorkspaceFileEntry> = fromCoreValue(CoreLinkSharedClient::call(&proxy,
            CoreCallRequest::new("remote-list", service, "listWorkspaceFiles",
                toCoreValue(json!({"chatId": chat_id, "relativePath": remote_name})).unwrap()))
            .await.result.unwrap()).unwrap();
        assert!(entries.iter().all(|entry| entry.path.starts_with(&remote_address)));
        let text: String = fromCoreValue(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("remote-read", service,
            "readWorkspaceTextFile", toCoreValue(json!({"chatId": chat_id, "relativePath": remote_path("report.txt")})).unwrap()))
            .await.result.unwrap()).unwrap();
        assert_eq!(text, "remote content");
        let result = operit_tools::ToolExecutionManager::ToolExecutionManager::scopeToolRuntimeContext(
            operit_tools::ToolExecutionManager::ToolRuntimeContext {
                callerName: None,
                callerChatId: Some(chat_id.clone()), callerParticipantId: None,
                workspacePath: Some(remote_address.clone()), workspaceFolders: vec![remote_address.clone()],

                extensionOwner: "test-owner".into(), executionData: Default::default(),
            },
            handler.clone().executeTool(operit_tools::ToolExecutionManager::AITool {
                name: "read_file_binary".into(), parameters: vec![operit_tools::ToolExecutionManager::ToolParameter {
                    name: "path".into(), value: "report.txt".into(),
                }],
            }),
        ).await;
        assert!(result.success, "{:?}", result.error);
        let operit_tools::tools::ToolResultDataClasses::ToolResultData::BinaryFileContentData(bytes) = result.result else {
            panic!("relative file access must return binary content");
        };
        assert_eq!(bytes.path, format!("{remote_address}/report.txt"));
        assert_eq!(bytes.contentBase64, "cmVtb3RlIGNvbnRlbnQ=");
        assert_eq!(std::fs::read_to_string(project.join("report.txt")).unwrap(), "original");
        CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("remote-write", service, "writeWorkspaceTextFile",
            toCoreValue(json!({"chatId": chat_id, "relativePath": remote_path("new.txt"), "content": "remote save"})).unwrap()))
            .await.result.unwrap();
        assert_eq!(std::fs::read_to_string(remote_project.join("new.txt")).unwrap(), "remote save");
        assert!(!project.join("new.txt").exists());
        assert!(mutate!("copy", remote_path("src"), remote_path("src/child")).is_err());
        mutate!("copy", remote_path("new.txt"), remote_path("copy.txt")).unwrap();
        mutate!("move", remote_path("copy.txt"), remote_path("moved.txt")).unwrap();
        mutate!("delete", remote_path("moved.txt"), None::<String>).unwrap();
        assert!(mutate!("move", remote_path("new.txt"), remote_path("report.txt")).is_err());
        assert!(mutate!("delete", remote_name, None::<String>).is_err());
        assert!(mutate!("delete", remote_path("../report.txt"), None::<String>).is_err());
        macro_rules! file_action {
            ($method:expr, $path:expr) => {
                Box::pin(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("workspace-action", service, $method,
                    toCoreValue(json!({"path": $path})).unwrap()))).await.result
            };
        }
        use operit_runtime::services::WorkspaceService::WorkspaceFileInfo;
        let address = format!("{remote_address}/report.txt");
        let local = "/operitapp/workspaces/project/report.txt";
        let here: WorkspaceFileInfo = fromCoreValue(file_action!("inspectWorkspaceFile", local).unwrap()).unwrap();
        assert!(!here.remote);
        assert_eq!(here.size, 8);
        let path: String = fromCoreValue(file_action!("downloadWorkspaceFile", local).unwrap()).unwrap();
        assert_eq!(path, local);
        let before = requests.lock().unwrap().len();
        let there: WorkspaceFileInfo = fromCoreValue(file_action!("inspectWorkspaceFile", &address).unwrap()).unwrap();
        assert!(there.remote);
        assert_eq!(there.size, 14);
        assert!(requests.lock().unwrap()[before..].iter().all(|request| request.tool_name == "file_info"));
        // A link from a shared chat directory must reach the external mount on the writing device.
        let link = format!("../../..{mount_path}/release.apk");
        let directory = "/operitapp/workspaces/project";
        macro_rules! resolve_link {
            ($path:expr, $source:expr, $live:expr) => {{
                let result = Box::pin(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("link", service,
                    "resolveFileAddress", toCoreValue(json!({"path": $path, "directory": directory,
                        "sourceNode": $source, "liveChatId": $live})).unwrap()))).await.result.unwrap();
                fromCoreValue::<String>(result).unwrap()
            }};
        }
        let apk = resolve_link!(&link, "core-remote", None::<String>);
        assert_eq!(apk, format!("{remote_address}/release.apk"));
        assert_eq!(resolve_link!("report.txt", "core-remote", None::<String>), local);
        assert_eq!(resolve_link!(&address, "core-chat", None::<String>), address);
        assert_eq!(resolve_link!(&link, None::<String>, &chat_id),
            operit_vfs::VfsPath::nodePath("core-chat", &format!("{mount_path}/release.apk")));
        let batch = 4 * 524288;
        let sample: Vec<u8> = (0..2 * batch + 17).map(|i| (i / 524288) as u8).collect();
        std::fs::write(remote_project.join("release.apk"), &sample).unwrap();
        use operit_runtime::services::WorkspaceService::WorkspaceDownloadProgress;
        let info: WorkspaceFileInfo = fromCoreValue(file_action!("inspectWorkspaceFile", &apk).unwrap()).unwrap();
        let key = info.downloadKey.unwrap();
        macro_rules! step {
            ($offset:expr) => {{
                let result = Box::pin(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("chunk", service,
                    "downloadWorkspaceFileChunk", toCoreValue(json!({"path": &apk, "downloadKey": &key,
                        "offset": $offset, "size": info.size})).unwrap()))).await.result.unwrap();
                fromCoreValue::<WorkspaceDownloadProgress>(result).unwrap()
            }};
        }
        let first = step!(0);
        assert_eq!(first.downloadedBytes, batch as i64);
        assert!(first.localPath.is_none());
        let paused: WorkspaceFileInfo = fromCoreValue(file_action!("inspectWorkspaceFile", &apk).unwrap()).unwrap();
        assert_eq!(paused.downloadedBytes, first.downloadedBytes);
        let part = runtime_root.join(format!("temp/clean_on_exit/workspace_downloads/{key}.part"));
        assert_eq!(std::fs::metadata(&part).unwrap().len(), batch as u64);
        Box::pin(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("discard", service,
            "discardWorkspaceDownload", toCoreValue(json!({"downloadKey": &key})).unwrap()))).await.result.unwrap();
        assert!(!part.exists());
        let first = step!(0);
        let second = step!(first.downloadedBytes);
        let last = step!(second.downloadedBytes);
        let copy = last.localPath.unwrap();
        assert!(!part.exists());
        assert_eq!(std::fs::read(runtime_root.join(copy.strip_prefix("/operitapp/data/").unwrap())).unwrap(), sample);
        assert_eq!(std::fs::read(remote_project.join("release.apk")).unwrap(), sample);
        let before = requests.lock().unwrap().len();
        let downloaded: String = fromCoreValue(file_action!("downloadWorkspaceFile", &apk).unwrap()).unwrap();
        assert!(downloaded.starts_with("/operitapp/data/temp/clean_on_exit/workspace_downloads/"));
        assert!(downloaded.ends_with("/release.apk"));
        let saved = runtime_root.join(downloaded.strip_prefix("/operitapp/data/").unwrap());
        assert_eq!(std::fs::read(&saved).unwrap(), sample);
        let app = LocalCoreProxy::generatedTargetForSchema("application").unwrap();
        macro_rules! report {
            ($method:expr, $args:expr) => {{
                let result = Box::pin(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("storage", app,
                    $method, toCoreValue($args).unwrap()))).await.result.unwrap();
                let report: serde_json::Value = fromCoreValue(result).unwrap();
                report
            }};
        }
        let usage = report!("storageUsage", json!({}));
        assert_eq!(usage["limitMiB"], 512);
        let categories = usage["categories"].as_array().unwrap();
        let cache = categories.iter().find(|group| group["kind"] == "cache").unwrap();
        assert_eq!(cache["largest"][0]["bytes"], sample.len());
        assert!(cache["largest"][0]["path"].as_str().unwrap().ends_with("/release.apk"));
        assert!(categories.iter().any(|group| group["kind"] == "workspaces"));
        assert_eq!(report!("setFileCacheLimit", json!({"limitMiB": 1}))["limitMiB"], 1);
        assert!(saved.exists(), "resizing must preserve current downloads");
        let orphan = "runtime/.record.3d75c4a5-2e81-4d0a-8f85-11ee23df1e79.partial";
        storage.writeSyncedFile(orphan, b"partial", Some(1_000_000)).unwrap();
        assert_eq!(report!("clearExpiredStaging", json!({}))["limitMiB"], 1);
        assert!(!storage.exists(orphan).unwrap() && saved.exists());
        assert_eq!(report!("clearFileCache", json!({}))["limitMiB"], 1);
        assert!(!saved.exists());
        assert_eq!(std::fs::read(remote_project.join("release.apk")).unwrap(), sample);
        assert_eq!(report!("setFileCacheLimit", json!({"limitMiB": 512}))["limitMiB"], 512);
        {
            let calls = requests.lock().unwrap();
            assert_eq!(calls[before..].len(), 9);
            assert!(calls[before..].iter().all(|request| request.tool_name == "__fs_read_chunk"));
        }
        let suggestions: Vec<WorkspaceFileEntry> = fromCoreValue(CoreLinkSharedClient::call(&proxy,
            CoreCallRequest::new("remote-mentions", service, "listMentionWorkspaceSuggestions",
                toCoreValue(json!({"chatId": chat_id, "searchQuery": "remote.txt"})).unwrap()))
            .await.result.unwrap()).unwrap();
        assert!(suggestions.iter().any(|entry| entry.path == format!("{remote_address}/src/remote.txt")));
        std::fs::write(project.join("upload.bin"), &sample).unwrap();
        let before = requests.lock().unwrap().len();
        mutate!("copy", "project/upload.bin", remote_path("upload.bin")).unwrap();
        assert_eq!(std::fs::read(remote_project.join("upload.bin")).unwrap(), sample);
        assert_eq!(requests.lock().unwrap()[before..].iter()
            .filter(|request| request.tool_name == "__fs_transfer_chunk").count(), 3);
        mutate!("copy", "project/report.txt", remote_path("from-local.txt")).unwrap();
        assert_eq!(std::fs::read_to_string(remote_project.join("from-local.txt")).unwrap(), "original");
        mutate!("move", remote_path("new.txt"), "project/from-remote.txt").unwrap();
        assert_eq!(std::fs::read_to_string(project.join("from-remote.txt")).unwrap(), "remote save");
        assert!(!remote_project.join("new.txt").exists());
        {
            let holder = proxy.chatRuntimeHolder();
            let mut holder = holder.lock().await;
            let core = holder.coreForTarget(chat_target).unwrap();
            core.handleAttachment(format!("workspace_mention:{}", remote_path("report.txt"))).await;
            assert!(core.attachments().iter().any(|entry| entry.content.contains("File content:\nremote content")));
        }
        assert!(!requests.lock().unwrap().iter().any(|request| request.tool_name == "open_file"));
        macro_rules! read_bytes {
            ($path:expr, $directory:expr, $only:expr, $prefer:expr) => {
                Box::pin(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("file-bytes", service, "readFileBytes",
                    toCoreValue(json!({"path": $path, "directory": $directory, "sourceNode": "core-remote",
                        "localOnly": $only, "preferLocal": $prefer})).unwrap()))).await.result
            };
        }
        let received = "/operitapp/workspaces/project/report.txt";
        let received_remote = operit_vfs::VfsPath::nodePath("core-remote", received);
        // Exercise seeking through the generated client and both real storage roots.
        macro_rules! read_range {
            ($path:expr, $offset:expr, $length:expr) => {
                Box::pin(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("file-range", service, "readFileRange",
                    toCoreValue(json!({"path": $path, "directory": null, "sourceNode": null,
                        "preferLocal": false, "offset": $offset, "length": $length})).unwrap()))).await.result
            };
        }
        use operit_runtime::services::WorkspaceService::WorkspaceFileRange;
        let local: WorkspaceFileRange = fromCoreValue(read_range!(received, 2, 3).unwrap()).unwrap();
        assert_eq!(local.bytes.0.as_ref(), b"igi");
        assert_eq!(local.totalSize, 8);
        let media = format!("{remote_address}/clip.mp4");
        let size = 400 * 1024 * 1024;
        let file = std::fs::File::create(remote_project.join("clip.mp4")).unwrap();
        file.set_len(size).unwrap();
        drop(file);
        let tail: WorkspaceFileRange = fromCoreValue(read_range!(&media, size - 8, 512).unwrap()).unwrap();
        assert_eq!(tail.totalSize, size as i64);
        assert_eq!(tail.bytes.0.len(), 8);
        assert_eq!(requests.lock().unwrap().last().unwrap().tool_name, "__fs_read_chunk");
        // Opt into a full disk transfer without allocating a second 400 MiB test buffer.
        if std::env::var_os("OPERIT_TEST_LARGE_DOWNLOAD").is_some() {
            let before = requests.lock().unwrap().len();
            let path: String = fromCoreValue(file_action!("downloadWorkspaceFile", &media).unwrap()).unwrap();
            let saved = runtime_root.join(path.strip_prefix("/operitapp/data/").unwrap());
            assert_eq!(std::fs::metadata(&saved).unwrap().len(), size);
            let calls = requests.lock().unwrap();
            assert_eq!(calls[before..].len(), 800);
            assert!(calls[before..].iter().all(|call| call.tool_name == "__fs_read_chunk"));
        }
        assert!(read_range!(&media, 0, 512 * 1024 + 1).is_err());
        assert!(read_range!(received, -1, 1).is_err());
        let bytes: operit_link::CoreBuffer = fromCoreValue(read_bytes!("report.txt", "/operitapp/workspaces/project", true, true).unwrap()).unwrap();
        assert_eq!(bytes.0.as_ref(), b"original");
        let bytes: operit_link::CoreBuffer = fromCoreValue(read_bytes!(format!("{remote_address}/report.txt"), None::<String>, false, true).unwrap()).unwrap();
        assert_eq!(bytes.0.as_ref(), b"remote content");
        assert!(read_bytes!(format!("{remote_address}/report.txt"), None::<String>, true, true).is_err());
        // Access hints must stop at the selecting peer, including on remote reads.
        assert!(requests.lock().unwrap().last().unwrap().parameters.keys().all(|key|
            !operit_tools::files::RemoteFileGateway::FILE_ACCESS_HINTS.contains(&key.as_str())));
        // The reader has no copy of the peer's pool. Only the thumbnail should cross the link.
        use base64::{engine::general_purpose::STANDARD, Engine};
        let png = STANDARD.decode("iVBORw0KGgoAAAANSUhEUgAAAAEAAAABCAYAAAAfFcSJAAAAAXNSR0IArs4c6QAAAARnQU1BAACxjwv8YQUAAAAJcEhZcwAADsMAAA7DAcdvqGQAAAANSURBVBhXY2Bg+P8fAAMCAf/Jsq3uAAAAAElFTkSuQmCC").unwrap();
        std::fs::write(remote_project.join("frame.png"), &png).unwrap();
        macro_rules! preview {
            ($image:expr, $node:expr, $full:expr) => {{
                Box::pin(CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("preview", service, "readMessageImage",
                    toCoreValue(json!({"imageId": $image, "path": "frame.png", "directory": mount_path,
                        "sourceNode": $node, "liveChatId": null, "messageTimestamp": 42, "fullResolution": $full})).unwrap()))).await.result
            }};
        }
        let thumbnail: operit_link::CoreBuffer = fromCoreValue(preview!("peer-image", "core-remote", false).unwrap()).unwrap();
        assert!(thumbnail.0.starts_with(&[0xff, 0xd8]), "expected an opaque PNG to be encoded as a JPEG preview");
        let inline: operit_link::CoreBuffer = fromCoreValue(preview!(None::<String>, "core-remote", false).unwrap()).unwrap();
        assert_eq!(inline.0, thumbnail.0);
        assert_eq!(requests.lock().unwrap().last().unwrap().parameters["image_thumbnail"], "true");
        let original: operit_link::CoreBuffer = fromCoreValue(preview!(None::<String>, "core-remote", true).unwrap()).unwrap();
        assert_eq!(original.0.as_ref(), png);
        let calls_before = requests.lock().unwrap().len();
        routes.0.lock().unwrap().nodes.iter_mut().find(|node| node.nodeId == "core-remote").unwrap().reachable = false;
        for id in [None, Some("peer-image")] {
            let cached: operit_link::CoreBuffer = fromCoreValue(preview!(id, "core-remote", false).unwrap()).unwrap();
            assert_eq!(cached.0, thumbnail.0);
        }
        assert!(preview!("different-read", "core-remote", false).is_err());
        assert!(preview!("peer-image", &local_node, false).is_err());
        report!("clearFileCache", json!({}));
        assert!(preview!("peer-image", "core-remote", false).is_err());
        assert!(read_range!(&media, 0, 1).is_err());
        assert!(file_action!("downloadWorkspaceFile", &media).is_err());
        let bytes: operit_link::CoreBuffer = fromCoreValue(read_bytes!(&received_remote, None::<String>, true, true).unwrap()).unwrap();
        assert_eq!(bytes.0.as_ref(), b"original");
        assert!(read_bytes!(&received_remote, None::<String>, true, false).is_err());
        assert!(read_bytes!(&received_remote, None::<String>, false, false).is_err());
        let error = CoreLinkSharedClient::call(&proxy, CoreCallRequest::new("offline", service, "readWorkspaceTextFile",
            toCoreValue(json!({"chatId": chat_id, "relativePath": remote_path("report.txt")})).unwrap()))
            .await.result.unwrap_err();
        assert!(error.message.contains("unreachable"));
        assert_eq!(requests.lock().unwrap().len(), calls_before);
        assert_eq!(std::fs::read_to_string(project.join("report.txt")).unwrap(), "original");
    })
}
