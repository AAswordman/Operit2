use super::*;

use crate::sync::SqlChatSyncStore::tests::{openTestStore, DATABASE_MUTEX};
use std::sync::mpsc;
use std::time::Duration;

const CHAT_ID: &str = "chat-variants";
const MESSAGE_TIMESTAMP: i64 = 123;

/// Metadata saves and namespace edits must never republish unrelated message bodies.
#[test]
fn memory_regression_metadata_keeps_history_out_of_sync() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (manager, database) = chatOrderFixture("metadata-only-sync");
    manager.addMessage("recent".into(), ChatMessage::new_with_markdown_timestamp("ai".into(), "x".repeat(65536), 1)).unwrap();
    let mut history = manager.loadChatHistoriesByIds(&["recent".into()]).unwrap().remove(0);
    history.title = "changed".into();
    manager.saveChatHistory(history).unwrap();
    manager.syncStore.mutatePluginExtension("fixture.owner", &operit_model::PluginExtensionTarget::PluginExtensionTarget::Chat {
        chatId: "recent".into(),
    }, Some(serde_json::json!({"edited":true}))).unwrap();
    let rows = database.store().queryScalar::<i64>("SELECT COUNT(*) FROM sync_sql_message_part_rows JOIN sync_sql_operations USING(opId) WHERE entityType='chat'", vec![]).unwrap();
    assert_eq!(rows, 0);
    assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM message_parts", vec![]).unwrap(), 1);
}

/// Bounds SQLite work on all context queries, including histories without a summary checkpoint.
#[test]
fn context_summary_lookup_runs_once_for_long_histories() {
    use rusqlite::{params, Connection, StatementStatus};
    let connection = Connection::open_in_memory().unwrap();
    connection.execute_batch("CREATE TABLE messages(chatId TEXT,sender TEXT,timestamp INTEGER);
        CREATE UNIQUE INDEX index_messages_chatId_timestamp ON messages(chatId,timestamp);
        WITH RECURSIVE n(i) AS (VALUES(1) UNION ALL SELECT i+1 FROM n WHERE i<10000)
        INSERT INTO messages SELECT 'long-chat','ai',i FROM n;
        INSERT INTO messages VALUES('other-chat','summary',10001);").unwrap();
    for summaries in [false, true] {
        if summaries {
            connection.execute("UPDATE messages SET sender='summary' WHERE chatId='long-chat' AND timestamp IN (2000,8000)", []).unwrap();
        }
        for (sql, upper, before, expectedStart, expectedEnd) in [
            (RUNTIME_CHAT_MESSAGES_SQL, None, None, if summaries { 8000 } else { 1 }, 10000),
            (RUNTIME_CHAT_MESSAGES_UP_TO_SQL, Some(6000), None, if summaries { 2000 } else { 1 }, 6000),
            (RUNTIME_CHAT_MESSAGES_UP_TO_SQL, Some(2000), None, if summaries { 2000 } else { 1 }, 2000),
            (MESSAGES_AFTER_SUMMARY_IN_RANGE_SQL, Some(4000), Some(6000), if summaries { 2001 } else { 1 }, 4000),
            (MESSAGES_AFTER_SUMMARY_IN_RANGE_SQL, None, None, if summaries { 8001 } else { 1 }, 10000),
            (MESSAGES_AFTER_SUMMARY_IN_RANGE_SQL, Some(6000), None, if summaries { 2001 } else { 1 }, 6000),
            (MESSAGES_AFTER_SUMMARY_IN_RANGE_SQL, None, Some(2000), 1, 1999),
            (MESSAGES_AFTER_SUMMARY_IN_RANGE_SQL, Some(1000), Some(6000), if summaries { 2001 } else { 1 }, 1000),
        ] {
            let mut statement = connection.prepare(sql).unwrap();
            let mut rows = match statement.parameter_count() {
                1 => statement.query(params!["long-chat"]).unwrap(),
                2 => statement.query(params!["long-chat", upper]).unwrap(),
                3 => statement.query(params!["long-chat", before, upper]).unwrap(),
                _ => unreachable!(),
            };
            let mut timestamps = Vec::<i64>::new();
            while let Some(row) = rows.next().unwrap() { timestamps.push(row.get("timestamp").unwrap()); }
            drop(rows);
            assert_eq!(timestamps, (expectedStart..=expectedEnd).collect::<Vec<_>>());
            // Count VM work instead of depending on machine speed or asserting a planner's text.
            assert!(statement.get_status(StatementStatus::VmStep) < 1_000_000,
                "summary lookup repeated per message: summaries={summaries}, steps={}",
                statement.get_status(StatementStatus::VmStep));
        }
    }
}

/// Depth lookup preserves request order and counts unselected messages, unsaved snapshots and new inserts correctly.
#[test]
fn display_depth_lookup_reads_only_ordered_message_identities() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, _) = chatOrderFixture("display-depth-identities");
    for timestamp in [10, 20, 30] {
        manager.addMessage("recent".into(), ChatMessage::new_with_markdown_timestamp("ai".into(), "body".into(), timestamp)).unwrap();
    }
    manager.addMessage("older".into(), ChatMessage::new_with_markdown_timestamp("ai".into(), "other chat".into(), 100)).unwrap();
    assert_eq!(manager.loadChatMessageDepths("recent", &[30, 10, 15, 40, 0, 20, 20]).unwrap(), [0, 2, 2, 0, 3, 1, 1]);
    assert!(manager.loadChatMessageDepths("recent", &[]).unwrap().is_empty());
    manager.addMessage("recent".into(), ChatMessage::new_with_markdown_timestamp("user".into(), "later".into(), 50)).unwrap();
    assert_eq!(manager.loadChatMessageDepths("recent", &[30, 50]).unwrap(), [1, 0]);
}

/// Keeps a completed reply's totals when an older asynchronous summary refreshes the window.
#[test]
fn summary_context_window_update_preserves_completed_reply_totals() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, _) = chatOrderFixture("summary-context-window-totals");
    manager
        .updateChatTokenCounts("older".to_string(), 100, 20, 120)
        .unwrap();
    let snapshot = manager
        .loadChatHistory("older".to_string())
        .unwrap()
        .unwrap();
    manager
        .updateChatTokenCounts("older".to_string(), 160, 50, 210)
        .unwrap();

    let compacted = manager
        .updateChatContextWindow("older".to_string(), 40)
        .unwrap();

    assert_eq!((snapshot.inputTokens, snapshot.outputTokens), (100, 20));
    assert_eq!((compacted.inputTokens, compacted.outputTokens), (160, 50));
    assert_eq!(compacted.currentWindowSize, 40);
    assert_eq!(compacted.title, snapshot.title);
    let persisted = manager
        .loadChatHistory("older".to_string())
        .unwrap()
        .unwrap();
    assert_eq!(
        (
            persisted.inputTokens,
            persisted.outputTokens,
            persisted.currentWindowSize
        ),
        (160, 50, 40)
    );
    assert!(manager
        .updateChatContextWindow("missing".to_string(), 40)
        .is_err());
}

/// Opens a chat whose binding arrives before its workspace preference record.
fn workspaceMetadataFixture(name: &str) -> (ChatHistoryManager, Arc<AppDatabase>, Workspace) {
    crate::PreferencesDataStore::installPreferenceObserverTestHost();
    let (paths, database, _) = openTestStore(name);
    let workspace = Workspace {
        id: "workspace-metadata".to_string(),
        name: "Project".to_string(),
        folders: vec![WorkspaceFolder {
            name: "project".to_string(),
            path: "/operitapp/workspaces/project".to_string(),
        }],
        createdAt: 1,
        updatedAt: 1,
    };
    let mut chat = ChatEntity::new(CHAT_ID.to_string(), "Workspace chat".to_string(), 1);
    chat.workspaceId = Some(workspace.id.clone());
    database.chatDao().insertChat(chat).unwrap();
    let manager = ChatHistoryManager::create(paths).unwrap();
    (manager, database, workspace)
}

/// Receives a real repository emission without triggering a chat-table refresh.
fn receiveWorkspaceChat(receiver: &mpsc::Receiver<Vec<ChatHistory>>) -> ChatHistory {
    let histories = receiver.recv_timeout(Duration::from_secs(2)).unwrap();
    assert_eq!(histories.len(), 1);
    histories.into_iter().next().unwrap()
}

/// Refreshes bound workspace names and paths when preference records arrive or change alone.
#[test]
fn workspace_preferences_refresh_chat_metadata_without_sql_changes() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database, mut workspace) = workspaceMetadataFixture("workspace-metadata-arrival");
    let originalChat = database.chatDao().getChatById(CHAT_ID).unwrap().unwrap();
    let histories = manager.chatHistoriesFlow().unwrap();
    let (sender, receiver) = mpsc::channel();
    let subscription = histories.subscribe(move |value| sender.send(value).unwrap());

    let initial = receiveWorkspaceChat(&receiver);
    assert_eq!(initial.workspaceId.as_deref(), Some(workspace.id.as_str()));
    assert_eq!(initial.workspaceName, None);
    assert_eq!(initial.workspacePrimaryPath, None);

    manager.workspaceStore.upsert(workspace.clone()).unwrap();
    let arrived = receiveWorkspaceChat(&receiver);
    assert_eq!(arrived.workspaceName.as_deref(), Some("Project"));
    assert_eq!(
        arrived.workspacePrimaryPath.as_deref(),
        Some("/operitapp/workspaces/project")
    );
    assert_eq!(arrived, manager.loadChatHistories().unwrap().remove(0));

    workspace.name = "Renamed project".to_string();
    workspace.folders[0].path = "/operitapp/workspaces/renamed".to_string();
    workspace.updatedAt = 2;
    manager.workspaceStore.upsert(workspace).unwrap();
    let renamed = receiveWorkspaceChat(&receiver);
    assert_eq!(renamed.workspaceName.as_deref(), Some("Renamed project"));
    assert_eq!(
        renamed.workspacePrimaryPath.as_deref(),
        Some("/operitapp/workspaces/renamed")
    );
    assert_eq!(renamed, manager.loadChatHistories().unwrap().remove(0));
    assert_eq!(
        database.chatDao().getChatById(CHAT_ID).unwrap().unwrap(),
        originalChat
    );
    histories.unsubscribe(subscription);
}

