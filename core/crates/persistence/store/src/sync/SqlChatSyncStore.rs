pub use crate::Transaction::chat_blocks::ChatSeal;
use crate::PluginExtensions::{decodePluginExtensions, encodePluginExtensions};
use std::collections::{BTreeMap, BTreeSet};

use crate::sqliteParams;
use crate::RuntimeFileSyncStore::RuntimeFileSyncStore;
use crate::dao::MessagePartDao::{mapMessagePartEntity, partParams, MessagePartDao};
use operit_host_api::RuntimeStorageHost;
use crate::RuntimeStorePaths::RuntimeStorePaths;
use crate::SqliteStore::{
    MessageChange, SqliteRow, SqliteRowGet, SqliteStore, SqliteStoreError, SqliteTransaction, SqliteValue,
};
use crate::SyncOperationStore::{
    compactSyncOperations, verifySyncOperation, publishSyncMutation, SyncClock, SyncOperation, SyncOperationSemantics,
    SyncOperationStore, SyncOperationStoreError, SyncOperationKnowledge, SyncReceipt,
};
use serde::{Deserialize, Serialize};
use thiserror::Error;

use crate::dao::ChatDao::ChatDao;
use crate::db::AppDatabase::{AppDatabase, AppDatabaseError};
use operit_model::ChatEntity::ChatEntity;
use operit_model::ChatMessage::ENVIRONMENT_EXTENSION;
use operit_model::ChatMessagePresentation::{ChatMessagePresentation, PRESENTATION_EXTENSION};
use operit_model::MessageEntity::MessageEntity;
use operit_model::MessagePart::MessagePartKind;
use operit_model::MessagePartEntity::MessagePartEntity;
use operit_model::MessageVariantEntity::MessageVariantEntity;

/// Sync domain used for SQL-backed chat history operations.
pub const CHAT_SYNC_DOMAIN: &str = "chat";

/// Wire format for chat operations emitted by this store.
pub const CHAT_SYNC_OPERATION_SCHEMA_VERSION: i32 = 9;

const EXPORT_OPERATIONS_SQL: &str = "
    SELECT opId, originDeviceId, sequence, domain, entityType, entityId, operation, semantics, createdAt, schemaVersion
    FROM _operit_chat_live AS original
    WHERE domain=?1 AND originDeviceId=?2 AND sequence>=?3
      AND (semantics!='entity_state' OR NOT EXISTS (
          SELECT 1 FROM _operit_chat_live AS newer
          WHERE newer.originDeviceId=original.originDeviceId AND newer.domain=original.domain
            AND newer.entityType=original.entityType AND newer.entityId=original.entityId
            AND newer.semantics='entity_state' AND newer.sequence>original.sequence))
    ORDER BY sequence LIMIT ?4";

const DELETE_CHAT: &str = "chats";
const DELETE_MESSAGE: &str = "messages";
const DELETE_MESSAGES_FROM: &str = "messages_from";
const DELETE_MESSAGES_FOR_CHAT: &str = "messages_for_chat";
const DELETE_VARIANT: &str = "message_variants";
const DELETE_VARIANTS_FROM: &str = "message_variants_from";
const DELETE_VARIANTS_FOR_MESSAGE: &str = "message_variants_for_message";
const DELETE_VARIANTS_FOR_CHAT: &str = "message_variants_for_chat";

/// Error type for SQL chat sync recording and replay.
#[derive(Debug, Error)]
pub enum SqlChatSyncStoreError {
    #[error(transparent)]
    Database(#[from] AppDatabaseError),
    #[error(transparent)]
    Store(#[from] SqliteStoreError),
    #[error(transparent)]
    Sync(#[from] SyncOperationStoreError),
    #[error(transparent)]
    Json(#[from] serde_json::Error),
    #[error("{0}")]
    Message(String),
}

/// Describes one deletion operation inside a chat sync payload.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatSyncDeletion {
    pub tableName: String,
    pub chatId: String,
    pub messageTimestamp: Option<i64>,
    pub variantIndex: Option<i32>,
}

/// Carries chat, message, part, variant, and deletion rows for one sync operation.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ChatSyncPayload {
    pub chatRows: Vec<ChatEntity>,
    pub messageRows: Vec<MessageEntity>,
    pub partRows: Vec<MessagePartEntity>,
    pub variantRows: Vec<MessageVariantEntity>,
    pub deletions: Vec<ChatSyncDeletion>,
}

impl ChatSyncPayload {
    /// Matches the persisted outbox order and excludes database-local row identifiers.
    fn canonical(mut self) -> Self {
        self.chatRows.sort_by(|a,b|a.id.cmp(&b.id));
        self.messageRows.sort_by(|a,b|(&a.chatId,a.timestamp).cmp(&(&b.chatId,b.timestamp)));
        self.variantRows.sort_by(|a,b|(&a.chatId,a.messageTimestamp,a.variantIndex).cmp(&(&b.chatId,b.messageTimestamp,b.variantIndex)));
        self.partRows.sort_by(|a,b|(&a.chatId,a.messageTimestamp,a.variantIndex,a.sequence,&a.partId).cmp(&(&b.chatId,b.messageTimestamp,b.variantIndex,b.sequence,&b.partId)));
        for row in &mut self.messageRows { row.messageId = 0; }
        for row in &mut self.variantRows { row.variantId = 0; }
        self
    }
}

impl SyncOperation {
    /// Match exact chat keys and timestamped message or range keys, including IDs containing colons.
    pub fn addressesChat(&self, chatId: &str) -> bool {
        self.domain == CHAT_SYNC_DOMAIN && match self.entityType.as_str() {
            "chat" => self.entityId == chatId,
            "messages" if self.entityId == chatId => true,
            "message" | "messages" => self.entityId.rsplit_once(':')
                .is_some_and(|(id, time)| id == chatId && time.parse::<i64>().is_ok()),
            _ => false,
        }
    }
}

/// Records and applies sync operations for SQL-backed chat data.
#[derive(Clone)]
pub struct SqlChatSyncStore {
    store: SqliteStore,
    syncOperationStore: SyncOperationStore,
    files: RuntimeFileSyncStore,
    blobTransport: blob::Transport,
}

impl SqlChatSyncStore {
    /// Creates a SQL chat sync store recording through an explicit runtime storage host.
    pub async fn newWithStorage(
        storageHost: std::sync::Arc<dyn RuntimeStorageHost>,
        paths: RuntimeStorePaths,
        database: &AppDatabase,
    ) -> Result<Self, SqlChatSyncStoreError> {
        prepareChatSchema(database.store()).await?;
        crate::Transaction::compaction::migrate_coverage(database.store()).await?;
        database.store().runTransaction(|tx| {
            if tx.queryOne("SELECT 1 FROM _operit_compaction_progress WHERE version=1",vec![])?.is_none() {
                for row in tx.queryRows("SELECT * FROM _operit_chat_live ORDER BY createdAt,originDeviceId,sequence",vec![])? {
                    let operation = mapOperationMetadata(&row)?;
                    if let Ok(payload) = readPayload(&mut |sql,params|tx.queryRows(sql,params),&operation.opId) {
                        compactRecord(tx, &operation, payload, &[], None)?;
                    }
                }
                tx.execute("INSERT INTO _operit_compaction_progress VALUES(1)",vec![])?;
            }
            compactHistoricalDeletions(tx)?;
            crate::Transaction::receipt_index::install(tx.raw(), "sync_sql_operations", "originDeviceId", Some("opId"))?;
            Ok(())
        }).await?;
        let root = crate::RuntimeStorageHost::runtimeStoragePath(&paths.sync_dir());
        let files = RuntimeFileSyncStore::new(storageHost.clone(), root.clone());
        let blobTransport = blob::Transport { host: storageHost.clone(), root: root.clone() };
        let syncOperationStore = SyncOperationStore::new(storageHost, root);
        syncOperationStore.localDeviceId().await?;
        syncOperationStore.registerChatMaintenance(database.store());
        Ok(Self {
            store: database.store().clone(),
            syncOperationStore,
            files,
            blobTransport,
        })
    }

    fn dataset(&self) -> crate::Transaction::SqlDataset<'_> {
        crate::Transaction::SqlDataset {
            store: &self.store,
            owner: crate::Transaction::Owner { backend: crate::Transaction::Backend::Sql,
                path: operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH.into(), format: CHAT_SYNC_OPERATION_SCHEMA_VERSION as u32, layout: 1 },
            node: self.syncOperationStore.sqlOrigin(),
            tables: &["chats", "messages", "message_variants", "message_parts", "sync_sql_versions"],
            revisions: "SELECT opId,createdAt,originDeviceId,sequence FROM sync_sql_operations UNION ALL SELECT id,business_time,origin,sequence FROM _operit_compacted",
            cleanup: "",
            migrations: &[CHAT_STRUCTURED_PARTS_MIGRATION],
            restore_schema: None,
        }
    }

    pub async fn syncSnapshot(&self) -> Result<crate::Transaction::Snapshot, SqlChatSyncStoreError> {
        self.dataset().snapshot().await.map_err(SqlChatSyncStoreError::Message)
    }

    /// Reads the current indexed business state without staging conversation rows.
    pub async fn syncManifest(&self) -> Result<crate::Transaction::Manifest, String> {
        self.dataset().manifest(|_| Ok(())).await
    }

    /// Read the chat partition index or materialize only the requested differences.
    pub async fn chatPartitions(&self, expected: &str, peer: Option<&crate::Transaction::sql_snapshot::Partitions>)
        -> Result<(crate::Transaction::Snapshot, crate::Transaction::sql_snapshot::Partitions,
            Option<crate::Transaction::sql_snapshot::Reuse>), String> {
        self.dataset().chat_partitions(expected, peer).await
    }

    /// Seal a verified correction and retire its covered originals atomically.
    pub async fn repairChatPartitions(&self, expected: &str, source: &crate::Transaction::Snapshot,
        plan: &crate::Transaction::sql_snapshot::Reuse) -> Result<bool, String> {
        let store = self.clone();
        self.dataset().repair_chat_partitions(expected, source, plan, move |tx, snapshot| {
            store.reconcileInitialization(tx, snapshot, false)
        }).await
    }

    /// Returns exact applied identities independently of the chat table contents.
    pub async fn syncCoverage(&self) -> Result<BTreeSet<String>, String> { self.dataset().coverage().await }

    /// Hashes and counts synchronized chat contents independently of local row identities.
    pub fn snapshotContentSummary(snapshot: &crate::Transaction::Snapshot) -> Result<(String, u64), String> {
        crate::Transaction::sql_state::snapshot(snapshot, true).map(|summary| (summary.hash, summary.bytes))
    }

    pub async fn repairSyncedSnapshot(&self, expected: &str, source: &crate::Transaction::Snapshot) -> Result<bool, SqlChatSyncStoreError> {
        let store = self.clone();
        self.dataset().repair_with(expected, source, None, move |tx, snapshot| store.reconcileInitialization(tx, snapshot, false)).await
            .map_err(SqlChatSyncStoreError::Message)
    }

    /// Build immutable carriers before taking the delivery lock. Publication rechecks the live state.
    pub async fn prepareRetention(&self, cutoff: i64) -> Result<Option<ChatSeal<'_>>, String> {
        ChatSeal::prepare(self.dataset(), cutoff, &self.files).await
    }

    /// Seal directly when the caller owns an isolated chat database.
    #[cfg(test)]
    async fn sealExpiredTransactions(&self, cutoff: i64) -> Result<bool, String> {
        match self.prepareRetention(cutoff).await? {
            Some(seal) => seal.commit().await,
            None => Ok(false),
        }
    }

    /// Reads the current restore lineage without reading any conversation records.
    pub async fn restoration(&self) -> Result<Option<crate::Transaction::Revision>, SqlChatSyncStoreError> {
        Ok(self.store.transaction(restorationIn).await?)
    }

    /// Starts a new authoritative lineage after the database file has been restored.
    pub async fn establishRestoreBaseline(&self, previous: Option<crate::Transaction::Revision>) -> Result<(), SqlChatSyncStoreError> {
        let createdAt = currentTimeMillis()?.max(previous.map_or(0, |revision| revision.createdAt.saturating_add(1)));
        let restoration = crate::Transaction::Revision {
            createdAt, originDeviceId: uuid::Uuid::new_v4().to_string(), sequence: 1,
        };
        self.dataset().rebase(restoration, &["sync_sql_versions", "_operit_compaction_scopes"], |tx| {
            crate::Transaction::chat_blocks::invalidate_restored_index(tx)?;
            tx.execute("DELETE FROM sync_sql_operations", vec![])?;
            Ok(())
        }).await.map_err(SqlChatSyncStoreError::Message)?;
        publishSyncMutation();
        Ok(())
    }

