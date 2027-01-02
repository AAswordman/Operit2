//! Stable output ownership and historical relative links across chat lifecycle changes.
use operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost;
use operit_host_api::RuntimeStorageHost;
use operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::{
    ChatHistory::ChatHistory, ChatMessage::ChatMessage, Workspace::WorkspaceFolder,
};
use operit_store::{
    repository::ChatHistoryManager::ChatHistoryManager,
    ChatOutputStore::ChatOutputStore,
    CoreNodeIdentityStore::CoreNodeIdentityStore,
    RuntimeStorageHost::{setDefaultRuntimeSqliteHost, setDefaultRuntimeStorageHost},
};

use std::sync::Arc;

/// Prepares the same conversation directory on another device before its binding arrives.
#[tokio::test]
async fn remote_output_preparation_preserves_directory_and_existing_files() {
    let root = std::env::temp_dir().join(format!("operit-remote-outputs-{}", uuid::Uuid::new_v4()));
    let source = Arc::new(NativeRuntimeStorageHost::new(
        root.join("source/runtime"), root.join("source/workspaces"),
    ));
    let target = Arc::new(NativeRuntimeStorageHost::new(
        root.join("target/runtime"), root.join("target/workspaces"),
    ));
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    let outputs = ChatOutputStore::new(source);
    let directory = outputs.bind("remote-terminal", 1793740800123, None).await.unwrap();
    outputs.prepare("remote-terminal").unwrap();
    let remote = ChatOutputStore::new(target.clone());
    let storage = ChatOutputStore::storagePath(&directory).unwrap();
    assert!(!target.exists(&storage).unwrap());

    remote.prepareDirectory(&directory).unwrap();
    assert!(target.exists(&format!("{storage}/.operit/sync.json")).unwrap());
    assert!(remote.directory("remote-terminal").unwrap().is_none());
    target.writeBytes(&format!("{storage}/report.txt"), b"keep output").unwrap();
    let policy = br#"{"version":1,"exclude":["private/"]}"#;
    target.writeBytes(&format!("{storage}/.operit/sync.json"), policy).unwrap();
    remote.prepareDirectory(&directory).unwrap();
    assert_eq!(target.readBytes(&format!("{storage}/report.txt")).unwrap(), b"keep output");
    assert_eq!(target.readBytes(&format!("{storage}/.operit/sync.json")).unwrap(), policy);
    assert!(!root.join("target/workspaces").exists());
    for invalid in ["/operitapp/workspaces", "/operitapp/outputs/", "/operitapp/outputs/../other"] {
        assert!(remote.prepareDirectory(invalid).is_err());
    }
    std::fs::remove_dir_all(root).unwrap();
}

/// Builds a draft with stable timestamps for the branch and output assertions.
async fn draft(
    manager: &ChatHistoryManager,
    title: &str,
    time: i64,
    parent: Option<&str>,
) -> ChatHistory {
    let mut draft = manager
        .newChatDraft(
            title.into(),
            Default::default(),
            None,
            parent.map(str::to_string),
        ).await
        .unwrap();
    draft.createdAt = time.to_string();
    draft.updatedAt = time.to_string();
    draft
}