/// Keeps an unbound chat free of workspace metadata after later workspace preference changes.
#[test]
fn workspace_preferences_do_not_restore_an_unbound_chat() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database, mut workspace) = workspaceMetadataFixture("workspace-metadata-unbind");
    let histories = manager.chatHistoriesFlow().unwrap();
    let (sender, receiver) = mpsc::channel();
    let subscription = histories.subscribe(move |value| sender.send(value).unwrap());
    receiveWorkspaceChat(&receiver);
    manager.workspaceStore.upsert(workspace.clone()).unwrap();
    receiveWorkspaceChat(&receiver);

    database
        .chatDao()
        .updateChatWorkspaceId(CHAT_ID, None, 2)
        .unwrap();
    let unbound = receiveWorkspaceChat(&receiver);
    assert_eq!(unbound.workspaceId, None);
    assert_eq!(unbound.workspaceName, None);
    assert_eq!(unbound.workspacePrimaryPath, None);
    assert_eq!(manager.getWorkspaceForChat(CHAT_ID).unwrap(), None);

    workspace.name = "Updated after unbind".to_string();
    workspace.updatedAt = 3;
    manager.workspaceStore.upsert(workspace).unwrap();
    assert_eq!(histories.value(), vec![unbound.clone()]);
    assert_eq!(manager.loadChatHistories().unwrap(), vec![unbound]);
    assert_eq!(manager.getWorkspaceForChat(CHAT_ID).unwrap(), None);
    histories.unsubscribe(subscription);
}

/// Deletes an unlocked orphaned workspace chat, its messages, selection, and binding without resolving the workspace.
#[test]
fn missing_workspace_chat_deletion_preserves_lock_policy_and_removes_history() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database, workspace) = workspaceMetadataFixture("workspace-metadata-delete");
    manager.bindingStore.createLocal(CHAT_ID).unwrap();
    manager.setCurrentChatId(CHAT_ID.to_string()).unwrap();
    let message = ChatMessage::new_with_markdown_timestamp(
        "user".to_string(),
        "Orphaned conversation".to_string(),
        MESSAGE_TIMESTAMP,
    );
    database
        .messageDao()
        .insertMessage(MessageEntity::fromChatMessage(
            CHAT_ID.to_string(),
            message,
            1,
            0,
        ))
        .unwrap();
    let histories = manager.chatHistoriesFlow().unwrap();
    assert_eq!(
        histories.value()[0].workspaceId.as_deref(),
        Some(workspace.id.as_str())
    );
    assert_eq!(histories.value()[0].workspaceName, None);
    assert!(manager
        .workspaceStore
        .getById(&workspace.id)
        .unwrap()
        .is_none());

    manager.updateChatLocked(CHAT_ID.to_string(), true).unwrap();
    assert!(!manager.deleteChatHistory(CHAT_ID.to_string()).unwrap());
    assert!(database.chatDao().getChatById(CHAT_ID).unwrap().is_some());
    assert!(manager.bindingStore.contains(CHAT_ID).unwrap());

    manager
        .updateChatLocked(CHAT_ID.to_string(), false)
        .unwrap();
    assert!(manager.deleteChatHistory(CHAT_ID.to_string()).unwrap());
    assert!(database.chatDao().getChatById(CHAT_ID).unwrap().is_none());
    assert!(database
        .messageDao()
        .getMessagesForChatAsc(CHAT_ID, 80)
        .unwrap()
        .is_empty());
    assert!(histories.value().is_empty());
    assert_eq!(manager.currentChatIdFlow().unwrap(), None);
    assert!(!manager.bindingStore.contains(CHAT_ID).unwrap());
    assert!(manager.workspaceStore.getAll().unwrap().is_empty());
}

/// Missing routing metadata cannot veto offline deletion or its idempotent cleanup retry.
#[test]
fn chat_deletion_without_binding_is_durable_and_cannot_be_routed_back() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database, _) = workspaceMetadataFixture("delete-without-binding");
    assert!(!manager.bindingStore.contains(CHAT_ID).unwrap());
    manager.setCurrentChatId(CHAT_ID.into()).unwrap();
    assert!(manager.deleteChatHistory(CHAT_ID.into()).unwrap());
    assert!(manager.syncStore.chatIsDeleted(CHAT_ID).unwrap());
    assert!(manager.canDeleteChatHistory(CHAT_ID.into()).unwrap());
    assert!(manager.deleteChatHistory(CHAT_ID.into()).unwrap());
    assert_eq!(manager.currentChatIdFlow().unwrap(), None);
    assert!(database.chatDao().getChatById(CHAT_ID).unwrap().is_none());

    // A delayed route change may arrive independently; it must not recreate SQL history.
    let mut route = manager.bindingStore.createLocal("late-route-template").unwrap().operation;
    route.originDeviceId = "late-route-source".into();
    route.sequence = 1;
    route.opId = "late-route-source:1".into();
    route.entityId = CHAT_ID.into();
    route.payload["key"] = serde_json::json!(CHAT_ID);
    route.createdAt += 100_000;
    manager.bindingStore.applyBootstrapOperation(&route).unwrap();
    assert!(manager.bindingStore.contains(CHAT_ID).unwrap());
    assert!(manager.ensureRoutedChat(CHAT_ID.into()).is_err());
    assert!(database.chatDao().getChatById(CHAT_ID).unwrap().is_none());
    assert!(manager.deleteChatHistory(CHAT_ID.into()).unwrap());
    assert!(!manager.bindingStore.contains(CHAT_ID).unwrap());
}

/// Keeps one synchronized Moss identity without selecting it in the workspace.
#[test]
fn moss_opens_locally_without_moving_the_background_worker() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database, _) = workspaceMetadataFixture("moss-initialization");
    manager.setCurrentChatId(CHAT_ID.into()).unwrap();

    manager.ensureMossChat("linux-server").unwrap();
    let initial = manager.bindingStore.binding(MOSS_CHAT_ID).unwrap();
    let chat = database.chatDao().getChatById(MOSS_CHAT_ID).unwrap().unwrap();
    assert_eq!(chat.title, "moss");
    assert_eq!(initial.nodeId, "linux-server");

    manager.ensureMossChat("linux-server").unwrap();
    manager.ensureMossChat("phone").unwrap();
    assert_eq!(manager.bindingStore.binding(MOSS_CHAT_ID).unwrap(), initial);
    assert_eq!(manager.currentChatIdFlow().unwrap().as_deref(), Some(CHAT_ID));
    for at in [50, 80, 60] {
        manager.addMessage(MOSS_CHAT_ID.into(), ChatMessage::new_with_markdown_timestamp(
            "ai".into(), format!("reply {at}"), at,
        )).unwrap();
    }
    assert_eq!(manager.messageTimestampsInRange(MOSS_CHAT_ID, 50, 80, 2).unwrap(), vec![60, 80]);
    let late = manager.loadMessagesByTimestamp(MOSS_CHAT_ID, &[60]).unwrap();
    assert_eq!(late.len(), 1);
    assert_eq!(late[0].displayText(), "reply 60");
}

#[test]
fn moss_deliveries_use_the_current_variant_and_an_exclusive_cursor() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, _, _) = workspaceMetadataFixture("moss-deliveries");
    manager.ensureMossChat("phone").unwrap();
    let reply = |at: i64, name: &str| {
        let mut message = ChatMessage::new_with_markdown_timestamp("ai".into(), "answer".into(), at);
        message.pluginExtensions.insert("host.moss.artifacts".into(),
            serde_json::json!({"items":[{"name":name}]}));
        message
    };
    manager.addMessage(MOSS_CHAT_ID.into(), reply(10, "old")).unwrap();
    manager.addMessage(MOSS_CHAT_ID.into(), reply(20, "base")).unwrap();
    manager.addMessageVariant(MOSS_CHAT_ID.into(), 20, reply(20, "chosen")).unwrap();
    manager.addMessage(CHAT_ID.into(), reply(30, "workspace")).unwrap();
    manager.addMessage(MOSS_CHAT_ID.into(), ChatMessage::new_with_markdown_timestamp(
        "ai".into(), "/operitapp/outputs/test/mentioned.md".into(), 40,
    )).unwrap();
    let page = manager.mossArtifactPage(None, 1).unwrap();
    assert_eq!(page.len(), 1);
    assert_eq!(page[0].1[0]["name"], "chosen");
    let older = manager.mossArtifactPage(Some(page[0].0), 16).unwrap();
    assert_eq!(older.len(), 1);
    assert_eq!(older[0].1[0]["name"], "old");
    manager.selectMessageVariant(MOSS_CHAT_ID.into(), 20, 0).unwrap();
    assert_eq!(manager.mossArtifactPage(None, 16).unwrap()[0].1[0]["name"], "base");
}

#[test]
fn moss_sparse_review_loads_only_requested_selected_parts_in_one_snapshot() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (history, _, _) = workspaceMetadataFixture("moss-sparse");
    history.ensureMossChat("desktop").unwrap();
    assert_eq!(history.moss_latest_timestamp().unwrap(), 0);
    let message = |at, text: &str| ChatMessage::new_with_markdown_timestamp("ai".into(), text.into(), at);
    for (at, text) in [(1, "first"), (30, "unrelated"), (90, "base")] {
        history.addMessage(MOSS_CHAT_ID.into(), message(at, text)).unwrap();
    }
    history.addMessageVariant(MOSS_CHAT_ID.into(), 30, message(30, "unused")).unwrap();
    history.addMessageVariant(MOSS_CHAT_ID.into(), 90, message(90, "selected")).unwrap();
    let ids = [90, 1, 90, 25];
    let snapshot = history.messageDao.selected_snapshot(MOSS_CHAT_ID, &ids).unwrap();
    assert_eq!(snapshot.messages.len(), 2);
    assert_eq!(snapshot.variants.len(), 1);
    assert_eq!(snapshot.parts.iter().map(|p| p.content.as_str()).collect::<Vec<_>>(), ["first", "selected"]);
    let rows = history.loadMessagesByTimestamp(MOSS_CHAT_ID, &ids).unwrap();
    assert_eq!(rows[1].selectedVariantIndex, 1);
    assert_eq!(rows[1].variantCount, 2);
    assert_eq!(rows[1].displayText(), "selected");
    assert!(history.loadMessagesByTimestamp(MOSS_CHAT_ID, &[]).unwrap().is_empty());
    assert_eq!(history.moss_latest_timestamp().unwrap(), 90);
    let mut hidden = message(100, "pending");
    hidden.displayMode = operit_model::ChatMessageDisplayMode::ChatMessageDisplayMode::HIDDEN_PLACEHOLDER;
    history.addMessage(MOSS_CHAT_ID.into(), hidden).unwrap();
    assert_eq!(history.moss_latest_timestamp().unwrap(), 100);
}