    fn reconcileInitialization(&self, tx: &mut SqliteTransaction<'_>, snapshot: &crate::Transaction::Snapshot, replay: bool) -> Result<(), SqliteStoreError> {
        let originals = tx.queryRows("SELECT * FROM _operit_chat_live",vec![])?.iter()
            .map(mapOperationMetadata).collect::<Result<Vec<_>,_>>()?;
        let originals = crate::Transaction::ordered(originals, |op| &op.opId, crate::Transaction::Revision::fromOperation)
            .map_err(SqliteStoreError::Message)?;
        for operation in originals {
            if snapshot.covered.contains(&operation.opId)
                || operationRestoration(&operation.originDeviceId)? != snapshot.data.restoration {
                crate::Transaction::compaction::seal_identity(tx.raw(),&operation.opId,&operation.originDeviceId,operation.sequence,operation.createdAt,"")?;
                tx.execute("DELETE FROM sync_sql_operations WHERE opId=?1",sqliteParams![operation.opId])?;
            } else if replay {
                let payload = readPayload(&mut |sql,params|tx.queryRows(sql,params),&operation.opId)?;
                applyPayload(tx, &operation, &payload, false)?;
                scopes::observe_payload(tx, &operation, &payload)?;
            }
        }
        Ok(())
    }

    /// Records a metadata-only upsert for a chat.
    pub async fn recordChatMetadata(&self, chatId: &str) -> Result<(), SqlChatSyncStoreError> {
        let ownedChatId = chatId.to_owned();
        let operation = self.localOperation("chat", chatId, "upsert", SyncOperationSemantics::EntityState)?;
        self.commitLocalOperation(operation, false, move |tx| {
            let Some(row) = tx.queryOne("SELECT * FROM chats WHERE id=?1", sqliteParams![ownedChatId])? else { return Ok(None); };
            let chat = crate::dao::ChatDao::mapChatEntity(&row)?;
            Ok(Some(((), ChatSyncPayload { chatRows: vec![chat], ..Default::default() })))
        }).await?;
        Ok(())
    }

    /// Records a full chat snapshot including messages and variants.
    pub async fn recordChatSnapshot(&self, chatId: &str) -> Result<(), SqlChatSyncStoreError> {
        self.recordSnapshot(chatId, None).await
    }

    /// Records a snapshot for one message and its variants.
    pub async fn recordMessageSnapshot(
        &self,
        chatId: &str,
        timestamp: i64,
    ) -> Result<(), SqlChatSyncStoreError> {
        self.recordSnapshot(chatId, Some(timestamp)).await
    }

    /// Reads and records a chat or message snapshot in a single transaction.
    async fn recordSnapshot(&self, chatId: &str, timestamp: Option<i64>) -> Result<(), SqlChatSyncStoreError> {
        if ChatDao::new(self.store.clone()).getChatById(chatId).await?.is_none() {
            return Ok(());
        }
        let (entityType, entityId) = match timestamp {
            Some(timestamp) => ("message", format!("{chatId}:{timestamp}")),
            None => ("chat", chatId.to_owned()),
        };
        let chatId = chatId.to_owned();
        let operation = self.localOperation(entityType, &entityId, "upsert", SyncOperationSemantics::EntityState)?;
        self.commitLocalOperation(operation, false, move |transaction| {
            Ok(Some(((), extension_transactions::payloadInTransaction(transaction, &chatId, timestamp)?)))
        }).await?;
        Ok(())
    }

    /// Commits an assistant segment and its usage delta against transaction-local chat totals.
    pub async fn commitAssistantMessageSegment(
        &self,
        chat: ChatEntity,
        message: MessageEntity,
        baseParts: Vec<MessagePartEntity>,
        currentWindowSize: Option<i64>,
    ) -> Result<SyncClock, SqlChatSyncStoreError> {
        if message.chatId != chat.id {
            return Err(SqlChatSyncStoreError::Message(format!(
                "assistant message chat {} does not match metadata chat {}",
                message.chatId, chat.id
            )));
        }
        if message.sender != "ai" {
            return Err(SqlChatSyncStoreError::Message(format!(
                "assistant segment requires an ai message for chat {}",
                chat.id
            )));
        }
        if baseParts.iter().any(|part| {
            part.chatId != chat.id
                || part.messageTimestamp != message.timestamp
                || part.variantIndex != 0
        }) {
            return Err(SqlChatSyncStoreError::Message(format!(
                "assistant segment contains parts outside {}:{} base revision",
                chat.id, message.timestamp
            )));
        }

        if baseParts.is_empty() {
            return Err(SqlChatSyncStoreError::Message("Assistant segment requires at least one base part".to_string()));
        }
        let presentation = message.pluginExtensions.get(PRESENTATION_EXTENSION)
            .map(|value| serde_json::from_value::<ChatMessagePresentation>(value.clone()))
            .transpose()?;
        let createdAt = currentTimeMillis()?;
        let originDeviceId = self.syncOperationStore.sqlOrigin();
        self.store.runTransactionWithCommit(move |transaction| {
            MessagePartDao::replacePartsInTransaction(transaction, &chat.id, message.timestamp, 0, &baseParts)?;
            let mut current = extension_transactions::snapshotWithRevision(transaction, &chat.id, Some(message.timestamp), baseParts)?;
            let previous = current.messageRows.pop().ok_or_else(|| SqliteStoreError::Message("Assistant base record does not exist".into()))?;
            let updatedAt = chat.updatedAt;
            let mut chat = current.chatRows.remove(0);
            chat.updatedAt = updatedAt;
            let mut message = message;
            // The placeholder predates prompt resolution. Merge only the finalized host
            // baseline into the live map so concurrent plugin updates are preserved.
            let environment = message.pluginExtensions.remove(ENVIRONMENT_EXTENSION);
            message.pluginExtensions = previous.pluginExtensions;
            if let Some(environment) = environment {
                message.pluginExtensions.insert(ENVIRONMENT_EXTENSION.into(), environment);
            }
            // Repeated presentation/final commits must account only for newly persisted usage.
            // Read both sides under this transaction so stale runtime snapshots cannot reset totals.
            chat.inputTokens += message.inputTokens - previous.inputTokens;
            chat.outputTokens += message.outputTokens - previous.outputTokens;
            if let Some(size) = currentWindowSize { chat.currentWindowSize = size; }
            if let Some(presentation) = &presentation {
                message.pluginExtensions.insert(PRESENTATION_EXTENSION.to_string(),
                    serde_json::to_value(presentation).map_err(|error| SqliteStoreError::Message(error.to_string()))?);
            }
            upsertChat(transaction, &chat)?;
            upsertMessage(transaction, &message)?;

            let origin = localOrigin(transaction, &originDeviceId)?;
            let sequence = nextLocalSequence(transaction, &origin)?;
            let operation = SyncOperation {
                opId: format!("{origin}:{sequence}"),
                originDeviceId: origin,
                sequence,
                domain: CHAT_SYNC_DOMAIN.to_string(),
                entityType: "message".to_string(),
                entityId: format!("{}:{}", chat.id, message.timestamp),
                operation: "upsert".to_string(),
                semantics: SyncOperationSemantics::EntityState,
                payload: serde_json::Value::Null,
                createdAt,
                schemaVersion: CHAT_SYNC_OPERATION_SCHEMA_VERSION,
            };
            insertOperation(transaction, &operation, ChatSyncPayload {
                chatRows: vec![chat],
                messageRows: vec![message],
                partRows: current.partRows,
                variantRows: current.variantRows,
                deletions: Vec::new(),
            })?;
            observeOperation(transaction, &operation)?;
            Ok(((), true))
        }, |store| async move {
            let invalidated = store.notifyChanges(Some(MessageChange::ChatMetadata)).await;
            publishSyncMutation();
            invalidated
        }).await?;
        self.localClock().await
    }

    /// Compare the materialized conversation, including variants and tool parts, in one read snapshot.
    pub async fn chatContextDigest(&self, chatId: String) -> Result<Option<String>, SqlChatSyncStoreError> {
        use sha2::{Digest, Sha256};
        Ok(self.store.readTransaction(move |tx| {
            if chatDeletedInTransaction(tx, &chatId)? {
                return Err(SqliteStoreError::Message(format!("Chat was deleted: {chatId}")));
            }
            if tx.queryOne("SELECT 1 FROM chats WHERE id=?1", sqliteParams![chatId])?.is_none() {
                return Ok(None);
            }
            let rows = extension_transactions::readSnapshot(tx, &chatId, "", "", sqliteParams![chatId], Vec::new())?;
            let mut digest = Sha256::new();
            serde_json::to_writer(&mut digest, &rows.canonical()).map_err(|e| SqliteStoreError::Message(e.to_string()))?;
            Ok(Some(format!("{:x}", digest.finalize())))
        }).await?)
    }

    /// Reads the durable lifecycle tombstone independently of routing or current membership.
    pub async fn chatIsDeleted(&self, chatId: &str) -> Result<bool, SqlChatSyncStoreError> {
        Ok(self.store.queryOne(
            "SELECT 1 FROM sync_sql_versions WHERE kind='delete:chats' AND chatId=?1 LIMIT 1",
            sqliteParams![chatId],
        ).await?.is_some())
    }

    /// Probe the lifecycle index only for the supplied chat IDs, using one bound array.
    pub(crate) async fn deletedChatIds(&self, ids: &[&str]) -> Result<BTreeSet<String>, SqlChatSyncStoreError> {
        let rows = self.store.queryRows(
            "SELECT chatId FROM sync_sql_versions WHERE kind='delete:chats' AND chatId IN (SELECT value FROM json_each(?1))",
            sqliteParams![serde_json::to_string(ids)?],
        ).await?;
        Ok(rows.iter().map(|row| row.get(0)).collect::<Result<_, SqliteStoreError>>()?)
    }

    /// Resolves the unlocked subtree before runtime cancellation and owner cleanup.
    pub(crate) async fn chatDeletionIds(&self, chatId: &str) -> Result<Vec<String>, SqlChatSyncStoreError> {
        let root = chatId.to_owned();
        Ok(self.store.readTransaction(move |tx| unlockedChatTree(tx, &root)).await?)
    }

    /// Deletes the selected chat and its descendants without following source or workspace links.
    pub async fn deleteChat(&self, chatId: &str) -> Result<bool, SqlChatSyncStoreError> {
        let ids = self.chatDeletionIds(chatId).await?;
        self.deleteChatTree(&ids).await
    }

    /// Rechecks the prepared subtree and commits individually addressable tombstones in one transaction.
    pub(crate) async fn deleteChatTree(&self, ids: &[String]) -> Result<bool, SqlChatSyncStoreError> {
        if ids.is_empty() { return Ok(false); }
        let ids = ids.to_vec();
        let createdAt = currentTimeMillis()?;
        let originDeviceId = self.syncOperationStore.sqlOrigin();
        let deleted = self.store.runTransactionWithCommit(move |transaction| {
            if unlockedChatTree(transaction, &ids[0])? != ids {
                return Ok((false, false));
            }
            if chatDeletedInTransaction(transaction, &ids[0])? {
                return Ok((true, true));
            }
            let origin = localOrigin(transaction, &originDeviceId)?;
            for chatId in ids.into_iter().rev() {
                let deletion = ChatSyncDeletion {
                    tableName: DELETE_CHAT.into(), chatId: chatId.clone(),
                    messageTimestamp: None, variantIndex: None,
                };
                applyDeletion(transaction, &deletion)?;
                let sequence = nextLocalSequence(transaction, &origin)?;
                let operation = SyncOperation {
                    opId: format!("{origin}:{sequence}"),
                    originDeviceId: origin.clone(), sequence,
                    domain: CHAT_SYNC_DOMAIN.into(), entityType: "chat".into(), entityId: chatId,
                    operation: "delete".into(), semantics: SyncOperationSemantics::Transaction,
                    payload: serde_json::Value::Null,
                    createdAt, schemaVersion: CHAT_SYNC_OPERATION_SCHEMA_VERSION,
                };
                insertOperation(transaction, &operation, ChatSyncPayload {
                    deletions: vec![deletion], ..ChatSyncPayload::default()
                })?;
                observeOperation(transaction, &operation)?;
            }
            Ok((true, true))
        }, Self::notifySyncMutation).await?;
        Ok(deleted)
    }

