use super::*;

use crate::sync::SqlChatSyncStore::tests::{openTestStore, DATABASE_MUTEX};
use tokio::sync::mpsc;
use std::time::Duration;

const CHAT_ID: &str = "chat-variants";
const MESSAGE_TIMESTAMP: i64 = 123;

/// A one-part edit must leave other live and journal rows untouched and skip unrelated observers.
#[tokio::test]
async fn message_edits_write_only_changed_parts_and_refresh_affected_queries() {
    use crate::SqliteStore::QueryScope;
    use std::sync::atomic::{AtomicUsize, Ordering};
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, db) = chatOrderFixture("part-diff").await;
    let store = db.store();
    let mut observers = Vec::new();
    for scope in [QueryScope::Any, QueryScope::Chats, QueryScope::MessageCounts, QueryScope::Other] {
        let calls = Arc::new(AtomicUsize::new(0));
        observers.push(store.observeQuery(scope, async move |_| Ok(calls.fetch_add(1, Ordering::SeqCst))).await.unwrap());
    }
    let refreshes = || observers.iter().map(|flow| flow.value()).collect::<Vec<_>>();
    let mut message = ChatMessage::new_with_markdown_timestamp("ai".into(), String::new(), 123);
    message.parts = (0..4).map(|i| MessagePart::markdown(format!("p{i}"), i, format!("text{i}"))).collect();
    let mut message = manager.addMessage("recent".into(), message).await.unwrap();
    assert_eq!(refreshes(), [1, 1, 1, 0]);
    store.executeBatch("CREATE TEMP TABLE writes(kind TEXT, part TEXT)").await.unwrap();
    for table in ["message_parts", "sync_sql_state_parts", "sync_sql_message_part_rows"] {
        for action in ["INSERT", "UPDATE", "DELETE"] {
            let row = if action == "DELETE" { "OLD" } else { "NEW" };
            store.executeBatch(&format!("CREATE TEMP TRIGGER audit_{table}_{action} AFTER {action} ON {table}
                BEGIN INSERT INTO writes VALUES('{table}:{action}', {row}.partId); END")).await.unwrap();
        }
    }
    message.parts[2].content = "textX".into();
    manager.updateMessage("recent".into(), message.clone()).await.unwrap();
    assert_eq!(refreshes(), [2, 1, 1, 0]);
    store.transaction(|tx| {
        let rows = tx.queryRows("SELECT kind || ':' || part FROM writes ORDER BY kind", vec![])?;
        assert_eq!(rows.iter().map(|row| row.get::<_,String>(0).unwrap()).collect::<Vec<_>>(),
            ["message_parts:UPDATE:p2", "sync_sql_state_parts:UPDATE:p2"]);
        Ok(())
    }).await.unwrap();
    message.parts[0].sequence = 1;
    message.parts[1].sequence = 0;
    message.parts[2].incomplete = true;
    message.parts.pop();
    message.parts.push(MessagePart::markdown("added".into(), 4, "new".into()));
    message.completedAt = 321;
    manager.updateMessage("recent".into(), message).await.unwrap();
    assert_eq!(refreshes(), [3, 2, 1, 0]);
    let live = db.messagePartDao().getPartsForMessage("recent", 123, 0).await.unwrap();
    assert_eq!(live.iter().map(|p| p.partId.as_str()).collect::<Vec<_>>(), ["p1", "p0", "p2", "added"]);
    assert!(live[2].incomplete);
    assert_eq!(live[2].content, "textX");
    let operations = manager.syncStore.operationsSince(&crate::SyncOperationStore::SyncClock::empty(), &[], 10).await.unwrap();
    assert_eq!(operations.len(), 1);
    let (_, peer, sync) = openTestStore("part-diff-peer").await;
    sync.applyOperation(&operations[0]).await.unwrap();
    assert_eq!(peer.messagePartDao().getPartsForMessage("recent", 123, 0).await.unwrap(), live);
}

/// Concurrent drafts share a commit while an invalid message rolls back independently.
#[tokio::test]
async fn concurrent_checkpoints_isolate_failed_revisions() {
    let _guard = DATABASE_MUTEX.lock().await;
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
        operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new()));
    let (manager, db) = chatOrderFixture("draft-batch").await;
    let draft = ChatMessage::new_with_markdown_timestamp("ai".into(), "stream".into(), 123);
    let (cancelled, response) = oneshot::channel();
    drop(response);
    manager.checkpointSender().await.unwrap().send(("older".into(), draft.clone(), cancelled)).unwrap();
    let mut invalid = draft.clone();
    invalid.parts.push(invalid.parts[0].clone());
    let (first, failed, last) = tokio::join!(
        manager.saveStreamingCheckpoint("recent", draft.clone()),
        manager.saveStreamingCheckpoint("older", invalid),
        manager.saveStreamingCheckpoint("pinned", draft),
    );
    first.unwrap();
    assert!(failed.is_err());
    last.unwrap();
    assert!(db.messageDao().getMessageByTimestamp("older", 123).await.unwrap().is_none());
    let page = manager.syncStore.operationsSince(&crate::SyncOperationStore::SyncClock::empty(), &[], 10).await.unwrap();
    assert_eq!(page.len(), 2);
    assert!(page.iter().any(|op| op.entityId == "recent:123"));
    assert!(page.iter().any(|op| op.entityId == "pinned:123"));
}

/// Metadata saves and namespace edits must never republish unrelated message bodies.
#[tokio::test]
async fn memory_regression_metadata_keeps_history_out_of_sync() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("metadata-only-sync").await;
    manager.addMessage("recent".into(), ChatMessage::new_with_markdown_timestamp("ai".into(), "x".repeat(65536), 1)).await.unwrap();
    let mut history = manager.loadChatHistoriesByIds(&["recent".into()]).await.unwrap().remove(0);
    history.title = "changed".into();
    manager.saveChatHistory(history).await.unwrap();
    manager.syncStore.mutatePluginExtension("fixture.owner", &operit_model::PluginExtensionTarget::PluginExtensionTarget::Chat {
        chatId: "recent".into(),
    }, Some(serde_json::json!({"edited":true}))).await.unwrap();
    let rows = database.store().queryScalar::<i64>("SELECT COUNT(*) FROM sync_sql_message_part_rows JOIN sync_sql_operations USING(opId) WHERE entityType='chat'", vec![]).await.unwrap();
    assert_eq!(rows, 0);
    assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM message_parts", vec![]).await.unwrap(), 1);
}