#[test]
fn moss_prompt_reads_selected_final_markdown_without_altering_the_journal() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, _, _) = workspaceMetadataFixture("moss-prompt");
    manager.ensureMossChat("phone").unwrap();
    for (at, sender, text) in [(10, "user", "old"), (20, "summary", "checkpoint"), (30, "user", "recent")] {
        manager.addMessage(MOSS_CHAT_ID.into(), ChatMessage::new_with_markdown_timestamp(
            sender.into(), text.into(), at,
        )).unwrap();
    }
    let message = ChatMessage::new_with_timestamp("ai".into(), vec![
        MessagePart::markdown("draft".into(), 0, "intermediate".into()),
        MessagePart::toolCall("call".into(), 1, "x".into(), "visit_web".into(), BTreeMap::new()),
        MessagePart::toolResult("result".into(), 2, Some("x".into()), "visit_web".into(),
            "success".into(), "body".repeat(10000)),
        MessagePart::thinking("thinking".into(), 3, "thought".into()),
        MessagePart::markdown("answer".into(), 4, "done".into()),
    ], 40);
    manager.addMessage(MOSS_CHAT_ID.into(), message).unwrap();
    let snapshot = manager.loadMossPromptMessages(40, 96).unwrap();
    assert_eq!(snapshot.iter().map(ChatMessage::displayText).collect::<Vec<_>>(),
        vec!["checkpoint", "recent", "done"]);
    assert_eq!(snapshot[2].parts.len(), 1);
    // Episode lookup counts both speakers before filtering, and stops at the
    // same summary even if there is room left in the window.
    let inputs = manager.moss_recent_inputs(40).unwrap();
    assert_eq!(inputs, snapshot[1..2]);
    assert!(manager.moss_window(40, 1, true).unwrap().is_empty());
    assert_eq!(manager.moss_window(40, 2, true).unwrap(), inputs);
    assert!(manager.moss_recent_inputs(20).unwrap().is_empty());
    manager.addMessageVariant(MOSS_CHAT_ID.into(), 40,
        ChatMessage::new_with_markdown_timestamp("ai".into(), "revised".into(), 40)).unwrap();
    let updated = manager.loadMossPromptMessages(i64::MAX, 1).unwrap();
    assert_eq!(updated[1].selectedVariantIndex, 1);
    assert_eq!(updated[1].displayText(), "revised");
    assert_eq!(manager.loadChatMessageVariant(MOSS_CHAT_ID, 40, 0).unwrap().parts.len(), 5);
    manager.selectMessageVariant(MOSS_CHAT_ID.into(), 40, 0).unwrap();
    let original = manager.loadMossPromptMessages(i64::MAX, 1).unwrap();
    assert_eq!(original[1].variantCount, 2);
    assert_eq!(original[1].displayText(), "done");
    assert_eq!(manager.loadMossPromptMessages(30, 96).unwrap().len(), 2);
}

mod moss_persistence {
    use super::*;
    use crate::SyncOperationStore::{SyncClock, SyncOperation, SyncOperationKnowledge};
    use crate::sync::SqlChatSyncStore::CHAT_SYNC_DOMAIN;
    use operit_model::PluginExtensionTarget::PluginExtensionTarget;
    use serde_json::json;

    const TURN: &str = "host.moss.turn";
    const SCHEDULE: &str = "host.moss.schedule";

    /// Keep the shared fixture lock across every database close and replica switch.
    fn fixture(name: &str) -> (std::sync::MutexGuard<'static, ()>, ChatHistoryManager) {
        let guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
        let (history, _, _) = workspaceMetadataFixture(name);
        history.ensureMossChat("linux").unwrap();
        (guard, history)
    }