    /// Deletes one message and its variants together with their sync deletion record.
    pub async fn recordMessageDeletion(
        &self,
        chatId: &str,
        timestamp: i64,
    ) -> Result<(), SqlChatSyncStoreError> {
        self.commitMessageDeletion(chatId, "message", Some(timestamp), [DELETE_VARIANTS_FOR_MESSAGE, DELETE_MESSAGE]).await
    }

    /// Deletes messages from a timestamp and records their sync deletions atomically.
    pub async fn recordMessagesFromDeletion(
        &self,
        chatId: &str,
        timestamp: i64,
    ) -> Result<(), SqlChatSyncStoreError> {
        self.commitMessageDeletion(chatId, "messages", Some(timestamp), [DELETE_VARIANTS_FROM, DELETE_MESSAGES_FROM]).await
    }

    /// Clears message records and records their sync deletions atomically.
    pub async fn recordAllMessagesForChatDeletion(
        &self,
        chatId: &str,
    ) -> Result<(), SqlChatSyncStoreError> {
        self.commitMessageDeletion(chatId, "messages", None, [DELETE_VARIANTS_FOR_CHAT, DELETE_MESSAGES_FOR_CHAT]).await
    }

    /// Reads the latest observed SQL chat sync clock.
    pub async fn localClock(&self) -> Result<SyncClock, SqlChatSyncStoreError> {
        let sequences = self
            .store
            .queryRows(
                "SELECT originDeviceId, sequence FROM sync_sql_clocks ORDER BY originDeviceId",
                sqliteParams![],
            ).await?
            .into_iter()
            .map(|row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?)))
            .collect::<Result<BTreeMap<_, _>, SqliteStoreError>>()?;
        Ok(SyncClock { sequences })
    }

    /// Reads actual committed operation sequences without inferring missing SQL history.
    pub async fn receipt(&self) -> Result<SyncReceipt, SqlChatSyncStoreError> {
        Ok(crate::Transaction::receipt_index::read(&self.store).await?)
    }

    /// Inventories retained SQL records using metadata and the same export floors as normal paging.
    pub async fn operationIdsSince<K: SyncOperationKnowledge>(
        &self, clock: &K, domains: &[String],
    ) -> Result<BTreeSet<String>, SqlChatSyncStoreError> {
        if !domains.is_empty() && !domains.iter().any(|domain| domain == CHAT_SYNC_DOMAIN) {
            return Ok(BTreeSet::new());
        }
        self.dataset().prepare_chat_export(clock).await.map_err(SqlChatSyncStoreError::Message)?;
        let mut floors = BTreeMap::new();
        let mut ids = BTreeSet::new();
        for row in self.store.queryRows(
            "SELECT opId,originDeviceId,sequence FROM _operit_chat_live WHERE domain=?1",
            sqliteParams![CHAT_SYNC_DOMAIN],
        ).await? {
            let origin: String = row.get(1)?;
            let sequence: i64 = row.get(2)?;
            let floor = match floors.get(&origin) {
                Some(floor) => *floor,
                None => {
                    let floor = self.syncOperationStore.exportFloorFor(&origin)?;
                    floors.insert(origin.clone(), floor);
                    floor
                }
            };
            if sequence > floor && !clock.containsSequence(&origin, sequence) { ids.insert(row.get(0)?); }
        }
        if let Some((id,_,_)) = crate::Transaction::compaction::initialization_for_peer(&self.store, clock, None).await? {
            ids.insert(id);
        }
        Ok(ids)
    }

    /// Lists compacted SQL chat operations newer than the supplied clock.
    pub async fn operationsSince<K: SyncOperationKnowledge>(
        &self,
        clock: &K,
        domains: &[String],
        limit: usize,
    ) -> Result<Vec<SyncOperation>, SqlChatSyncStoreError> {
        self.operationsSinceWithBudget(clock, domains, limit, usize::MAX).await
    }

    /// Selects metadata first and stops hydrating payloads at the shared byte budget.
    pub async fn operationsSinceWithBudget<K: SyncOperationKnowledge>(
        &self, clock: &K, domains: &[String], limit: usize, maxBytes: usize,
    ) -> Result<Vec<SyncOperation>, SqlChatSyncStoreError> {
        let (page, errors) = crate::SyncOperationStore::readPlannedSyncOperations(self.planExports(clock, domains, limit, false).await?, limit, maxBytes, async |operation| Ok(operation)).await
            .map_err(SqlChatSyncStoreError::Message)?;
        if !errors.is_empty() { return Err(SqlChatSyncStoreError::Message(errors.join("; "))); }
        Ok(page)
    }

    /// Plans immutable identities without reading the relational payload tables.
    pub async fn planOperationsSince<K: SyncOperationKnowledge>(
        &self, clock: &K, domains: &[String], limit: usize,
    ) -> Result<Vec<crate::SyncOperationStore::PlannedSyncOperation>, SqlChatSyncStoreError> {
        self.planExports(clock, domains, limit, true).await
    }

    /// Defers reading each immutable body until the page selects its identity.
    async fn planExports<K: SyncOperationKnowledge>(
        &self, clock: &K, domains: &[String], limit: usize, useTransport: bool,
    ) -> Result<Vec<crate::SyncOperationStore::PlannedSyncOperation>, SqlChatSyncStoreError> {
        if limit == 0 { return Ok(Vec::new()); }
        let domainSet = domains.iter().cloned().collect::<BTreeSet<_>>();
        if !domainSet.is_empty() && !domainSet.contains(CHAT_SYNC_DOMAIN) {
            return Ok(Vec::new());
        }
        self.dataset().prepare_chat_export(clock).await.map_err(SqlChatSyncStoreError::Message)?;
        let mut operations = Vec::new();
        for originRow in self.store.queryRows(
            "SELECT DISTINCT originDeviceId FROM _operit_chat_live WHERE domain=?1",
            sqliteParams![CHAT_SYNC_DOMAIN],
        ).await? {
            let origin: String = originRow.get(0)?;
            let mut cursor = clock
                .sequenceFor(&origin)
                .max(self.syncOperationStore.exportFloorFor(&origin)?);
            let mut missing = 0usize;
            while missing < limit {
                let Some(next) = clock.nextMissingSequence(&origin, cursor) else {
                    break;
                };
                let rows = self.store.queryRows(
                    EXPORT_OPERATIONS_SQL,
                    sqliteParams![CHAT_SYNC_DOMAIN, origin, next, limit.min(256) as i64],
                ).await?;
                if rows.is_empty() {
                    break;
                }
                for row in rows {
                    let operation = mapOperationMetadata(&row)?;
                    cursor = operation.sequence;
                    if clock.containsSequence(&origin, cursor) {
                        continue;
                    }
                    operations.push(operation);
                    missing += 1;
                    if missing == limit {
                        break;
                    }
                }
            }
        }
        operations.sort_by(|left, right| {
            (left.createdAt, &left.originDeviceId, left.sequence).cmp(&(
                right.createdAt,
                &right.originDeviceId,
                right.sequence,
            ))
        });
        let mut operations = compactSyncOperations(operations);
        operations.truncate(limit);
        let mut planned = self.planIncrements(operations, useTransport);
        if limit > 0 && crate::Transaction::compaction::initialization_for_peer(
            &self.store, clock, Some(operit_util::RuntimeStorageLayout::SQLITE_DATABASE_PATH),
        ).await?.is_some() {
            if let Some(initialization) = self.dataset().initialization().await.map_err(SqlChatSyncStoreError::Message)? {
                planned.insert(0,crate::SyncOperationStore::PlannedSyncOperation::ready(initialization));
                planned.truncate(limit);
            }
        }
        Ok(planned)
    }

    /// Read only this chat's retained originals, without running database-wide initialization or maintenance.
    pub async fn planChatIncrements(&self, chatId: &str, receipt: &SyncReceipt)
        -> Result<Vec<crate::SyncOperationStore::PlannedSyncOperation>, SqlChatSyncStoreError> {
        let rows = self.store.queryRows(
            "SELECT * FROM _operit_chat_live WHERE domain=?1 AND (entityId=?2 OR (entityId>=?3 AND entityId<?4))
             ORDER BY originDeviceId,sequence",
            sqliteParams![CHAT_SYNC_DOMAIN, chatId, format!("{chatId}:"), format!("{chatId};")],
        ).await?;
        let mut operations = Vec::new();
        for row in rows {
            let op = mapOperationMetadata(&row)?;
            if op.addressesChat(chatId) && op.sequence > self.syncOperationStore.exportFloorFor(&op.originDeviceId)? {
                operations.push(op);
            }
        }
        let mut operations = compactSyncOperations(operations);
        operations.retain(|op| !receipt.containsSequence(&op.originDeviceId, op.sequence));
        Ok(self.planIncrements(operations, true))
    }

    /// Share the ordinary immutable payload and blob readers with handoff pages.
    fn planIncrements(&self, operations: Vec<SyncOperation>, useTransport: bool)
        -> Vec<crate::SyncOperationStore::PlannedSyncOperation> {
        operations.into_iter().map(|mut operation| {
            let store = self.store.clone();
            let transport = (useTransport && blob::isSnapshot(&operation)).then(|| self.blobTransport.clone());
            crate::SyncOperationStore::PlannedSyncOperation {
                sqlInitialization: false, id: operation.opId.clone(), revision: crate::Transaction::Revision::fromOperation(&operation),
                read: Box::new(move |_| Box::pin(async move {
                    if let Some(transport) = transport {
                        return blob::export(&store, &transport, operation).await;
                    }
                    let id = operation.opId.clone();
                    let payload = store.readTransaction(move |tx| {
                        readPayload(&mut |sql, params| tx.queryRows(sql, params), &id)
                    }).await.map_err(|error| error.to_string())?;
                    if retired_original(&store, &operation).await? { return Ok(None); }
                    operation.payload = serde_json::to_value(payload).map_err(|error| error.to_string())?;
                    Ok(Some(operation))
                })),
            }
        }).collect()
    }

    /// Commit only verified increments for the requested chat, without replaying other owners' queues.
    pub async fn applyChatIncrements(&self, chatId: &str, operations: &[SyncOperation]) -> Result<(), SqlChatSyncStoreError> {
        for op in operations {
            op.validateIdentity()?;
            if !op.addressesChat(chatId) {
                return Err(SqlChatSyncStoreError::Message("Unexpected operation in chat handoff".into()));
            }
        }
        self.applyOperations(operations).await
    }

    /// Applies a remote SQL chat sync operation to the local database.
    pub async fn applyOperation(&self, operation: &SyncOperation) -> Result<(), SqlChatSyncStoreError> {
        self.applyOperations(std::slice::from_ref(operation)).await
    }

    /// Applies one Space bootstrap operation without local entity conflict filtering.
    #[allow(non_snake_case)]
    pub async fn applyBootstrapOperation(
        &self,
        operation: &SyncOperation,
    ) -> Result<(), SqlChatSyncStoreError> {
        self.applyOperationsInternal(std::slice::from_ref(operation), true).await
    }

    /// Commits contiguous increments together; initializations retain their ordering boundary.
    pub async fn applyOperations(&self, operations: &[SyncOperation]) -> Result<(), SqlChatSyncStoreError> {
        self.applyOperationsInternal(operations, false).await
    }

    async fn applyOperationsInternal(&self, operations: &[SyncOperation], bootstrap: bool) -> Result<(), SqlChatSyncStoreError> {
        let isInitialization = |op: &SyncOperation| op.operation == "initialize" && op.entityType == "initialization";
        for batch in operations.split_inclusive(isInitialization) {
            let initialization = batch.last().filter(|op| isInitialization(op));
            let increments = &batch[..batch.len()-usize::from(initialization.is_some())];
            if !increments.is_empty() {
                // Lease immutable sources before taking the destination connection. The transaction
                // decides whether an original needs its body, including when a source is missing.
                let mut blobPaths = BTreeMap::new();
                for operation in increments {
                    if !blob::isSnapshot(operation) || operation.schemaVersion != CHAT_SYNC_OPERATION_SCHEMA_VERSION { continue; }
                    let Some(reference) = crate::SyncBlobIo::transaction_reference(operation).map_err(SqlChatSyncStoreError::Message)? else { continue; };
                    if !blobPaths.contains_key(&reference.contentHash) {
                        let path = self.files.blobReadPath(&reference.contentHash).await;
                        blobPaths.insert(reference.contentHash, path);
                    }
                }
                let increments = increments.to_vec();
                let host = self.blobTransport.host.clone();
                self.store.runTransactionWithCommit(move |transaction| {
                    let mut changed = false;
                    for operation in &increments {
                        changed |= Self::applyIncrementalOperation(transaction, operation, bootstrap, &blobPaths, host.as_ref())?;
                    }
                    Ok(((), changed))
                }, Self::notifySyncMutation).await?;
            }
            if let Some(operation) = initialization {
                let store = self.clone();
                self.dataset().receive_initialization(operation, move |tx,snapshot| store.reconcileInitialization(tx,snapshot,true)).await
                    .map_err(SqlChatSyncStoreError::Message)?;
            }
        }
        Ok(())
    }

    /// Applies one incremental original using its leased blob source when required.
    fn applyIncrementalOperation(
        transaction: &mut SqliteTransaction<'_>,
        operation: &SyncOperation,
        ignoreNewerEntityState: bool,
        blobPaths: &BTreeMap<String, Result<String, String>>,
        host: &dyn RuntimeStorageHost,
    ) -> Result<bool, SqliteStoreError> {
        if crate::Transaction::compaction::retired(transaction.raw(),operation)? { return Ok(false); }
        if let Some(row) = transaction.queryOne(
            "SELECT * FROM _operit_chat_live WHERE opId = ?1", sqliteParams![operation.opId],
        )? {
            let mut existing = mapOperationMetadata(&row)?;
            if let Some(reference) = crate::SyncBlobIo::transaction_reference(operation).map_err(SqliteStoreError::Message)? {
                if existing != operation.with_payload(serde_json::Value::Null) {
                    return Err(SqliteStoreError::Message("Transaction blob differs from its envelope".into()));
                }
                if transaction.queryOne("SELECT 1 FROM _operit_compacted WHERE id=?1 AND fingerprint=?2",
                    sqliteParams![operation.opId, reference.contentHash])?.is_some() { return Ok(false); }
            }
            existing.payload = serde_json::to_value(readPayload(
                &mut |sql, params| transaction.queryRows(sql, params), &operation.opId,
            )?).map_err(|error| SqliteStoreError::Message(error.to_string()))?;
            verifySyncOperation(&existing, operation).map_err(|e| SqliteStoreError::Message(e.to_string()))?;
            observeOperation(transaction, operation)?;
            return Ok(false);
        }
        let reference = crate::SyncBlobIo::transaction_reference(operation).map_err(SqliteStoreError::Message)?;
        let payload = if let Some(reference) = &reference {
            if !blob::isSnapshot(operation) || operation.schemaVersion != CHAT_SYNC_OPERATION_SCHEMA_VERSION {
                return Err(SqliteStoreError::Message("Unsupported chat snapshot envelope".into()));
            }
            insertHeader(transaction, operation)?;
            let path = blobPaths.get(&reference.contentHash)
                .ok_or_else(|| SqliteStoreError::Message(format!("Missing leased snapshot source: {}", operation.opId)))?
                .as_ref().map_err(|error| SqliteStoreError::Message(error.clone()))?;
            let mut reader = crate::SyncBlobIo::reader(host, path, reference);
            let original = blob::stage(&mut reader, transaction, &operation.opId).map_err(SqliteStoreError::Message)?;
            crate::SyncBlobIo::verify_reader(reader, reference).map_err(SqliteStoreError::Message)?;
            if original.with_payload(()) != operation.with_payload(()) {
                return Err(SqliteStoreError::Message("Transaction blob differs from its envelope".into()));
            }
            original.payload
        } else {
            decodePayload(operation).map_err(|error| SqliteStoreError::Message(error.to_string()))?
        };
        let restoration = restorationIn(transaction)?;
        let incoming = operationRestoration(&operation.originDeviceId)?;
        if incoming > restoration {
            return Err(SqliteStoreError::Message("Receive the restored database baseline before its edits".into()));
        }
        if incoming != restoration || crate::Transaction::covered_by_initialization(transaction, operation)? {
            if reference.is_some() {
                transaction.execute("DELETE FROM sync_sql_operations WHERE opId=?1", sqliteParams![operation.opId])?;
            }
            crate::Transaction::compaction::seal(transaction.raw(),operation)?;
            observeOperation(transaction, operation)?;
            return Ok(false);
        }
        applyPayload(transaction, operation, &payload, ignoreNewerEntityState)?;
        if reference.is_some() {
            let revisions = transaction.queryRows("SELECT DISTINCT chatId,messageTimestamp,variantIndex FROM sync_sql_message_part_rows WHERE opId=?1", sqliteParams![operation.opId])?
                .iter().map(|row| Ok((row.get::<_, String>(0)?, row.get::<_, i64>(1)?, row.get::<_, i32>(2)?)))
                .collect::<Result<Vec<_>, SqliteStoreError>>()?;
            for (chat, timestamp, variant) in &revisions {
                let (kind, index) = if *variant == 0 { (DELETE_MESSAGE, None) } else { (DELETE_VARIANT, Some(*variant)) };
                if !chatDeletedInTransaction(transaction, chat)? && (ignoreNewerEntityState || scopes::accepts(transaction, operation, kind, chat, Some(*timestamp), index)?) {
                    transaction.execute("DELETE FROM message_parts WHERE chatId=?1 AND messageTimestamp=?2 AND variantIndex=?3", sqliteParams![chat, timestamp, variant])?;
                    transaction.execute("INSERT INTO message_parts (chatId,messageTimestamp,variantIndex,partId,sequence,kind,content,toolCallId,toolName,attributesJson,argumentsJson,providerDataJson,incomplete)
                        SELECT chatId,messageTimestamp,variantIndex,partId,sequence,kind,content,toolCallId,toolName,attributesJson,argumentsJson,providerDataJson,incomplete FROM sync_sql_message_part_rows
                        WHERE opId=?1 AND chatId=?2 AND messageTimestamp=?3 AND variantIndex=?4", sqliteParams![operation.opId, chat, timestamp, variant])?;
                }
                scopes::save(transaction, operation, kind, chat, Some(*timestamp), index)?;
            }
            finishOperation(transaction, operation, payload, &revisions)?;
        } else {
            insertOperation(transaction, operation, payload)?;
        }
        observeOperation(transaction, operation)?;
        Ok(true)
    }

    /// Marks local SQL operations before the Space join as unexportable.
    #[allow(non_snake_case)]
    pub async fn markLocalOperationsUnexportable(&self) -> Result<(), SqlChatSyncStoreError> {
        let origin = self.store.transaction(|tx| localOrigin(tx, &self.syncOperationStore.sqlOrigin())).await?;
        let sequence = self.localClock().await?.sequenceFor(&origin);
        self.syncOperationStore
            .setExportFloor(&origin, sequence).await?;
        Ok(())
    }

    /// Prepares the local envelope before the mutation, preserving its original timestamp.
    fn localOperation(
        &self, entityType: &str, entityId: &str, operationName: &str,
        semantics: SyncOperationSemantics,
    ) -> Result<SyncOperation, SqlChatSyncStoreError> {
        let createdAt = currentTimeMillis()?;
        Ok(SyncOperation {
            opId: String::new(),
            originDeviceId: self.syncOperationStore.sqlOrigin(),
            sequence: 0,
            domain: CHAT_SYNC_DOMAIN.to_string(),
            entityType: entityType.to_owned(),
            entityId: entityId.to_owned(),
            operation: operationName.to_owned(),
            semantics,
            payload: serde_json::Value::Null,
            createdAt,
            schemaVersion: CHAT_SYNC_OPERATION_SCHEMA_VERSION,
        })
    }

    /// Allocates the final identity and records the payload in the same transaction as the mutation.
    fn recordLocalPayload(
        transaction: &mut SqliteTransaction<'_>, mut operation: SyncOperation, payload: ChatSyncPayload,
    ) -> Result<SyncOperation, SqliteStoreError> {
        for chatId in payloadChatIds(&payload) { requireLiveChatId(transaction, chatId)?; }
        operation.originDeviceId = localOrigin(transaction, &operation.originDeviceId)?;
        operation.sequence = nextLocalSequence(transaction, &operation.originDeviceId)?;
        operation.opId = format!("{}:{}", operation.originDeviceId, operation.sequence);
        insertOperation(transaction, &operation, payload)?;
        observeOperation(transaction, &operation)?;
        Ok(operation)
    }

    /// Invalidates chat readers before publishing the committed synchronization change.
    async fn notifySyncMutation(store: SqliteStore) -> Result<(), SqliteStoreError> {
        let invalidated = store.notifyInvalidated().await;
        publishSyncMutation();
        invalidated
    }

    /// Commits a mutation and its sync payload atomically, or skips both when the action returns None.
    async fn commitLocalOperation<T, F>(
        &self,
        operation: SyncOperation,
        invalidate: bool,
        action: F,
    ) -> Result<Option<T>, SqlChatSyncStoreError>
    where
        T: Send + 'static,
        F: FnOnce(&mut SqliteTransaction<'_>) -> Result<Option<(T, ChatSyncPayload)>, SqliteStoreError> + Send + 'static,
    {
        Ok(self.store.runTransactionWithCommit(move |transaction| {
            let Some((result, payload)) = action(transaction)? else { return Ok((None, false)); };
            Self::recordLocalPayload(transaction, operation, payload)?;
            Ok((Some(result), true))
        }, move |store| async move {
            publishSyncMutation();
            if invalidate { store.notifyInvalidated().await?; }
            Ok(())
        }).await?)
    }

    /// Allocate each message its own revision inside the business transaction.
    pub(crate) fn recordMessageWrite(&self, transaction: &mut SqliteTransaction<'_>, chatId: &str, timestamp: i64,
        parts: Vec<MessagePartEntity>) -> Result<SyncOperation, SqliteStoreError> {
        let operation = self.localOperation("message", &format!("{chatId}:{timestamp}"), "upsert", SyncOperationSemantics::EntityState).map_err(|e| SqliteStoreError::Message(e.to_string()))?;
        let payload = extension_transactions::snapshotWithRevision(transaction, chatId, Some(timestamp), parts)?;
        Self::recordLocalPayload(transaction, operation, payload)
    }

    /// Publish checkpoint progress only after SQLite successfully committed the batch.
    pub(crate) fn recordStreamCheckpoint(&self, operation: SyncOperation) {
        self.syncOperationStore.recordStreamCheckpoint(operation);
    }

    /// Skips both persistence and sync recording when the caller's transaction-local guard rejects a write.
    pub(crate) async fn mutateMessage<T, F>(
        &self,
        chatId: &str,
        timestamp: i64,
        action: F,
    ) -> Result<Option<T>, SqlChatSyncStoreError>
    where
        F: FnOnce(&mut SqliteTransaction<'_>) -> Result<Option<(T, MessageChange, Vec<MessagePartEntity>)>, SqliteStoreError>,
    {
        let result = self.store.transaction(|transaction| {
            let Some((result, change, parts)) = action(transaction)? else { return Ok(None); };
            self.recordMessageWrite(transaction, chatId, timestamp, parts)?;
            Ok(Some((result, change)))
        }).await?;
        if let Some((value, change)) = result {
            publishSyncMutation();
            self.store.notifyChanges(Some(change)).await?;
            Ok(Some(value))
        } else {
            Ok(None)
        }
    }

    /// Applies deletions and records their metadata and sync operation atomically.
    async fn commitMessageDeletion(
        &self,
        chatId: &str,
        entityType: &str,
        timestamp: Option<i64>,
        tables: [&str; 2],
    ) -> Result<(), SqlChatSyncStoreError> {
        let entityId = timestamp.map_or_else(|| chatId.to_owned(), |time| format!("{chatId}:{time}"));
        let deletions = tables.map(|table| ChatSyncDeletion {
            tableName: table.into(), chatId: chatId.into(), messageTimestamp: timestamp, variantIndex: None,
        }).to_vec();
        let updatedAt = currentTimeMillis()?;
        let chatId = chatId.to_owned();
        let operation = self.localOperation(entityType, &entityId, "delete", SyncOperationSemantics::Transaction)?;
        self.commitLocalOperation(operation, true, move |transaction| {
            for deletion in &deletions {
                applyDeletion(transaction, deletion)?;
            }
            transaction.execute(
                "UPDATE chats SET updatedAt = ?2 WHERE id = ?1",
                sqliteParams![chatId, updatedAt],
            )?;
            let chatRows = transaction
                .queryRows("SELECT * FROM chats WHERE id = ?1", sqliteParams![chatId])?
                .iter()
                .map(crate::dao::ChatDao::mapChatEntity)
                .collect::<Result<_, _>>()?;
            Ok(Some((
                (),
                ChatSyncPayload {
                    chatRows,
                    deletions,
                    ..ChatSyncPayload::default()
                },
            )))
        }).await?;
        Ok(())
    }

}

/// Declares the same format step used by the physical database upgrade and sealed history.
pub(crate) const CHAT_STRUCTURED_PARTS_MIGRATION: crate::Transaction::SqlMigration =
    crate::Transaction::SqlMigration { from: 8, apply: migrateChatParts };

/// Converts the owner's message table through the existing semantic row migration.
fn migrateChatParts(tx: &mut SqliteTransaction<'_>) -> Result<(), SqliteStoreError> {
    crate::db::AppDatabase::migrateMessagePartTables(tx, &[("message_parts", "''")])
}

/// Decodes one versioned chat sync payload into the canonical structured representation.
fn decodePayload(operation: &SyncOperation) -> Result<ChatSyncPayload, SqlChatSyncStoreError> {
    match operation.schemaVersion {
        CHAT_SYNC_OPERATION_SCHEMA_VERSION => {
            Ok(ChatSyncPayload::deserialize(&operation.payload)?)
        }
        unsupported => Err(SqlChatSyncStoreError::Message(format!(
            "unsupported chat sync operation schemaVersion: {unsupported}"
        ))),
    }
}

/// Maps operation metadata columns into a sync operation without payload rows.
fn mapOperationMetadata(row: &SqliteRow) -> Result<SyncOperation, SqliteStoreError> {
    Ok(SyncOperation {
        opId: row.get("opId")?,
        originDeviceId: row.get("originDeviceId")?,
        sequence: row.get("sequence")?,
        domain: row.get("domain")?,
        entityType: row.get("entityType")?,
        entityId: row.get("entityId")?,
        operation: row.get("operation")?,
        semantics: SyncOperationSemantics::fromStorageValue(&row.get::<_, String>("semantics")?)
            .map_err(SqliteStoreError::Message)?,
        payload: serde_json::Value::Null,
        createdAt: row.get("createdAt")?,
        schemaVersion: row.get("schemaVersion")?,
    })
}

type ChatPayloadQuery<'a> = dyn FnMut(&str, Vec<SqliteValue>) -> Result<Vec<SqliteRow>, SqliteStoreError> + 'a;

/// Reads one complete operation through the same query path inside or outside a transaction.
fn readPayload(query: &mut ChatPayloadQuery<'_>, opId: &str) -> Result<ChatSyncPayload, SqliteStoreError> {
    Ok(ChatSyncPayload { partRows: readPartRows(query, opId)?, ..readMetadata(query, opId)? })
}

/// Reads the snapshot fields that do not contain message bodies.
fn readMetadata(query: &mut ChatPayloadQuery<'_>, opId: &str) -> Result<ChatSyncPayload, SqliteStoreError> {
    Ok(ChatSyncPayload {
        chatRows: readChatRows(query, opId)?,
        messageRows: readMessageRows(query, opId)?,
        partRows: Vec::new(),
        variantRows: readVariantRows(query, opId)?,
        deletions: readDeletions(query, opId)?,
    })
}

/// Reads complete chat sync records including independently persisted extension maps.
fn readChatRows(query: &mut ChatPayloadQuery<'_>, opId: &str) -> Result<Vec<ChatEntity>, SqliteStoreError> {
    query("SELECT * FROM sync_sql_chat_rows WHERE opId=?1 ORDER BY id", sqliteParams![opId])?
        .iter().map(crate::dao::ChatDao::mapChatEntity).collect()
}

/// Reads complete message sync records including independently persisted extension maps.
fn readMessageRows(
    query: &mut ChatPayloadQuery<'_>,
    opId: &str,
) -> Result<Vec<MessageEntity>, SqliteStoreError> {
    query("SELECT 0 AS messageId, * FROM sync_sql_message_rows WHERE opId=?1 ORDER BY chatId, timestamp", sqliteParams![opId])?
        .iter().map(crate::dao::MessageDao::mapMessageEntity).collect()
}

/// Reads complete variant sync records including independently persisted extension maps.
fn readVariantRows(
    query: &mut ChatPayloadQuery<'_>,
    opId: &str,
) -> Result<Vec<MessageVariantEntity>, SqliteStoreError> {
    query("SELECT 0, chatId, messageTimestamp, variantIndex, roleName, provider, modelName, inputTokens, outputTokens, cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt, pluginExtensions FROM sync_sql_message_variant_rows WHERE opId = ?1 ORDER BY chatId, messageTimestamp, variantIndex", sqliteParams![opId])?
        .iter().map(crate::dao::MessageVariantDao::mapMessageVariantEntity).collect()
}

/// Reads structured part rows stored for one pending sync operation.
fn readPartRows(
    query: &mut ChatPayloadQuery<'_>,
    opId: &str,
) -> Result<Vec<MessagePartEntity>, SqliteStoreError> {
    query(PART_ROWS_SQL, sqliteParams![opId])?.iter().map(mapMessagePartEntity).collect()
}

const PART_ROWS_SQL: &str = r#"
            SELECT chatId, messageTimestamp, variantIndex, partId, sequence, kind, content,
                toolCallId, toolName, attributesJson, argumentsJson, providerDataJson, incomplete
            FROM sync_sql_operation_parts
            WHERE opId = ?1
            ORDER BY chatId, messageTimestamp, variantIndex, sequence
            "#;

/// A missing payload is safe to omit only when its exact immutable identity was retired.
async fn retired_original(store: &SqliteStore, op: &SyncOperation) -> Result<bool, String> {
    let row = store.queryOne("SELECT retired FROM _operit_compacted WHERE id=?1 AND origin=?2 AND sequence=?3",
        sqliteParams![op.opId, op.originDeviceId, op.sequence]).await.map_err(|e| e.to_string())?;
    let row = row.ok_or_else(|| format!("Missing chat operation identity: {}", op.opId))?;
    Ok(row.get::<_, i64>(0).map_err(|e| e.to_string())? != 0)
}

mod blob {
    use super::*;
    use crate::Transaction::CanonicalValue;
    use serde::{de::{self, DeserializeSeed, MapAccess, SeqAccess, Visitor}, ser::SerializeSeq};
    use serde_json::Value;
    use operit_host_api::RuntimeStorageWriteSession;
    use sha2::{Digest, Sha256};
    use std::cell::Cell;
    use std::io::{self, BufReader, BufWriter, Read, Write};

    /// Identifies the full history format owned by the chat store.
    pub(super) fn isSnapshot(op: &SyncOperation) -> bool {
        op.domain == CHAT_SYNC_DOMAIN && op.entityType == "chat" && op.operation == "upsert"
    }

    impl SqlChatSyncStore {
        /// Defers snapshot decoding until the chat transaction owns the destination rows.
        pub async fn hydrateTransaction(files: &RuntimeFileSyncStore, op: SyncOperation) -> Result<SyncOperation, String> {
            if isSnapshot(&op) && crate::SyncBlobIo::transaction_reference(&op)?.is_some() { return Ok(op); }
            files.hydrateTransaction(op).await
        }
    }

    const PART_PAGE_SQL: &str = "SELECT chatId, messageTimestamp, variantIndex, partId, sequence, kind, content,
        toolCallId, toolName, attributesJson, argumentsJson, providerDataJson, incomplete FROM sync_sql_operation_parts
        WHERE opId=?1 AND (chatId,messageTimestamp,variantIndex,sequence)>(?2,?3,?4,?5)
        ORDER BY chatId,messageTimestamp,variantIndex,sequence LIMIT 128";

    #[derive(Clone)]
    pub(super) struct Transport {
        pub(super) host: std::sync::Arc<dyn RuntimeStorageHost>,
        pub(super) root: String,
    }

    const INLINE_LIMIT: usize = 32 * 1024;

    struct SnapshotWriter<'a> {
        host: &'a dyn RuntimeStorageHost,
        path: &'a str,
        session: Option<Box<dyn RuntimeStorageWriteSession>>,
        hash: Sha256,
        size: u64,
    }

    impl Write for SnapshotWriter<'_> {
        /// Opens the blob only when the original exceeds the inline buffer.
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            if self.session.is_none() {
                self.session = Some(self.host.openWriteSession(self.path).map_err(io::Error::other)?
                    .ok_or_else(|| io::Error::other("Storage host cannot stream synchronization blobs"))?);
            }
            self.session.as_mut().expect("open blob writer").writeChunk(bytes).map_err(io::Error::other)?;
            self.hash.update(bytes);
            self.size += bytes.len() as u64;
            Ok(bytes.len())
        }

        /// The outer buffer sends chunks directly to the write session.
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }

    impl Drop for SnapshotWriter<'_> {
        /// Discards an incomplete, cancelled, or unverified original.
        fn drop(&mut self) {
            if let Some(session) = self.session.take() { let _ = session.discard(); }
        }
    }

    struct PartsSlot<'a> {
        offset: &'a Cell<usize>,
        start: &'a Cell<usize>,
    }

    impl Serialize for PartsSlot<'_> {
        /// Records the position of the empty array while preserving the enclosing wire format.
        fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok, S::Error> {
            self.start.set(self.offset.get());
            serializer.serialize_seq(Some(0))?.end()
        }
    }

    /// Captures the serialized envelope around the part array without buffering any part bodies.
    fn snapshotEnvelope(operation: &SyncOperation, metadata: &Value) -> Result<(Vec<u8>, usize), String> {
        #[derive(Serialize)]
        struct Export<'a> {
            chatRows: CanonicalValue<'a>,
            deletions: CanonicalValue<'a>,
            messageRows: CanonicalValue<'a>,
            partRows: PartsSlot<'a>,
            variantRows: CanonicalValue<'a>,
        }
        let mut bytes = Vec::new();
        let offset = Cell::new(0);
        let start = Cell::new(0);
        let wire = operation.with_payload(Export {
            chatRows: CanonicalValue(&metadata["chatRows"]),
            deletions: CanonicalValue(&metadata["deletions"]),
            messageRows: CanonicalValue(&metadata["messageRows"]),
            partRows: PartsSlot { offset: &offset, start: &start },
            variantRows: CanonicalValue(&metadata["variantRows"]),
        });
        serde_json::to_writer(EnvelopeWriter { bytes: &mut bytes, offset: &offset }, &wire)
            .map_err(|error| error.to_string())?;
        Ok((bytes, start.get()))
    }

    struct EnvelopeWriter<'a> {
        bytes: &'a mut Vec<u8>,
        offset: &'a Cell<usize>,
    }

    impl Write for EnvelopeWriter<'_> {
        /// Tracks the exact byte offset used by the part array serializer.
        fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
            self.bytes.extend_from_slice(bytes);
            self.offset.set(self.bytes.len());
            Ok(bytes.len())
        }

        /// The envelope lives in memory until the part array is streamed.
        fn flush(&mut self) -> io::Result<()> { Ok(()) }
    }

    /// Streams the original array in indexed pages, releasing the database before encoding each page.
    async fn writeParts(store: &SqliteStore, id: &str, writer: &mut impl Write) -> Result<(), String> {
        let mut serializer = serde_json::Serializer::new(writer);
        let mut sequence = serde::Serializer::serialize_seq(&mut serializer, None).map_err(|error| error.to_string())?;
        let mut cursor = None;
        loop {
            let (sql, params) = match cursor.take() {
                None => (format!("{PART_ROWS_SQL} LIMIT 128"), sqliteParams![id]),
                Some((chat, time, variant, position)) => (PART_PAGE_SQL.to_owned(),
                    sqliteParams![id, chat, time, variant, position]),
            };
            let rows = store.queryRows(&sql, params).await.map_err(|error| error.to_string())?;
            let done = rows.len() < 128;
            for row in rows {
                let part = mapMessagePartEntity(&row).map_err(|error| error.to_string())?;
                let value = serde_json::to_value(&part).map_err(|error| error.to_string())?;
                sequence.serialize_element(&CanonicalValue(&value)).map_err(|error| error.to_string())?;
                cursor = Some((part.chatId, part.messageTimestamp, part.variantIndex, part.sequence));
            }
            if done { break; }
        }
        sequence.end().map_err(|error| error.to_string())
    }

    /// Captures a selected snapshot and publishes only the bytes matching its original fingerprint.
    async fn captureOriginal(store: &SqliteStore, transport: &Transport, operation: &SyncOperation,
        fingerprint: &str, metadata: &Value) -> Result<Option<Value>, String> {
        crate::SyncBlobIo::validateContentHash(fingerprint)?;
        let path = format!("{}/blobs/{fingerprint}", transport.root);
        let mut writer = BufWriter::with_capacity(INLINE_LIMIT + 1, SnapshotWriter {
            host: transport.host.as_ref(), path: &path, session: None, hash: Sha256::new(), size: 0,
        });
        let (envelope, start) = snapshotEnvelope(operation, metadata)?;
        writer.write_all(&envelope[..start]).map_err(|error| error.to_string())?;
        writeParts(store, &operation.opId, &mut writer).await?;
        writer.write_all(&envelope[start + b"[]".len()..]).map_err(|error| error.to_string())?;
        if writer.get_ref().session.is_none() && writer.buffer().len() <= INLINE_LIMIT {
            let (_, bytes) = writer.into_parts();
            let bytes = bytes.map_err(|error| error.to_string())?;
            if format!("{:x}", Sha256::digest(&bytes)) != fingerprint { return Ok(None); }
            let original: SyncOperation = serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
            return Ok(Some(original.payload));
        }
        let mut sink = writer.into_inner().map_err(|error| error.to_string())?;
        if format!("{:x}", sink.hash.clone().finalize()) != fingerprint { return Ok(None); }
        let reference = crate::RuntimeFileSyncStore::RuntimeFileSyncReference {
            contentHash: fingerprint.to_owned(), size: sink.size as i64,
        };
        sink.session.take().expect("streamed original").commit().map_err(|error| error.to_string())?;
        Ok(Some(serde_json::json!({"transactionBlob": reference})))
    }

    /// Confirms the exact identity before and after reconstructing its snapshot.
    pub(super) async fn export(store: &SqliteStore, transport: &Transport, mut operation: SyncOperation) -> Result<Option<SyncOperation>, String> {
        let id = &operation.opId;
        let row = store.queryOne("SELECT fingerprint,retired FROM _operit_compacted WHERE id=?1 AND origin=?2 AND sequence=?3",
            sqliteParams![id, operation.originDeviceId, operation.sequence]).await.map_err(|error| error.to_string())?
            .ok_or_else(|| format!("Missing chat snapshot identity: {id}"))?;
        if row.get::<_, i64>(1).map_err(|error| error.to_string())? != 0 { return Ok(None); }
        let fingerprint: String = row.get(0).map_err(|error| error.to_string())?;
        let operationId = id.clone();
        let metadata = store.runTransaction(move |tx| {
            readMetadata(&mut |sql, params| tx.queryRows(sql, params), &operationId)
        }).await.map_err(|error| error.to_string())?;
        let value = serde_json::to_value(metadata).map_err(|error| error.to_string())?;
        let payload = captureOriginal(store, transport, &operation, &fingerprint, &value).await?;
        if retired_original(store, &operation).await? { return Ok(None); }
        operation.payload = payload.ok_or_else(|| format!("Chat snapshot fingerprint mismatch: {id}"))?;
        Ok(Some(operation))
    }

    /// Decodes metadata while staging the body in the same SQL transaction.
    pub(super) fn stage(reader: &mut dyn Read, transaction: &mut SqliteTransaction<'_>, id: &str)
        -> Result<SyncOperation<ChatSyncPayload>, String> {
        let mut decoder = serde_json::Deserializer::from_reader(BufReader::with_capacity(64 * 1024, reader));
        let seed = Snapshot { transaction, id, field: Field::Envelope };
        let metadata = seed.deserialize(&mut decoder).map_err(|error| error.to_string())?;
        decoder.end().map_err(|error| error.to_string())?;
        serde_json::from_value(metadata).map_err(|error| error.to_string())
    }

    enum Field { Envelope, Payload, Parts }
    struct Snapshot<'a, 'db> {
        transaction: &'a mut SqliteTransaction<'db>,
        id: &'a str,
        field: Field,
    }

    impl<'de> DeserializeSeed<'de> for Snapshot<'_, '_> {
        type Value = Value;
        /// Accepts a sequence only at payload.partRows.
        fn deserialize<D: de::Deserializer<'de>>(self, decoder: D) -> Result<Value, D::Error> {
            match self.field {
                Field::Parts => decoder.deserialize_seq(self),
                _ => decoder.deserialize_map(self),
            }
        }
    }

    impl<'de> Visitor<'de> for Snapshot<'_, '_> {
        type Value = Value;
        /// Describes the chat wire format for parse errors.
        fn expecting(&self, formatter: &mut std::fmt::Formatter) -> std::fmt::Result {
            formatter.write_str("a chat snapshot with a partRows array")
        }

        /// Reads envelope and payload fields independently of their order.
        fn visit_map<A: MapAccess<'de>>(self, mut map: A) -> Result<Value, A::Error> {
            let mut fields = serde_json::Map::new();
            while let Some(key) = map.next_key::<String>()? {
                if fields.contains_key(&key) { return Err(de::Error::custom("Duplicate snapshot field")); }
                let field = match (&self.field, key.as_str()) {
                    (Field::Envelope, "payload") => Field::Payload,
                    (Field::Payload, "partRows") => Field::Parts,
                    _ => { fields.insert(key, map.next_value()?); continue; }
                };
                let seed = Snapshot { field, transaction: self.transaction, id: self.id };
                fields.insert(key, map.next_value_seed(seed)?);
            }
            Ok(Value::Object(fields))
        }

        /// Stage each decoded part directly in the enclosing transaction.
        fn visit_seq<A: SeqAccess<'de>>(self, mut parts: A) -> Result<Value, A::Error> {
            while let Some(part) = parts.next_element::<MessagePartEntity>()? {
                insertSyncPart(self.transaction, self.id, &part).map_err(de::Error::custom)?;
            }
            Ok(Value::Array(Vec::new()))
        }
    }
}

