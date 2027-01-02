use crate::sqliteParams;
use crate::SqliteStore::{toSqliteValue, SqliteRow, SqliteRowGet, SqliteStore, SqliteStoreError, SqliteTransaction};

use operit_model::MessagePart::MessagePartKind;
use operit_model::MessagePartEntity::MessagePartEntity;

const SELECT_PART_COLUMNS: &str = r#"
    SELECT chatId, messageTimestamp, variantIndex, partId, sequence, kind, content,
        toolCallId, toolName, attributesJson, argumentsJson, providerDataJson, incomplete
    FROM message_parts
"#;

/// Provides persistence operations for ordered structured message parts.
#[derive(Clone)]
pub struct MessagePartDao {
    store: SqliteStore,
}

impl MessagePartDao {
    /// Creates a part DAO bound to one SQLite store.
    pub fn new(store: SqliteStore) -> Self {
        Self { store }
    }

    /// Loads all parts for one message revision in display order.
    pub async fn getPartsForMessage(
        &self,
        chatId: &str,
        messageTimestamp: i64,
        variantIndex: i32,
    ) -> Result<Vec<MessagePartEntity>, SqliteStoreError> {
        self.selectParts(
            &format!(
                "{SELECT_PART_COLUMNS}
                WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3
                ORDER BY sequence ASC"
            ),
            sqliteParams![chatId, messageTimestamp, variantIndex],
        ).await
    }

    /// Loads all parts for an explicitly requested full-chat snapshot.
    pub async fn getPartsForChat(
        &self,
        chatId: &str,
    ) -> Result<Vec<MessagePartEntity>, SqliteStoreError> {
        self.selectParts(
            &format!(
                "{SELECT_PART_COLUMNS}
                WHERE chatId = ?1
                ORDER BY messageTimestamp ASC, variantIndex ASC, sequence ASC"
            ),
            sqliteParams![chatId],
        ).await
    }

    /// Loads all revisions' parts for the supplied message timestamps in display order.
    pub async fn getPartsForMessages(
        &self,
        chatId: &str,
        messageTimestamps: Vec<i64>,
    ) -> Result<Vec<MessagePartEntity>, SqliteStoreError> {
        let placeholders = messageTimestamps
            .iter()
            .map(|_| "?")
            .collect::<Vec<_>>()
            .join(",");
        let sql = format!(
            "{SELECT_PART_COLUMNS}
            WHERE chatId = ? AND messageTimestamp IN ({placeholders})
            ORDER BY messageTimestamp ASC, variantIndex ASC, sequence ASC"
        );
        let mut params = sqliteParams![chatId];
        for timestamp in &messageTimestamps {
            params.push(toSqliteValue(timestamp));
        }
        self.selectParts(&sql, params).await
    }

    /// Replaces the complete ordered part set for one message revision atomically.
    pub async fn replaceParts(
        &self,
        chatId: &str,
        messageTimestamp: i64,
        variantIndex: i32,
        parts: Vec<MessagePartEntity>,
    ) -> Result<(), SqliteStoreError> {
        self.store.transaction(|transaction| {
            Self::replacePartsInTransaction(
                transaction,
                chatId,
                messageTimestamp,
                variantIndex,
                &parts,
            )
        }).await
    }

    /// Replaces parts inside the transaction that also writes the owning message revision.
    pub(crate) fn replacePartsInTransaction(
        transaction: &mut SqliteTransaction<'_>,
        chatId: &str,
        messageTimestamp: i64,
        variantIndex: i32,
        parts: &[MessagePartEntity],
    ) -> Result<(), SqliteStoreError> {
        Self::writeRevision(transaction, chatId, messageTimestamp, variantIndex, &parts.iter().collect::<Vec<_>>())
    }

