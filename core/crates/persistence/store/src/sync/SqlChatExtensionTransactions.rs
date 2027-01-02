use super::*;
use crate::dao::ChatDao::{chatInsertParams, chatInsertSql, mapChatEntity};
use crate::dao::MessageDao::{insertMessageParams, insertMessageSql, mapMessageEntity};
use crate::dao::MessagePartDao::{mapMessagePartEntity, partParams};
use crate::dao::MessageVariantDao::mapMessageVariantEntity;
use operit_model::ChatHistory::ChatHistory;
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use serde_json::Value;

/// Returns exact row statements for one host-validated extension target.
pub(crate) fn extensionStatements(
    target: &PluginExtensionTarget,
) -> Result<(&'static str, &'static str, Vec<SqliteValue>), SqliteStoreError> {
    target.validate().map_err(SqliteStoreError::Message)?;
    Ok(match target {
        PluginExtensionTarget::Chat { chatId } => (
            "SELECT pluginExtensions FROM chats WHERE id = ?1",
            "UPDATE chats SET pluginExtensions = ?2 WHERE id = ?1",
            sqliteParams![chatId],
        ),
        PluginExtensionTarget::Message { chatId, messageTimestamp, variantIndex: 0 } => (
            "SELECT pluginExtensions FROM messages WHERE chatId = ?1 AND timestamp = ?2",
            "UPDATE messages SET pluginExtensions = ?3 WHERE chatId = ?1 AND timestamp = ?2",
            sqliteParams![chatId, messageTimestamp],
        ),
        PluginExtensionTarget::Message { chatId, messageTimestamp, variantIndex } => (
            "SELECT pluginExtensions FROM message_variants WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
            "UPDATE message_variants SET pluginExtensions = ?4 WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
            sqliteParams![chatId, messageTimestamp, variantIndex],
        ),
    })
}

/// Reads mutated records, representing old empty revisions in the current sync format.
pub(super) fn payloadInTransaction(
    transaction: &mut SqliteTransaction<'_>,
    chatId: &str,
    timestamp: Option<i64>,
) -> Result<ChatSyncPayload, SqliteStoreError> {
    snapshotWithRevision(transaction, chatId, timestamp, Vec::new())
}

/// Reuse the validated revision just written by the caller. Only other revisions need a body read.
pub(super) fn snapshotWithRevision(
    transaction: &mut SqliteTransaction<'_>, chatId: &str, timestamp: Option<i64>,
    partRows: Vec<MessagePartEntity>,
) -> Result<ChatSyncPayload, SqliteStoreError> {
    let (messageFilter, revisionFilter, params) = match timestamp {
        Some(time) => ("AND timestamp = ?2", "AND messageTimestamp = ?2", sqliteParams![chatId, time]),
        None => ("", "", sqliteParams![chatId]),
    };
    transaction.execute(
        &format!("WITH revisions(timestamp, variantIndex) AS (
            SELECT timestamp, 0 FROM messages WHERE chatId = ?1 {messageFilter}
            UNION ALL
            SELECT messageTimestamp, variantIndex FROM message_variants WHERE chatId = ?1 {revisionFilter}
        )
        INSERT INTO message_parts (chatId, messageTimestamp, variantIndex, partId, sequence, kind, content, attributesJson)
        SELECT ?1, revisions.timestamp, revisions.variantIndex, 'part-0', 0, 'markdown', '', '{{}}'
        FROM revisions WHERE NOT EXISTS (
            SELECT 1 FROM message_parts WHERE chatId = ?1 AND messageTimestamp = revisions.timestamp
                AND variantIndex = revisions.variantIndex
        )"),
        params.clone(),
    )?;
    readSnapshot(transaction, chatId, messageFilter, revisionFilter, params, partRows)
}