/// Reads restore lineage from the existing initializer metadata.
fn restorationIn(tx: &mut SqliteTransaction<'_>) -> Result<Option<crate::Transaction::Revision>, SqliteStoreError> {
    let row = tx.queryOne("SELECT data FROM _operit_initialization_metadata WHERE id=1", vec![])?;
    let Some(row) = row else { return Ok(None); };
    let metadata: serde_json::Value = serde_json::from_str(&row.get::<_, String>(0)?)
        .map_err(|e| SqliteStoreError::Message(e.to_string()))?;
    serde_json::from_value(metadata["restoration"].clone()).map_err(|e| SqliteStoreError::Message(e.to_string()))
}

/// Names a fresh operation origin per restore so rolled-back sequence numbers cannot collide.
fn localOrigin(tx: &mut SqliteTransaction<'_>, device: &str) -> Result<String, SqliteStoreError> {
    Ok(match restorationIn(tx)? {
        Some(restoration) => format!("{device}:restore:{}:{}", restoration.createdAt, restoration.originDeviceId),
        None => device.to_string(),
    })
}

/// Decodes the restore lineage carried by the operation's immutable origin identifier.
fn operationRestoration(origin: &str) -> Result<Option<crate::Transaction::Revision>, SqliteStoreError> {
    let Some((_, lineage)) = origin.split_once(":restore:") else { return Ok(None); };
    let (time, id) = lineage.split_once(':').ok_or_else(|| SqliteStoreError::Message("Invalid restore operation origin".into()))?;
    Ok(Some(crate::Transaction::Revision {
        createdAt: time.parse::<i64>().map_err(|e| SqliteStoreError::Message(e.to_string()))?,
        originDeviceId: id.to_string(), sequence: 1,
    }))
}