    /// Open the same on-disk identity with fresh Host, DAO and execution state.
    fn restart(history: ChatHistoryManager) -> ChatHistoryManager {
        let host = history.storageHost();
        let fresh = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(
            host.runtimeRootDir().unwrap(), host.workspaceRootDir().unwrap(),
        ));
        drop(history);
        AppDatabase::closeDatabase();
        ChatHistoryManager::createWithStorage(fresh.clone(), fresh, RuntimeStorePaths::default()).unwrap()
    }

    fn turn(sender: &str, at: i64, worker: &str, id: &str, status: &str) -> ChatMessage {
        let mut message = ChatMessage::new_with_markdown_timestamp(sender.into(), format!("{id} {status}"), at);
        let user_at = if sender == "user" { at } else { at - 1 };
        message.pluginExtensions.insert(TURN.into(), json!({
            "id": id, "worker": worker, "userTimestamp": user_at, "status": status,
        }));
        message
    }

    fn add(history: &ChatHistoryManager, message: ChatMessage) -> ChatMessage {
        history.addMessage(MOSS_CHAT_ID.into(), message).unwrap()
    }

    fn finish(mut message: ChatMessage, body: &str, at: i64) -> ChatMessage {
        message.replace_with_markdown(body.into());
        message.completedAt = at;
        message.pluginExtensions.get_mut(TURN).unwrap()["status"] = json!("completed");
        message
    }

    fn target(at: i64) -> PluginExtensionTarget {
        PluginExtensionTarget::Message {
            chatId: MOSS_CHAT_ID.into(), messageTimestamp: at, variantIndex: 0,
        }
    }

    fn interrupted(history: &ChatHistoryManager, worker: &str) -> Vec<i64> {
        history.interruptedMossMessages(worker).unwrap().into_iter().map(|m| m.timestamp).collect()
    }

    #[test]
    fn settling_keeps_the_old_revision_protected_without_owning_the_new_foreground() {
        let (_guard, history) = fixture("moss-settling-leases");
        let store = history.database.store();
        let ordinary = history.beginChatExecution(CHAT_ID).unwrap();
        assert!(ordinary.settleMossTurn().is_err());
        assert!(history.beginChatExecution(CHAT_ID).is_err());
        ordinary.release().unwrap();

        let old = history.beginChatExecution(MOSS_CHAT_ID).unwrap();
        let late_callback = old.clone();
        old.protectRevision(10, 0).unwrap();
        add(&history, turn("user", 10, "phone", "first", "accepted"));
        let mut previous = add(&history, turn("ai", 11, "phone", "first", "streaming"));
        old.protectRevision(11, 0).unwrap();
        assert!(history.beginChatExecution(MOSS_CHAT_ID).is_err());
        old.settleMossTurn().unwrap();
        assert!(store.withIdleConversations(|| Ok(())).is_err());
        previous.pluginExtensions.get_mut(TURN).unwrap()["status"] = json!("settling");
        previous.pluginExtensions.insert("host.moss.receipt".into(), json!({
            "id":"turn-11", "worker":"phone", "dueAt":10, "status":"running",
        }));
        previous.replace_with_markdown("waiting for the active tool".into());
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), previous.clone(), None).unwrap();

        let next = history.beginChatExecution(MOSS_CHAT_ID).unwrap();
        next.protectRevision(20, 0).unwrap();
        add(&history, turn("user", 20, "phone", "second", "accepted"));
        let current = add(&history, turn("ai", 21, "phone", "second", "streaming"));
        next.protectRevision(21, 0).unwrap();
        let pending = history.interruptedMossMessages("phone").unwrap();
        assert_eq!(pending.len(), 2);
        assert_eq!(pending[0].pluginExtensions[TURN]["status"], "settling");
        assert_eq!(pending[0].pluginExtensions["host.moss.receipt"]["status"], "running");
        assert_eq!(pending[1].pluginExtensions[TURN]["status"], "streaming");
        assert!(old.settleMossTurn().is_err());
        assert!(old.protectRevision(21, 0).is_err());
        let edit = |at| history.writePluginExtension("fixture.owner", &target(at), json!({"edited":true}));
        for at in [10, 11, 20, 21] { assert!(edit(at).is_err()); }
        let mut published = Vec::new();
        old.whileActive(|| published.push("old"));
        next.whileActive(|| published.push("new"));
        assert_eq!(published, ["new"]);

        previous.pluginExtensions.get_mut("host.moss.receipt").unwrap()["status"] = json!("completed");
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), finish(previous, "first done", 30), None).unwrap();
        old.release().unwrap();
        drop(late_callback);
        drop(old);
        edit(11).unwrap();
        assert!(edit(21).is_err());
        assert_eq!(interrupted(&history, "phone"), [21]);
        assert!(history.beginChatExecution(MOSS_CHAT_ID).is_err());
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), finish(current, "second done", 40), None).unwrap();
        drop(next);
        store.withIdleConversations(|| Ok(())).unwrap();

        let history = restart(history);
        let rows = history.loadMessagesByTimestamp(MOSS_CHAT_ID, &[10, 11, 20, 21]).unwrap();
        assert_eq!(rows.iter().map(ChatMessage::displayText).collect::<Vec<_>>(),
            ["first accepted", "first done", "second accepted", "second done"]);
        assert_eq!(rows[1].pluginExtensions[TURN]["id"], "first");
        assert_eq!(rows[1].pluginExtensions["host.moss.receipt"]["status"], "completed");
        assert_eq!(rows[3].pluginExtensions[TURN]["id"], "second");
        assert!(interrupted(&history, "phone").is_empty());
    }

    #[test]
    fn cancelling_a_new_request_and_releasing_settling_turns_out_of_order_preserves_exact_leases() {
        let (_guard, history) = fixture("moss-overlapping-leases");
        add(&history, turn("ai", 11, "phone", "first", "settling"));
        history.addMessageVariant(MOSS_CHAT_ID.into(), 11,
            ChatMessage::new_with_markdown_timestamp("ai".into(), "alternate".into(), 11)).unwrap();
        history.selectMessageVariant(MOSS_CHAT_ID.into(), 11, 0).unwrap();
        let first = history.beginChatExecution(MOSS_CHAT_ID).unwrap();
        first.protectRevision(11, 0).unwrap();
        first.settleMossTurn().unwrap();
        let second = history.beginChatExecution(MOSS_CHAT_ID).unwrap();
        add(&history, turn("ai", 21, "phone", "second", "settling"));
        second.protectRevision(21, 0).unwrap();
        second.settleMossTurn().unwrap();
        let cancelled = history.beginChatExecution(MOSS_CHAT_ID).unwrap();
        drop(cancelled.requestGuard());
        let edit = |at, variant| history.writePluginExtension("fixture.owner", &PluginExtensionTarget::Message {
            chatId: MOSS_CHAT_ID.into(), messageTimestamp: at, variantIndex: variant,
        }, json!({"edited":true}));
        assert!(edit(11, 0).is_err());
        assert!(edit(21, 0).is_err());
        edit(11, 1).unwrap();
        drop(second);
        edit(21, 0).unwrap();
        assert!(edit(11, 0).is_err());
        assert!(history.database.store().withIdleConversations(|| Ok(())).is_err());
        drop(first);
        history.database.store().withIdleConversations(|| Ok(())).unwrap();
        let history = restart(history);
        assert!(history.readPluginExtension("fixture.owner", &target(11)).unwrap().is_none());
        assert_eq!(history.loadChatMessageVariant(MOSS_CHAT_ID, 11, 1).unwrap().pluginExtensions["fixture.owner"],
            json!({"edited":true}));
    }

    #[test]
    fn restart_recovers_only_the_workers_unfinished_selected_base_replies_once() {
        let (_guard, history) = fixture("moss-worker-recovery");
        for (at, worker, status) in [
            (31, "phone", "settling"), (11, "phone", "streaming"), (21, "linux", "streaming"),
            (41, "phone", "completed"), (51, "phone", "background"), (61, "phone", "failed"),
            (71, "phone", "cancelled"), (81, "phone", "interrupted"), (91, "phone", "streaming"),
        ] {
            add(&history, turn("ai", at, worker, &format!("turn-{at}"), status));
        }
        let mut ended = turn("ai", 101, "phone", "already-ended", "settling");
        ended.completedAt = 102;
        add(&history, ended);
        add(&history, turn("user", 110, "phone", "user", "streaming"));
        history.addMessage(CHAT_ID.into(), turn("ai", 121, "phone", "ordinary", "streaming")).unwrap();
        history.addMessageVariant(MOSS_CHAT_ID.into(), 91,
            ChatMessage::new_with_markdown_timestamp("ai".into(), "chosen revision".into(), 91)).unwrap();

        let history = restart(history);
        assert_eq!(history.bindingStore.binding(MOSS_CHAT_ID).unwrap().nodeId, "linux");
        assert_eq!(interrupted(&history, "phone"), [11, 31]);
        assert_eq!(interrupted(&history, "linux"), [21]);
        assert!(interrupted(&history, "windows").is_empty());
        for mut reply in history.interruptedMossMessages("phone").unwrap() {
            reply.completedAt = 200;
            reply.pluginExtensions.get_mut(TURN).unwrap()["status"] = json!("interrupted");
            history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), reply, None).unwrap();
        }
        let history = restart(history);
        assert!(interrupted(&history, "phone").is_empty());
        assert_eq!(interrupted(&history, "linux"), [21]);
        let rows = history.loadMessagesByTimestamp(MOSS_CHAT_ID, &[11, 31, 91]).unwrap();
        assert_eq!(rows.len(), 3);
        assert!(rows[..2].iter().all(|m| m.completedAt == 200 && m.pluginExtensions[TURN]["status"] == "interrupted"));
        assert_eq!(rows[2].selectedVariantIndex, 1);
        assert_eq!(rows[2].displayText(), "chosen revision");
    }

    #[test]
    fn submission_lookup_requires_the_exact_native_user_intent_and_worker_after_restart() {
        let (_guard, history) = fixture("moss-intent-identity");
        add(&history, turn("user", 10, "phone", "intent-7", "accepted"));
        add(&history, turn("user", 20, "phone", "intent-70", "accepted"));
        add(&history, turn("user", 30, "phone-2", "intent-7", "accepted"));
        add(&history, turn("ai", 31, "phone", "intent-7", "streaming"));
        let mut unrelated = turn("user", 40, "phone", "different", "accepted");
        unrelated.pluginExtensions.insert("fixture.owner".into(), json!({"id":"intent-7","worker":"phone"}));
        add(&history, unrelated);
        history.addMessage(CHAT_ID.into(), turn("user", 50, "phone", "intent-7", "accepted")).unwrap();

        let history = restart(history);
        let clock = history.syncClock().unwrap();
        for (worker, id, expected) in [
            ("phone", "intent-7", Some(10)), ("phone", "intent-70", Some(20)),
            ("phone-2", "intent-7", Some(30)), ("phone", "intent", None),
            ("phone", "Intent-7", None), ("linux", "intent-7", None),
        ] {
            assert_eq!(history.mossSubmissionTimestamp(worker, id).unwrap(), expected, "{worker}/{id}");
        }
        assert_eq!(history.syncClock().unwrap(), clock);
    }

    // Foreground completion has a turn receipt. Only task summaries carry an
    // occurrence receipt, which requires an existing failed result on update.
    fn final_reply(draft: ChatMessage) -> ChatMessage {
        let mut reply = finish(draft, "ready", 80);
        reply.completedExecutionGeneration = 7;
        reply.inputTokens = 120;
        reply.cachedInputTokens = 90;
        reply.outputTokens = 12;
        reply.pluginExtensions.insert("host.moss.receipt".into(), json!({
            "id":"turn-11", "worker":"phone", "dueAt":10, "status":"completed", "title":"Report",
        }));
        reply.pluginExtensions.insert("host.moss.usage".into(), json!({
            "turnId":"report", "requestIndex":2, "nodeId":"phone",
            "turn":{"input":120, "cachedInput":90, "uncachedInput":30, "output":12},
            "ledger":{"id":"request-2", "originNodeId":"phone", "createdAtMs":79},
        }));
        reply.pluginExtensions.insert("host.moss.artifacts".into(), json!({"items":[{"artifactId":"report-1"}]}));
        reply.pluginExtensions.insert("host.moss.browser".into(), json!({"nodeId":"phone", "tabId":"tab-1"}));
        reply
    }

    fn task_result(attempt: u64, succeeded: bool) -> ChatMessage {
        let mut result = ChatMessage::new_with_markdown_timestamp(
            "ai".into(), format!("report attempt {attempt}"), 11,
        );
        result.completedAt = 80 + attempt as i64;
        result.pluginExtensions.insert(SCHEDULE.into(), json!({
            "taskId":"report", "dueAt":10, "worker":"linux", "attempt":attempt,
            "revision":format!("r{attempt}"), "succeeded":succeeded,
        }));
        result
    }

    #[test]
    fn task_retry_rejects_stale_attempts_and_other_occurrences_without_writing() {
        let (_guard, history) = fixture("moss-retry-rejected");
        add(&history, task_result(2, false));
        let history = restart(history);
        let original = history.loadChatMessageVariant(MOSS_CHAT_ID, 11, 0).unwrap();
        let receipt = history.syncStore.receipt().unwrap();
        let clock = history.syncClock().unwrap();
        for (field, value) in [
            ("attempt", json!(1)), ("attempt", json!(2)), ("worker", json!("phone")),
            ("taskId", json!("other-report")), ("dueAt", json!(20)),
        ] {
            let mut retry = task_result(3, true);
            retry.pluginExtensions.get_mut(SCHEDULE).unwrap()[field] = value.clone();
            let result = history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), retry, None);
            assert!(result.is_err(), "accepted invalid retry {field}={value}");
            assert_eq!(history.loadChatMessageVariant(MOSS_CHAT_ID, 11, 0).unwrap(), original);
            assert_eq!(history.syncStore.receipt().unwrap(), receipt);
            assert_eq!(history.syncClock().unwrap(), clock);
        }
        let history = restart(history);
        assert_eq!(history.loadChatMessageVariant(MOSS_CHAT_ID, 11, 0).unwrap(), original);
        assert_eq!(history.syncStore.receipt().unwrap(), receipt);
    }

    #[test]
    fn task_retry_updates_only_the_failed_base_and_preserves_message_id_selection_and_favorite() {
        let (_guard, history) = fixture("moss-retry-selected");
        let mut failed = task_result(1, false);
        failed.pluginExtensions.insert("host.moss.artifacts".into(), json!({"items":[{"artifactId":"old"}]}));
        failed.pluginExtensions.insert("host.moss.browser".into(), json!({"tabId":"old"}));
        failed.pluginExtensions.insert("host.moss.usage".into(), json!({"requestIndex":1}));
        failed.pluginExtensions.insert("fixture.owner".into(), json!({"keep":true}));
        add(&history, failed);
        let original_id = history.messageDao.getMessageByTimestamp(MOSS_CHAT_ID, 11).unwrap().unwrap().messageId;
        assert!(original_id > 0);

        // The incoming base was prepared before the user picked an earlier alternative.
        let mut retry = task_result(2, true);
        retry.pluginExtensions.insert("host.moss.usage".into(), json!({"requestIndex":2}));
        for text in ["selected by user", "another alternative"] {
            history.addMessageVariant(MOSS_CHAT_ID.into(), 11,
                ChatMessage::new_with_markdown_timestamp("ai".into(), text.into(), 11)).unwrap();
        }
        history.selectMessageVariant(MOSS_CHAT_ID.into(), 11, 1).unwrap();
        history.setMessageFavorite(MOSS_CHAT_ID.into(), 11, true).unwrap();
        let selected = history.loadChatMessagesDescUpTo(MOSS_CHAT_ID.into(), 11, 1).unwrap();
        assert_eq!(selected[0].displayText(), "selected by user");
        let history = restart(history);
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), retry.clone(), None).unwrap();
        assert_eq!(history.loadChatMessagesDescUpTo(MOSS_CHAT_ID.into(), 11, 1).unwrap(), selected);

        let history = restart(history);
        let row = history.messageDao.getMessageByTimestamp(MOSS_CHAT_ID, 11).unwrap().unwrap();
        assert_eq!((row.messageId, row.selectedVariantIndex, row.isFavorite), (original_id, 1, true));
        assert_eq!(history.loadChatMessagesDescUpTo(MOSS_CHAT_ID.into(), 11, 1).unwrap(), selected);
        let base = history.loadChatMessageVariant(MOSS_CHAT_ID, 11, 0).unwrap();
        assert_eq!(base.displayText(), retry.displayText());
        assert_eq!((base.variantCount, base.completedAt), (3, retry.completedAt));
        let mut expected = retry.pluginExtensions;
        expected.insert("fixture.owner".into(), json!({"keep":true}));
        assert_eq!(base.pluginExtensions, expected, "discard stale attempt data and retain independent edits");

        // Even a newer attempt cannot replace an already successful occurrence.
        let receipt = history.syncStore.receipt().unwrap();
        assert!(history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), task_result(3, true), None).is_err());
        assert_eq!(history.loadChatMessageVariant(MOSS_CHAT_ID, 11, 0).unwrap(), base);
        assert_eq!(history.syncStore.receipt().unwrap(), receipt);
    }

    fn assert_final(history: &ChatHistoryManager, expected: &ChatMessage) {
        let rows = history.loadMessagesByTimestamp(MOSS_CHAT_ID, &[expected.timestamp]).unwrap();
        assert_eq!(rows.len(), 1);
        let actual = &rows[0];
        assert_eq!(actual.displayText(), expected.displayText());
        assert_eq!(actual.pluginExtensions, expected.pluginExtensions);
        assert_eq!((actual.completedAt, actual.completedExecutionGeneration), (80, 7));
        assert_eq!((actual.inputTokens, actual.cachedInputTokens, actual.outputTokens), (120, 90, 12));
        let chat = history.chatDao.getChatById(MOSS_CHAT_ID).unwrap().unwrap();
        assert_eq!((chat.inputTokens, chat.outputTokens, chat.currentWindowSize), (120, 12, 4096));
        assert!(interrupted(history, "phone").is_empty());
    }

    #[test]
    fn final_commit_merges_native_receipts_with_live_plugin_edits_and_counts_usage_once() {
        let (_guard, history) = fixture("moss-final-extensions");
        let mut draft = turn("ai", 11, "phone", "report", "settling");
        draft.pluginExtensions.insert("fixture.owner".into(), json!({"revision":1}));
        draft.pluginExtensions.insert("host.moss.receipt".into(), json!({"id":"turn-11","status":"running"}));
        let draft = add(&history, draft);
        let reply = final_reply(draft);
        assert!(history.syncStore.mutatePluginExtension(
            "fixture.owner", &target(11), Some(json!({"revision":2})),
        ).unwrap());
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), reply.clone(), Some(4096)).unwrap();
        let mut expected = reply.clone();
        expected.pluginExtensions.insert("fixture.owner".into(), json!({"revision":2}));
        assert_final(&history, &expected);

        let history = restart(history);
        assert_final(&history, &expected);
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), reply.clone(), None).unwrap();
        // The native namespace merge is confined to the reserved conversation.
        history.addMessage(CHAT_ID.into(),
            ChatMessage::new_with_markdown_timestamp("ai".into(), "ordinary".into(), 11)).unwrap();
        history.commitAssistantMessageSegment(CHAT_ID.into(), reply, None).unwrap();
        let history = restart(history);
        assert_final(&history, &expected);
        let ordinary = history.loadMessagesByTimestamp(CHAT_ID, &[11]).unwrap();
        assert_eq!(ordinary[0].displayText(), "ready");
        assert!(!ordinary[0].pluginExtensions.keys().any(|key| key.starts_with("host.moss.")));
    }

    #[test]
    fn failed_final_outbox_write_leaves_a_recoverable_draft_and_no_usage_delta() {
        let (_guard, history) = fixture("moss-final-rollback");
        let draft = add(&history, turn("ai", 11, "phone", "report", "settling"));
        let reply = final_reply(draft.clone());
        let before = history.chatDao.getChatById(MOSS_CHAT_ID).unwrap().unwrap();
        let receipt = history.syncStore.receipt().unwrap();
        history.database.store().executeBatch(
            "CREATE TRIGGER reject_moss_final BEFORE INSERT ON sync_sql_operations
             BEGIN SELECT RAISE(ABORT, 'injected final outbox failure'); END;"
        ).unwrap();
        let error = history.commitAssistantMessageSegment(
            MOSS_CHAT_ID.into(), reply.clone(), Some(4096),
        ).unwrap_err();
        assert!(error.to_string().contains("injected final outbox failure"), "{error}");
        history.database.store().executeBatch("DROP TRIGGER reject_moss_final").unwrap();

        let history = restart(history);
        assert_eq!(history.syncStore.receipt().unwrap(), receipt);
        assert_eq!(history.chatDao.getChatById(MOSS_CHAT_ID).unwrap().unwrap(), before);
        assert_eq!(history.interruptedMossMessages("phone").unwrap(), [draft]);
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), reply.clone(), Some(4096)).unwrap();
        assert_final(&restart(history), &reply);
    }

    fn exported_reply(history: &ChatHistoryManager) -> SyncOperation {
        history.syncStore.operationsSince(&SyncClock::empty(), &[CHAT_SYNC_DOMAIN.into()], 16).unwrap()
            .into_iter().find(|op| op.entityType == "message" && op.entityId == format!("{MOSS_CHAT_ID}:11"))
            .expect("the selected assistant revision must have a durable sync operation")
    }

    #[test]
    fn stale_repair_and_late_stream_operations_cannot_replace_a_restarted_final_reply() {
        let (_guard, history) = fixture("moss-stale-source");
        let draft = add(&history, turn("ai", 11, "phone", "report", "streaming"));
        let stale = history.syncStore.syncSnapshot().unwrap();
        let expected_token = stale.token().unwrap();
        let partial = exported_reply(&history);
        let reply = final_reply(draft);
        history.commitAssistantMessageSegment(MOSS_CHAT_ID.into(), reply.clone(), Some(4096)).unwrap();

        let history = restart(history);
        let final_op = exported_reply(&history);
        assert_eq!(partial.originDeviceId, final_op.originDeviceId);
        assert!(partial.sequence < final_op.sequence);
        let before = history.syncStore.receipt().unwrap();
        assert!(!history.syncStore.repairSyncedSnapshot(&expected_token, &stale).unwrap());
        assert_eq!(history.syncStore.receipt().unwrap(), before);
        assert_final(&history, &reply);
        drop(stale);
        drop(history);

        // Deliver the final operation first on a new replica. The earlier
        // stream is genuinely unseen, not a duplicate filtered by its ID.
        let (paths, _, _) = openTestStore("moss-stale-receiver");
        let replica = ChatHistoryManager::create(paths).unwrap();
        replica.syncStore.applyOperation(&final_op).unwrap();
        let replica = restart(replica);
        assert_final(&replica, &reply);
        assert!(!replica.syncStore.receipt().unwrap().containsSequence(&partial.originDeviceId, partial.sequence));
        replica.syncStore.applyOperation(&partial).unwrap();
        assert_final(&replica, &reply);
        replica.syncStore.applyOperation(&final_op).unwrap();
        let replica = restart(replica);
        let receipt = replica.syncStore.receipt().unwrap();
        for op in [&partial, &final_op] {
            assert!(receipt.containsSequence(&op.originDeviceId, op.sequence));
        }
        assert_final(&replica, &reply);
    }
}

