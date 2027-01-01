use std::sync::Arc;

use operit_host_api::HostManager::HostManager;
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_model::{ChatEntity::ChatEntity, ChatMessage::ChatMessage};
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;
use operit_store::db::AppDatabase::AppDatabase;
use operit_store::RuntimeStorePaths::RuntimeStorePaths;

#[path = "support/summary_http.rs"]
mod summary_http;

/// Verifies summary edits through an initialized runtime without changing identity or metadata.
#[test]
fn summary_memory_edits_are_persisted() {
    std::thread::Builder::new().stack_size(16 * 1024 * 1024)
        .spawn(summary_memory_edit_scenario).unwrap().join().unwrap();
}

/// Runs the summary editing scenario on its dedicated test thread.
#[tokio::main(flavor = "current_thread")]
async fn summary_memory_edit_scenario() {
    async {
            let root = std::env::temp_dir().join(format!("operit-summary-edit-{}", uuid::Uuid::new_v4()));
            let storage = Arc::new(NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
            let mut host = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()))
                .withRuntimeStorageHost(storage.clone());
            host.runtimeSqliteHost = Some(storage.clone());
            host.httpHost = Some(Arc::new(summary_http::SummaryHttpHost::default()));
            host.hostJavaScriptRuntimeHost = Some(Arc::new(operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new()));
            host.hostRuntimeTaskSchedulerHost = Some(Arc::new(operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()));
            let app = OperitApplication::newWithContext(host).await;
            operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::reloadRegistry(
                app.toolHandler.getOrCreatePackageManager(),
            ).await.unwrap();
            let database = AppDatabase::getDatabaseWithStorage(storage, RuntimeStorePaths::default()).await.unwrap();
            database.chatDao().insertChat(ChatEntity::new("chat".into(), "Summary editing".into(), 1)).await.unwrap();
            let mut holder = app.chatRuntimeHolder.lock().await;
            let core = holder.getCore(ChatRuntimeSlot::MAIN);
            core.chatHistoryDelegate
                .openChatHistory("chat".into(), true).await
                .unwrap();
            let mut summary =
                ChatMessage::new_with_markdown_timestamp("summary".into(), "Original memory".into(), 123);
            summary.inputTokens = 100;
            summary.outputTokens = 20;
            summary.completedAt = 124;
            core.chatHistoryDelegate
                .addMessageToChat(summary.clone(), Some("chat".into())).await;

            // Markdown containing protocol-like text must remain literal summary content.
            let edited = "Updated **memory**.\n\n<think>Remember this literally</think>";
            assert!(core.updateMessage("chat".into(), 123, edited.into()).await);
            let snapshot = core
                .chatHistoryDelegate
                .chatMessagesSnapshotForChat("chat".into()).await;
            assert_eq!(snapshot.len(), 1);
            let mut expected = summary;
            expected.parts = vec![operit_model::MessagePart::MessagePart::markdown(
                "part-0".into(),
                0,
                edited.into(),
            )];
            assert_eq!(
                serde_json::to_value(&snapshot[0]).unwrap(),
                serde_json::to_value(&expected).unwrap()
            );
            let parts = database
                .messagePartDao()
                .getPartsForMessage("chat", 123, 0).await
                .unwrap();
            assert_eq!(parts.len(), 1);
            assert_eq!(parts[0].content, edited);
            let persisted = database
                .messageDao()
                .getMessageByTimestamp("chat", 123).await
                .unwrap()
                .unwrap();
            assert_eq!(persisted.sender, "summary");
            assert_eq!(persisted.inputTokens, 100);
            assert_eq!(persisted.outputTokens, 20);
            assert_eq!(persisted.completedAt, 124);

            assert!(core.updateMessage("chat".into(), 123, String::new()).await);
            let parts = database
                .messagePartDao()
                .getPartsForMessage("chat", 123, 0).await
                .unwrap();
            assert_eq!(parts.len(), 1);
            assert!(parts[0].content.is_empty());
            assert!(
                !core
                    .updateMessage("chat".into(), 999, "Missing".into())
                    .await
            );

            // Editing one revision invalidates only its own delivered bubbles.
            let key = operit_model::ChatMessagePresentation::PRESENTATION_EXTENSION;
            let mut reply = ChatMessage::new_with_markdown_timestamp("ai".into(), "Old".into(), 150);
            reply.pluginExtensions.insert(key.into(), serde_json::json!({"pending": false, "bubbles": [reply.parts]}));
            reply.pluginExtensions.insert("actor".into(), serde_json::json!({"name": "Alice"}));
            let manager = core.chatHistoryDelegate.chatHistoryManager.clone();
            manager.addMessage("chat".into(), reply.clone()).await.unwrap();
            manager.addMessageVariant("chat".into(), 150, reply.clone()).await.unwrap();
            for (index, text) in [(0, "Edited"), (1, "")] {
                manager.selectMessageVariant("chat".into(), 150, index).await.unwrap();
                let opened = core.chatHistoryDelegate.loadLatestCurrentChatDisplayWindow().await;
                assert_eq!(opened.last().unwrap().pluginExtensions, reply.pluginExtensions);
                assert!(core.updateMessage("chat".into(), 150, text.into()).await);
                let live = core.chatHistoryDelegate.currentChatMessagesSnapshot().await;
                let saved = manager.loadChatMessageVariant("chat", 150, index).await.unwrap();
                for message in [live.last().unwrap(), &saved] {
                    assert_eq!(message.displayText(), text);
                    assert!(!message.pluginExtensions.contains_key(key));
                    assert_eq!(message.pluginExtensions["actor"], reply.pluginExtensions["actor"]);
                }
            }

            // An editor may outlive the display page that originally supplied its message.
            for timestamp in 200..260 {
                core.chatHistoryDelegate.chatHistoryManager.addMessage(
                    "chat".into(),
                    ChatMessage::new_with_markdown_timestamp("user".into(), format!("Input {timestamp}"), timestamp),
                ).await.unwrap();
            }
            core.chatHistoryDelegate.loadLatestCurrentChatDisplayWindow().await;
            assert!(!core.chatHistoryDelegate.currentChatMessagesSnapshot().await.iter()
                .any(|message| message.timestamp == 200));
            assert_eq!(core.previewWorkspaceChangesForMessage("chat".into(), 200).await.unwrap(), Some(Vec::new()));
            assert!(core.previewWorkspaceChangesForMessage("chat".into(), 999).await.is_err());
            assert_eq!(core.chatHistoryDelegate.chatHistoryManager.loadChatMessageVariant("chat", 200, 0).await
                .unwrap().displayText(), "Input 200");

            // A newer file snapshot must not prevent undoing the earlier message.
            let workspace = root.join("workspaces/project");
            let backup = workspace.join(".operit/backups/chat");
            std::fs::create_dir_all(&backup).unwrap();
            std::fs::write(workspace.join("keep.txt"), "latest").unwrap();
            std::fs::write(backup.join("state.json"), r#"{"turnTimestamp":259,"workspacePath":"/operitapp/workspaces/project","files":{"keep.txt":{"before":null,"after":"new"}}}"#).unwrap();
            core.bindChatToWorkspace("chat".into(), "/operitapp/workspaces/project".into()).await.unwrap();
            assert_eq!(core.previewWorkspaceChangesForMessage("chat".into(), 200).await.unwrap(), None);
            let rollback = core.rollbackToMessage("chat".into(), 200);
            drop(holder);
            assert_eq!(rollback.await.unwrap().as_deref(), Some("Input 200"));
            assert!(database.messageDao().getMessageByTimestamp("chat", 123).await.unwrap().is_some());
            assert!(database.messageDao().getMessageByTimestamp("chat", 200).await.unwrap().is_none());
            assert!(database.messageDao().getMessageByTimestamp("chat", 259).await.unwrap().is_none());
            assert_eq!(std::fs::read_to_string(workspace.join("keep.txt")).unwrap(), "latest");
    }.await;
}