/// Reads the ordered deletion effects from the selected SQL operation.
fn readDeletions(
    query: &mut ChatPayloadQuery<'_>,
    opId: &str,
) -> Result<Vec<ChatSyncDeletion>, SqliteStoreError> {
    query(
            r#"
            SELECT tableName, chatId, messageTimestamp, variantIndex
            FROM sync_sql_deletions
            WHERE opId = ?1
            ORDER BY ordinal
            "#,
            sqliteParams![opId],
        )?
        .into_iter()
        .map(|row| {
            Ok(ChatSyncDeletion {
                tableName: row.get(0)?,
                chatId: row.get(1)?,
                messageTimestamp: row.get(2)?,
                variantIndex: row.get(3)?,
            })
        })
        .collect()
}

/// Records only complete message revisions, rejecting malformed writes within their transaction.
fn insertOperation(
    transaction: &mut SqliteTransaction<'_>,
    operation: &SyncOperation,
    payload: ChatSyncPayload,
) -> Result<(), SqliteStoreError> {
    insertHeader(transaction, operation)?;
    finishOperation(transaction, operation, payload, &[])
}

/// Completes streamed and inline revisions inside the same write transaction.
fn finishOperation(transaction: &mut SqliteTransaction<'_>, operation: &SyncOperation,
    payload: ChatSyncPayload, streamed: &[(String, i64, i32)]) -> Result<(), SqliteStoreError> {
    if payload.deletions.iter().any(|row| row.tableName == DELETE_CHAT)
        && operation.semantics != SyncOperationSemantics::Transaction {
        return Err(SqliteStoreError::Message("Chat deletion must be a retained transaction".into()));
    }
    let revisions = payload.partRows.iter()
        .map(|part| (part.chatId.as_str(), part.messageTimestamp, part.variantIndex))
        .chain(streamed.iter().map(|(chat, time, variant)| (chat.as_str(), *time, *variant)))
        .collect::<BTreeSet<_>>();
    let required = payload.messageRows.iter().flat_map(|message| {
        [0, message.selectedVariantIndex].map(|index| (message.chatId.as_str(), message.timestamp, index))
    }).chain(payload.variantRows.iter().map(|variant| {
        (variant.chatId.as_str(), variant.messageTimestamp, variant.variantIndex)
    }));
    for (chatId, timestamp, variantIndex) in required {
        if !revisions.contains(&(chatId, timestamp, variantIndex)) {
            return Err(SqliteStoreError::Message(format!(
                "Missing parts for message {chatId}:{timestamp} variant {variantIndex}"
            )));
        }
    }
    insertDetails(transaction, operation, payload, streamed)
}

