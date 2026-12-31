use crate::dao::MessagePartDao::mapMessagePartEntity;
use crate::dao::MessageVariantDao::mapMessageVariantEntity;
use crate::sqliteParams;
use crate::PluginExtensions::{decodePluginExtensions, encodePluginExtensions};
use crate::SqliteStore::{SqliteRow, SqliteRowGet, SqliteStore, SqliteStoreError, SqliteTransaction, SqliteValue};

use operit_model::ChatMessageLocatorPreview::ChatMessageLocatorPreview;
use operit_model::MessageEntity::{ChatMessageCount, MessageEntity};
use operit_model::MessagePartEntity::MessagePartEntity;
use operit_model::MessageVariantEntity::MessageVariantEntity;

/// Restricts the transcript before paging without hydrating inactive revisions.
pub enum TranscriptFilter {
    All,
    Timestamps(Vec<i64>),
    Through(i64),
}

/// Text and attribution of the selected revision, without structured tool payloads.
pub struct MessageTranscriptRow {
    pub sender: String,
    pub timestamp: i64,
    pub variantIndex: i32,
    pub variantCount: i32,
    pub provider: String,
    pub modelName: String,
    pub content: String,
}

/// History pages need only the visible revision's content. Exports and exact reads need all parts.
pub(crate) enum SnapshotParts {
    Selected,
    All,
}

/// Message records and their revisions read from one SQLite snapshot.
pub(crate) struct MessageSnapshot {
    pub messages: Vec<MessageEntity>,
    pub variants: Vec<MessageVariantEntity>,
    pub parts: Vec<MessagePartEntity>,
}

#[derive(Clone)]
pub struct MessageDao {
    store: SqliteStore,
}

impl MessageDao {
    /// Processes the exact persisted message record with explicit storage errors.
    pub fn new(store: SqliteStore) -> Self {
        Self { store }
    }

    /// Reads metadata, variants, and parts under one transaction and connection lock.
    pub(crate) async fn getSnapshot(
        &self,
        chatId: &str,
        sql: &str,
        params: Vec<SqliteValue>,
        parts: SnapshotParts,
    ) -> Result<MessageSnapshot, SqliteStoreError> {
        self.store.transaction(|transaction| {
            Self::getSnapshotInTransaction(transaction, chatId, sql, params, parts)
        }).await
    }