/// Bounds SQLite work on all context queries, including histories without a summary checkpoint.
#[tokio::test]
async fn context_summary_lookup_runs_once_for_long_histories() {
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
#[tokio::test]
async fn display_depth_lookup_reads_only_ordered_message_identities() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, _) = chatOrderFixture("display-depth-identities").await;
    for timestamp in [10, 20, 30] {
        manager.addMessage("recent".into(), ChatMessage::new_with_markdown_timestamp("ai".into(), "body".into(), timestamp)).await.unwrap();
    }
    manager.addMessage("older".into(), ChatMessage::new_with_markdown_timestamp("ai".into(), "other chat".into(), 100)).await.unwrap();
    assert_eq!(manager.loadChatMessageDepths("recent", &[30, 10, 15, 40, 0, 20, 20]).await.unwrap(), [0, 2, 2, 0, 3, 1, 1]);
    assert!(manager.loadChatMessageDepths("recent", &[]).await.unwrap().is_empty());
    manager.addMessage("recent".into(), ChatMessage::new_with_markdown_timestamp("user".into(), "later".into(), 50)).await.unwrap();
    assert_eq!(manager.loadChatMessageDepths("recent", &[30, 50]).await.unwrap(), [1, 0]);
}

/// Keeps a completed reply's totals when an older asynchronous summary refreshes the window.
#[tokio::test]
async fn summary_context_window_update_preserves_completed_reply_totals() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, _) = chatOrderFixture("summary-context-window-totals").await;
    manager
        .updateChatTokenCounts("older".to_string(), 100, 20, 120).await
        .unwrap();
    let snapshot = manager
        .loadChatHistory("older".to_string()).await
        .unwrap()
        .unwrap();
    manager
        .updateChatTokenCounts("older".to_string(), 160, 50, 210).await
        .unwrap();

    let compacted = manager
        .updateChatContextWindow("older".to_string(), 40).await
        .unwrap();

    assert_eq!((snapshot.inputTokens, snapshot.outputTokens), (100, 20));
    assert_eq!((compacted.inputTokens, compacted.outputTokens), (160, 50));
    assert_eq!(compacted.currentWindowSize, 40);
    assert_eq!(compacted.title, snapshot.title);
    let persisted = manager
        .loadChatHistory("older".to_string()).await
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
        .updateChatContextWindow("missing".to_string(), 40).await
        .is_err());
}

/// Opens a chat whose binding arrives before its workspace preference record.
async fn workspaceMetadataFixture(name: &str) -> (ChatHistoryManager, Arc<AppDatabase>, Workspace) {
    crate::PreferencesDataStore::installPreferenceObserverTestHost();
    let (paths, database, _) = openTestStore(name).await;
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
    database.chatDao().insertChat(chat).await.unwrap();
    let manager = ChatHistoryManager::create(paths).await.unwrap();
    (manager, database, workspace)
}

/// Receives a real repository emission without triggering a chat-table refresh.
async fn receiveWorkspaceChat(receiver: &mut mpsc::UnboundedReceiver<Vec<ChatHistory>>) -> ChatHistory {
    let histories = tokio::time::timeout(Duration::from_secs(2), receiver.recv()).await.unwrap().unwrap();
    assert_eq!(histories.len(), 1);
    histories.into_iter().next().unwrap()
}

/// Refreshes bound workspace names and paths when preference records arrive or change alone.
#[tokio::test]
async fn workspace_preferences_refresh_chat_metadata_without_sql_changes() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database, mut workspace) = workspaceMetadataFixture("workspace-metadata-arrival").await;
    let originalChat = database.chatDao().getChatById(CHAT_ID).await.unwrap().unwrap();
    let histories = manager.chatHistoriesFlow().unwrap();
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let subscription = histories.subscribe(move |value| sender.send(value).unwrap());

    let initial = receiveWorkspaceChat(&mut receiver).await;
    assert_eq!(initial.workspaceId.as_deref(), Some(workspace.id.as_str()));
    assert_eq!(initial.workspaceName, None);
    assert_eq!(initial.workspacePrimaryPath, None);

    manager.workspaceStore.upsert(workspace.clone()).await.unwrap();
    let arrived = receiveWorkspaceChat(&mut receiver).await;
    assert_eq!(arrived.workspaceName.as_deref(), Some("Project"));
    assert_eq!(
        arrived.workspacePrimaryPath.as_deref(),
        Some("/operitapp/workspaces/project")
    );
    assert_eq!(arrived, manager.loadChatHistories().await.unwrap().remove(0));

    workspace.name = "Renamed project".to_string();
    workspace.folders[0].path = "/operitapp/workspaces/renamed".to_string();
    workspace.updatedAt = 2;
    manager.workspaceStore.upsert(workspace).await.unwrap();
    let renamed = receiveWorkspaceChat(&mut receiver).await;
    assert_eq!(renamed.workspaceName.as_deref(), Some("Renamed project"));
    assert_eq!(
        renamed.workspacePrimaryPath.as_deref(),
        Some("/operitapp/workspaces/renamed")
    );
    assert_eq!(renamed, manager.loadChatHistories().await.unwrap().remove(0));
    assert_eq!(
        database.chatDao().getChatById(CHAT_ID).await.unwrap().unwrap(),
        originalChat
    );
    histories.unsubscribe(subscription);
}

/// Keeps an unbound chat free of workspace metadata after later workspace preference changes.
#[tokio::test]
async fn workspace_preferences_do_not_restore_an_unbound_chat() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database, mut workspace) = workspaceMetadataFixture("workspace-metadata-unbind").await;
    let histories = manager.chatHistoriesFlow().unwrap();
    let (sender, mut receiver) = mpsc::unbounded_channel();
    let subscription = histories.subscribe(move |value| sender.send(value).unwrap());
    receiveWorkspaceChat(&mut receiver).await;
    manager.workspaceStore.upsert(workspace.clone()).await.unwrap();
    receiveWorkspaceChat(&mut receiver).await;

    database
        .chatDao()
        .updateChatWorkspaceId(CHAT_ID, None, 2).await
        .unwrap();
    let unbound = receiveWorkspaceChat(&mut receiver).await;
    assert_eq!(unbound.workspaceId, None);
    assert_eq!(unbound.workspaceName, None);
    assert_eq!(unbound.workspacePrimaryPath, None);
    assert_eq!(manager.getWorkspaceForChat(CHAT_ID).await.unwrap(), None);

    workspace.name = "Updated after unbind".to_string();
    workspace.updatedAt = 3;
    manager.workspaceStore.upsert(workspace).await.unwrap();
    assert_eq!(histories.value(), vec![unbound.clone()]);
    assert_eq!(manager.loadChatHistories().await.unwrap(), vec![unbound]);
    assert_eq!(manager.getWorkspaceForChat(CHAT_ID).await.unwrap(), None);
    histories.unsubscribe(subscription);
}