/// Reserves the parent before receiving body rows.
fn insertHeader(transaction: &mut SqliteTransaction<'_>, operation: &SyncOperation) -> Result<(), SqliteStoreError> {
    transaction.execute(
        "INSERT INTO sync_sql_operations (opId, originDeviceId, sequence, domain, entityType, entityId,
            operation, semantics, createdAt, schemaVersion) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10)",
        sqliteParams![operation.opId, operation.originDeviceId, operation.sequence, operation.domain,
            operation.entityType, operation.entityId, operation.operation, operation.semantics.storageValue(),
            operation.createdAt, operation.schemaVersion],
    )?;
    Ok(())
}

/// Persists metadata after revision completeness checks.
fn insertDetails(transaction: &mut SqliteTransaction<'_>, operation: &SyncOperation,
    payload: ChatSyncPayload, streamed: &[(String, i64, i32)]) -> Result<(), SqliteStoreError> {
    for chat in &payload.chatRows {
        insertChatSyncRow(transaction, &operation.opId, chat)?;
    }
    for message in &payload.messageRows {
        insertMessageSyncRow(transaction, &operation.opId, message)?;
    }
    // Only locally produced, single-message snapshots are identical to the live rows
    // in this transaction. Received operations may have lost a conflict on this device.
    let localMessage = match payload.messageRows.as_slice() {
        [message] if operation.payload.is_null() && operation.entityType == "message"
            && operation.semantics == SyncOperationSemantics::EntityState => Some((message.chatId.clone(), message.timestamp)),
        _ => None,
    };
    if localMessage.is_none() {
        for part in &payload.partRows { insertSyncPart(transaction, &operation.opId, part)?; }
    }
    for variant in &payload.variantRows {
        insertVariantSyncRow(transaction, &operation.opId, variant)?;
    }
    for (index, deletion) in payload.deletions.iter().enumerate() {
        transaction.execute(
            "INSERT INTO sync_sql_deletions (opId, ordinal, tableName, chatId, messageTimestamp, variantIndex)
             VALUES (?1, ?2, ?3, ?4, ?5, ?6)",
            sqliteParams![operation.opId, index as i32, deletion.tableName, deletion.chatId,
                deletion.messageTimestamp, deletion.variantIndex],
        )?;
    }
    scopes::observe_payload(transaction, operation, &payload)?;
    compactRecord(transaction, operation, payload, streamed, localMessage)
}

pub(crate) async fn prepareChatSchema(store: &SqliteStore) -> Result<(), SqliteStoreError> {
    scopes::prepare(store).await?;
    store.executeBatch(crate::Transaction::compaction::SCHEMA).await
}