/// Creates one original reply and ordered variants with colliding part identities.
fn variantFixture(name: &str, alternateCount: i32) -> Arc<AppDatabase> {
    let (_, database, _) = openTestStore(name);
    database
        .chatDao()
        .insertChat(ChatEntity::new(
            CHAT_ID.to_string(),
            "Variants".to_string(),
            1,
        ))
        .unwrap();
    let mut message = ChatMessage::new_with_markdown_timestamp(
        "ai".to_string(),
        "original".to_string(),
        MESSAGE_TIMESTAMP,
    );
    message.roleName = "original-role".to_string();
    message.isFavorite = true;
    message.completedExecutionGeneration = 42;
    database
        .messageDao()
        .insertMessage(MessageEntity::fromChatMessage(
            CHAT_ID.to_string(),
            message.clone(),
            7,
            0,
        ))
        .unwrap();
    database
        .messagePartDao()
        .replaceParts(
            CHAT_ID,
            MESSAGE_TIMESTAMP,
            0,
            messagePartEntities(CHAT_ID, MESSAGE_TIMESTAMP, 0, &message.parts),
        )
        .unwrap();
    for index in 1..=alternateCount {
        let mut variant = ChatMessage::new_with_markdown_timestamp(
            "ai".to_string(),
            format!("revision-{index}"),
            MESSAGE_TIMESTAMP,
        );
        variant.roleName = format!("role-{index}");
        variant.provider = format!("provider-{index}");
        variant.modelName = format!("model-{index}");
        variant.inputTokens = 10 + i64::from(index);
        variant.outputTokens = 20 + i64::from(index);
        variant.cachedInputTokens = 30 + i64::from(index);
        variant.sentAt = 40 + i64::from(index);
        variant.outputDurationMs = 50 + i64::from(index);
        variant.waitDurationMs = 60 + i64::from(index);
        variant.completedAt = 70 + i64::from(index);
        database
            .messageVariantDao()
            .insertVariant(MessageVariantEntity::fromChatMessage(
                CHAT_ID.to_string(),
                MESSAGE_TIMESTAMP,
                index,
                variant.clone(),
                0,
            ))
            .unwrap();
        database
            .messagePartDao()
            .replaceParts(
                CHAT_ID,
                MESSAGE_TIMESTAMP,
                index,
                messagePartEntities(CHAT_ID, MESSAGE_TIMESTAMP, index, &variant.parts),
            )
            .unwrap();
    }
    database
}

/// Runs the exact persistence mutation used by the chat history manager.
fn deleteRevision(database: &AppDatabase, index: i32) -> ChatHistoryManagerResult<()> {
    let base = database
        .messageDao()
        .getMessageByTimestamp(CHAT_ID, MESSAGE_TIMESTAMP)
        .unwrap()
        .unwrap();
    let variants = database
        .messageVariantDao()
        .getVariantsForMessage(CHAT_ID, MESSAGE_TIMESTAMP)
        .unwrap();
    deleteMessageVariantRevision(database.store(), &base, &variants, index)
}

/// Captures every persisted message field, variant, and part for mutation assertions.
fn snapshot(
    database: &AppDatabase,
) -> (
    MessageEntity,
    Vec<MessageVariantEntity>,
    Vec<MessagePartEntity>,
) {
    (
        database
            .messageDao()
            .getMessageByTimestamp(CHAT_ID, MESSAGE_TIMESTAMP)
            .unwrap()
            .unwrap(),
        database
            .messageVariantDao()
            .getVariantsForMessage(CHAT_ID, MESSAGE_TIMESTAMP)
            .unwrap(),
        database.messagePartDao().getPartsForChat(CHAT_ID).unwrap(),
    )
}

/// Checks contiguous revision identities, selected state, and the matching structured content.
fn assertRevisions(database: &AppDatabase, selectedIndex: i32, contents: &[&str]) {
    let (base, variants, parts) = snapshot(database);
    assert_eq!(base.selectedVariantIndex, selectedIndex);
    assert_eq!(
        variants
            .iter()
            .map(|variant| variant.variantIndex)
            .collect::<Vec<_>>(),
        (1..contents.len() as i32).collect::<Vec<_>>()
    );
    assert_eq!(
        parts
            .iter()
            .map(|part| part.variantIndex)
            .collect::<Vec<_>>(),
        (0..contents.len() as i32).collect::<Vec<_>>()
    );
    assert_eq!(
        parts
            .iter()
            .map(|part| part.content.as_str())
            .collect::<Vec<_>>(),
        contents
    );
}

/// Promotes the first alternate while preserving the original message identity and chat flags.
#[test]
fn deleting_original_promotes_metadata_and_parts_and_reindexes_alternates() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let database = variantFixture("delete-original", 3);
    let (original, variants, _) = snapshot(&database);
    deleteRevision(&database, 0).unwrap();
    assertRevisions(&database, 0, &["revision-1", "revision-2", "revision-3"]);
    let (promoted, remaining, _) = snapshot(&database);
    assert_eq!(promoted.messageId, original.messageId);
    assert_eq!(promoted.timestamp, original.timestamp);
    assert_eq!(promoted.orderIndex, original.orderIndex);
    assert_eq!(promoted.isFavorite, original.isFavorite);
    assert_eq!(
        promoted.completedExecutionGeneration,
        original.completedExecutionGeneration
    );
    assert_eq!(promoted.roleName, variants[0].roleName);
    assert_eq!(promoted.provider, variants[0].provider);
    assert_eq!(promoted.modelName, variants[0].modelName);
    assert_eq!(promoted.inputTokens, variants[0].inputTokens);
    assert_eq!(promoted.outputTokens, variants[0].outputTokens);
    assert_eq!(promoted.cachedInputTokens, variants[0].cachedInputTokens);
    assert_eq!(promoted.sentAt, variants[0].sentAt);
    assert_eq!(promoted.outputDurationMs, variants[0].outputDurationMs);
    assert_eq!(promoted.waitDurationMs, variants[0].waitDurationMs);
    assert_eq!(promoted.completedAt, variants[0].completedAt);
    assert_eq!(remaining[0].variantId, variants[1].variantId);
    assert_eq!(remaining[1].variantId, variants[2].variantId);
}