/// Deletes an unlocked orphaned workspace chat, its messages, selection, and binding without resolving the workspace.
#[tokio::test]
async fn missing_workspace_chat_deletion_preserves_lock_policy_and_removes_history() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database, workspace) = workspaceMetadataFixture("workspace-metadata-delete").await;
    manager.bindingStore.createLocal(CHAT_ID).await.unwrap();
    manager.setCurrentChatId(CHAT_ID.to_string()).await.unwrap();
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
        )).await
        .unwrap();
    let histories = manager.chatHistoriesFlow().unwrap();
    assert_eq!(
        histories.value()[0].workspaceId.as_deref(),
        Some(workspace.id.as_str())
    );
    assert_eq!(histories.value()[0].workspaceName, None);
    assert!(manager
        .workspaceStore
        .getById(&workspace.id).await
        .unwrap()
        .is_none());

    manager.updateChatLocked(CHAT_ID.to_string(), true).await.unwrap();
    assert!(!manager.deleteChatHistory(CHAT_ID.to_string()).await.unwrap());
    assert!(database.chatDao().getChatById(CHAT_ID).await.unwrap().is_some());
    assert!(manager.bindingStore.contains(CHAT_ID).unwrap());

    manager
        .updateChatLocked(CHAT_ID.to_string(), false).await
        .unwrap();
    assert!(manager.deleteChatHistory(CHAT_ID.to_string()).await.unwrap());
    assert!(database.chatDao().getChatById(CHAT_ID).await.unwrap().is_none());
    assert!(database
        .messageDao()
        .getMessagesForChatAsc(CHAT_ID, 80).await
        .unwrap()
        .is_empty());
    assert!(histories.value().is_empty());
    assert_eq!(manager.currentChatIdFlow().unwrap(), None);
    assert!(!manager.bindingStore.contains(CHAT_ID).unwrap());
    assert!(manager.workspaceStore.getAll().await.unwrap().is_empty());
}

/// Missing routing metadata cannot veto offline deletion or its idempotent cleanup retry.
#[tokio::test]
async fn chat_deletion_without_binding_is_durable_and_cannot_be_routed_back() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database, _) = workspaceMetadataFixture("delete-without-binding").await;
    assert!(!manager.bindingStore.contains(CHAT_ID).unwrap());
    manager.setCurrentChatId(CHAT_ID.into()).await.unwrap();
    assert!(manager.deleteChatHistory(CHAT_ID.into()).await.unwrap());
    assert!(manager.syncStore.chatIsDeleted(CHAT_ID).await.unwrap());
    assert!(manager.canDeleteChatHistory(CHAT_ID.into()).await.unwrap());
    assert!(manager.deleteChatHistory(CHAT_ID.into()).await.unwrap());
    assert_eq!(manager.currentChatIdFlow().unwrap(), None);
    assert!(database.chatDao().getChatById(CHAT_ID).await.unwrap().is_none());

    // A delayed route change may arrive independently; it must not recreate SQL history.
    let mut route = manager.bindingStore.createLocal("late-route-template").await.unwrap().operation;
    route.originDeviceId = "late-route-source".into();
    route.sequence = 1;
    route.opId = "late-route-source:1".into();
    route.entityId = CHAT_ID.into();
    route.payload["key"] = serde_json::json!(CHAT_ID);
    route.createdAt += 100_000;
    manager.bindingStore.applyBootstrapOperation(&route).await.unwrap();
    assert!(manager.bindingStore.contains(CHAT_ID).unwrap());
    assert!(manager.ensureRoutedChat(CHAT_ID.into()).await.is_err());
    assert!(database.chatDao().getChatById(CHAT_ID).await.unwrap().is_none());
    assert!(manager.deleteChatHistory(CHAT_ID.into()).await.unwrap());
    assert!(!manager.bindingStore.contains(CHAT_ID).unwrap());
}

/// Creates one original reply and ordered variants with colliding part identities.
async fn variantFixture(name: &str, alternateCount: i32) -> Arc<AppDatabase> {
    let (_, database, _) = openTestStore(name).await;
    database
        .chatDao()
        .insertChat(ChatEntity::new(
            CHAT_ID.to_string(),
            "Variants".to_string(),
            1,
        )).await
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
        )).await
        .unwrap();
    database
        .messagePartDao()
        .replaceParts(
            CHAT_ID,
            MESSAGE_TIMESTAMP,
            0,
            messagePartEntities(CHAT_ID, MESSAGE_TIMESTAMP, 0, &message.parts),
        ).await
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
            )).await
            .unwrap();
        database
            .messagePartDao()
            .replaceParts(
                CHAT_ID,
                MESSAGE_TIMESTAMP,
                index,
                messagePartEntities(CHAT_ID, MESSAGE_TIMESTAMP, index, &variant.parts),
            ).await
            .unwrap();
    }
    database
}

/// Runs the exact persistence mutation used by the chat history manager.
async fn deleteRevision(database: &AppDatabase, index: i32) -> ChatHistoryManagerResult<()> {
    let base = database
        .messageDao()
        .getMessageByTimestamp(CHAT_ID, MESSAGE_TIMESTAMP).await
        .unwrap()
        .unwrap();
    let variants = database
        .messageVariantDao()
        .getVariantsForMessage(CHAT_ID, MESSAGE_TIMESTAMP).await
        .unwrap();
    deleteMessageVariantRevision(database.store(), &base, &variants, index).await
}

/// Captures every persisted message field, variant, and part for mutation assertions.
async fn snapshot(
    database: &AppDatabase,
) -> (
    MessageEntity,
    Vec<MessageVariantEntity>,
    Vec<MessagePartEntity>,
) {
    (
        database
            .messageDao()
            .getMessageByTimestamp(CHAT_ID, MESSAGE_TIMESTAMP).await
            .unwrap()
            .unwrap(),
        database
            .messageVariantDao()
            .getVariantsForMessage(CHAT_ID, MESSAGE_TIMESTAMP).await
            .unwrap(),
        database.messagePartDao().getPartsForChat(CHAT_ID).await.unwrap(),
    )
}