    /// Reads one unfiltered, timestamp-ordered interval of a single chat in this transaction.
    pub(crate) fn getSnapshotInTransaction(
        transaction: &mut SqliteTransaction<'_>,
        chatId: &str,
        sql: &str,
        params: Vec<SqliteValue>,
        parts: SnapshotParts,
    ) -> Result<MessageSnapshot, SqliteStoreError> {
        let messages = transaction.queryRows(sql, params)?
            .iter().map(mapMessageEntity).collect::<Result<Vec<_>, _>>()?;
        let (Some(first), Some(last)) = (messages.first(), messages.last()) else {
            return Ok(MessageSnapshot { messages, variants: Vec::new(), parts: Vec::new() });
        };
        // Snapshot queries select a contiguous page in either timestamp order.
        let lower = first.timestamp.min(last.timestamp);
        let upper = first.timestamp.max(last.timestamp);
        let variants = transaction.queryRows(
            "SELECT * FROM message_variants WHERE chatId = ?1 AND messageTimestamp BETWEEN ?2 AND ?3
             ORDER BY messageTimestamp, variantIndex",
            sqliteParams![chatId, lower, upper],
        )?.iter().map(mapMessageVariantEntity).collect::<Result<_, _>>()?;
        // Sort selected parts after grouping: ORDER BY across this join materializes
        // the full message payloads in a temporary SQLite B-tree.
        let partsSql = match parts {
            SnapshotParts::Selected => "SELECT p.* FROM messages m JOIN message_parts p
               ON p.chatId = m.chatId AND p.messageTimestamp = m.timestamp AND p.variantIndex = m.selectedVariantIndex
             WHERE m.chatId = ?1 AND m.timestamp BETWEEN ?2 AND ?3",
            SnapshotParts::All => "SELECT * FROM message_parts WHERE chatId = ?1 AND messageTimestamp BETWEEN ?2 AND ?3
             ORDER BY messageTimestamp, variantIndex, sequence",
        };
        let parts = transaction.queryRows(partsSql, sqliteParams![chatId, lower, upper])?
            .iter().map(mapMessagePartEntity).collect::<Result<_, _>>()?;
        Ok(MessageSnapshot { messages, variants, parts })
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getTotalMessageCount(&self) -> Result<i32, SqliteStoreError> {
        self.store
            .queryScalar("SELECT COUNT(*) FROM messages", sqliteParams![]).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn countMessagesForChatUpToTimestamp(
        &self,
        chatId: &str,
        upToTimestampInclusive: Option<i64>,
    ) -> Result<i32, SqliteStoreError> {
        self.store.queryScalar(
            "SELECT COUNT(*) FROM messages WHERE chatId = ?1 AND (?2 IS NULL OR timestamp <= ?2)",
            sqliteParams![chatId, upToTimestampInclusive],
        ).await
    }

    /// Counts later messages without materializing their identities or content.
    pub async fn countMessagesAfterTimestamp(&self, chatId: &str, timestamp: i64) -> Result<i32, SqliteStoreError> {
        self.store.queryScalar("SELECT COUNT(*) FROM messages WHERE chatId = ?1 AND timestamp > ?2",
            sqliteParams![chatId, timestamp]).await
    }

    /// Checks continuation ownership using the persisted user-message index.
    pub async fn existsUserMessageAfterTimestamp(&self, chatId: &str, timestamp: i64) -> Result<bool, SqliteStoreError> {
        self.store.queryScalar("SELECT EXISTS(SELECT 1 FROM messages WHERE chatId = ?1 AND sender = 'user' AND timestamp > ?2)",
            sqliteParams![chatId, timestamp]).await
    }

    /// Resolves an exact global index position without hydrating message content.
    pub async fn getMessageIndexPosition(&self, chatId: &str, timestamp: i64) -> Result<Option<i32>, SqliteStoreError> {
        self.store.queryOne(
            "SELECT (SELECT COUNT(*) FROM messages AS earlier WHERE earlier.chatId = messages.chatId AND earlier.timestamp < messages.timestamp) FROM messages WHERE chatId = ?1 AND timestamp = ?2",
            sqliteParams![chatId, timestamp],
        ).await?.map(|row| row.get(0)).transpose()
    }

    /// Reads every matching index entry while returning only metadata and a bounded text preview.
    pub async fn getMessageLocatorIndex(
        &self,
        chatId: &str,
        query: &str,
        previewCharCount: i32,
    ) -> Result<Vec<ChatMessageLocatorPreview>, SqliteStoreError> {
        self.store.queryRows(r#"
            WITH identities AS (
                SELECT timestamp, sender, displayMode, isFavorite, selectedVariantIndex,
                    CASE WHEN selectedVariantIndex = 0 THEN pluginExtensions ELSE (
                        SELECT pluginExtensions FROM message_variants
                        WHERE message_variants.chatId = messages.chatId
                            AND message_variants.messageTimestamp = messages.timestamp
                            AND message_variants.variantIndex = messages.selectedVariantIndex
                    ) END AS identityJson
                FROM messages WHERE chatId = ?1
            ), indexed AS (
                SELECT ROW_NUMBER() OVER (ORDER BY timestamp) - 1 AS messageIndex,
                    timestamp, sender, displayMode, isFavorite, selectedVariantIndex,
                    CASE WHEN sender = 'ai' AND json_type(identityJson, '$."host.chat.identity".title') = 'text'
                        THEN json_extract(identityJson, '$."host.chat.identity".title') ELSE '' END AS displayName,
                    -- NULL selects canonical text. An empty presentation has zero searchable characters.
                    CASE WHEN json_extract(identityJson, '$."host.response.presentation".bubblesOnly') = 1 THEN (
                        SELECT COALESCE(GROUP_CONCAT(body, CHAR(10)), '') FROM (
                            SELECT GROUP_CONCAT(json_extract(part.value, '$.content'), '') AS body
                            FROM json_each(identityJson, '$."host.response.presentation".bubbles') AS bubble,
                                 json_each(bubble.value) AS part
                            WHERE json_extract(part.value, '$.kind') = 'markdown'
                            GROUP BY bubble.key ORDER BY bubble.key
                        )
                    ) END AS bubbleText
                FROM identities
            ), previews AS (
                SELECT messageIndex, timestamp, sender, displayMode, isFavorite,
                    CASE WHEN sender = 'user' AND displayMode = 'HIDDEN_PLACEHOLDER' THEN ''
                         WHEN bubbleText IS NOT NULL THEN bubbleText ELSE (
                    SELECT GROUP_CONCAT(CASE WHEN ?2 = '' THEN SUBSTR(content, 1, ?3) ELSE content END, '') FROM (
                        SELECT content FROM message_parts
                        WHERE message_parts.chatId = ?1
                            AND message_parts.messageTimestamp = indexed.timestamp
                            AND message_parts.variantIndex = indexed.selectedVariantIndex
                            AND message_parts.kind IN ('markdown', 'status')
                        ORDER BY sequence ASC
                    )
                    ) END AS content,
                    CASE WHEN sender = 'user' AND displayMode = 'HIDDEN_PLACEHOLDER' THEN 0
                         WHEN bubbleText IS NOT NULL THEN LENGTH(bubbleText) ELSE (
                        SELECT COALESCE(SUM(LENGTH(content)), 0) FROM message_parts
                        WHERE chatId = ?1 AND messageTimestamp = indexed.timestamp
                            AND variantIndex = indexed.selectedVariantIndex
                            AND kind IN ('markdown', 'status')
                    ) END AS contentLength, displayName
                FROM indexed
            )
            SELECT messageIndex, timestamp, sender,
                CASE WHEN contentLength = 0 THEN ''
                    ELSE SUBSTR(content, MAX(1, INSTR(LOWER(content), LOWER(?2)) - (?3 / 2)), ?3)
                END AS previewContent,
                contentLength, displayMode, isFavorite, displayName
            FROM previews
            WHERE ?2 = '' OR (
                NOT (sender = 'user' AND displayMode = 'HIDDEN_PLACEHOLDER')
                AND INSTR(LOWER(content), LOWER(?2)) > 0
            )
            ORDER BY timestamp ASC
        "#, sqliteParams![chatId, query, previewCharCount]).await?
            .into_iter().map(|row| mapLocatorPreview(&row)).collect()
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getMessagesForChatAsc(
        &self,
        chatId: &str,
        limit: i32,
    ) -> Result<Vec<MessageEntity>, SqliteStoreError> {
        self.selectMessages(
            "SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp ASC LIMIT ?2",
            sqliteParams![chatId, limit],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getMessagesForChatDesc(
        &self,
        chatId: &str,
        limit: i32,
    ) -> Result<Vec<MessageEntity>, SqliteStoreError> {
        self.selectMessages(
            "SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp DESC LIMIT ?2",
            sqliteParams![chatId, limit],
        ).await
    }

    /// Keeps raw page offsets for history browsing and counts only visible rows for context.
    pub(crate) async fn transcriptRange(
        &self, chatId: &str, descending: bool, offset: i32, limit: i32,
        filter: TranscriptFilter,
    ) -> Result<Vec<MessageTranscriptRow>, SqliteStoreError> {
        let mut params = sqliteParams![chatId, limit, offset];
        let predicate = match filter {
            TranscriptFilter::All => "",
            TranscriptFilter::Timestamps(timestamps) => {
                let keys = serde_json::to_string(&timestamps)
                    .map_err(|error| SqliteStoreError::Message(error.to_string()))?;
                params.push(crate::SqliteStore::toSqliteValue(&keys));
                "AND timestamp IN (SELECT value FROM json_each(?4))"
            }
            TranscriptFilter::Through(timestamp) => {
                params.push(crate::SqliteStore::toSqliteValue(&timestamp));
                "AND timestamp <= ?4 AND sender <> 'summary'"
            }
        };
        let direction = if descending { "DESC" } else { "ASC" };
        let sql = format!(r#"
            WITH page AS (
                SELECT chatId, timestamp, sender, selectedVariantIndex, provider, modelName
                FROM messages WHERE chatId = ?1 {predicate}
                ORDER BY timestamp {direction} LIMIT ?2 OFFSET ?3
            )
            SELECT m.sender, m.timestamp, m.selectedVariantIndex,
                1 + (SELECT COUNT(*) FROM message_variants
                     WHERE chatId = m.chatId AND messageTimestamp = m.timestamp) AS variantCount,
                CASE WHEN m.selectedVariantIndex = 0 THEN m.provider ELSE v.provider END AS provider,
                CASE WHEN m.selectedVariantIndex = 0 THEN m.modelName ELSE v.modelName END AS modelName,
                (SELECT COALESCE(GROUP_CONCAT(content, ''), '') FROM (
                    SELECT content FROM message_parts
                    WHERE chatId = m.chatId AND messageTimestamp = m.timestamp
                        AND variantIndex = m.selectedVariantIndex AND kind IN ('markdown', 'status')
                    ORDER BY sequence
                )) AS content, v.variantIndex AS revision
            FROM page m LEFT JOIN message_variants v ON v.chatId = m.chatId
                AND v.messageTimestamp = m.timestamp AND v.variantIndex = m.selectedVariantIndex
            WHERE m.sender <> 'summary' ORDER BY m.timestamp {direction}
        "#);
        self.store.queryRows(&sql, params).await?
            .into_iter().map(|row| {
                let timestamp: i64 = row.get("timestamp")?;
                let variantIndex: i32 = row.get("selectedVariantIndex")?;
                if variantIndex != 0 && row.get::<_, Option<i64>>("revision")?.is_none() {
                    return Err(SqliteStoreError::Message(format!(
                        "Selected variant {variantIndex} does not exist for message {timestamp}"
                    )));
                }
                Ok(MessageTranscriptRow {
                    sender: row.get("sender")?, timestamp, variantIndex,
                    variantCount: row.get("variantCount")?, provider: row.get("provider")?,
                    modelName: row.get("modelName")?, content: row.get("content")?,
                })
            }).collect()
    }

    /// Loads an ascending message range using a zero-based offset and limit.
    pub async fn getMessagesForChatAscRange(
        &self,
        chatId: &str,
        offset: i32,
        limit: i32,
    ) -> Result<Vec<MessageEntity>, SqliteStoreError> {
        self.selectMessages(
            "SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp ASC LIMIT ?3 OFFSET ?2",
            sqliteParams![chatId, offset, limit],
        ).await
    }

    /// Loads a descending message range using a zero-based offset and limit.
    pub async fn getMessagesForChatDescRange(
        &self,
        chatId: &str,
        offset: i32,
        limit: i32,
    ) -> Result<Vec<MessageEntity>, SqliteStoreError> {
        self.selectMessages(
            "SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp DESC LIMIT ?3 OFFSET ?2",
            sqliteParams![chatId, offset, limit],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getMessagesForChatAfterTimestampExclusiveAsc(
        &self,
        chatId: &str,
        afterTimestampExclusive: i64,
        limit: i32,
    ) -> Result<Vec<MessageEntity>, SqliteStoreError> {
        self.selectMessages(
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp > ?2 ORDER BY timestamp ASC LIMIT ?3",
            sqliteParams![chatId, afterTimestampExclusive, limit],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getMessagesForChatBeforeTimestampDesc(
        &self,
        chatId: &str,
        maxTimestamp: i64,
        limit: i32,
    ) -> Result<Vec<MessageEntity>, SqliteStoreError> {
        self.selectMessages(
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp <= ?2 ORDER BY timestamp DESC LIMIT ?3",
            sqliteParams![chatId, maxTimestamp, limit],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getMessagesForChatBeforeTimestampExclusiveDesc(
        &self,
        chatId: &str,
        beforeTimestampExclusive: i64,
        limit: i32,
    ) -> Result<Vec<MessageEntity>, SqliteStoreError> {
        self.selectMessages(
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp < ?2 ORDER BY timestamp DESC LIMIT ?3",
            sqliteParams![chatId, beforeTimestampExclusive, limit],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn existsMessagesBeforeTimestamp(
        &self,
        chatId: &str,
        beforeTimestampExclusive: i64,
    ) -> Result<bool, SqliteStoreError> {
        self.exists(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE chatId = ?1 AND timestamp < ?2 LIMIT 1)",
            sqliteParams![chatId, beforeTimestampExclusive],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn existsMessagesAfterTimestamp(
        &self,
        chatId: &str,
        afterTimestampExclusive: i64,
    ) -> Result<bool, SqliteStoreError> {
        self.exists(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE chatId = ?1 AND timestamp > ?2 LIMIT 1)",
            sqliteParams![chatId, afterTimestampExclusive],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getLatestSummaryTimestamp(&self, chatId: &str) -> Result<Option<i64>, SqliteStoreError> {
        self.optionalTimestamp(
            "SELECT timestamp FROM messages WHERE chatId = ?1 AND sender = 'summary' ORDER BY timestamp DESC LIMIT 1",
            sqliteParams![chatId],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getLatestSummaryTimestampBefore(
        &self,
        chatId: &str,
        beforeTimestampExclusive: i64,
    ) -> Result<Option<i64>, SqliteStoreError> {
        self.optionalTimestamp(
            "SELECT timestamp FROM messages WHERE chatId = ?1 AND sender = 'summary' AND timestamp < ?2 ORDER BY timestamp DESC LIMIT 1",
            sqliteParams![chatId, beforeTimestampExclusive],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getLatestSummaryTimestampUpTo(
        &self,
        chatId: &str,
        upToTimestampInclusive: i64,
    ) -> Result<Option<i64>, SqliteStoreError> {
        self.optionalTimestamp(
            "SELECT timestamp FROM messages WHERE chatId = ?1 AND sender = 'summary' AND timestamp <= ?2 ORDER BY timestamp DESC LIMIT 1",
            sqliteParams![chatId, upToTimestampInclusive],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn existsUserMessage(&self, chatId: &str) -> Result<bool, SqliteStoreError> {
        self.exists(
            "SELECT EXISTS(SELECT 1 FROM messages WHERE chatId = ?1 AND sender = 'user' LIMIT 1)",
            sqliteParams![chatId],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getMaxOrderIndex(&self, chatId: &str) -> Result<Option<i32>, SqliteStoreError> {
        self.store
            .queryOne(
                "SELECT MAX(orderIndex) FROM messages WHERE chatId = ?1",
                sqliteParams![chatId],
            ).await?
            .map(|row| row.get(0))
            .transpose()
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn insertMessage(&self, message: MessageEntity) -> Result<i64, SqliteStoreError> {
        if message.messageId == 0 {
            self.store.transaction(|tx| {
                tx.execute(insertMessageSql(false), insertMessageParams(&message, false)?)?;
                tx.lastInsertRowId()
            }).await
        } else {
            self.store
                .execute(insertMessageSql(true), insertMessageParams(&message, true)?).await?;
            Ok(message.messageId)
        }
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn insertMessages(&self, messages: Vec<MessageEntity>) -> Result<(), SqliteStoreError> {
        self.store.transaction(|transaction| {
            for message in messages {
                if message.messageId == 0 {
                    transaction.execute(
                        insertMessageSql(false),
                        insertMessageParams(&message, false)?,
                    )?;
                } else {
                    transaction
                        .execute(insertMessageSql(true), insertMessageParams(&message, true)?)?;
                }
            }
            Ok(())
        }).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn copyMessagesToChat(
        &self,
        sourceChatId: &str,
        targetChatId: &str,
        upToTimestampInclusive: Option<i64>,
    ) -> Result<(), SqliteStoreError> {
        self.store.execute(
            r#"
                INSERT INTO messages (
                    chatId, sender, timestamp, orderIndex, roleName,
                    selectedVariantIndex, provider, modelName, inputTokens, outputTokens,
                    cachedInputTokens, sentAt, outputDurationMs, waitDurationMs,
                    completedAt, completedExecutionGeneration, displayMode, isFavorite, pluginExtensions
                )
                SELECT
                    ?2, sender, timestamp, orderIndex, roleName,
                    selectedVariantIndex, provider, modelName, inputTokens, outputTokens,
                    cachedInputTokens, sentAt, outputDurationMs, waitDurationMs,
                    completedAt, completedExecutionGeneration, displayMode, isFavorite, pluginExtensions
                FROM messages
                WHERE chatId = ?1 AND (?3 IS NULL OR timestamp <= ?3)
                "#,
            sqliteParams![sourceChatId, targetChatId, upToTimestampInclusive],
        ).await?;
        Ok(())
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn updateMessage(&self, message: MessageEntity) -> Result<(), SqliteStoreError> {
        self.store.execute(
            r#"
                UPDATE messages
                SET chatId = ?2, sender = ?3, timestamp = ?4,
                    orderIndex = ?5, roleName = ?6, selectedVariantIndex = ?7,
                    provider = ?8, modelName = ?9, inputTokens = ?10,
                    outputTokens = ?11, cachedInputTokens = ?12, sentAt = ?13,
                    outputDurationMs = ?14, waitDurationMs = ?15, completedAt = ?16,
                    completedExecutionGeneration = ?17,
                    displayMode = ?18, isFavorite = ?19
                WHERE messageId = ?1
                "#,
            sqliteParams![
                message.messageId,
                message.chatId,
                message.sender,
                message.timestamp,
                message.orderIndex,
                message.roleName,
                message.selectedVariantIndex,
                message.provider,
                message.modelName,
                message.inputTokens,
                message.outputTokens,
                message.cachedInputTokens,
                message.sentAt,
                message.outputDurationMs,
                message.waitDurationMs,
                message.completedAt,
                message.completedExecutionGeneration,
                message.displayMode,
                message.isFavorite,
            ],
        ).await?;
        Ok(())
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn deleteAllMessagesForChat(&self, chatId: &str) -> Result<(), SqliteStoreError> {
        self.store.execute(
            "DELETE FROM messages WHERE chatId = ?1",
            sqliteParams![chatId],
        ).await?;
        Ok(())
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getMessageByTimestamp(
        &self,
        chatId: &str,
        timestamp: i64,
    ) -> Result<Option<MessageEntity>, SqliteStoreError> {
        self.store
            .queryOne(
                r#"
                SELECT * FROM messages
                WHERE chatId = ?1 AND timestamp = ?2
                LIMIT 1
                "#,
                sqliteParams![chatId, timestamp],
            ).await?
            .map(|row| mapMessageEntity(&row))
            .transpose()
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn deleteMessagesFrom(&self, chatId: &str, timestamp: i64) -> Result<(), SqliteStoreError> {
        self.store.execute(
            "DELETE FROM messages WHERE chatId = ?1 AND timestamp >= ?2",
            sqliteParams![chatId, timestamp],
        ).await?;
        Ok(())
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn deleteMessageByTimestamp(
        &self,
        chatId: &str,
        timestamp: i64,
    ) -> Result<(), SqliteStoreError> {
        self.store.execute(
            "DELETE FROM messages WHERE chatId = ?1 AND timestamp = ?2",
            sqliteParams![chatId, timestamp],
        ).await?;
        Ok(())
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn getMessageCountsByChatId(&self) -> Result<Vec<ChatMessageCount>, SqliteStoreError> {
        self.store
            .queryRows(
                "SELECT chatId AS chatId, COUNT(*) AS count FROM messages GROUP BY chatId",
                sqliteParams![],
            ).await?
            .into_iter()
            .map(|row| {
                Ok(ChatMessageCount {
                    chatId: row.get(0)?,
                    count: row.get(1)?,
                })
            })
            .collect()
    }

    /// Counts messages only for an explicitly bounded set of chat identities.
    pub async fn getMessageCountsForChats(
        &self,
        chat_ids: &[String],
    ) -> Result<Vec<ChatMessageCount>, SqliteStoreError> {
        if chat_ids.is_empty() || chat_ids.len() > 200 {
            return Err(SqliteStoreError::Message(
                "Message counts require 1..200 chat identities".into(),
            ));
        }
        let placeholders = vec!["?"; chat_ids.len()].join(",");
        let params = chat_ids.iter().cloned().map(SqliteValue::Text).collect();
        self.store.queryRows(
            &format!("SELECT chatId, COUNT(*) FROM messages WHERE chatId IN ({placeholders}) GROUP BY chatId"),
            params,
        ).await?.into_iter().map(|row| Ok(ChatMessageCount { chatId: row.get(0)?, count: row.get(1)? })).collect()
    }

    /// Sums persisted input and cached input tokens across measured messages in a chat.
    pub async fn getChatCachedTokenTotals(&self, chatId: &str) -> Result<(i64, i64), SqliteStoreError> {
        let row = self.store.queryOne(
            "SELECT COALESCE(SUM(CASE WHEN inputTokens > 0 THEN inputTokens ELSE 0 END), 0), COALESCE(SUM(CASE WHEN inputTokens > 0 AND cachedInputTokens > 0 THEN MIN(cachedInputTokens, inputTokens) ELSE 0 END), 0) FROM messages WHERE chatId = ?1",
            sqliteParams![chatId],
        ).await?;
        match row {
            Some(row) => Ok((row.get(0)?, row.get(1)?)),
            None => Ok((0, 0)),
        }
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn updateSelectedVariantIndex(
        &self,
        chatId: &str,
        timestamp: i64,
        selectedVariantIndex: i32,
    ) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE messages SET selectedVariantIndex = ?3 WHERE chatId = ?1 AND timestamp = ?2",
            sqliteParams![chatId, timestamp, selectedVariantIndex],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn updateMessageFavorite(
        &self,
        chatId: &str,
        timestamp: i64,
        isFavorite: bool,
    ) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE messages SET isFavorite = ?3 WHERE chatId = ?1 AND timestamp = ?2",
            sqliteParams![chatId, timestamp, isFavorite],
        ).await
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn searchChatIdsByContent(&self, query: &str) -> Result<Vec<String>, SqliteStoreError> {
        self.store
            .queryRows(
                r#"
                SELECT DISTINCT messages.chatId
                FROM messages
                INNER JOIN message_parts
                    ON message_parts.chatId = messages.chatId
                    AND message_parts.messageTimestamp = messages.timestamp
                    AND message_parts.variantIndex = messages.selectedVariantIndex
                WHERE message_parts.kind IN ('markdown', 'status')
                    AND message_parts.content LIKE '%' || ?1 || '%' ESCAPE '\\' COLLATE NOCASE
                "#,
                sqliteParams![query],
            ).await?
            .into_iter()
            .map(|row| row.get(0))
            .collect()
    }

    /// Processes the exact persisted message record with explicit storage errors.
    pub async fn renameRoleName(&self, oldName: &str, newName: &str) -> Result<i32, SqliteStoreError> {
        let count = self.store.execute(
            "UPDATE messages SET roleName = ?2 WHERE roleName = ?1",
            sqliteParams![oldName, newName],
        ).await? as i32;
        Ok(count)
    }

    /// Processes the exact persisted message record with explicit storage errors.
    async fn selectMessages(
        &self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<Vec<MessageEntity>, SqliteStoreError> {
        self.store
            .queryRows(sql, params).await?
            .into_iter()
            .map(|row| mapMessageEntity(&row))
            .collect()
    }

    /// Processes the exact persisted message record with explicit storage errors.
    async fn exists(&self, sql: &str, params: Vec<SqliteValue>) -> Result<bool, SqliteStoreError> {
        let value: i32 = self.store.queryScalar(sql, params).await?;
        Ok(value != 0)
    }

    /// Processes the exact persisted message record with explicit storage errors.
    async fn optionalTimestamp(
        &self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<Option<i64>, SqliteStoreError> {
        self.store
            .queryOne(sql, params).await?
            .map(|row| row.get(0))
            .transpose()
    }

    /// Processes the exact persisted message record with explicit storage errors.
    async fn execute(&self, sql: &str, params: Vec<SqliteValue>) -> Result<(), SqliteStoreError> {
        self.store.execute(sql, params).await?;
        Ok(())
    }
}

/// Processes the exact persisted message record with explicit storage errors.
pub(crate) fn mapMessageEntity(row: &SqliteRow) -> Result<MessageEntity, SqliteStoreError> {
    Ok(MessageEntity {
        messageId: row.get("messageId")?,
        chatId: row.get("chatId")?,
        sender: row.get("sender")?,
        timestamp: row.get("timestamp")?,
        orderIndex: row.get("orderIndex")?,
        roleName: row.get("roleName")?,
        selectedVariantIndex: row.get("selectedVariantIndex")?,
        provider: row.get("provider")?,
        modelName: row.get("modelName")?,
        inputTokens: row.get("inputTokens")?,
        outputTokens: row.get("outputTokens")?,
        cachedInputTokens: row.get("cachedInputTokens")?,
        sentAt: row.get("sentAt")?,
        outputDurationMs: row.get("outputDurationMs")?,
        waitDurationMs: row.get("waitDurationMs")?,
        completedAt: row.get("completedAt")?,
        completedExecutionGeneration: row.get("completedExecutionGeneration")?,
        displayMode: row.get("displayMode")?,
        isFavorite: row.get("isFavorite")?,
        pluginExtensions: decodePluginExtensions(&row.get::<_, String>("pluginExtensions")?)?,
    })
}

/// Processes the exact persisted message record with explicit storage errors.
pub(crate) fn insertMessageSql(withMessageId: bool) -> &'static str {
    if withMessageId {
        r#"
        INSERT INTO messages (
            messageId, chatId, sender, timestamp, orderIndex,
            roleName, selectedVariantIndex, provider, modelName, inputTokens,
            outputTokens, cachedInputTokens, sentAt, outputDurationMs,
            waitDurationMs, completedAt, completedExecutionGeneration, displayMode, isFavorite, pluginExtensions
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19, ?20)
        ON CONFLICT(chatId, timestamp) DO UPDATE SET sender = excluded.sender, orderIndex = excluded.orderIndex, roleName = excluded.roleName, selectedVariantIndex = excluded.selectedVariantIndex, provider = excluded.provider, modelName = excluded.modelName, inputTokens = excluded.inputTokens, outputTokens = excluded.outputTokens, cachedInputTokens = excluded.cachedInputTokens, sentAt = excluded.sentAt, outputDurationMs = excluded.outputDurationMs, waitDurationMs = excluded.waitDurationMs, completedAt = excluded.completedAt, completedExecutionGeneration = excluded.completedExecutionGeneration, displayMode = excluded.displayMode, isFavorite = excluded.isFavorite
        "#
    } else {
        r#"
        INSERT INTO messages (
            chatId, sender, timestamp, orderIndex,
            roleName, selectedVariantIndex, provider, modelName, inputTokens,
            outputTokens, cachedInputTokens, sentAt, outputDurationMs,
            waitDurationMs, completedAt, completedExecutionGeneration, displayMode, isFavorite, pluginExtensions
        )
        VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14, ?15, ?16, ?17, ?18, ?19)
        ON CONFLICT(chatId, timestamp) DO UPDATE SET sender = excluded.sender, orderIndex = excluded.orderIndex, roleName = excluded.roleName, selectedVariantIndex = excluded.selectedVariantIndex, provider = excluded.provider, modelName = excluded.modelName, inputTokens = excluded.inputTokens, outputTokens = excluded.outputTokens, cachedInputTokens = excluded.cachedInputTokens, sentAt = excluded.sentAt, outputDurationMs = excluded.outputDurationMs, waitDurationMs = excluded.waitDurationMs, completedAt = excluded.completedAt, completedExecutionGeneration = excluded.completedExecutionGeneration, displayMode = excluded.displayMode, isFavorite = excluded.isFavorite
        "#
    }
}

/// Processes the exact persisted message record with explicit storage errors.
pub(crate) fn insertMessageParams(
    message: &MessageEntity,
    withMessageId: bool,
) -> Result<Vec<SqliteValue>, SqliteStoreError> {
    if withMessageId {
        Ok(sqliteParams![
            message.messageId,
            message.chatId,
            message.sender,
            message.timestamp,
            message.orderIndex,
            message.roleName,
            message.selectedVariantIndex,
            message.provider,
            message.modelName,
            message.inputTokens,
            message.outputTokens,
            message.cachedInputTokens,
            message.sentAt,
            message.outputDurationMs,
            message.waitDurationMs,
            message.completedAt,
            message.completedExecutionGeneration,
            message.displayMode,
            message.isFavorite,
            encodePluginExtensions(&message.pluginExtensions)?,
        ])
    } else {
        Ok(sqliteParams![
            message.chatId,
            message.sender,
            message.timestamp,
            message.orderIndex,
            message.roleName,
            message.selectedVariantIndex,
            message.provider,
            message.modelName,
            message.inputTokens,
            message.outputTokens,
            message.cachedInputTokens,
            message.sentAt,
            message.outputDurationMs,
            message.waitDurationMs,
            message.completedAt,
            message.completedExecutionGeneration,
            message.displayMode,
            message.isFavorite,
            encodePluginExtensions(&message.pluginExtensions)?,
        ])
    }
}

/// Reads the saved author from the same revision as the locator's preview text.
fn mapLocatorPreview(row: &SqliteRow) -> Result<ChatMessageLocatorPreview, SqliteStoreError> {
    let sender: String = row.get(2)?;
    let displayName: String = row.get(7)?;
    Ok(ChatMessageLocatorPreview {
        messageIndex: row.get(0)?,
        timestamp: row.get(1)?,
        sender,
        displayName: displayName.trim().to_string(),
        previewContent: row.get(3)?,
        contentLength: row.get(4)?,
        displayMode: row.get(5)?,
        isFavorite: row.get(6)?,
    })
}