    /// Reconcile one revision by identity, freeing moved sequence slots before inserting their new owners.
    pub(crate) fn writeRevision(
        transaction: &mut SqliteTransaction<'_>, chatId: &str, messageTimestamp: i64,
        variantIndex: i32, parts: &[&MessagePartEntity],
    ) -> Result<(), SqliteStoreError> {
        if parts.is_empty() {
            return Err(SqliteStoreError::Message(format!(
                "Message {chatId}:{messageTimestamp} revision {variantIndex} requires at least one part"
            )));
        }
        let mut pending = std::collections::HashMap::with_capacity(parts.len());
        for &part in parts {
            if part.chatId != chatId || part.messageTimestamp != messageTimestamp || part.variantIndex != variantIndex
                || pending.insert(part.partId.as_str(), part).is_some()
            {
                return Err(SqliteStoreError::Message(format!("Invalid or duplicate part {} in {chatId}:{messageTimestamp}:{variantIndex}", part.partId)));
            }
        }
        let rows = transaction.queryRows(
            &format!("{SELECT_PART_COLUMNS} WHERE chatId=?1 AND messageTimestamp=?2 AND variantIndex=?3"),
            sqliteParams![chatId, messageTimestamp, variantIndex],
        )?;
        for row in &rows {
            let old = mapMessagePartEntity(row)?;
            if let Some(&part) = pending.get(old.partId.as_str()).filter(|part| part.sequence == old.sequence) {
                pending.remove(old.partId.as_str());
                if part != &old {
                    transaction.execute(
                        "UPDATE message_parts SET kind=?6,content=?7,toolCallId=?8,toolName=?9,attributesJson=?10,
                            argumentsJson=?11,providerDataJson=?12,incomplete=?13
                         WHERE chatId=?1 AND messageTimestamp=?2 AND variantIndex=?3 AND partId=?4 AND sequence=?5",
                        partParams(part)?,
                    )?;
                }
            } else {
                transaction.execute(
                    "DELETE FROM message_parts WHERE chatId=?1 AND messageTimestamp=?2 AND variantIndex=?3 AND partId=?4",
                    sqliteParams![chatId, messageTimestamp, variantIndex, old.partId],
                )?;
            }
        }
        let inserts = parts.iter().filter(|part| pending.contains_key(part.partId.as_str())).collect::<Vec<_>>();
        for batch in inserts.chunks(64) {
            let mut params = Vec::with_capacity(batch.len() * 13);
            for part in batch { params.extend(partParams(part)?); }
            let values = vec!["(?,?,?,?,?,?,?,?,?,?,?,?,?)"; batch.len()].join(",");
            transaction.execute(&format!("INSERT INTO message_parts (chatId,messageTimestamp,variantIndex,partId,sequence,kind,content,
                toolCallId,toolName,attributesJson,argumentsJson,providerDataJson,incomplete) VALUES {values}"), params)?;
        }
        Ok(())
    }

    /// Read only the first saved file context without hydrating any message bodies.
    pub(crate) async fn fileContext(
        &self, chatId: &str, timestamp: i64, variant: i32,
    ) -> Result<Option<(String, Option<String>)>, SqliteStoreError> {
        self.store.queryOne(
            "SELECT json_extract(attributesJson, '$.file_base_path'), json_extract(attributesJson, '$.file_node_id')
             FROM message_parts WHERE chatId=?1 AND messageTimestamp=?2 AND variantIndex=?3
               AND json_extract(attributesJson, '$.file_base_path') IS NOT NULL ORDER BY sequence LIMIT 1",
            sqliteParams![chatId, timestamp, variant],
        ).await?.map(|row| Ok((row.get(0)?, row.get(1)?))).transpose()
    }

    /// Copies all selected revision parts into a different chat identifier.
    pub async fn copyPartsToChat(
        &self,
        sourceChatId: &str,
        targetChatId: &str,
        upToTimestampInclusive: Option<i64>,
    ) -> Result<(), SqliteStoreError> {
        self.store.execute(
            r#"
            INSERT INTO message_parts (
                chatId, messageTimestamp, variantIndex, partId, sequence, kind, content,
                toolCallId, toolName, attributesJson, argumentsJson, providerDataJson, incomplete
            )
            SELECT
                ?2, messageTimestamp, variantIndex, partId, sequence, kind, content,
                toolCallId, toolName, attributesJson, argumentsJson, providerDataJson, incomplete
            FROM message_parts
            WHERE chatId = ?1 AND (?3 IS NULL OR messageTimestamp <= ?3)
            "#,
            sqliteParams![sourceChatId, targetChatId, upToTimestampInclusive],
        ).await?;
        Ok(())
    }

    /// Deletes all parts belonging to one message revision.
    pub async fn deletePartsForMessage(
        &self,
        chatId: &str,
        messageTimestamp: i64,
        variantIndex: i32,
    ) -> Result<(), SqliteStoreError> {
        self.store.execute(
            "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
            sqliteParams![chatId, messageTimestamp, variantIndex],
        ).await?;
        Ok(())
    }

    /// Deletes all parts belonging to all revisions of one message.
    pub async fn deletePartsForMessageTimestamp(
        &self,
        chatId: &str,
        messageTimestamp: i64,
    ) -> Result<(), SqliteStoreError> {
        self.store.execute(
            "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp = ?2",
            sqliteParams![chatId, messageTimestamp],
        ).await?;
        Ok(())
    }

    /// Deletes parts from one timestamp through the end of a chat.
    pub async fn deletePartsFrom(
        &self,
        chatId: &str,
        messageTimestamp: i64,
    ) -> Result<(), SqliteStoreError> {
        self.store.execute(
            "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp >= ?2",
            sqliteParams![chatId, messageTimestamp],
        ).await?;
        Ok(())
    }

    /// Deletes every structured part associated with a chat.
    pub async fn deleteAllPartsForChat(&self, chatId: &str) -> Result<(), SqliteStoreError> {
        self.store.execute(
            "DELETE FROM message_parts WHERE chatId = ?1",
            sqliteParams![chatId],
        ).await?;
        Ok(())
    }

    /// Loads part rows with the caller's ordering and filtering statement.
    async fn selectParts(
        &self,
        sql: &str,
        params: Vec<operit_host_api::SqliteValue>,
    ) -> Result<Vec<MessagePartEntity>, SqliteStoreError> {
        self.store
            .queryRows(sql, params).await?
            .into_iter()
            .map(|row| mapMessagePartEntity(&row))
            .collect()
    }
}

/// Converts one SQLite row into a typed message part entity.
pub(crate) fn mapMessagePartEntity(row: &SqliteRow) -> Result<MessagePartEntity, SqliteStoreError> {
    let attributesJson: String = row.get("attributesJson")?;
    let kind: String = row.get("kind")?;
    Ok(MessagePartEntity {
        chatId: row.get("chatId")?,
        messageTimestamp: row.get("messageTimestamp")?,
        variantIndex: row.get("variantIndex")?,
        partId: row.get("partId")?,
        sequence: row.get("sequence")?,
        kind: partKindFromLabel(&kind)?,
        content: row.get("content")?,
        toolCallId: row.get("toolCallId")?,
        toolName: row.get("toolName")?,
        arguments: row.get::<_, Option<String>>("argumentsJson")?.map(|json| serde_json::from_str(&json)).transpose().map_err(|error| SqliteStoreError::Message(error.to_string()))?,
        providerData: serde_json::from_str(&row.get::<_, String>("providerDataJson")?).map_err(|error| SqliteStoreError::Message(error.to_string()))?,
        incomplete: row.get::<_, i64>("incomplete")? != 0,
        attributes: serde_json::from_str(&attributesJson).map_err(|error| {
            SqliteStoreError::Message(format!("invalid message-part attributes JSON: {error}"))
        })?,
    })
}

/// Serializes a message part entity for one INSERT statement.
pub(crate) fn partParams(
    part: &MessagePartEntity,
) -> Result<Vec<operit_host_api::SqliteValue>, SqliteStoreError> {
    let attributesJson = serde_json::to_string(&part.attributes).map_err(|error| {
        SqliteStoreError::Message(format!("message-part attributes cannot serialize: {error}"))
    })?;
    Ok(sqliteParams![
        part.chatId,
        part.messageTimestamp,
        part.variantIndex,
        part.partId,
        part.sequence,
        partKindLabel(&part.kind),
        part.content,
        part.toolCallId,
        part.toolName,
        attributesJson,
        part.arguments.as_ref().map(serde_json::to_string).transpose().map_err(|error| SqliteStoreError::Message(error.to_string()))?,
        serde_json::to_string(&part.providerData).map_err(|error| SqliteStoreError::Message(error.to_string()))?,
        part.incomplete,
    ])
}

/// Converts a message-part kind into its database label.
fn partKindLabel(kind: &MessagePartKind) -> &'static str {
    match kind {
        MessagePartKind::Markdown => "markdown",
        MessagePartKind::Thinking => "thinking",
        MessagePartKind::ToolCall => "tool_call",
        MessagePartKind::ToolResult => "tool_result",
        MessagePartKind::Status => "status",
    }
}

/// Converts a database label into a message-part kind.
fn partKindFromLabel(value: &str) -> Result<MessagePartKind, SqliteStoreError> {
    match value {
        "markdown" => Ok(MessagePartKind::Markdown),
        "thinking" => Ok(MessagePartKind::Thinking),
        "tool_call" => Ok(MessagePartKind::ToolCall),
        "tool_result" => Ok(MessagePartKind::ToolResult),
        "status" => Ok(MessagePartKind::Status),
        _ => Err(SqliteStoreError::Message(format!(
            "unknown message-part kind: {value}"
        ))),
    }
}