/// Checks contiguous revision identities, selected state, and the matching structured content.
async fn assertRevisions(database: &AppDatabase, selectedIndex: i32, contents: &[&str]) {
    let (base, variants, parts) = snapshot(database).await;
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
#[tokio::test]
async fn deleting_original_promotes_metadata_and_parts_and_reindexes_alternates() {
    let _guard = DATABASE_MUTEX.lock().await;
    let database = variantFixture("delete-original", 3).await;
    let (original, variants, _) = snapshot(&database).await;
    deleteRevision(&database, 0).await.unwrap();
    assertRevisions(&database, 0, &["revision-1", "revision-2", "revision-3"]).await;
    let (promoted, remaining, _) = snapshot(&database).await;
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
#[tokio::test]
async fn deleting_middle_reindexes_parts_and_selects_next_revision() {
    let _guard = DATABASE_MUTEX.lock().await;
    let database = variantFixture("delete-middle", 3).await;
    deleteRevision(&database, 2).await.unwrap();
    assertRevisions(&database, 2, &["original", "revision-1", "revision-3"]).await;
}

/// Selects the preceding revision after deleting the last alternate.
#[tokio::test]
async fn deleting_last_selects_previous_revision() {
    let _guard = DATABASE_MUTEX.lock().await;
    let database = variantFixture("delete-last", 3).await;
    deleteRevision(&database, 3).await.unwrap();
    assertRevisions(&database, 2, &["original", "revision-1", "revision-2"]).await;
}

/// Supports deleting either revision from a two-revision message without deleting the message.
#[tokio::test]
async fn deleting_from_two_revisions_keeps_one_complete_reply() {
    let _guard = DATABASE_MUTEX.lock().await;
    for (deletedIndex, expected) in [(0, "revision-1"), (1, "original")] {
        let database = variantFixture("delete-two", 1).await;
        deleteRevision(&database, deletedIndex).await.unwrap();
        assertRevisions(&database, 0, &[expected]).await;
    }
}

/// Repeated original deletion promotes each survivor and keeps all part indices navigable.
#[tokio::test]
async fn repeated_deletion_preserves_contiguous_revision_indices() {
    let _guard = DATABASE_MUTEX.lock().await;
    let database = variantFixture("delete-repeated", 3).await;
    deleteRevision(&database, 1).await.unwrap();
    assertRevisions(&database, 1, &["original", "revision-2", "revision-3"]).await;
    deleteRevision(&database, 0).await.unwrap();
    assertRevisions(&database, 0, &["revision-2", "revision-3"]).await;
    deleteRevision(&database, 0).await.unwrap();
    assertRevisions(&database, 0, &["revision-3"]).await;
    assert!(deleteRevision(&database, 0).await.is_err());
    assertRevisions(&database, 0, &["revision-3"]).await;
}

/// Rejects nonexistent revision indices and sole-revision deletion without any mutation.
#[tokio::test]
async fn invalid_deletion_leaves_persisted_message_unchanged() {
    let _guard = DATABASE_MUTEX.lock().await;
    let database = variantFixture("delete-invalid", 2).await;
    let before = snapshot(&database).await;
    for index in [-1, 3, 100] {
        assert!(matches!(
            deleteRevision(&database, index).await,
            Err(ChatHistoryManagerError::IllegalArgument(_))
        ));
        assert_eq!(snapshot(&database).await, before);
    }
    let database = variantFixture("delete-sole", 0).await;
    let before = snapshot(&database).await;
    assert!(matches!(
        deleteRevision(&database, 0).await,
        Err(ChatHistoryManagerError::IllegalState(_))
    ));
    assert_eq!(snapshot(&database).await, before);
}

/// Rolls back promotion, deletion, parts migration, and reindexing on a database write failure.
#[tokio::test]
async fn failed_reindex_rolls_back_the_entire_revision_deletion() {
    let _guard = DATABASE_MUTEX.lock().await;
    let database = variantFixture("delete-atomic", 3).await;
    database.store().executeBatch(
        "CREATE TRIGGER reject_revision_reindex BEFORE UPDATE ON message_variants BEGIN SELECT RAISE(ABORT, 'test reindex failure'); END;",
    ).await.unwrap();
    let before = snapshot(&database).await;
    for index in [0, 1] {
        assert!(deleteRevision(&database, index).await.is_err());
        assert_eq!(snapshot(&database).await, before);
    }
}

/// Creates a manually ordered sidebar with a pinned chat above two ordinary chats.
async fn chatOrderFixture(name: &str) -> (ChatHistoryManager, Arc<AppDatabase>) {
    let (paths, database, _) = openTestStore(name).await;
    let manager = ChatHistoryManager::create(paths).await.unwrap();
    for (index, id) in ["pinned", "recent", "older"].into_iter().enumerate() {
        let mut chat = ChatEntity::new(id.to_string(), id.to_string(), 1);
        chat.displayOrder = index as i64;
        chat.pinned = id == "pinned";
        chat.pluginExtensions.insert(
            "fixture.owner".to_string(),
            serde_json::json!({"opaque": id}),
        );
        database.chatDao().insertChat(chat).await.unwrap();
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
#[tokio::test]
async fn streamed_chat_messages_round_trip_with_bounded_sync() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("streamed-chat-round-trip").await;
    let chatId = manager.importChatMessages("Streamed chat".into(), |push| {
        for index in 0..=CHAT_ARCHIVE_BATCH_SIZE {
            push(streamedArchiveMessage(index))?;
        }
        Ok(())
    }).await.unwrap();
    assert!(manager.bindingStore.contains(&chatId).unwrap());
    let chat = database.chatDao().getChatById(&chatId).await.unwrap().unwrap();
    assert_eq!(chat.title, "Streamed chat");

    let mut index = 0;
    manager.exportChatMessages(&chatId, |message| {
        assert_eq!(message, streamedArchiveMessage(index));
        index += 1;
        Ok(())
    }).await.unwrap();
    assert_eq!(index, CHAT_ARCHIVE_BATCH_SIZE + 1);
    let batchSizes = database.store().queryRows(
        "SELECT COUNT(*) FROM sync_sql_message_rows WHERE chatId = ?1 GROUP BY opId ORDER BY COUNT(*)",
        sqliteParams![chatId],
    ).await.unwrap().iter().map(|row| row.get::<_, i32>(0).unwrap()).collect::<Vec<_>>();
    assert_eq!(batchSizes, [1, CHAT_ARCHIVE_BATCH_SIZE]);
}

/// Replacing an existing conversation must roll back both the reset and flushed pages on failure.
#[tokio::test]
async fn streamed_chat_replacement_is_atomic() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("streamed-replacement").await;
    let id = manager.importChatMessages("Original".into(), |push| push(streamedArchiveMessage(0))).await.unwrap();
    let mut metadata = manager.buildOperitArchivedChat(manager.loadChatHistories().await.unwrap().into_iter()
        .find(|chat| chat.id == id).unwrap()).await.unwrap();
    metadata.messages.clear();
    metadata.title = "Updated".into();
    let clock = manager.syncClock().await.unwrap();
    let result = manager.importArchivedChatStream(&metadata, |push| {
        for index in 1..=CHAT_ARCHIVE_BATCH_SIZE { push(streamedArchiveMessage(index))?; }
        Err("source failed".into())
    }).await;
    assert_eq!(result.unwrap_err(), "source failed");
    assert_eq!(manager.syncClock().await.unwrap(), clock);
    assert_eq!(database.chatDao().getChatById(&id).await.unwrap().unwrap().title, "Original");
    manager.importArchivedChatStream(&metadata, |push| {
        for index in (1..=CHAT_ARCHIVE_BATCH_SIZE + 1).rev() { push(streamedArchiveMessage(index))?; }
        Ok(())
    }).await.unwrap();
    assert_eq!(manager.getTotalMessageCount().await.unwrap() as i32, CHAT_ARCHIVE_BATCH_SIZE + 1);
    assert_eq!(database.chatDao().getChatById(&id).await.unwrap().unwrap().title, "Updated");
}

/// Rolls back already journaled batches when either the reader or plugin validation fails.
#[tokio::test]
async fn streamed_chat_messages_roll_back_after_a_flushed_batch() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("streamed-chat-rollback").await;
    let clock = manager.syncClock().await.unwrap();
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
        }).await.unwrap_err();
        if readerFails {
            assert_eq!(error, "reader failed");
        } else {
            assert!(error.contains("requires a nonempty owner and a JSON object"));
        }
        assert_eq!(manager.getTotalChatCount().await.unwrap(), 3);
        assert_eq!(manager.getTotalMessageCount().await.unwrap(), 0);
        assert_eq!(manager.syncClock().await.unwrap(), clock);
        assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM sync_sql_operations", vec![]).await.unwrap(), 0);
    }
}