/// Replay deletion metadata once, after scope indexing. No historical bodies are needed.
pub(crate) fn compactHistoricalDeletions(tx: &mut SqliteTransaction<'_>) -> Result<(), SqliteStoreError> {
    // Older upgrades may not have built the coverage index yet. Leave the
    // completion marker unset until normal sync initialization has indexed it.
    if tx.queryOne("SELECT 1 FROM sqlite_master WHERE type='table' AND name='_operit_compaction_progress'", vec![])?.is_none()
        || tx.queryOne("SELECT 1 FROM _operit_compaction_progress WHERE version=1
            AND NOT EXISTS (SELECT 1 FROM _operit_compaction_progress WHERE version=2)", vec![])?.is_none()
    {
        return Ok(());
    }
    for row in tx.queryRows("SELECT o.* FROM (SELECT DISTINCT opId FROM sync_sql_deletions) d
        JOIN sync_sql_operations o ON o.opId=d.opId WHERE o.semantics='transaction'
        AND NOT EXISTS(SELECT 1 FROM _operit_compacted WHERE id=o.opId AND retired=1)", vec![])? {
        let operation = mapOperationMetadata(&row)?;
        let deletions = readDeletions(&mut |sql,params|tx.queryRows(sql,params), &operation.opId)?;
        compactDeletions(tx, &operation, &deletions)?;
    }
    tx.execute("INSERT INTO _operit_compaction_progress VALUES(2)",vec![])?;
    Ok(())
}

/// Keeps the deletion available to offline peers while retiring only fully replaced originals.
fn compactDeletions(tx: &mut SqliteTransaction<'_>, operation: &SyncOperation, deletions: &[ChatSyncDeletion]) -> Result<(), SqliteStoreError> {
    let mut keys = scopes::deleted_keys(tx, deletions)?;
    for row in tx.queryRows("SELECT id FROM sync_sql_chat_rows WHERE opId=?1", sqliteParams![operation.opId])? {
        keys.insert(format!("chat:{}", row.get::<_,String>(0)?));
    }
    let revision = crate::Transaction::Revision::fromOperation(operation);
    for id in crate::Transaction::compaction::replace_scopes(tx.raw(), &revision, None, keys)? {
        tx.execute("DELETE FROM sync_sql_operations WHERE opId=?1", sqliteParams![id])?;
    }
    Ok(())
}

/// Preserves the verified wire fingerprint for streamed snapshots.
fn compactRecord(
    transaction: &mut SqliteTransaction<'_>, operation: &SyncOperation, payload: ChatSyncPayload,
    streamed: &[(String, i64, i32)], localMessage: Option<(String, i64)>,
) -> Result<(), SqliteStoreError> {
    let scopes = if payload.deletions.is_empty() {
        scopes::assignments(transaction, operation, &payload, streamed)?
    } else {
        if operation.semantics == SyncOperationSemantics::Transaction {
            compactDeletions(transaction, operation, &payload.deletions)?;
        }
        None
    };
    let normalized;
    let canonical = if operation.payload.get("transactionBlob").is_some() {
        operation
    } else {
        normalized = operation.with_payload(serde_json::to_value(payload.canonical())
            .map_err(|e|SqliteStoreError::Message(e.to_string()))?);
        &normalized
    };
    let retired = crate::Transaction::compaction::record(transaction.raw(), canonical, scopes)?;
    if let Some((chat, timestamp)) = localMessage {
        if !retired.contains(&operation.opId) {
            storeMessageParts(transaction, &operation.opId, &chat, timestamp, &retired)?;
        }
    }
    for id in retired {
        transaction.execute("DELETE FROM sync_sql_operations WHERE opId=?1",vec![SqliteValue::Text(id)])?;
    }
    Ok(())
}

/// Transfer a fully retired snapshot's storage before its parent cascades away. No live
/// operation shares mutable rows, and every exported snapshot remains self-contained.
fn storeMessageParts(
    tx: &mut SqliteTransaction<'_>, opId: &str, chat: &str, timestamp: i64, retired: &[String],
) -> Result<(), SqliteStoreError> {
    let mut reused = false;
    for id in retired {
        if tx.execute("UPDATE sync_sql_part_sets SET opId=?1 WHERE opId=?2 AND chatId=?3 AND messageTimestamp=?4",
            sqliteParams![opId, id, chat, timestamp])? == 1 {
            reused = true;
            break;
        }
    }
    if !reused {
        tx.execute("INSERT INTO sync_sql_part_sets(opId,chatId,messageTimestamp) VALUES(?1,?2,?3)",
            sqliteParams![opId, chat, timestamp])?;
    }
    let setId: i64 = tx.queryOne("SELECT setId FROM sync_sql_part_sets WHERE opId=?1", sqliteParams![opId])?
        .ok_or_else(|| SqliteStoreError::Message(format!("Missing message part set for {opId}")))?.get(0)?;
    if reused {
        tx.execute("DELETE FROM sync_sql_state_parts AS p WHERE setId=?1 AND NOT EXISTS (
            SELECT 1 FROM message_parts WHERE chatId=?2 AND messageTimestamp=?3
                AND variantIndex=p.variantIndex AND sequence=p.sequence)", sqliteParams![setId, chat, timestamp])?;
    }
    tx.execute("INSERT INTO sync_sql_state_parts (setId,variantIndex,sequence,partId,kind,content,toolCallId,
            toolName,attributesJson,argumentsJson,providerDataJson,incomplete)
        SELECT ?1,m.variantIndex,m.sequence,m.partId,m.kind,m.content,m.toolCallId,m.toolName,
            m.attributesJson,m.argumentsJson,m.providerDataJson,m.incomplete
        FROM message_parts m WHERE m.chatId=?2 AND m.messageTimestamp=?3
        ON CONFLICT(setId,variantIndex,sequence) DO UPDATE SET partId=excluded.partId,kind=excluded.kind,
            content=excluded.content,toolCallId=excluded.toolCallId,toolName=excluded.toolName,
            attributesJson=excluded.attributesJson,argumentsJson=excluded.argumentsJson,
            providerDataJson=excluded.providerDataJson,incomplete=excluded.incomplete
        WHERE (partId,kind,content,toolCallId,toolName,attributesJson,argumentsJson,providerDataJson,incomplete)
           IS NOT (excluded.partId,excluded.kind,excluded.content,excluded.toolCallId,excluded.toolName,
                   excluded.attributesJson,excluded.argumentsJson,excluded.providerDataJson,excluded.incomplete)",
        sqliteParams![setId, chat, timestamp])?;
    Ok(())
}

/// Stores a complete chat record in the real sync operation payload table.
fn insertChatSyncRow(
    transaction: &mut SqliteTransaction<'_>,
    opId: &str,
    chat: &ChatEntity,
) -> Result<(), SqliteStoreError> {
    transaction.execute("INSERT INTO sync_sql_chat_rows (opId, id, title, createdAt, updatedAt, inputTokens, outputTokens, currentWindowSize, displayOrder, workspaceId, parentChatId, locked, pinned, pluginExtensions, \"group\") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)", sqliteParams![opId, chat.id, chat.title, chat.createdAt, chat.updatedAt, chat.inputTokens, chat.outputTokens, chat.currentWindowSize, chat.displayOrder, chat.workspaceId, chat.parentChatId, chat.locked, chat.pinned, encodePluginExtensions(&chat.pluginExtensions)?, chat.group])?;
    Ok(())
}

/// Stores a complete message record in the real sync operation payload table.
fn insertMessageSyncRow(
    transaction: &mut SqliteTransaction<'_>,
    opId: &str,
    message: &MessageEntity,
) -> Result<(), SqliteStoreError> {
    transaction.execute("INSERT INTO sync_sql_message_rows (opId, chatId, sender, timestamp, orderIndex, roleName, selectedVariantIndex, provider, modelName, inputTokens, outputTokens, cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt, completedExecutionGeneration, displayMode, isFavorite, pluginExtensions) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)", sqliteParams![opId, message.chatId, message.sender, message.timestamp, message.orderIndex, message.roleName, message.selectedVariantIndex, message.provider, message.modelName, message.inputTokens, message.outputTokens, message.cachedInputTokens, message.sentAt, message.outputDurationMs, message.waitDurationMs, message.completedAt, message.completedExecutionGeneration, message.displayMode, message.isFavorite, encodePluginExtensions(&message.pluginExtensions)?])?;
    Ok(())
}

/// Reuse one outbox statement without SQLite's multi-row statement journal.
fn insertSyncPart(tx: &mut SqliteTransaction<'_>, id: &str, part: &MessagePartEntity) -> Result<(), SqliteStoreError> {
    let mut params = partParams(part)?;
    params.push(SqliteValue::Text(id.into()));
    tx.execute("INSERT INTO sync_sql_message_part_rows (chatId,messageTimestamp,variantIndex,partId,sequence,kind,content,
        toolCallId,toolName,attributesJson,argumentsJson,providerDataJson,incomplete,opId) VALUES (?,?,?,?,?,?,?,?,?,?,?,?,?,?)", params)?;
    Ok(())
}

/// Stores a complete variant record in the real sync operation payload table.
fn insertVariantSyncRow(
    transaction: &mut SqliteTransaction<'_>,
    opId: &str,
    variant: &MessageVariantEntity,
) -> Result<(), SqliteStoreError> {
    transaction.execute("INSERT INTO sync_sql_message_variant_rows (opId, chatId, messageTimestamp, variantIndex, roleName, provider, modelName, inputTokens, outputTokens, cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt, pluginExtensions) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15)", sqliteParams![opId, variant.chatId, variant.messageTimestamp, variant.variantIndex, variant.roleName, variant.provider, variant.modelName, variant.inputTokens, variant.outputTokens, variant.cachedInputTokens, variant.sentAt, variant.outputDurationMs, variant.waitDurationMs, variant.completedAt, encodePluginExtensions(&variant.pluginExtensions)?])?;
    Ok(())
}

fn applyPayload(
    transaction: &mut SqliteTransaction<'_>,
    operation: &SyncOperation,
    payload: &ChatSyncPayload,
    bootstrap: bool,
) -> Result<(), SqliteStoreError> {
    for deletion in &payload.deletions {
        scopes::delete(transaction, operation, deletion, bootstrap)?;
    }
    let mut deleted = BTreeSet::new();
    for chatId in payloadChatIds(payload) {
        if chatDeletedInTransaction(transaction, chatId)? { deleted.insert(chatId.to_owned()); }
    }
    deleted.extend(payload.deletions.iter().filter(|row| row.tableName == DELETE_CHAT).map(|row| row.chatId.clone()));
    for chat in payload.chatRows.iter().filter(|row| !deleted.contains(&row.id)) {
        if bootstrap || scopes::accepts(transaction, operation, DELETE_CHAT, &chat.id, None, None)? {
            upsertChat(transaction, chat)?;
        }
    }
    for message in payload.messageRows.iter().filter(|row| !deleted.contains(&row.chatId)) {
        if bootstrap || scopes::accepts(transaction, operation, DELETE_MESSAGE, &message.chatId, Some(message.timestamp), None)? {
            upsertMessage(transaction, message)?;
        }
    }
    for variant in payload.variantRows.iter().filter(|row| !deleted.contains(&row.chatId)) {
        if bootstrap || scopes::accepts(transaction, operation, DELETE_VARIANT, &variant.chatId, Some(variant.messageTimestamp), Some(variant.variantIndex))? {
            upsertVariant(transaction, variant)?;
        }
    }
    let parts = payload.partRows.iter().filter(|row| !deleted.contains(&row.chatId));
    for ((chat, time, variant), rows) in partGroups(parts) {
        let (kind, index) = if variant == 0 { (DELETE_MESSAGE, None) } else { (DELETE_VARIANT, Some(variant)) };
        if bootstrap || scopes::accepts(transaction, operation, kind, chat, Some(time), index)? {
            MessagePartDao::writeRevision(transaction, chat, time, variant, &rows)?;
        }
    }
    Ok(())
}

/// Enumerates affected conversation lifecycles without decoding unrelated history.
fn payloadChatIds(payload: &ChatSyncPayload) -> BTreeSet<&str> {
    payload.chatRows.iter().map(|row| row.id.as_str())
        .chain(payload.messageRows.iter().map(|row| row.chatId.as_str()))
        .chain(payload.variantRows.iter().map(|row| row.chatId.as_str()))
        .chain(payload.partRows.iter().map(|row| row.chatId.as_str())).collect()
}

/// Returns the root first, then a stable set of descendants. UNION visits each identity once.
fn unlockedChatTree(tx: &mut SqliteTransaction<'_>, root: &str) -> Result<Vec<String>, SqliteStoreError> {
    let rows = tx.queryRows(
        "WITH RECURSIVE subtree(id) AS (
            SELECT id FROM chats WHERE id = ?1
            UNION
            SELECT child.id FROM chats child JOIN subtree ON child.parentChatId = subtree.id
         )
         SELECT chats.id, chats.locked FROM subtree JOIN chats ON chats.id = subtree.id
         ORDER BY chats.id = ?1 DESC, chats.id",
        sqliteParams![root],
    )?;
    if rows.is_empty() && chatDeletedInTransaction(tx, root)? {
        return Ok(vec![root.to_owned()]);
    }
    let mut ids = Vec::with_capacity(rows.len());
    for row in rows {
        if row.get::<_, bool>(1)? { return Ok(Vec::new()); }
        ids.push(row.get(0)?);
    }
    Ok(ids)
}