/// Read persisted rows without creating placeholder parts or changing the database.
pub(super) fn readSnapshot(
    transaction: &mut SqliteTransaction<'_>, chatId: &str, messageFilter: &str, revisionFilter: &str,
    params: Vec<SqliteValue>, mut partRows: Vec<MessagePartEntity>,
) -> Result<ChatSyncPayload, SqliteStoreError> {
    let chat = transaction
        .queryOne("SELECT * FROM chats WHERE id = ?1", sqliteParams![chatId])?
        .ok_or_else(|| SqliteStoreError::Message(format!("Chat does not exist: {chatId}")))?;
    let variantRows = transaction.queryRows(&format!("SELECT * FROM message_variants WHERE chatId = ?1 {revisionFilter} ORDER BY messageTimestamp, variantIndex"),
        params.clone())?.iter().map(mapMessageVariantEntity).collect::<Result<Vec<_>, _>>()?;
    let mut partParams = params.clone();
    let otherRevisions = if let Some(saved) = partRows.first() {
        partParams.push(SqliteValue::Integer(saved.variantIndex.into()));
        "AND variantIndex <> ?3"
    } else { "" };
    let rows = transaction.queryRows(&format!("SELECT * FROM message_parts WHERE chatId = ?1 {revisionFilter} {otherRevisions}
        ORDER BY messageTimestamp, variantIndex, sequence"), partParams)?;
    for row in rows { partRows.push(mapMessagePartEntity(&row)?); }
    Ok(ChatSyncPayload {
        chatRows: vec![mapChatEntity(&chat)?],
        messageRows: transaction.queryRows(&format!("SELECT * FROM messages WHERE chatId = ?1 {messageFilter} ORDER BY orderIndex, timestamp"),
            params)?.iter().map(mapMessageEntity).collect::<Result<_, _>>()?,
        variantRows,
        partRows,
        deletions: Vec::new(),
    })
}

/// Records a sync operation atomically with its authoritative record mutation.
fn recordInTransaction(
    transaction: &mut SqliteTransaction<'_>,
    origin: &str,
    payload: ChatSyncPayload,
    createdAt: i64,
) -> Result<(), SqliteStoreError> {
    let origin = localOrigin(transaction, origin)?;
    let sequence = nextLocalSequence(transaction, &origin)?;
    let chatId = &payload.chatRows[0].id;
    let operation = SyncOperation {
        opId: format!("{origin}:{sequence}"),
        originDeviceId: origin.to_string(),
        sequence,
        domain: CHAT_SYNC_DOMAIN.to_string(),
        entityType: "chat".to_string(),
        entityId: chatId.clone(),
        operation: "upsert".to_string(),
        semantics: SyncOperationSemantics::Transaction,
        payload: serde_json::Value::Null,
        createdAt,
        schemaVersion: CHAT_SYNC_OPERATION_SCHEMA_VERSION,
    };
    insertOperation(transaction, &operation, payload)?;
    observeOperation(transaction, &operation)
}

/// Validates imported namespaces and the ownership and selection of independent revisions.
fn validateImportedMessageRows(
    chat: &ChatEntity,
    messages: &[MessageEntity],
    variants: &[MessageVariantEntity],
) -> Result<(), SqlChatSyncStoreError> {
    for message in messages {
        if message.chatId != chat.id {
            return Err(SqlChatSyncStoreError::Message(
                "Imported message belongs to a different chat".to_string(),
            ));
        }
        crate::PluginExtensions::validatePluginExtensions(&message.pluginExtensions)?;
    }
    for variant in variants {
        if variant.chatId != chat.id
            || variant.variantIndex <= 0
            || !messages
                .iter()
                .any(|message| message.timestamp == variant.messageTimestamp)
        {
            return Err(SqlChatSyncStoreError::Message(
                "Imported variant has an invalid owning message or index".to_string(),
            ));
        }
        crate::PluginExtensions::validatePluginExtensions(&variant.pluginExtensions)?;
    }
    for message in messages {
        if message.selectedVariantIndex < 0
            || (message.selectedVariantIndex > 0
                && !variants.iter().any(|variant| {
                    variant.messageTimestamp == message.timestamp
                        && variant.variantIndex == message.selectedVariantIndex
                }))
        {
            return Err(SqlChatSyncStoreError::Message(
                "Imported selected variant does not exist".to_string(),
            ));
        }
    }
    Ok(())
}

/// Writes complete imported message revisions using the same row statements as sync replay.
fn writeImportedMessageRows(
    transaction: &mut SqliteTransaction<'_>,
    messages: &[MessageEntity],
    variants: &[MessageVariantEntity],
    parts: &[MessagePartEntity],
) -> Result<(), SqliteStoreError> {
    for message in messages {
        upsertMessage(transaction, message)?;
    }
    for variant in variants {
        upsertVariant(transaction, variant)?;
    }
    replacePartRows(transaction, parts)
}

/// Replace the local revision set in the same transaction as the incoming records.
fn replaceImportedChat(transaction: &mut SqliteTransaction<'_>, chat: &ChatEntity) -> Result<(), SqliteStoreError> {
    upsertChat(transaction, chat)?;
    for table in ["message_parts", "message_variants", "messages"] {
        transaction.execute(&format!("DELETE FROM {table} WHERE chatId = ?1"), sqliteParams![chat.id])?;
    }
    Ok(())
}

/// Mirror the replacement once, before replaying the first imported batch.
fn recordImportedReset(payload: &mut ChatSyncPayload, id: &str) {
    for table in [DELETE_MESSAGES_FOR_CHAT, DELETE_VARIANTS_FOR_CHAT] {
        payload.deletions.push(ChatSyncDeletion {
            tableName: table.into(), chatId: id.into(), messageTimestamp: None, variantIndex: None,
        });
    }
}

impl SqlChatSyncStore {
    /// Reads the complete map from one exact persisted row without accepting missing records.
    pub async fn readPluginExtensions(
        &self,
        target: &PluginExtensionTarget,
    ) -> Result<BTreeMap<String, Value>, SqlChatSyncStoreError> {
        let (select, _, params) = extensionStatements(target)?;
        let row = self.store.queryOne(select, params).await?.ok_or_else(|| {
            SqliteStoreError::Message(format!(
                "Plugin extension record does not exist: {target:?}"
            ))
        })?;
        Ok(decodePluginExtensions(&row.get::<_, String>(0)?)?)
    }

    /// Replaces one namespace inside the caller's existing journal transaction.
    pub(crate) fn setExtensionInTransaction(
        transaction: &mut SqliteTransaction<'_>,
        target: &PluginExtensionTarget,
        owner: &str,
        value: Option<Value>,
    ) -> Result<bool, SqliteStoreError> {
        let (select, update, mut params) = extensionStatements(target)?;
        let row = transaction.queryOne(select, params.clone())?.ok_or_else(|| {
            SqliteStoreError::Message(format!("Plugin extension record does not exist: {target:?}"))
        })?;
        let mut extensions = decodePluginExtensions(&row.get::<_, String>(0)?)?;
        if extensions.get(owner) == value.as_ref() {
            return Ok(false);
        }
        match value {
            Some(value) => extensions.insert(owner.to_owned(), value),
            None => extensions.remove(owner),
        };
        params.push(SqliteValue::Text(encodePluginExtensions(&extensions)?));
        if transaction.execute(update, params)? != 1 {
            return Err(SqliteStoreError::Message(
                "Plugin extension update did not affect exactly one record".to_string(),
            ));
        }
        Ok(true)
    }

    /// Mutates exactly one authenticated namespace and records its full persisted state in the same transaction.
    pub async fn mutatePluginExtension(
        &self,
        owner: &str,
        target: &PluginExtensionTarget,
        value: Option<Value>,
    ) -> Result<bool, SqlChatSyncStoreError> {
        if owner.trim().is_empty() {
            return Err(SqlChatSyncStoreError::Message(
                "Plugin extension owner must be nonempty".to_string(),
            ));
        }
        if let Some(value) = &value {
            if !value.is_object() {
                return Err(SqlChatSyncStoreError::Message(
                    "Plugin extension value must be a JSON object".to_string(),
                ));
            }
        }
        let createdAt = currentTimeMillis()?;
        let changed = self.store.withPluginExtensionMutation(target, |transaction| {
            if !Self::setExtensionInTransaction(transaction, target, owner, value)? {
                return Ok(false);
            }
            let payload = match target {
                PluginExtensionTarget::Chat { chatId } => ChatSyncPayload {
                    chatRows: transaction.queryRows("SELECT * FROM chats WHERE id=?1", sqliteParams![chatId])?
                        .iter().map(mapChatEntity).collect::<Result<_, _>>()?,
                    ..Default::default()
                },
                PluginExtensionTarget::Message { chatId, messageTimestamp, .. } =>
                    payloadInTransaction(transaction, chatId, Some(*messageTimestamp))?,
            };
            recordInTransaction(transaction, &self.syncOperationStore.sqlOrigin(), payload, createdAt)?;
            Ok(true)
        }).await?;
        if changed {
            self.store.notifyInvalidated().await?;
            publishSyncMutation();
        }
        Ok(changed)
    }

    /// Commits a validated chat draft, its initial messages or exact branch clone, and sync state atomically.
    pub async fn commitChatDraft(
        &self,
        draft: &ChatHistory,
        source: Option<(&str, Option<i64>)>,
    ) -> Result<(), SqlChatSyncStoreError> {
        let chat = ChatEntity::fromChatHistory(draft);
        let params = chatInsertParams(&chat)?;
        let createdAt = currentTimeMillis()?;
        let chatId = chat.id;
        let messages = draft.messages.clone();
        let source = source.map(|(id, timestamp)| (id.to_owned(), timestamp));
        let originDeviceId = self.syncOperationStore.sqlOrigin();
        self.store.runTransactionWithCommit(move |transaction| {
            requireLiveChatId(transaction, &chatId)?;
            transaction.execute(chatInsertSql(), params)?;
            if let Some((sourceChatId, throughTimestamp)) = source {
                if transaction.queryOne("SELECT id FROM chats WHERE id = ?1", sqliteParams![sourceChatId])?.is_none() {
                    return Err(SqliteStoreError::Message(format!("Branch source chat does not exist: {sourceChatId}")));
                }
                if let Some(timestamp) = throughTimestamp {
                    if transaction.queryOne("SELECT timestamp FROM messages WHERE chatId = ?1 AND timestamp = ?2", sqliteParams![sourceChatId, timestamp])?.is_none() {
                        return Err(SqliteStoreError::Message(format!("Branch source message does not exist: {sourceChatId}:{timestamp}")));
                    }
                }
                transaction.execute("INSERT INTO messages (chatId, sender, timestamp, orderIndex, roleName, selectedVariantIndex, provider, modelName, inputTokens, outputTokens, cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt, completedExecutionGeneration, displayMode, isFavorite, pluginExtensions) SELECT ?2, sender, timestamp, orderIndex, roleName, selectedVariantIndex, provider, modelName, inputTokens, outputTokens, cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt, completedExecutionGeneration, displayMode, isFavorite, pluginExtensions FROM messages WHERE chatId = ?1 AND (?3 IS NULL OR timestamp <= ?3)", sqliteParams![sourceChatId, chatId, throughTimestamp])?;
                transaction.execute("INSERT INTO message_variants (chatId, messageTimestamp, variantIndex, roleName, provider, modelName, inputTokens, outputTokens, cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt, pluginExtensions) SELECT ?2, messageTimestamp, variantIndex, roleName, provider, modelName, inputTokens, outputTokens, cachedInputTokens, sentAt, outputDurationMs, waitDurationMs, completedAt, pluginExtensions FROM message_variants WHERE chatId = ?1 AND (?3 IS NULL OR messageTimestamp <= ?3)", sqliteParams![sourceChatId, chatId, throughTimestamp])?;
                transaction.execute("INSERT INTO message_parts (chatId, messageTimestamp, variantIndex, partId, sequence, kind, content, toolCallId, toolName, attributesJson, argumentsJson, providerDataJson, incomplete) SELECT ?2, messageTimestamp, variantIndex, partId, sequence, kind, content, toolCallId, toolName, attributesJson, argumentsJson, providerDataJson, incomplete FROM message_parts WHERE chatId = ?1 AND (?3 IS NULL OR messageTimestamp <= ?3)", sqliteParams![sourceChatId, chatId, throughTimestamp])?;
            }
            for (index, mut message) in messages.into_iter().enumerate() {
                if message.selectedVariantIndex != 0 {
                    return Err(SqliteStoreError::Message("Initial draft messages must be explicit base revisions".to_string()));
                }
                let parts = std::mem::take(&mut message.parts);
                let entity = MessageEntity::fromChatMessage(chatId.clone(), message, index as i32, 0);
                transaction.execute(insertMessageSql(false), insertMessageParams(&entity, false)?)?;
                for part in parts {
                    let part = MessagePartEntity::fromMessagePart(chatId.clone(), entity.timestamp, 0, part);
                    transaction.execute("INSERT INTO message_parts (chatId, messageTimestamp, variantIndex, partId, sequence, kind, content, toolCallId, toolName, attributesJson, argumentsJson, providerDataJson, incomplete) VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13)", partParams(&part)?)?;
                }
            }
            let payload = payloadInTransaction(transaction, &chatId, None)?;
            recordInTransaction(transaction, &originDeviceId, payload, createdAt)?;
            Ok(((), true))
        }, Self::notifySyncMutation).await?;
        Ok(())
    }

    /// Commit all batches atomically. Only the first replacement operation clears old revisions.
    pub(crate) async fn commitImportedChatMessageBatches(
        &self,
        chat: &ChatEntity,
        replace: bool,
        write: impl FnOnce(
            &mut dyn FnMut(ChatSyncPayload) -> Result<(), SqliteStoreError>,
        ) -> Result<(), SqliteStoreError>,
    ) -> Result<bool, SqlChatSyncStoreError> {
        crate::PluginExtensions::validatePluginExtensions(&chat.pluginExtensions)?;
        let createdAt = currentTimeMillis()?;
        let created = self.store.transaction(|transaction| {
            let created = !replace || transaction.queryOne("SELECT 1 FROM chats WHERE id=?1", sqliteParams![chat.id])?.is_none();
            if replace {
                replaceImportedChat(transaction, chat)?;
            } else {
                requireLiveChatId(transaction, &chat.id)?;
                transaction.execute(chatInsertSql(), chatInsertParams(chat)?)?;
            }
            let mut reset = replace;
            write(&mut |mut payload| {
                if reset {
                    recordImportedReset(&mut payload, &chat.id);
                    reset = false;
                }
                validateImportedMessageRows(chat, &payload.messageRows, &payload.variantRows)
                    .map_err(|error| SqliteStoreError::Message(error.to_string()))?;
                writeImportedMessageRows(
                    transaction, &payload.messageRows, &payload.variantRows, &payload.partRows,
                )?;
                // Each batch can replay independently even when its peers arrive out of order.
                payload.chatRows.push(chat.clone());
                recordInTransaction(transaction, &self.syncOperationStore.sqlOrigin(), payload, createdAt)
            })?;
            Ok(created)
        }).await?;
        publishSyncMutation();
        Ok(created)
    }

    /// Imports complete chat and independent revision records in one transaction without a metadata side table.
    pub async fn commitImportedChatRecords(
        &self,
        chat: ChatEntity,
        messages: Vec<MessageEntity>,
        variants: Vec<MessageVariantEntity>,
        parts: Vec<MessagePartEntity>,
    ) -> Result<(), SqlChatSyncStoreError> {
        crate::PluginExtensions::validatePluginExtensions(&chat.pluginExtensions)?;
        validateImportedMessageRows(&chat, &messages, &variants)?;
        let createdAt = currentTimeMillis()?;
        let originDeviceId = self.syncOperationStore.sqlOrigin();
        self.store.runTransactionWithCommit(move |transaction| {
            replaceImportedChat(transaction, &chat)?;
            writeImportedMessageRows(transaction, &messages, &variants, &parts)?;
            let mut payload = payloadInTransaction(transaction, &chat.id, None)?;
            recordImportedReset(&mut payload, &chat.id);
            recordInTransaction(transaction, &originDeviceId, payload, createdAt)?;
            Ok(((), true))
        }, Self::notifySyncMutation).await?;
        Ok(())
    }
}