/// Deletes obsolete drafts with terminal sync facts and commits replacements under fresh identities.
#[tokio::test]
async fn new_chat_replacement_deletes_old_ids_and_preserves_named_empty_histories() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("replace-blank-draft").await;
    let mut draft = ChatEntity::new("draft".into(), String::new(), 5);
    draft.displayOrder = 99;
    draft.pluginExtensions.insert("fixture.owner".into(), serde_json::json!({"retained": true}));
    database.chatDao().insertChat(draft.clone()).await.unwrap();
    database.chatDao().insertChat(ChatEntity::new("named".into(), "Earlier conversation".into(), 500)).await.unwrap();
    let named = database.chatDao().getAllChatsDirectly().await.unwrap().into_iter()
        .filter(|chat| chat.id != "draft").collect::<Vec<_>>();
    assert_eq!(manager.emptyChatDraftIds(None).await.unwrap(), vec!["draft"]);
    assert!(manager.deleteChatHistory("draft".into()).await.unwrap());
    assert!(manager.chatIsDeleted("draft").await.unwrap());
    assert!(!manager.chatExists("draft".into()).await.unwrap());
    let replacement = manager.newChatDraft("New Chat".into(), BTreeMap::new(), None, None).await.unwrap();
    assert_ne!(replacement.id, "draft");
    let replacement = manager.commitChatDraft(replacement, None).await.unwrap();
    assert!(manager.chatExists(replacement.id.clone()).await.unwrap());
    assert!(!manager.chatIsDeleted(&replacement.id).await.unwrap());
    for chat in named {
        assert_eq!(database.chatDao().getChatById(&chat.id).await.unwrap().unwrap(), chat);
    }
    assert_eq!(database.store().queryScalar::<i64>("SELECT COUNT(*) FROM sync_sql_operations WHERE entityId='draft' AND operation='delete'", sqliteParams![]).await.unwrap(), 1);
}

/// Keeps workspace boundaries and preserves protected drafts, branches, and assistant-only histories.
#[tokio::test]
async fn empty_chat_cleanup_respects_workspace_protection_and_all_message_senders() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("replace-blank-workspace").await;
    for (id, workspace, timestamp) in [("current", None, 1), ("newer", None, 2), ("bound", Some("workspace"), 3)] {
        let mut chat = ChatEntity::new(id.into(), if id == "newer" { "New Chat".into() } else { String::new() }, timestamp);
        chat.workspaceId = workspace.map(str::to_string);
        database.chatDao().insertChat(chat).await.unwrap();
    }
    for id in ["locked-draft", "pinned-draft", "parent-draft"] {
        let mut chat = ChatEntity::new(id.into(), "New Chat".into(), 4);
        chat.locked = id == "locked-draft";
        chat.pinned = id == "pinned-draft";
        database.chatDao().insertChat(chat).await.unwrap();
    }
    let mut child = ChatEntity::new("child".into(), "Named branch".into(), 5);
    child.parentChatId = Some("parent-draft".into());
    database.chatDao().insertChat(child).await.unwrap();
    let mut drafts = manager.emptyChatDraftIds(None).await.unwrap();
    drafts.sort();
    assert_eq!(drafts, vec!["current", "newer"]);
    assert_eq!(manager.emptyChatDraftIds(Some("workspace")).await.unwrap(), vec!["bound"]);
    assert!(manager.emptyChatDraftIds(Some("missing")).await.unwrap().is_empty());
    for id in ["current", "newer"] {
        manager.addMessage(id.into(), ChatMessage::new_with_markdown_timestamp("ai".into(), "opening".into(), 100)).await.unwrap();
    }
    assert!(manager.emptyChatDraftIds(None).await.unwrap().is_empty());
}

/// Checks pinned insertions, non-adjacent swaps and rejected ancestor swaps against SQLite.
#[tokio::test]
async fn sidebar_branch_drop_exchanges_slots_and_pin_state() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("sidebar-swap").await;
    let entity = async |id: &str| database.chatDao().getChatById(id).await.unwrap().unwrap();
    let mut item = ChatHistoryListItem::fromChatHistory(&entity("older").await.toChatHistory(Vec::new()));
    item.pinned = true;
    let order = ["older", "pinned", "recent"];
    manager.updateChatOrderWithMove(order.map(str::to_string).to_vec(), Some(&item)).await.unwrap();
    assert_eq!(sidebarChatIds(&manager).await, order);
    manager.swapChatPositions("older", "pinned").await.unwrap();
    assert_eq!(sidebarChatIds(&manager).await, ["pinned", "older", "recent"]);
    manager.swapChatPositions("pinned", "recent").await.unwrap();
    assert_eq!(sidebarChatIds(&manager).await, ["recent", "older", "pinned"]);
    assert!(!entity("pinned").await.pinned);
    assert!(entity("recent").await.pinned);
    let mut child = entity("older").await;
    child.parentChatId = Some("recent".into());
    database.chatDao().updateChats(vec![child]).await.unwrap();
    assert!(manager.swapChatPositions("older", "recent").await.is_err());
    assert_eq!(entity("older").await.parentChatId.as_deref(), Some("recent"));
    assert_eq!(sidebarChatIds(&manager).await, ["recent", "older", "pinned"]);
}

/// Exchanges complete branches across workspaces without swapping chat content.
#[tokio::test]
async fn sidebar_branch_drop_swaps_workspace_branches() {
    let _guard = DATABASE_MUTEX.lock().await;
    crate::PreferencesDataStore::installPreferenceObserverTestHost();
    let (manager, database) = chatOrderFixture("sidebar-workspace-swap").await;
    let workspace = manager.createWorkspace("Project".into(), vec![WorkspaceFolder {
        name: "project".into(), path: "/operitapp/workspaces/project".into(),
    }]).await.unwrap();
    let entity = async |id: &str| database.chatDao().getChatById(id).await.unwrap().unwrap();
    let mut parent = entity("pinned").await;
    parent.workspaceId = Some(workspace.id.clone());
    let mut child = entity("older").await;
    child.parentChatId = Some("pinned".into());
    child.workspaceId = parent.workspaceId.clone();
    let mut target = entity("recent").await;
    target.group = Some("Folder".into());
    database.chatDao().updateChats(vec![parent, child, target]).await.unwrap();
    let mut moved = manager.swapChatPositions("pinned", "recent").await.unwrap();
    moved.sort();
    assert_eq!(moved, ["older", "pinned", "recent"]);
    assert_eq!(entity("recent").await.workspaceId, Some(workspace.id));
    assert_eq!(entity("pinned").await.group.as_deref(), Some("Folder"));
    assert_eq!(entity("older").await.parentChatId.as_deref(), Some("pinned"));
    assert!(entity("older").await.workspaceId.is_none());
    assert_eq!(entity("pinned").await.title, "pinned");
}