/// One process owns repository singletons; each scenario uses distinct chats.
#[tokio::test]
async fn output_bindings_survive_branches_promotion_deletion_and_workspace_changes() {
    // The process-wide history registry holds SQLite files open until this test binary exits.
    let root = std::path::Path::new(env!("CARGO_TARGET_TMPDIR"))
        .join(format!("operit-output-bindings-{}", uuid::Uuid::new_v4()));
    let host = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));

    setDefaultRuntimeStorageHost(host.clone());
    setDefaultRuntimeSqliteHost(host.clone());
    CoreNodeIdentityStore::new(host.clone())
        .writeNodeId("output-source".into()).await
        .unwrap();
    setDefaultHostRuntimeTaskSchedulerHost(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    let manager = ChatHistoryManager::getInstanceWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).await.unwrap();
    let outputs = ChatOutputStore::new(host.clone());
    let time = 1793740800123;
    let parent = manager
        .commitChatDraft(draft(&manager, "parent", time, None).await, None).await
        .unwrap();
    let base = manager.fileDirectoryForChat(&parent.id).await.unwrap();
    assert!(base.starts_with("/operitapp/outputs/"));
    assert!(manager.getWorkspaceForChat(&parent.id).await.unwrap().is_none());
    let storage_base = ChatOutputStore::storagePath(&base).unwrap();
    assert!(host
        .exists(&format!("{storage_base}/.operit/sync.json"))
        .unwrap());
    host.writeBytes(&format!("{storage_base}/report.md"), b"persistent output")
        .unwrap();

    let child = manager
        .commitChatDraft(
            draft(&manager, "child", time + 86_400_000, Some(&parent.id)).await,
            None,
        ).await
        .unwrap();
    let grandchild = manager
        .commitChatDraft(
            draft(&manager, "grandchild", time + 172_800_000, Some(&child.id)).await,
            None,
        ).await
        .unwrap();
    for chat in [&child, &grandchild] {
        assert_eq!(manager.fileDirectoryForChat(&chat.id).await.unwrap(), base);
    }
    // Equal creation timestamps intentionally share the same output area.
    let overlapping = manager
        .commitChatDraft(draft(&manager, "overlap", time, None).await, None).await
        .unwrap();
    assert_eq!(manager.fileDirectoryForChat(&overlapping.id).await.unwrap(), base);

    let first = manager
        .addMessage(
            parent.id.clone(),
            ChatMessage::new_with_markdown_timestamp(
                "ai".into(),
                "![chart](images/chart.png)".into(),
                time + 1,
            ),
        ).await
        .unwrap();
    assert_eq!(first.parts[0].attributes["file_base_path"], base);
    assert_eq!(first.parts[0].attributes["file_node_id"], "output-source");

    // Terminal assistant commits receive fresh stream parts, without the saved attributes.
    let terminal = ChatMessage::new_with_markdown_timestamp(
        "ai".into(), "![](operit_art.jpg)".into(), first.timestamp,
    );
    manager.commitAssistantMessageSegment(parent.id.clone(), terminal, None).await.unwrap();
    let committed = manager.loadChatMessageVariant(&parent.id, first.timestamp, 0).await.unwrap();
    assert_eq!(committed.parts[0].attributes["file_base_path"], base);
    assert_eq!(committed.parts[0].attributes["file_node_id"], "output-source");

    let branch = manager
        .commitChatDraft(
            draft(&manager, "branch", time + 259_200_000, None).await,
            Some((&parent.id, None)),
        ).await
        .unwrap();
    assert_eq!(manager.fileDirectoryForChat(&branch.id).await.unwrap(), base);
    assert_eq!(
        manager.loadChatMessagesRange(branch.id.clone(), "asc".to_string(), 0, 79).await.unwrap()[0].parts[0].attributes["file_base_path"],
        base
    );

    let workspace = manager
        .createWorkspace(
            "project".into(),
            vec![WorkspaceFolder {
                name: "project".into(),
                path: "another-core://operitapp/workspaces/project".into(),
            }],
        ).await
        .unwrap();
    manager
        .updateChatWorkspaceId(parent.id.clone(), Some(workspace.id)).await
        .unwrap();
    assert_eq!(
        manager.fileDirectoryForChat(&parent.id).await.unwrap(),
        "/operitapp/workspaces/project"
    );
    let edited = manager
        .addMessage(
            parent.id.clone(),
            ChatMessage::new_with_markdown_timestamp(
                "ai".into(),
                "![edited](images/chart.png)".into(),
                first.timestamp,
            ),
        ).await
        .unwrap();
    assert_eq!(
        edited.parts[0].attributes["file_base_path"], base,
        "edits keep the historical base"
    );
    let next = manager
        .addMessage(
            parent.id.clone(),
            ChatMessage::new_with_markdown_timestamp("ai".into(), "new output".into(), time + 2),
        ).await
        .unwrap();
    assert_eq!(
        next.parts[0].attributes["file_base_path"],
        "/operitapp/workspaces/project"
    );
    manager
        .updateChatWorkspaceId(parent.id.clone(), None).await
        .unwrap();
    assert_eq!(manager.fileDirectoryForChat(&parent.id).await.unwrap(), base);

    manager.promoteChatToRoot(child.id.clone()).await.unwrap();
    assert_eq!(manager.fileDirectoryForChat(&child.id).await.unwrap(), base);
    let new_child = manager
        .commitChatDraft(
            draft(
                &manager,
                "after promotion",
                time + 345_600_000,
                Some(&child.id),
            ).await,
            None,
        ).await
        .unwrap();
    assert_eq!(manager.fileDirectoryForChat(&new_child.id).await.unwrap(), base);
    assert!(manager.deleteChatHistory(parent.id.clone()).await.unwrap());
    for chat in [&child, &grandchild, &branch, &new_child] {
        assert_eq!(manager.fileDirectoryForChat(&chat.id).await.unwrap(), base);
    }
    assert_eq!(
        host.readBytes(&format!("{storage_base}/report.md"))
            .unwrap(),
        b"persistent output"
    );
    // A reopened store must use the persisted binding, even with a different time.
    assert_eq!(
        ChatOutputStore::new(host.clone())
            .bind(&grandchild.id, time + 999_999_999, None).await
            .unwrap(),
        base
    );

    // Migrate a legacy child before removing its unbound parent metadata.
    let legacy_parent = manager
        .commitChatDraft(
            draft(&manager, "legacy parent", time + 432_000_000, None).await,
            None,
        ).await
        .unwrap();
    let legacy_child = manager
        .commitChatDraft(
            draft(
                &manager,
                "legacy child",
                time + 518_400_000,
                Some(&legacy_parent.id),
            ).await,
            None,
        ).await
        .unwrap();
    let legacy_base = outputs.directory(&legacy_parent.id).unwrap().unwrap();
    host.delete(
        &format!("runtime/data/chat_output_bindings/{}.json", legacy_child.id),
        false,
    )
    .unwrap();
    assert!(outputs.directory(&legacy_child.id).unwrap().is_none());
    manager.promoteChatToRoot(legacy_child.id.clone()).await.unwrap();
    assert!(manager.deleteChatHistory(legacy_parent.id).await.unwrap());
    assert_eq!(
        manager.fileDirectoryForChat(&legacy_child.id).await.unwrap(),
        legacy_base
    );
}
