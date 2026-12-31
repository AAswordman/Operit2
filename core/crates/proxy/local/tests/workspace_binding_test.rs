use std::sync::Arc;
use std::time::{SystemTime, UNIX_EPOCH};

use operit_host_api::HostManager::HostManager;
use operit_host_native_common::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost, NativeRuntimeStorageHost,
    PosixFileSystemHost,
};
use operit_link::{fromCoreValue, toCoreValue, CoreCallRequest, CoreEventKind, CoreLinkSharedClient, CoreWatchRequest};
use operit_model::ChatMessage::ChatMessage;
use operit_proxy_local::LocalCoreProxy;
use operit_runtime::core::application::OperitApplication::OperitApplication;

use serde_json::json;

/// Exercises Flutter's generated proxy route, not just the CLI's direct Core calls.
#[test]
fn flutter_workspace_binding_is_idempotent_and_errors_remain_recoverable() {
    // The debug build polls the entire application and generated proxy on the LocalSet thread.
    std::thread::Builder::new()
        .stack_size(32 * 1024 * 1024)
        .spawn(run_workspace_binding)
        .unwrap()
        .join()
        .unwrap();
}

/// Runs the native workspace scenario on its own runtime thread.
#[tokio::main(flavor = "multi_thread", worker_threads = 2)]
async fn run_workspace_binding() {
    tokio::task::LocalSet::new()
        .run_until(async {
            let root = std::env::temp_dir().join(format!(
                "operit-proxy-workspace-binding-{}-{}",
                std::process::id(),
                SystemTime::now()
                    .duration_since(UNIX_EPOCH)
                    .unwrap()
                    .as_nanos()
            ));
            let runtime_root = root.join("runtime");
            let workspace_root = root.join("workspaces");
            std::fs::create_dir_all(&runtime_root).unwrap();
            std::fs::create_dir_all(&workspace_root).unwrap();

            let storage = Arc::new(NativeRuntimeStorageHost::new(runtime_root, workspace_root));
            let host_manager = HostManager {
                fileSystemHost: Some(Arc::new(PosixFileSystemHost::new())),
                runtimeStorageHost: Some(storage.clone()),
                runtimeSqliteHost: Some(storage),
                hostJavaScriptRuntimeHost: Some(Arc::new(NativeHostJavaScriptRuntimeHost::new())),
                hostRuntimeTaskSchedulerHost: Some(Arc::new(
                    NativeHostRuntimeTaskSchedulerHost::new(),
                )),
                ..HostManager::default()
            };
            let application = OperitApplication::newWithContext(host_manager).await;
            application.initMcpPlugins().await.unwrap();
            let proxy = LocalCoreProxy::new(application);
            let target = LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain")
                .expect("Flutter chat runtime target must be generated");
            let chat_id = {
                let holder = proxy.chatRuntimeHolder();
                let mut holder = holder.lock().await;
                let core = holder.coreForTarget(target).unwrap();
                core.createNewChat(true, None, None, None, None).await.unwrap();
                core.chatHistoryDelegate
                    .currentChatIdFlow()
                    .value()
                    .unwrap()
            };
            let response = CoreLinkSharedClient::call(
                &proxy,
                CoreCallRequest::new(
                    "flutter-bind-first",
                    target,
                    "bindChatToWorkspace",
                    toCoreValue(json!({"chatId": chat_id, "workspace": "/operitapp/workspaces/project"}))
                        .unwrap(),
                ),
            )
            .await;
            response
                .result
                .expect("first bind must succeed through the generated proxy");
            let (original_workspace, inherited_chat_id) = {
                let holder = proxy.chatRuntimeHolder();
                let mut holder = holder.lock().await;
                let core = holder.coreForTarget(target).unwrap();
                let workspace = core
                    .chatHistoryDelegate
                    .chatHistoryManager
                    .getWorkspaceForChat(&chat_id).await
                    .unwrap()
                    .unwrap();
                // Empty chats are deliberately reused; make this one non-empty
                // so the next chat exercises inherited workspace binding.
                let message = ChatMessage::new_with_markdown(
                    "user".to_string(),
                    "Keep the existing workspace".to_string(),
                );
                core.chatHistoryDelegate
                    .addMessageToChat(message, Some(chat_id.clone())).await;
                core.createNewChat(true, Some(chat_id.clone()), None, None, None)
                    .await
                    .unwrap();
                let inherited_chat_id = core
                    .chatHistoryDelegate
                    .currentChatIdFlow()
                    .value()
                    .unwrap();
                let inherited_workspace = core
                    .chatHistoryDelegate
                    .chatHistoryManager
                    .getWorkspaceForChat(&inherited_chat_id).await
                    .unwrap()
                    .unwrap();
                assert_eq!(inherited_workspace, workspace);
                let mismatch_error = core
                    .createNewChat(
                        true,
                        Some(inherited_chat_id.clone()),
                        None,
                        Some("missing-workspace".to_string()),
                        None,
                    )
                    .await
                    .expect_err("workspace mismatch must be rejected");
                assert!(mismatch_error.contains("does not match"));
                (workspace, inherited_chat_id)
            };
            assert_ne!(chat_id, inherited_chat_id);

            for (request_id, path, succeeds) in [
                ("flutter-rebind", "/operitapp/workspaces/project", true),
                (
                    "flutter-rebind-normalized",
                    " /operitapp/workspaces/project/ ",
                    true,
                ),
                ("flutter-invalid-path", "relative/project", false),
                (
                    "flutter-invalid-segment",
                    "/operitapp/workspaces/../escape",
                    false,
                ),
                ("flutter-retry-after-error", "/operitapp/workspaces/project", true),
            ] {
                let response = CoreLinkSharedClient::call(
                    &proxy,
                    CoreCallRequest::new(
                        request_id,
                        target,
                        "bindChatToWorkspace",
                        toCoreValue(json!({"chatId": inherited_chat_id, "workspace": path}))
                            .unwrap(),
                    ),
                )
                .await;
                if succeeds {
                    response
                        .result
                        .expect("repeat bind and retry must succeed without duplicate folders");
                } else {
                    response
                        .result
                        .expect_err("invalid binding must return a proxy error, not panic");
                }
                let holder = proxy.chatRuntimeHolder();
                let mut holder = holder.lock().await;
                let core = holder.coreForTarget(target).unwrap();
                let workspace = core
                    .chatHistoryDelegate
                    .chatHistoryManager
                    .getWorkspaceForChat(&inherited_chat_id).await
                    .unwrap()
                    .unwrap();
                assert_eq!(
                    workspace, original_workspace,
                    "rebind/error must not mutate the existing workspace"
                );
            }

            let mut folders = CoreLinkSharedClient::watch(
                &proxy,
                CoreWatchRequest::new(
                    "flutter-workspace-folders",
                    LocalCoreProxy::generatedTargetForSchema("application.workspaceService").unwrap(),
                    "workspaceFoldersFlow",
                    toCoreValue(json!({"chatId": inherited_chat_id})).unwrap(),
                ),
            ).await.expect("Flutter must be able to watch workspace folders");
            let initial = tokio::time::timeout(std::time::Duration::from_secs(3), folders.recv())
                .await.unwrap().unwrap();
            let snapshot = initial.value;
            let initial: Vec<serde_json::Value> = fromCoreValue(snapshot.clone()).unwrap();
            assert_eq!(initial.len(), 1);
            assert_eq!(initial[0]["path"], "/operitapp/workspaces/project");

            let response = CoreLinkSharedClient::call(
                &proxy,
                CoreCallRequest::new(
                    "flutter-add-different-folder",
                    target,
                    "bindChatToWorkspace",
                    toCoreValue(
                        json!({"chatId": inherited_chat_id, "workspace": "/operitapp/workspaces/extra"}),
                    )
                    .unwrap(),
                ),
            )
            .await;
            response
                .result
                .expect("a different folder must still be mountable after a bind error");
            let update = tokio::time::timeout(std::time::Duration::from_secs(3), folders.recv())
                .await.unwrap().unwrap();
            let value = match update.kind {
                CoreEventKind::Snapshot | CoreEventKind::Changed => update.value,
                CoreEventKind::Delta => snapshot.applyIncrementalDelta(&update.value).unwrap(),
                kind => panic!("unexpected workspace folder event: {kind:?}"),
            };
            let update: Vec<serde_json::Value> = fromCoreValue(value).unwrap();
            assert_eq!(update.len(), 2);
            assert_eq!(update[1]["path"], "/operitapp/workspaces/extra");
            drop(folders);
            let holder = proxy.chatRuntimeHolder();
            let mut holder = holder.lock().await;
            let core = holder.coreForTarget(target).unwrap();
            let workspace = core
                .chatHistoryDelegate
                .chatHistoryManager
                .getWorkspaceForChat(&inherited_chat_id).await
                .unwrap()
                .unwrap();
            assert_eq!(workspace.id, original_workspace.id);
            assert_eq!(workspace.folders.len(), 2);
            assert_eq!(workspace.folders[0], original_workspace.folders[0]);
            assert_eq!(workspace.folders[1].path, "/operitapp/workspaces/extra");
            drop(holder);
            CoreLinkSharedClient::call(&proxy, CoreCallRequest::new(
                "paired-workspace", target, "createAndBindWorkspace",
                toCoreValue(json!({"chatId": inherited_chat_id, "name": "双目录项目"})).unwrap(),
            )).await.result.expect("workspace creation must create both storage scopes through the proxy");
            let shared = root.join("workspaces/双目录项目");
            let local = root.join("runtime/data/local_workspaces/双目录项目");
            assert!(shared.join(".operit/sync.json").is_file());
            assert!(local.is_dir());
            std::fs::write(local.join("uncommitted.txt"), b"keep local edits").unwrap();
            let holder = proxy.chatRuntimeHolder();
            let mut holder = holder.lock().await;
            let core = holder.coreForTarget(target).unwrap();
            let workspace = core.chatHistoryDelegate.chatHistoryManager.getWorkspaceForChat(&inherited_chat_id).await.unwrap().unwrap();
            assert_eq!(workspace.folders.len(), 2);
            assert!(core.missingInternalWorkspaceFolders(inherited_chat_id.clone()).await.unwrap().is_empty());
            assert!(core.createAndBindWorkspace(inherited_chat_id.clone(), "双目录项目".into()).await.is_err());
            assert!(core.createAndMountWorkspaceFolder(inherited_chat_id.clone(), false).await.is_err());
            let local_folder = workspace.folders[1].clone();
            core.unmountChatWorkspaceFolder(inherited_chat_id.clone(), local_folder.name, local_folder.path).await.unwrap();
            assert_eq!(core.missingInternalWorkspaceFolders(inherited_chat_id.clone()).await.unwrap(), vec![false]);
            core.createAndMountWorkspaceFolder(inherited_chat_id.clone(), false).await.unwrap();
            assert_eq!(std::fs::read(local.join("uncommitted.txt")).unwrap(), b"keep local edits");
            let restored = core.chatHistoryDelegate.chatHistoryManager.getWorkspaceForChat(&inherited_chat_id).await.unwrap().unwrap();
            assert_eq!(restored.id, workspace.id);
            assert_eq!(restored.folders, workspace.folders);
            core.moveChatToWorkspace(inherited_chat_id.clone(), original_workspace.id.clone()).await.unwrap();
            let mounted = core.mountWorkspaceFolder(workspace.id.clone(), "/operitapp/workspaces/extra".into()).await.unwrap();
            assert_eq!(mounted.folders.len(), 3);
            let extra = mounted.folders.last().unwrap();
            assert!(core.unmountWorkspaceFolder(workspace.id.clone(), extra.name.clone(), workspace.folders[1].path.clone()).await.is_err());
            let detached = core.unmountWorkspaceFolder(workspace.id.clone(), extra.name.clone(), extra.path.clone()).await.unwrap();
            assert_eq!(detached.folders, workspace.folders);
            core.deleteWorkspace(workspace.id).await.unwrap();
            assert!(!shared.exists());
            assert!(!local.exists());
            assert_eq!(core.chatHistoryDelegate.chatHistoryManager.getWorkspaceForChat(&inherited_chat_id).await.unwrap().unwrap().id, original_workspace.id);
        })
        .await;
}