/// A nested row can change levels without losing descendants or creating cycles.
#[tokio::test]
async fn sidebar_branch_drop() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("sidebar-branch-drop").await;
    let parent = async |id: &str| database.chatDao().getChatById(id).await.unwrap().unwrap().parentChatId;
    let place = async |id: &str, parent: Option<&str>, ids: [&str; 3]| {
        let history = manager.loadChatHistoriesByIds(&[id.to_string()]).await.unwrap().remove(0);
        let mut item = ChatHistoryListItem::fromChatHistory(&history);
        item.parentChatId = parent.map(str::to_string);
        manager.updateChatOrderWithMove(ids.map(str::to_string).to_vec(), Some(&item)).await
    };
    let order = ["pinned", "recent", "older"];
    place("recent", Some("pinned"), order).await.unwrap();
    place("older", Some("recent"), order).await.unwrap();
    assert!(place("pinned", Some("older"), order).await.is_err());
    assert_eq!(parent("older").await.as_deref(), Some("recent"));
    let before = ["pinned", "older", "recent"];
    place("older", Some("pinned"), before).await.unwrap();
    assert_eq!(parent("older").await.as_deref(), Some("pinned"));
    assert_eq!(sidebarChatIds(&manager).await, before);
    manager.updateChatOrder(order.map(str::to_string).to_vec()).await.unwrap();
    assert_eq!(sidebarChatIds(&manager).await, order);
    assert_eq!(parent("older").await.as_deref(), Some("pinned"));
    place("older", Some("recent"), order).await.unwrap();
    place("recent", None, order).await.unwrap();
    assert_eq!(parent("recent").await, None);
    assert_eq!(parent("older").await.as_deref(), Some("recent"));
}

/// Detaches one branch while retaining its messages, descendants, and all other metadata.
#[tokio::test]
async fn promote_chat_to_root_preserves_contents_and_publishes_metadata() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("promote-chat-to-root").await;
    database.store().execute(
        "UPDATE chats SET parentChatId = 'pinned', workspaceId = 'workspace', locked = 1, pinned = 1, \"group\" = 'folder' WHERE id = 'recent'",
        sqliteParams![],
    ).await.unwrap();
    database.store().execute(
        "UPDATE chats SET parentChatId = 'recent' WHERE id = 'older'",
        sqliteParams![],
    ).await.unwrap();
    manager.addMessage("recent".to_string(), ChatMessage::new_with_markdown_timestamp(
        "user".to_string(), "retained message".to_string(), 100,
    )).await.unwrap();
    let mut expected = database.chatDao().getChatById("recent").await.unwrap().unwrap();
    let parent = database.chatDao().getChatById("pinned").await.unwrap();
    let child = database.chatDao().getChatById("older").await.unwrap();
    let messages = manager.loadChatMessagesRange("recent".to_string(), "asc".to_string(), 0, 79).await.unwrap();
    let clock = manager.syncClock().await.unwrap();
    let histories = manager.chatHistoriesFlow().unwrap();

    manager.promoteChatToRoot("recent".to_string()).await.unwrap();

    let promoted = database.chatDao().getChatById("recent").await.unwrap().unwrap();
    expected.parentChatId = None;
    expected.updatedAt = promoted.updatedAt;
    assert_eq!(promoted, expected);
    assert_eq!(database.chatDao().getChatById("pinned").await.unwrap(), parent);
    assert_eq!(database.chatDao().getChatById("older").await.unwrap(), child);
    assert_eq!(manager.loadChatMessagesRange("recent".to_string(), "asc".to_string(), 0, 79).await.unwrap(), messages);
    assert!(manager.getBranches("pinned".to_string()).await.unwrap().is_empty());
    assert_eq!(manager.getBranches("recent".to_string()).await.unwrap()[0].id, "older");
    assert_eq!(histories.value().into_iter().find(|chat| chat.id == "recent").unwrap().parentChatId, None);
    assert_ne!(manager.syncClock().await.unwrap(), clock);
    let synced: i64 = database.store().queryScalar(
        "SELECT COUNT(*) FROM sync_sql_chat_rows WHERE id = 'recent' AND parentChatId IS NULL",
        sqliteParams![],
    ).await.unwrap();
    assert_eq!(synced, 1);
    assert!(manager.promoteChatToRoot("missing".to_string()).await.is_err());
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
async fn sidebarChatIds(manager: &ChatHistoryManager) -> Vec<String> {
    manager
        .chatHistoriesFlow()
        .unwrap()
        .value()
        .into_iter()
        .map(|chat| chat.id)
        .collect()
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[tokio::test]
async fn new_user_message_promotes_chat_below_pins_and_preserves_metadata() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("chat-order-user-send").await;
    let original = database.chatDao().getChatById("older").await.unwrap().unwrap();
    let recent = database.chatDao().getChatById("recent").await.unwrap().unwrap();
    manager
        .addMessage(
            "older".to_string(),
            ChatMessage::new_with_markdown_timestamp("user".to_string(), "hello".to_string(), 100),
        ).await
        .unwrap();

    assert_eq!(sidebarChatIds(&manager).await, ["pinned", "older", "recent"]);
    let promoted = database.chatDao().getChatById("older").await.unwrap().unwrap();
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
        database.chatDao().getChatById("recent").await.unwrap().unwrap(),
        recent
    );
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[tokio::test]
async fn successive_user_sends_follow_send_order_even_with_negative_display_orders() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("chat-order-successive-sends").await;
    // A saved order can be smaller than the negated current time. Promotion must
    // still move ahead of it rather than relying solely on the wall clock.
    database
        .chatDao()
        .updateChatOrder("recent", -9_000_000_000_000_000).await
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
            ).await
            .unwrap();
        let expectedOther = if id == "older" { "recent" } else { "older" };
        assert_eq!(sidebarChatIds(&manager).await, ["pinned", id, expectedOther]);
    }
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[tokio::test]
async fn replies_edits_and_duplicate_user_saves_do_not_promote_chat() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("chat-order-no-promote-on-update").await;
    let userMessage =
        ChatMessage::new_with_markdown_timestamp("user".to_string(), "original".to_string(), 100);
    manager.addMessage("older".into(), userMessage.clone()).await.unwrap();
    let latest = ChatMessage::new_with_markdown_timestamp("user".into(), "latest".into(), 101);
    manager.addMessage("recent".into(), latest).await.unwrap();
    let order = async || database.chatDao().getChatById("older").await.unwrap().unwrap().displayOrder;
    let savedOrder = order().await;
    let edited = ChatMessage::new_with_markdown_timestamp("user".into(), "edited".into(), 100);
    manager.updateMessage("older".into(), edited).await.unwrap();
    manager.addMessage("older".into(), userMessage).await.unwrap();
    for (index, sender) in ["ai", "summary", "tool"].into_iter().enumerate() {
        let mut message = ChatMessage::new_with_markdown_timestamp(
            sender.to_string(),
            "reply".to_string(),
            102 + index as i64,
        );
        manager
            .addMessage("older".to_string(), message.clone()).await
            .unwrap();
        message.completedAt = 200;
        manager.updateMessage("older".to_string(), message).await.unwrap();
        assert_eq!(sidebarChatIds(&manager).await, ["pinned", "recent", "older"]);
        assert_eq!(order().await, savedOrder);
    }
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[tokio::test]
async fn new_background_user_message_promotes_chat_through_update_path() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("chat-order-background-send").await;
    let message = ChatMessage::new_with_markdown_timestamp(
        "user".to_string(),
        "background send".to_string(),
        100,
    );
    manager
        .updateMessage("older".to_string(), message.clone()).await
        .unwrap();
    assert_eq!(sidebarChatIds(&manager).await, ["pinned", "older", "recent"]);
    let savedOrder = database
        .chatDao()
        .getChatById("older").await
        .unwrap()
        .unwrap()
        .displayOrder;
    manager.updateMessage("older".to_string(), message).await.unwrap();
    assert_eq!(
        database
            .chatDao()
            .getChatById("older").await
            .unwrap()
            .unwrap()
            .displayOrder,
        savedOrder
    );
}