/// Selects the next remaining revision after deleting a middle alternate.
#[test]
fn deleting_middle_reindexes_parts_and_selects_next_revision() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let database = variantFixture("delete-middle", 3);
    deleteRevision(&database, 2).unwrap();
    assertRevisions(&database, 2, &["original", "revision-1", "revision-3"]);
}

/// Selects the preceding revision after deleting the last alternate.
#[test]
fn deleting_last_selects_previous_revision() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let database = variantFixture("delete-last", 3);
    deleteRevision(&database, 3).unwrap();
    assertRevisions(&database, 2, &["original", "revision-1", "revision-2"]);
}

/// Supports deleting either revision from a two-revision message without deleting the message.
#[test]
fn deleting_from_two_revisions_keeps_one_complete_reply() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    for (deletedIndex, expected) in [(0, "revision-1"), (1, "original")] {
        let database = variantFixture("delete-two", 1);
        deleteRevision(&database, deletedIndex).unwrap();
        assertRevisions(&database, 0, &[expected]);
    }
}

/// Repeated original deletion promotes each survivor and keeps all part indices navigable.
#[test]
fn repeated_deletion_preserves_contiguous_revision_indices() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let database = variantFixture("delete-repeated", 3);
    deleteRevision(&database, 1).unwrap();
    assertRevisions(&database, 1, &["original", "revision-2", "revision-3"]);
    deleteRevision(&database, 0).unwrap();
    assertRevisions(&database, 0, &["revision-2", "revision-3"]);
    deleteRevision(&database, 0).unwrap();
    assertRevisions(&database, 0, &["revision-3"]);
    assert!(deleteRevision(&database, 0).is_err());
    assertRevisions(&database, 0, &["revision-3"]);
}

/// Rejects nonexistent revision indices and sole-revision deletion without any mutation.
#[test]
fn invalid_deletion_leaves_persisted_message_unchanged() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let database = variantFixture("delete-invalid", 2);
    let before = snapshot(&database);
    for index in [-1, 3, 100] {
        assert!(matches!(
            deleteRevision(&database, index),
            Err(ChatHistoryManagerError::IllegalArgument(_))
        ));
        assert_eq!(snapshot(&database), before);
    }
    let database = variantFixture("delete-sole", 0);
    let before = snapshot(&database);
    assert!(matches!(
        deleteRevision(&database, 0),
        Err(ChatHistoryManagerError::IllegalState(_))
    ));
    assert_eq!(snapshot(&database), before);
}

/// Rolls back promotion, deletion, parts migration, and reindexing on a database write failure.
#[test]
fn failed_reindex_rolls_back_the_entire_revision_deletion() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let database = variantFixture("delete-atomic", 3);
    database.store().executeBatch(
        "CREATE TRIGGER reject_revision_reindex BEFORE UPDATE ON message_variants BEGIN SELECT RAISE(ABORT, 'test reindex failure'); END;",
    ).unwrap();
    let before = snapshot(&database);
    for index in [0, 1] {
        assert!(deleteRevision(&database, index).is_err());
        assert_eq!(snapshot(&database), before);
    }
}

/// Creates a manually ordered sidebar with a pinned chat above two ordinary chats.
fn chatOrderFixture(name: &str) -> (ChatHistoryManager, Arc<AppDatabase>) {
    let (paths, database, _) = openTestStore(name);
    let manager = ChatHistoryManager::create(paths).unwrap();
    for (index, id) in ["pinned", "recent", "older"].into_iter().enumerate() {
        let mut chat = ChatEntity::new(id.to_string(), id.to_string(), 1);
        chat.displayOrder = index as i64;
        chat.pinned = id == "pinned";
        chat.pluginExtensions.insert(
            "fixture.owner".to_string(),
            serde_json::json!({"opaque": id}),
        );
        database.chatDao().insertChat(chat).unwrap();
    }
    (manager, database)
}

/// Builds archive records that span a summary and a selected alternate revision.
fn streamedArchiveMessage(index: i32) -> OperitArchivedMessage {
    let timestamp = i64::MIN + i64::from(index);
    let sender = if index == 1 { "summary" } else { "ai" };
    let mut base = ChatMessage::new_with_markdown_timestamp(sender.into(), format!("base-{index}"), timestamp);
    base.pluginExtensions.insert("fixture.base".into(), serde_json::json!({"index": index}));
    let variants = if index == CHAT_ARCHIVE_BATCH_SIZE {
        base.selectedVariantIndex = 1;
        base.variantCount = 2;
        let mut revision = ChatMessage::new_with_markdown_timestamp("ai".into(), "alternate".into(), timestamp);
        revision.pluginExtensions.insert("fixture.variant".into(), serde_json::json!({"selected": true}));
        let row = MessageVariantEntity::fromChatMessage(String::new(), timestamp, 1, revision.clone(), 0);
        vec![OperitArchivedMessageVariant::fromEntity(row, revision.parts)]
    } else {
        Vec::new()
    };
    OperitArchivedMessage { baseMessage: base, variants }
}

/// Streams a complete history across a page boundary and journals only one batch per operation.
#[test]
fn streamed_chat_messages_round_trip_with_bounded_sync() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("streamed-chat-round-trip");
    let chatId = manager.importChatMessages("Streamed chat".into(), |push| {
        for index in 0..=CHAT_ARCHIVE_BATCH_SIZE {
            push(streamedArchiveMessage(index))?;
        }
        Ok(())
    }).unwrap();
    assert!(manager.bindingStore.contains(&chatId).unwrap());
    let chat = database.chatDao().getChatById(&chatId).unwrap().unwrap();
    assert_eq!(chat.title, "Streamed chat");

    let mut index = 0;
    manager.exportChatMessages(&chatId, |message| {
        assert_eq!(message, streamedArchiveMessage(index));
        index += 1;
        Ok(())
    }).unwrap();
    assert_eq!(index, CHAT_ARCHIVE_BATCH_SIZE + 1);
    let batchSizes = database.store().queryRows(
        "SELECT COUNT(*) FROM sync_sql_message_rows WHERE chatId = ?1 GROUP BY opId ORDER BY COUNT(*)",
        sqliteParams![chatId],
    ).unwrap().iter().map(|row| row.get::<_, i32>(0).unwrap()).collect::<Vec<_>>();
    assert_eq!(batchSizes, [1, CHAT_ARCHIVE_BATCH_SIZE]);
}

/// Replacing an existing conversation must roll back both the reset and flushed pages on failure.
#[test]
fn streamed_chat_replacement_is_atomic() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("streamed-replacement");
    let id = manager.importChatMessages("Original".into(), |push| push(streamedArchiveMessage(0))).unwrap();
    let mut metadata = manager.buildOperitArchivedChat(manager.loadChatHistories().unwrap().into_iter()
        .find(|chat| chat.id == id).unwrap()).unwrap();
    metadata.messages.clear();
    metadata.title = "Updated".into();
    let clock = manager.syncClock().unwrap();
    let result = manager.importArchivedChatStream(&metadata, |push| {
        for index in 1..=CHAT_ARCHIVE_BATCH_SIZE { push(streamedArchiveMessage(index))?; }
        Err("source failed".into())
    });
    assert_eq!(result.unwrap_err(), "source failed");
    assert_eq!(manager.syncClock().unwrap(), clock);
    assert_eq!(database.chatDao().getChatById(&id).unwrap().unwrap().title, "Original");
    manager.importArchivedChatStream(&metadata, |push| {
        for index in (1..=CHAT_ARCHIVE_BATCH_SIZE + 1).rev() { push(streamedArchiveMessage(index))?; }
        Ok(())
    }).unwrap();
    assert_eq!(manager.getTotalMessageCount().unwrap() as i32, CHAT_ARCHIVE_BATCH_SIZE + 1);
    assert_eq!(database.chatDao().getChatById(&id).unwrap().unwrap().title, "Updated");
}

/// Rolls back already journaled batches when either the reader or plugin validation fails.
#[test]
fn streamed_chat_messages_roll_back_after_a_flushed_batch() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("streamed-chat-rollback");
    let clock = manager.syncClock().unwrap();
    for readerFails in [true, false] {
        let error = manager.importChatMessages("Failed stream".into(), |push| {
            for index in 0..CHAT_ARCHIVE_BATCH_SIZE {
                push(streamedArchiveMessage(index))?;
            }
            if readerFails {
                return Err("reader failed".to_string());
            }
            let mut message = streamedArchiveMessage(CHAT_ARCHIVE_BATCH_SIZE);
            message.variants[0].pluginExtensions.insert("fixture.variant".into(), serde_json::Value::Null);
            push(message)
        }).unwrap_err();
        if readerFails {
            assert_eq!(error, "reader failed");
        } else {
            assert!(error.contains("requires a nonempty owner and a JSON object"));
        }
        assert_eq!(manager.getTotalChatCount().unwrap(), 3);
        assert_eq!(manager.getTotalMessageCount().unwrap(), 0);
        assert_eq!(manager.syncClock().unwrap(), clock);
        assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM sync_sql_operations", vec![]).unwrap(), 0);
    }
}

/// Deletes obsolete drafts with terminal sync facts and commits replacements under fresh identities.
#[test]
fn new_chat_replacement_deletes_old_ids_and_preserves_named_empty_histories() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("replace-blank-draft");
    let mut draft = ChatEntity::new("draft".into(), String::new(), 5);
    draft.displayOrder = 99;
    draft.pluginExtensions.insert("fixture.owner".into(), serde_json::json!({"retained": true}));
    database.chatDao().insertChat(draft.clone()).unwrap();
    database.chatDao().insertChat(ChatEntity::new("named".into(), "Earlier conversation".into(), 500)).unwrap();
    let named = database.chatDao().getAllChatsDirectly().unwrap().into_iter()
        .filter(|chat| chat.id != "draft").collect::<Vec<_>>();
    assert_eq!(manager.emptyChatDraftIds(None).unwrap(), vec!["draft"]);
    assert!(manager.deleteChatHistory("draft".into()).unwrap());
    assert!(manager.chatIsDeleted("draft").unwrap());
    assert!(!manager.chatExists("draft".into()).unwrap());
    let replacement = manager.newChatDraft("New Chat".into(), BTreeMap::new(), None, None).unwrap();
    assert_ne!(replacement.id, "draft");
    let replacement = manager.commitChatDraft(replacement, None).unwrap();
    assert!(manager.chatExists(replacement.id.clone()).unwrap());
    assert!(!manager.chatIsDeleted(&replacement.id).unwrap());
    for chat in named {
        assert_eq!(database.chatDao().getChatById(&chat.id).unwrap().unwrap(), chat);
    }
    assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM sync_sql_operations WHERE entityId='draft' AND operation='delete'", sqliteParams![]).unwrap(), 1);
}