/// Tests committed deletion facts rather than treating missing rows as deleted conversations.
fn chatDeletedInTransaction(transaction: &mut SqliteTransaction<'_>, chatId: &str) -> Result<bool, SqliteStoreError> {
    Ok(transaction.queryOne(
        "SELECT 1 FROM sync_sql_versions WHERE kind='delete:chats' AND chatId=?1 LIMIT 1",
        sqliteParams![chatId],
    )?.is_some())
}

/// Rejects local recreation of a retired conversation ID within its write transaction.
fn requireLiveChatId(transaction: &mut SqliteTransaction<'_>, chatId: &str) -> Result<(), SqliteStoreError> {
    if chatDeletedInTransaction(transaction, chatId)? {
        return Err(SqliteStoreError::Message(format!("Chat has been deleted: {chatId}")));
    }
    Ok(())
}

fn applyDeletion(
    transaction: &mut SqliteTransaction<'_>,
    deletion: &ChatSyncDeletion,
) -> Result<(), SqliteStoreError> {
    match deletion.tableName.as_str() {
        DELETE_CHAT => {
            transaction.execute(
                "DELETE FROM chats WHERE id = ?1",
                sqliteParams![deletion.chatId],
            )?;
        }
        DELETE_MESSAGE => {
            let timestamp = requiredTimestamp(deletion)?;
            transaction.execute(
                "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp = ?2",
                sqliteParams![deletion.chatId, timestamp],
            )?;
            transaction.execute(
                "DELETE FROM messages WHERE chatId = ?1 AND timestamp = ?2",
                sqliteParams![deletion.chatId, timestamp],
            )?;
        }
        DELETE_MESSAGES_FROM => {
            let timestamp = requiredTimestamp(deletion)?;
            transaction.execute(
                "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp >= ?2",
                sqliteParams![deletion.chatId, timestamp],
            )?;
            transaction.execute(
                "DELETE FROM messages WHERE chatId = ?1 AND timestamp >= ?2",
                sqliteParams![deletion.chatId, timestamp],
            )?;
        }
        DELETE_MESSAGES_FOR_CHAT => {
            transaction.execute(
                "DELETE FROM message_parts WHERE chatId = ?1",
                sqliteParams![deletion.chatId],
            )?;
            transaction.execute(
                "DELETE FROM messages WHERE chatId = ?1",
                sqliteParams![deletion.chatId],
            )?;
        }
        DELETE_VARIANT => {
            let timestamp = requiredTimestamp(deletion)?;
            let variantIndex = requiredVariantIndex(deletion)?;
            transaction.execute(
                "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
                sqliteParams![deletion.chatId, timestamp, variantIndex],
            )?;
            transaction.execute(
                "DELETE FROM message_variants WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
                sqliteParams![deletion.chatId, timestamp, variantIndex],
            )?;
        }
        DELETE_VARIANTS_FROM => {
            let timestamp = requiredTimestamp(deletion)?;
            transaction.execute(
                "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp >= ?2 AND variantIndex > 0",
                sqliteParams![deletion.chatId, timestamp],
            )?;
            transaction.execute(
                "DELETE FROM message_variants WHERE chatId = ?1 AND messageTimestamp >= ?2",
                sqliteParams![deletion.chatId, timestamp],
            )?;
        }
        DELETE_VARIANTS_FOR_MESSAGE => {
            let timestamp = requiredTimestamp(deletion)?;
            transaction.execute(
                "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex > 0",
                sqliteParams![deletion.chatId, timestamp],
            )?;
            transaction.execute(
                "DELETE FROM message_variants WHERE chatId = ?1 AND messageTimestamp = ?2",
                sqliteParams![deletion.chatId, timestamp],
            )?;
        }
        DELETE_VARIANTS_FOR_CHAT => {
            transaction.execute(
                "DELETE FROM message_parts WHERE chatId = ?1 AND variantIndex > 0",
                sqliteParams![deletion.chatId],
            )?;
            transaction.execute(
                "DELETE FROM message_variants WHERE chatId = ?1",
                sqliteParams![deletion.chatId],
            )?;
        }
        other => {
            return Err(SqliteStoreError::Message(format!(
                "unknown sync deletion table: {other}"
            )));
        }
    }
    Ok(())
}

/// Applies a complete authoritative synced chat record including its namespace objects.
fn upsertChat(
    transaction: &mut SqliteTransaction<'_>,
    chat: &ChatEntity,
) -> Result<(), SqliteStoreError> {
    requireLiveChatId(transaction, &chat.id)?;
    transaction.execute("INSERT INTO chats (id, title, createdAt, updatedAt, inputTokens, outputTokens, currentWindowSize, displayOrder, workspaceId, parentChatId, locked, pinned, pluginExtensions, \"group\") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) ON CONFLICT(id) DO UPDATE SET title = excluded.title, createdAt = excluded.createdAt, updatedAt = excluded.updatedAt, inputTokens = excluded.inputTokens, outputTokens = excluded.outputTokens, currentWindowSize = excluded.currentWindowSize, displayOrder = excluded.displayOrder, workspaceId = excluded.workspaceId, parentChatId = excluded.parentChatId, locked = excluded.locked, pinned = excluded.pinned, pluginExtensions = excluded.pluginExtensions, \"group\" = excluded.\"group\"", sqliteParams![chat.id, chat.title, chat.createdAt, chat.updatedAt, chat.inputTokens, chat.outputTokens, chat.currentWindowSize, chat.displayOrder, chat.workspaceId, chat.parentChatId, chat.locked, chat.pinned, encodePluginExtensions(&chat.pluginExtensions)?, chat.group])?;
    Ok(())
}

/// Applies a complete authoritative synced message record including its namespace objects.
fn upsertMessage(
    transaction: &mut SqliteTransaction<'_>,
    message: &MessageEntity,
) -> Result<(), SqliteStoreError> {
    transaction.execute("INSERT INTO messages (chatId, sender, timestamp, orderIndex, roleName, selectedVariantIndex, provider, modelName, inputTokens, outputTokens, cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt, completedExecutionGeneration, displayMode, isFavorite, pluginExtensions) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19) ON CONFLICT(chatId, timestamp) DO UPDATE SET sender = excluded.sender, orderIndex = excluded.orderIndex, roleName = excluded.roleName, selectedVariantIndex = excluded.selectedVariantIndex, provider = excluded.provider, modelName = excluded.modelName, inputTokens = excluded.inputTokens, outputTokens = excluded.outputTokens, cachedInputTokens = excluded.cachedInputTokens, sentAt = excluded.sentAt, outputDurationMs = excluded.outputDurationMs, waitDurationMs = excluded.waitDurationMs, completedAt = excluded.completedAt, completedExecutionGeneration = excluded.completedExecutionGeneration, displayMode = excluded.displayMode, isFavorite = excluded.isFavorite, pluginExtensions = excluded.pluginExtensions", sqliteParams![message.chatId, message.sender, message.timestamp, message.orderIndex, message.roleName, message.selectedVariantIndex, message.provider, message.modelName, message.inputTokens, message.outputTokens, message.cachedInputTokens, message.sentAt, message.outputDurationMs, message.waitDurationMs, message.completedAt, message.completedExecutionGeneration, message.displayMode, message.isFavorite, encodePluginExtensions(&message.pluginExtensions)?])?;
    Ok(())
}

/// Applies a complete authoritative synced variant record including its namespace objects.
fn upsertVariant(
    transaction: &mut SqliteTransaction<'_>,
    variant: &MessageVariantEntity,
) -> Result<(), SqliteStoreError> {
    transaction.execute("INSERT INTO message_variants (chatId, messageTimestamp, variantIndex, roleName, provider, modelName, inputTokens, outputTokens, cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt, pluginExtensions) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14) ON CONFLICT(chatId, messageTimestamp, variantIndex) DO UPDATE SET roleName = excluded.roleName, provider = excluded.provider, modelName = excluded.modelName, inputTokens = excluded.inputTokens, outputTokens = excluded.outputTokens, cachedInputTokens = excluded.cachedInputTokens, sentAt = excluded.sentAt, outputDurationMs = excluded.outputDurationMs, waitDurationMs = excluded.waitDurationMs, completedAt = excluded.completedAt, pluginExtensions = excluded.pluginExtensions", sqliteParams![variant.chatId, variant.messageTimestamp, variant.variantIndex, variant.roleName, variant.provider, variant.modelName, variant.inputTokens, variant.outputTokens, variant.cachedInputTokens, variant.sentAt, variant.outputDurationMs, variant.waitDurationMs, variant.completedAt, encodePluginExtensions(&variant.pluginExtensions)?])?;
    Ok(())
}

/// Group once per revision for both conflict resolution and replacement.
fn partGroups<'a>(parts: impl IntoIterator<Item = &'a MessagePartEntity>)
    -> BTreeMap<(&'a str, i64, i32), Vec<&'a MessagePartEntity>> {
    let mut groups = BTreeMap::new();
    for part in parts {
        groups.entry((part.chatId.as_str(), part.messageTimestamp, part.variantIndex)).or_insert_with(Vec::new).push(part);
    }
    groups
}

/// Replace every revision in a local edit.
fn replacePartRows(tx: &mut SqliteTransaction<'_>, parts: &[MessagePartEntity]) -> Result<(), SqliteStoreError> {
    for ((chat, time, variant), rows) in partGroups(parts) { MessagePartDao::writeRevision(tx, chat, time, variant, &rows)?; }
    Ok(())
}

/// Allocate above every durable identity of this author, even when its clock is stale.
fn nextLocalSequence(
    transaction: &mut SqliteTransaction<'_>,
    origin: &str,
) -> Result<i64, SqliteStoreError> {
    let highest: i64 = transaction.queryOne(
        "SELECT MAX(
            COALESCE((SELECT sequence FROM sync_sql_clocks WHERE originDeviceId=?1), 0),
            COALESCE((SELECT MAX(sequence) FROM sync_sql_operations WHERE originDeviceId=?1), 0),
            COALESCE((SELECT MAX(sequence) FROM _operit_compacted WHERE origin=?1), 0),
            COALESCE((SELECT MAX(last) FROM _operit_initialization_coverage_ranges WHERE origin=?1), 0)
        )",
        sqliteParams![origin],
    )?.ok_or_else(|| SqliteStoreError::Message("Missing SQL sequence high water mark".into()))?.get(0)?;
    highest.checked_add(1).ok_or_else(|| SqliteStoreError::Message("SQL sequence exhausted".into()))
}

/// Advance the observed clock independently of the already inserted operation.
fn observeOperation(
    transaction: &mut SqliteTransaction<'_>,
    operation: &SyncOperation,
) -> Result<(), SqliteStoreError> {
    transaction.execute(
        "INSERT INTO sync_sql_clocks(originDeviceId, sequence) VALUES (?1, ?2)
         ON CONFLICT(originDeviceId) DO UPDATE SET sequence = excluded.sequence
         WHERE excluded.sequence > sync_sql_clocks.sequence",
        sqliteParams![operation.originDeviceId, operation.sequence],
    )?;
    Ok(())
}

fn requiredTimestamp(deletion: &ChatSyncDeletion) -> Result<i64, SqliteStoreError> {
    deletion.messageTimestamp.ok_or_else(|| {
        SqliteStoreError::Message(format!(
            "missing messageTimestamp for {}",
            deletion.tableName
        ))
    })
}

fn requiredVariantIndex(deletion: &ChatSyncDeletion) -> Result<i32, SqliteStoreError> {
    deletion.variantIndex.ok_or_else(|| {
        SqliteStoreError::Message(format!("missing variantIndex for {}", deletion.tableName))
    })
}

fn currentTimeMillis() -> Result<i64, SqlChatSyncStoreError> {
    operit_host_api::TimeUtils::tryCurrentTimeMillis().map_err(SqlChatSyncStoreError::Message)
}

#[cfg(test)]
#[path = "SqlChatSyncStoreTests/mod.rs"]
pub(crate) mod tests;

#[path = "SqlChatExtensionTransactions.rs"]
mod extension_transactions;

#[path = "SqlChatScopeVersions.rs"]
pub(crate) mod scopes;