/// Verifies canonical chat persistence using real SQLite-backed repository operations.
#[tokio::test]
async fn user_send_in_pinned_chat_moves_it_to_front_without_unpinning() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("chat-order-pinned-send").await;
    manager.updateChatPinned("older".to_string(), true).await.unwrap();
    assert_eq!(sidebarChatIds(&manager).await, ["pinned", "older", "recent"]);
    manager
        .addMessage(
            "older".to_string(),
            ChatMessage::new_with_markdown_timestamp("user".to_string(), "hello".to_string(), 100),
        ).await
        .unwrap();
    assert_eq!(sidebarChatIds(&manager).await, ["older", "pinned", "recent"]);
    assert!(
        database
            .chatDao()
            .getChatById("older").await
            .unwrap()
            .unwrap()
            .pinned
    );
}

/// Leaves no message, part, sidebar change, or sync operation when either write stage fails.
#[tokio::test]
async fn message_insert_and_sync_failure_leave_no_partial_message() {
    let _guard = DATABASE_MUTEX.lock().await;
    for table in ["message_parts", "sync_sql_operations"] {
        let (manager, database) = chatOrderFixture(&format!("atomic-message-insert-{table}")).await;
        let chatBefore = database.chatDao().getChatById("older").await.unwrap();
        let clockBefore = manager.syncClock().await.unwrap();
        database.store().executeBatch(&format!(
            "CREATE TRIGGER reject_write BEFORE INSERT ON {table} BEGIN SELECT RAISE(ABORT, 'injected write failure'); END;"
        )).await.unwrap();
        let message =
            ChatMessage::new_with_markdown_timestamp("user".to_string(), "hello".to_string(), 100);
        assert!(manager.addMessage("older".to_string(), message).await.is_err());
        assert!(database
            .messageDao()
            .getMessageByTimestamp("older", 100).await
            .unwrap()
            .is_none());
        assert!(database
            .messagePartDao()
            .getPartsForChat("older").await
            .unwrap()
            .is_empty());
        assert_eq!(database.chatDao().getChatById("older").await.unwrap(), chatBefore);
        assert_eq!(manager.syncClock().await.unwrap(), clockBefore);
    }
}

/// Preserves the old metadata, contents, and clock when replacing revision parts fails.
#[tokio::test]
async fn failed_message_update_keeps_the_complete_previous_revision() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("atomic-message-update").await;
    let mut message =
        ChatMessage::new_with_markdown_timestamp("ai".to_string(), "original".to_string(), 100);
    message.provider = "original-provider".to_string();
    manager
        .addMessage("older".to_string(), message.clone()).await
        .unwrap();
    let before = manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).await.unwrap();
    let clockBefore = manager.syncClock().await.unwrap();
    database.store().executeBatch(
        "CREATE TRIGGER reject_parts BEFORE INSERT ON message_parts BEGIN SELECT RAISE(ABORT, 'injected part failure'); END;"
    ).await.unwrap();
    message.provider = "changed-provider".to_string();
    message.replace_with_markdown("changed".to_string());
    assert!(manager.updateMessage("older".to_string(), message).await.is_err());
    assert_eq!(manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).await.unwrap(), before);
    assert_eq!(manager.syncClock().await.unwrap(), clockBefore);
}

/// Saves empty replies and reads historical revisions without part rows.
#[tokio::test]
async fn empty_and_missing_message_parts_remain_readable() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("atomic-empty-message").await;
    let mut message =
        ChatMessage::new_with_markdown_timestamp("ai".to_string(), String::new(), 100);
    message.parts.clear();
    manager.updateMessage("older".to_string(), message.clone()).await.unwrap();
    manager.addMessageVariant("older".to_string(), 100, message).await.unwrap();
    let loaded = manager
        .loadChatMessagesDesc("older".to_string(), 10, None).await
        .unwrap();
    assert_eq!(loaded.len(), 1);
    assert_eq!(loaded[0].selectedVariantIndex, 1);
    assert_eq!(loaded[0].parts.len(), 1);
    assert_eq!(loaded[0].displayText(), "");
    database.store().executeBatch("DELETE FROM message_parts WHERE chatId = 'older' AND messageTimestamp = 100").await.unwrap();
    let loaded = manager.loadChatMessagesDesc("older".to_string(), 10, None).await.unwrap();
    assert_eq!(loaded[0].selectedVariantIndex, 1);
    assert!(loaded[0].parts.is_empty());
    manager.exportChatHistoriesToJson().await.unwrap();
    manager.selectMessageVariant("older".to_string(), 100, 0).await.unwrap();
}

/// Keeps the base selection and variant numbering unchanged after a failed regenerated response.
#[tokio::test]
async fn failed_variant_insert_does_not_leave_an_empty_revision() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("atomic-message-variant").await;
    let message =
        ChatMessage::new_with_markdown_timestamp("ai".to_string(), "original".to_string(), 100);
    manager
        .addMessage("older".to_string(), message.clone()).await
        .unwrap();
    let before = manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).await.unwrap();
    let clockBefore = manager.syncClock().await.unwrap();
    database.store().executeBatch(
        "CREATE TRIGGER reject_variant_parts BEFORE INSERT ON message_parts WHEN NEW.variantIndex > 0 BEGIN SELECT RAISE(ABORT, 'injected variant failure'); END;"
    ).await.unwrap();
    assert!(manager
        .addMessageVariant("older".to_string(), 100, message.clone()).await
        .is_err());
    assert!(database
        .messageVariantDao()
        .getVariantsForMessage("older", 100).await
        .unwrap()
        .is_empty());
    assert_eq!(manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).await.unwrap(), before);
    assert_eq!(manager.syncClock().await.unwrap(), clockBefore);
    database
        .store()
        .executeBatch("DROP TRIGGER reject_variant_parts").await
        .unwrap();
    assert_eq!(
        manager
            .addMessageVariant("older".to_string(), 100, message).await
            .unwrap(),
        1
    );
}