/// Keeps workspace boundaries and preserves protected drafts, branches, and assistant-only histories.
#[test]
fn empty_chat_cleanup_respects_workspace_protection_and_all_message_senders() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("replace-blank-workspace");
    for (id, workspace, timestamp) in [("current", None, 1), ("newer", None, 2), ("bound", Some("workspace"), 3)] {
        let mut chat = ChatEntity::new(id.into(), if id == "newer" { "New Chat".into() } else { String::new() }, timestamp);
        chat.workspaceId = workspace.map(str::to_string);
        database.chatDao().insertChat(chat).unwrap();
    }
    for id in ["locked-draft", "pinned-draft", "parent-draft", MOSS_CHAT_ID] {
        let mut chat = ChatEntity::new(id.into(), "New Chat".into(), 4);
        chat.locked = id == "locked-draft";
        chat.pinned = id == "pinned-draft";
        database.chatDao().insertChat(chat).unwrap();
    }
    let mut child = ChatEntity::new("child".into(), "Named branch".into(), 5);
    child.parentChatId = Some("parent-draft".into());
    database.chatDao().insertChat(child).unwrap();
    let mut drafts = manager.emptyChatDraftIds(None).unwrap();
    drafts.sort();
    assert_eq!(drafts, vec!["current", "newer"]);
    assert_eq!(manager.emptyChatDraftIds(Some("workspace")).unwrap(), vec!["bound"]);
    assert!(manager.emptyChatDraftIds(Some("missing")).unwrap().is_empty());
    for id in ["current", "newer"] {
        manager.addMessage(id.into(), ChatMessage::new_with_markdown_timestamp("ai".into(), "opening".into(), 100)).unwrap();
    }
    assert!(manager.emptyChatDraftIds(None).unwrap().is_empty());
}

/// Detaches one branch while retaining its messages, descendants, and all other metadata.
#[test]
fn promote_chat_to_root_preserves_contents_and_publishes_metadata() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("promote-chat-to-root");
    database.store().execute(
        "UPDATE chats SET parentChatId = 'pinned', workspaceId = 'workspace', locked = 1, pinned = 1, \"group\" = 'folder' WHERE id = 'recent'",
        sqliteParams![],
    ).unwrap();
    database.store().execute(
        "UPDATE chats SET parentChatId = 'recent' WHERE id = 'older'",
        sqliteParams![],
    ).unwrap();
    manager.addMessage("recent".to_string(), ChatMessage::new_with_markdown_timestamp(
        "user".to_string(), "retained message".to_string(), 100,
    )).unwrap();
    let mut expected = database.chatDao().getChatById("recent").unwrap().unwrap();
    let parent = database.chatDao().getChatById("pinned").unwrap();
    let child = database.chatDao().getChatById("older").unwrap();
    let messages = manager.loadChatMessagesRange("recent".to_string(), "asc".to_string(), 0, 79).unwrap();
    let clock = manager.syncClock().unwrap();
    let histories = manager.chatHistoriesFlow().unwrap();

    manager.promoteChatToRoot("recent".to_string()).unwrap();

    let promoted = database.chatDao().getChatById("recent").unwrap().unwrap();
    expected.parentChatId = None;
    expected.updatedAt = promoted.updatedAt;
    assert_eq!(promoted, expected);
    assert_eq!(database.chatDao().getChatById("pinned").unwrap(), parent);
    assert_eq!(database.chatDao().getChatById("older").unwrap(), child);
    assert_eq!(manager.loadChatMessagesRange("recent".to_string(), "asc".to_string(), 0, 79).unwrap(), messages);
    assert!(manager.getBranches("pinned".to_string()).unwrap().is_empty());
    assert_eq!(manager.getBranches("recent".to_string()).unwrap()[0].id, "older");
    assert_eq!(histories.value().into_iter().find(|chat| chat.id == "recent").unwrap().parentChatId, None);
    assert_ne!(manager.syncClock().unwrap(), clock);
    let synced: i64 = database.store().queryScalar(
        "SELECT COUNT(*) FROM sync_sql_chat_rows WHERE id = 'recent' AND parentChatId IS NULL",
        sqliteParams![],
    ).unwrap();
    assert_eq!(synced, 1);
    assert!(manager.promoteChatToRoot("missing".to_string()).is_err());
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
fn sidebarChatIds(manager: &ChatHistoryManager) -> Vec<String> {
    manager
        .chatHistoriesFlow()
        .unwrap()
        .value()
        .into_iter()
        .map(|chat| chat.id)
        .collect()
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[test]
fn new_user_message_promotes_chat_below_pins_and_preserves_metadata() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("chat-order-user-send");
    let original = database.chatDao().getChatById("older").unwrap().unwrap();
    let recent = database.chatDao().getChatById("recent").unwrap().unwrap();
    manager
        .addMessage(
            "older".to_string(),
            ChatMessage::new_with_markdown_timestamp("user".to_string(), "hello".to_string(), 100),
        )
        .unwrap();

    assert_eq!(sidebarChatIds(&manager), ["pinned", "older", "recent"]);
    let promoted = database.chatDao().getChatById("older").unwrap().unwrap();
    assert!(promoted.displayOrder < recent.displayOrder);
    assert_eq!(
        promoted.clone(),
        ChatEntity {
            group: None,
            displayOrder: promoted.displayOrder,
            updatedAt: promoted.updatedAt,
            ..original
        }
    );
    assert_eq!(
        database.chatDao().getChatById("recent").unwrap().unwrap(),
        recent
    );
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[test]
fn successive_user_sends_follow_send_order_even_with_negative_display_orders() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("chat-order-successive-sends");
    // A saved order can be smaller than the negated current time. Promotion must
    // still move ahead of it rather than relying solely on the wall clock.
    database
        .chatDao()
        .updateChatOrder("recent", -9_000_000_000_000_000)
        .unwrap();
    for (index, id) in ["older", "recent", "older"].into_iter().enumerate() {
        manager
            .addMessage(
                id.to_string(),
                ChatMessage::new_with_markdown_timestamp(
                    "user".to_string(),
                    "hello".to_string(),
                    100 + index as i64,
                ),
            )
            .unwrap();
        let expectedOther = if id == "older" { "recent" } else { "older" };
        assert_eq!(sidebarChatIds(&manager), ["pinned", id, expectedOther]);
    }
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[test]
fn replies_edits_and_duplicate_user_saves_do_not_promote_chat() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("chat-order-no-promote-on-update");
    let userMessage =
        ChatMessage::new_with_markdown_timestamp("user".to_string(), "original".to_string(), 100);
    manager.addMessage("older".into(), userMessage.clone()).unwrap();
    let latest = ChatMessage::new_with_markdown_timestamp("user".into(), "latest".into(), 101);
    manager.addMessage("recent".into(), latest).unwrap();
    let order = || database.chatDao().getChatById("older").unwrap().unwrap().displayOrder;
    let savedOrder = order();
    let edited = ChatMessage::new_with_markdown_timestamp("user".into(), "edited".into(), 100);
    manager.updateMessage("older".into(), edited).unwrap();
    manager.addMessage("older".into(), userMessage).unwrap();
    for (index, sender) in ["ai", "summary", "tool"].into_iter().enumerate() {
        let mut message = ChatMessage::new_with_markdown_timestamp(
            sender.to_string(),
            "reply".to_string(),
            102 + index as i64,
        );
        manager
            .addMessage("older".to_string(), message.clone())
            .unwrap();
        message.completedAt = 200;
        manager.updateMessage("older".to_string(), message).unwrap();
        assert_eq!(sidebarChatIds(&manager), ["pinned", "recent", "older"]);
        assert_eq!(order(), savedOrder);
    }
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[test]
fn new_background_user_message_promotes_chat_through_update_path() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("chat-order-background-send");
    let message = ChatMessage::new_with_markdown_timestamp(
        "user".to_string(),
        "background send".to_string(),
        100,
    );
    manager
        .updateMessage("older".to_string(), message.clone())
        .unwrap();
    assert_eq!(sidebarChatIds(&manager), ["pinned", "older", "recent"]);
    let savedOrder = database
        .chatDao()
        .getChatById("older")
        .unwrap()
        .unwrap()
        .displayOrder;
    manager.updateMessage("older".to_string(), message).unwrap();
    assert_eq!(
        database
            .chatDao()
            .getChatById("older")
            .unwrap()
            .unwrap()
            .displayOrder,
        savedOrder
    );
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[test]
fn user_send_in_pinned_chat_moves_it_to_front_without_unpinning() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("chat-order-pinned-send");
    manager.updateChatPinned("older".to_string(), true).unwrap();
    assert_eq!(sidebarChatIds(&manager), ["pinned", "older", "recent"]);
    manager
        .addMessage(
            "older".to_string(),
            ChatMessage::new_with_markdown_timestamp("user".to_string(), "hello".to_string(), 100),
        )
        .unwrap();
    assert_eq!(sidebarChatIds(&manager), ["older", "pinned", "recent"]);
    assert!(
        database
            .chatDao()
            .getChatById("older")
            .unwrap()
            .unwrap()
            .pinned
    );
}

/// Leaves no message, part, sidebar change, or sync operation when either write stage fails.
#[test]
fn message_insert_and_sync_failure_leave_no_partial_message() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    for table in ["message_parts", "sync_sql_operations"] {
        let (manager, database) = chatOrderFixture(&format!("atomic-message-insert-{table}"));
        let chatBefore = database.chatDao().getChatById("older").unwrap();
        let clockBefore = manager.syncClock().unwrap();
        database.store().executeBatch(&format!(
            "CREATE TRIGGER reject_write BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT, 'injected write failure'); END;"
        )).unwrap();
        let message =
            ChatMessage::new_with_markdown_timestamp("user".to_string(), "hello".to_string(), 100);
        assert!(manager.addMessage("older".to_string(), message).is_err());
        assert!(database
            .messageDao()
            .getMessageByTimestamp("older", 100)
            .unwrap()
            .is_none());
        assert!(database
            .messagePartDao()
            .getPartsForChat("older")
            .unwrap()
            .is_empty());
        assert_eq!(database.chatDao().getChatById("older").unwrap(), chatBefore);
        assert_eq!(manager.syncClock().unwrap(), clockBefore);
    }
}