/// Preserves message metadata, every revision, and sync state when any deletion stage fails.
#[tokio::test]
async fn failed_message_deletions_preserve_parts_and_variants() {
    let _guard = DATABASE_MUTEX.lock().await;
    for mode in 0..3 {
        let (manager, database) = chatOrderFixture(&format!("atomic-message-delete-{mode}")).await;
        let message =
            ChatMessage::new_with_markdown_timestamp("ai".to_string(), "original".to_string(), 100);
        manager
            .addMessage("older".to_string(), message.clone()).await
            .unwrap();
        manager
            .addMessageVariant("older".to_string(), 100, message).await
            .unwrap();
        let before = manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).await.unwrap();
        let clockBefore = manager.syncClock().await.unwrap();
        database.store().executeBatch(
            "CREATE TRIGGER reject_delete BEFORE DELETE ON messages BEGIN SELECT RAISE(ABORT, 'injected delete failure'); END;"
        ).await.unwrap();
        let result = match mode {
            0 => manager.deleteMessage("older".to_string(), 100).await,
            1 => manager.deleteMessagesFrom("older".to_string(), 100).await,
            2 => manager.clearChatMessages("older".to_string()).await,
            _ => unreachable!(),
        };
        assert!(result.is_err());
        assert_eq!(manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).await.unwrap(), before);
        assert_eq!(
            database
                .messagePartDao()
                .getPartsForMessage("older", 100, 0).await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(
            database
                .messagePartDao()
                .getPartsForMessage("older", 100, 1).await
                .unwrap()
                .len(),
            1
        );
        assert_eq!(manager.syncClock().await.unwrap(), clockBefore);
    }
}

/// Preserves page boundaries and summary context selection when loading transaction snapshots.
#[tokio::test]
async fn message_snapshots_preserve_paging_and_summary_boundaries() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, _) = chatOrderFixture("message-snapshot-boundaries").await;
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
        manager.addMessage("older".to_string(), message).await.unwrap();
    }
    let newest = manager
        .loadChatMessagesDesc("older".to_string(), 2, None).await
        .unwrap();
    assert_eq!(
        newest
            .iter()
            .map(|message| message.timestamp)
            .collect::<Vec<_>>(),
        [500, 400]
    );
    let older = manager
        .loadOlderChatMessages("older".to_string(), 400, 2).await
        .unwrap();
    assert_eq!(
        older
            .iter()
            .map(|message| message.timestamp)
            .collect::<Vec<_>>(),
        [200, 300]
    );
    let context = manager
        .loadRuntimeChatMessages("older".to_string()).await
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
            .loadMessagesAfterLatestSummaryInRange("older".to_string(), before, through).await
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
#[tokio::test]
async fn empty_reply_import_is_atomic() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, database) = chatOrderFixture("atomic-incomplete-import").await;
    let message =
        ChatMessage::new_with_markdown_timestamp("ai".to_string(), "original".to_string(), 100);
    manager
        .addMessage("older".to_string(), message.clone()).await
        .unwrap();
    let before = manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).await.unwrap();
    let clockBefore = manager.syncClock().await.unwrap();
    let chat = database.chatDao().getChatById("older").await.unwrap().unwrap();
    let message = MessageEntity::fromChatMessage("older".to_string(), message, 0, 0);
    database.store().executeBatch(
        "CREATE TRIGGER reject_empty_parts BEFORE INSERT ON message_parts WHEN NEW.content = '' BEGIN SELECT RAISE(ABORT, 'injected import failure'); END;"
    ).await.unwrap();
    assert!(manager
        .syncStore
        .commitImportedChatRecords(chat.clone(), vec![message.clone()], Vec::new(), Vec::new()).await
        .is_err());
    assert_eq!(manager.loadChatMessagesRange("older".to_string(), "asc".to_string(), 0, 79).await.unwrap(), before);
    assert_eq!(manager.syncClock().await.unwrap(), clockBefore);
    database.store().executeBatch("DROP TRIGGER reject_empty_parts").await.unwrap();
    manager.syncStore.commitImportedChatRecords(chat, vec![message], Vec::new(), Vec::new()).await.unwrap();
    assert_eq!(manager.loadChatMessagesDesc("older".to_string(), 10, None).await.unwrap()[0].displayText(), "");
}

/// Aggregates input and clamped cached input tokens per chat cleanly.
#[tokio::test]
async fn cached_token_totals_aggregate_and_clamp_per_chat() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (manager, _) = chatOrderFixture("cached-token-totals").await;

    let mut msg1 = ChatMessage::new_with_markdown_timestamp("ai".into(), "a".into(), 10);
    msg1.inputTokens = 1000;
    msg1.cachedInputTokens = 650;
    manager.addMessage("recent".into(), msg1).await.unwrap();

    let mut msg2 = ChatMessage::new_with_markdown_timestamp("ai".into(), "b".into(), 20);
    msg2.inputTokens = 500;
    msg2.cachedInputTokens = 900;
    manager.addMessage("recent".into(), msg2).await.unwrap();

    let mut unmeasured = ChatMessage::new_with_markdown_timestamp("ai".into(), "c".into(), 30);
    unmeasured.inputTokens = 0;
    unmeasured.cachedInputTokens = 200;
    manager.addMessage("recent".into(), unmeasured).await.unwrap();

    let mut other = ChatMessage::new_with_markdown_timestamp("ai".into(), "d".into(), 40);
    other.inputTokens = 400;
    other.cachedInputTokens = 100;
    manager.addMessage("older".into(), other).await.unwrap();

    assert_eq!(manager.getChatCachedTokenTotals("recent").await.unwrap(), (1500, 1150));
    assert_eq!(manager.getChatCachedTokenTotals("older").await.unwrap(), (400, 100));
}

/// Starts a history open on a separate runtime at the shared start barrier.
#[tokio::main(flavor = "current_thread")]
async fn openConcurrentHistory(
    storage: Arc<dyn operit_host_api::RuntimeStorageHost>,
    sqlite: Arc<dyn operit_host_api::RuntimeSqliteHost>,
    paths: RuntimeStorePaths,
    barrier: Arc<tokio::sync::Barrier>,
) -> ChatHistoryManager {
    barrier.wait().await;
    ChatHistoryManager::getInstanceWithStorage(storage, sqlite, paths).await.unwrap()
}

/// Concurrent cold opens must return the same live selection and history flows.
#[tokio::test]
async fn concurrent_history_opens_share_published_flows() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (paths, _, _) = openTestStore("concurrent-history").await;
    let storage = crate::RuntimeStorageHost::defaultRuntimeStorageHost();
    let sqlite = crate::RuntimeStorageHost::defaultRuntimeSqliteHost();
    let barrier = Arc::new(tokio::sync::Barrier::new(2));
    let other = {
        let storage = storage.clone();
        let sqlite = sqlite.clone();
        let paths = paths.clone();
        let barrier = barrier.clone();
        tokio::task::spawn_blocking(move || openConcurrentHistory(storage, sqlite, paths, barrier))
    };
    barrier.wait().await;
    let first = ChatHistoryManager::getInstanceWithStorage(storage, sqlite, paths).await.unwrap();
    let second = other.await.unwrap();
    first.currentChatIdFlow.set_value(Some("selected".into()));
    assert_eq!(second.currentChatIdFlow.value().as_deref(), Some("selected"));
}