/// Preserves the old metadata, contents, and clock when replacing revision parts fails.
#[test]
fn failed_message_update_keeps_the_complete_previous_revision() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("atomic-message-update");
    let mut message =
        ChatMessage::new_with_markdown_timestamp("ai".to_string(), "original".to_string(), 100);
    message.provider = "original-provider".to_string();
    manager
        .addMessage("older".to_string(), message.clone())
        .unwrap();
    let before = manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).unwrap();
    let clockBefore = manager.syncClock().unwrap();
    database.store().executeBatch(
        "CREATE TRIGGER reject_parts BEFORE INSERT ON message_parts BEGIN SELECT RAISE(ABORT, 'injected part failure'); END;"
    ).unwrap();
    message.provider = "changed-provider".to_string();
    message.replace_with_markdown("changed".to_string());
    assert!(manager.updateMessage("older".to_string(), message).is_err());
    assert_eq!(manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).unwrap(), before);
    assert_eq!(manager.syncClock().unwrap(), clockBefore);
}

/// Saves empty replies and reads historical revisions without part rows.
#[test]
fn empty_and_missing_message_parts_remain_readable() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("atomic-empty-message");
    let mut message =
        ChatMessage::new_with_markdown_timestamp("ai".to_string(), String::new(), 100);
    message.parts.clear();
    manager.updateMessage("older".to_string(), message.clone()).unwrap();
    manager.addMessageVariant("older".to_string(), 100, message).unwrap();
    let loaded = manager
        .loadChatMessagesDesc("older".to_string(), 10, None)
        .unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].selectedVariantIndex, 1);
    assert_eq!(loaded[0].parts.len(), 1);
    assert_eq!(loaded[0].displayText(), "");
    database.store().executeBatch("DELETE FROM message_parts WHERE chatId = 'older' AND messageTimestamp = 100").unwrap();
    let loaded = manager.loadChatMessagesDesc("older".to_string(), 10, None).unwrap();
    assert_eq!(loaded[0].selectedVariantIndex, 1);
    assert!(loaded[0].parts.is_empty());
    manager.exportChatHistoriesToJson().unwrap();
    manager.selectMessageVariant("older".to_string(), 100, 0).unwrap();
}

/// Keeps the base selection and variant numbering unchanged after a failed regenerated response.
#[test]
fn failed_variant_insert_does_not_leave_an_empty_revision() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("atomic-message-variant");
    let message =
        ChatMessage::new_with_markdown_timestamp("ai".to_string(), "original".to_string(), 100);
    manager
        .addMessage("older".to_string(), message.clone())
        .unwrap();
    let before = manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).unwrap();
    let clockBefore = manager.syncClock().unwrap();
    database.store().executeBatch(
        "CREATE TRIGGER reject_variant_parts BEFORE INSERT ON message_parts WHEN NEW.variantIndex > 0 BEGIN SELECT RAISE(ABORT, 'injected variant failure'); END;"
    ).unwrap();
    assert!(manager
        .addMessageVariant("older".to_string(), 100, message.clone())
        .is_err());
    assert!(database
        .messageVariantDao()
        .getVariantsForMessage("older", 100)
        .unwrap()
        .is_empty());
    assert_eq!(manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).unwrap(), before);
    assert_eq!(manager.syncClock().unwrap(), clockBefore);
    database
        .store()
        .executeBatch("DROP TRIGGER reject_variant_parts")
        .unwrap();
    assert_eq!(
        manager
            .addMessageVariant("older".to_string(), 100, message)
            .unwrap(),
        1
    );
}

/// Preserves message metadata, every revision, and sync state when any deletion stage fails.
#[test]
fn failed_message_deletions_preserve_parts_and_variants() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    for mode in 0..3 {
        let (manager, database) = chatOrderFixture(&format!("atomic-message-delete-{mode}"));
        let message =
            ChatMessage::new_with_markdown_timestamp("ai".to_string(), "original".to_string(), 100);
        manager
            .addMessage("older".to_string(), message.clone())
            .unwrap();
        manager
            .addMessageVariant("older".to_string(), 100, message)
            .unwrap();
        let before = manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).unwrap();
        let clockBefore = manager.syncClock().unwrap();
        database.store().executeBatch(
            "CREATE TRIGGER reject_delete BEFORE DELETE ON messages BEGIN SELECT RAISE(ABORT, 'injected delete failure'); END;"
        ).unwrap();
        let result = match mode {
            0 => manager.deleteMessage("older".to_string(), 100),
            1 => manager.deleteMessagesFrom("older".to_string(), 100),
            2 => manager.clearChatMessages("older".to_string()),
            _ => unreachable!(),
        };
        assert!(result.is_err());
        assert_eq!(manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).unwrap(), before);
        assert_eq!(
            database
                .messagePartDao()
                .getPartsForMessage("older", 100, 0)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            database
                .messagePartDao()
                .getPartsForMessage("older", 100, 1)
                .unwrap()
                .len(),
            1
        );
        assert_eq!(manager.syncClock().unwrap(), clockBefore);
    }
}

/// Preserves page boundaries and summary context selection when loading transaction snapshots.
#[test]
fn message_snapshots_preserve_paging_and_summary_boundaries() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, _) = chatOrderFixture("message-snapshot-boundaries");
    for (timestamp, sender) in [
        (100, "user"),
        (200, "summary"),
        (300, "ai"),
        (400, "summary"),
        (500, "user"),
    ] {
        let message = ChatMessage::new_with_markdown_timestamp(
            sender.to_string(),
            timestamp.to_string(),
            timestamp,
        );
        manager.addMessage("older".to_string(), message).unwrap();
    }
    let newest = manager
        .loadChatMessagesDesc("older".to_string(), 2, None)
        .unwrap();
    assert_eq!(
        newest
            .iter()
            .map(|message| message.timestamp)
            .collect::<Vec<_>>(),
        [500, 400]
    );
    let older = manager
        .loadOlderChatMessages("older".to_string(), 400, 2)
        .unwrap();
    assert_eq!(
        older
            .iter()
            .map(|message| message.timestamp)
            .collect::<Vec<_>>(),
        [200, 300]
    );
    let context = manager
        .loadRuntimeChatMessages("older".to_string())
        .unwrap();
    assert_eq!(
        context
            .iter()
            .map(|message| message.timestamp)
            .collect::<Vec<_>>(),
        [400, 500]
    );
    for (before, through, expected) in [
        (Some(400), None, vec![300]),
        (None, Some(300), vec![300]),
        (Some(500), Some(300), vec![]),
    ] {
        let context = manager
            .loadMessagesAfterLatestSummaryInRange("older".to_string(), before, through)
            .unwrap();
        assert_eq!(
            context
                .iter()
                .map(|message| message.timestamp)
                .collect::<Vec<_>>(),
            expected
        );
    }
}

/// Imports an empty reply and preserves existing chat and sync state if its write fails.
#[test]
fn empty_reply_import_is_atomic() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, database) = chatOrderFixture("atomic-incomplete-import");
    let message =
        ChatMessage::new_with_markdown_timestamp("ai".to_string(), "original".to_string(), 100);
    manager
        .addMessage("older".to_string(), message.clone())
        .unwrap();
    let before = manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).unwrap();
    let clockBefore = manager.syncClock().unwrap();
    let chat = database.chatDao().getChatById("older").unwrap().unwrap();
    let message = MessageEntity::fromChatMessage("older".to_string(), message, 0, 0);
    database.store().executeBatch(
        "CREATE TRIGGER reject_empty_parts BEFORE INSERT ON message_parts WHEN NEW.content = '' BEGIN SELECT RAISE(ABORT, 'injected import failure'); END;"
    ).unwrap();
    assert!(manager
        .syncStore
        .commitImportedChatRecords(chat.clone(), vec![message.clone()], Vec::new(), Vec::new())
        .is_err());
    assert_eq!(manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).unwrap(), before);
    assert_eq!(manager.syncClock().unwrap(), clockBefore);
    database.store().executeBatch("DROP TRIGGER reject_empty_parts").unwrap();
    manager.syncStore.commitImportedChatRecords(chat, vec![message], Vec::new(), Vec::new()).unwrap();
    assert_eq!(manager.loadChatMessagesDesc("older".to_string(), 10, None).unwrap()[0].displayText(), "");
}

/// Aggregates input and clamped cached input tokens per chat cleanly.
#[test]
fn cached_token_totals_aggregate_and_clamp_per_chat() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (manager, _) = chatOrderFixture("cached-token-totals");

    let mut msg1 = ChatMessage::new_with_markdown_timestamp("ai".into(), "a".into(), 10);
    msg1.inputTokens = 1000;
    msg1.cachedInputTokens = 650;
    manager.addMessage("recent".into(), msg1).unwrap();

    let mut msg2 = ChatMessage::new_with_markdown_timestamp("ai".into(), "b".into(), 20);
    msg2.inputTokens = 500;
    msg2.cachedInputTokens = 900;
    manager.addMessage("recent".into(), msg2).unwrap();

    let mut unmeasured = ChatMessage::new_with_markdown_timestamp("ai".into(), "c".into(), 30);
    unmeasured.inputTokens = 0;
    unmeasured.cachedInputTokens = 200;
    manager.addMessage("recent".into(), unmeasured).unwrap();

    let mut other = ChatMessage::new_with_markdown_timestamp("ai".into(), "d".into(), 40);
    other.inputTokens = 400;
    other.cachedInputTokens = 100;
    manager.addMessage("older".into(), other).unwrap();

    assert_eq!(manager.getChatCachedTokenTotals("recent").unwrap(), (1500, 1150));
    assert_eq!(manager.getChatCachedTokenTotals("older").unwrap(), (400, 100));
}

/// Concurrent cold opens must return the same live selection and history flows.
#[test]
fn concurrent_history_opens_share_published_flows() {
    let _guard = DATABASE_MUTEX.lock().unwrap_or_else(|error| error.into_inner());
    let (paths, _, _) = openTestStore("concurrent-history");
    let storage = crate::RuntimeStorageHost::defaultRuntimeStorageHost();
    let sqlite = crate::RuntimeStorageHost::defaultRuntimeSqliteHost();
    let barrier = std::sync::Barrier::new(2);
    let open = || {
        barrier.wait();
        ChatHistoryManager::getInstanceWithStorage(storage.clone(), sqlite.clone(), paths.clone()).unwrap()
    };
    let (first, second) = std::thread::scope(|scope| {
        let other = scope.spawn(open);
        (open(), other.join().unwrap())
    });
    first.currentChatIdFlow.set_value(Some("selected".into()));
    assert_eq!(second.currentChatIdFlow.value().as_deref(), Some("selected"));
}
