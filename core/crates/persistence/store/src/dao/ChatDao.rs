use std::collections::HashMap;

use crate::sqliteParams;
use crate::PluginExtensions::{decodePluginExtensions, encodePluginExtensions};
use crate::PreferencesDataStore::StateFlow;
use crate::SqliteStore::{
    toSqliteValue, QueryScope, SqliteRow, SqliteRowGet, SqliteStore, SqliteStoreError, SqliteValue,
};

use operit_model::ChatEntity::ChatEntity;

#[derive(Clone)]
pub struct ChatDao {
    store: SqliteStore,
}

impl ChatDao {
    pub fn new(store: SqliteStore) -> Self {
        Self { store }
    }

    pub async fn getAllChats(&self) -> Result<StateFlow<Vec<ChatEntity>>, SqliteStoreError> {
        self.observeChats(
            "SELECT * FROM chats ORDER BY pinned DESC, displayOrder ASC".to_string(),
            Vec::new(),
        ).await
    }

    pub async fn getTotalChatCount(&self) -> Result<i32, SqliteStoreError> {
        self.store
            .queryScalar("SELECT COUNT(*) FROM chats", sqliteParams![]).await
    }

    pub async fn getAllChatsDirectly(&self) -> Result<Vec<ChatEntity>, SqliteStoreError> {
        self.selectChats(
            "SELECT * FROM chats ORDER BY pinned DESC, displayOrder ASC",
            sqliteParams![],
        ).await
    }

    /// Observes per-conversation message counts, so metadata-only views can
    /// recognize empty conversations without hydrating message rows.
    pub async fn getMessageCountsByChatId(
        &self,
    ) -> Result<StateFlow<HashMap<String, i64>>, SqliteStoreError> {
        self.store.observeQuery(QueryScope::MessageCounts, async move |store| {
            ChatDao::new(store.clone()).getMessageCountsByChatIdDirectly().await
        }).await
    }

    /// Loads per-conversation message counts directly from persistent storage.
    pub async fn getMessageCountsByChatIdDirectly(
        &self,
    ) -> Result<HashMap<String, i64>, SqliteStoreError> {
        self.selectMessageCounts("SELECT chatId, COUNT(*) AS messageCount FROM messages GROUP BY chatId").await
    }

    async fn selectMessageCounts(&self, sql: &str) -> Result<HashMap<String, i64>, SqliteStoreError> {
        let mut messageCounts = HashMap::new();
        for row in self.store.queryRows(sql, sqliteParams![]).await? {
            messageCounts.insert(row.get("chatId")?, row.get("messageCount")?);
        }
        Ok(messageCounts)
    }

    pub async fn getChatById(&self, chatId: &str) -> Result<Option<ChatEntity>, SqliteStoreError> {
        self.store
            .queryOne("SELECT * FROM chats WHERE id = ?1", sqliteParams![chatId]).await?
            .map(|row| mapChatEntity(&row))
            .transpose()
    }

    /// Observe only the binding column, distinguishing a deleted chat from an unbound one.
    pub async fn observeWorkspaceBinding(&self, chatId: String) -> Result<StateFlow<Option<Option<String>>>, SqliteStoreError> {
        self.store.observeQuery(QueryScope::Other, async move |store| {
            store.queryOne("SELECT workspaceId FROM chats WHERE id = ?1", sqliteParams![chatId]).await?
                .map(|row| row.get(0)).transpose()
        }).await
    }

    /// Selects the latest active history by activity, using sidebar order to break ties.
    pub async fn getMostRecentChatId(&self) -> Result<Option<String>, SqliteStoreError> {
        self.store
            .queryOne(
                "SELECT id FROM chats ORDER BY updatedAt DESC, pinned DESC, displayOrder ASC, id ASC LIMIT 1",
                sqliteParams![],
            ).await?
            .map(|row| row.get("id"))
            .transpose()
    }

    /// Selects a bounded set of chat metadata through the primary-key index.
    pub async fn getChatsByIds(&self, ids: &[String]) -> Result<Vec<ChatEntity>, SqliteStoreError> {
        if ids.is_empty() || ids.len() > 200 {
            return Err(SqliteStoreError::Message(
                "Chat ID batch requires 1..200 identities".into(),
            ));
        }
        self.selectChats(
            &format!(
                "SELECT * FROM chats WHERE id IN ({})",
                vec!["?"; ids.len()].join(",")
            ),
            ids.iter().cloned().map(SqliteValue::Text).collect(),
        ).await
    }

    /// Inserts one metadata record with validated plugin-owned namespaces.
    pub async fn insertChat(&self, chat: ChatEntity) -> Result<(), SqliteStoreError> {
        self.store
            .execute(chatInsertSql(), chatInsertParams(&chat)?).await?;
        self.store.notifyInvalidated().await
    }

    pub async fn deleteChat(&self, chatId: &str) -> Result<(), SqliteStoreError> {
        self.execute("DELETE FROM chats WHERE id = ?1", sqliteParams![chatId]).await
    }

    pub async fn updateChatMetadata(
        &self,
        chatId: &str,
        title: String,
        timestamp: i64,
        inputTokens: i64,
        outputTokens: i64,
        currentWindowSize: i64,
    ) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET updatedAt = ?2, title = ?3, inputTokens = ?4, outputTokens = ?5, currentWindowSize = ?6 WHERE id = ?1",
            sqliteParams![chatId, timestamp, title, inputTokens, outputTokens, currentWindowSize],
        ).await
    }

    /// Updates a recalculated context window without replacing concurrent token totals.
    pub async fn updateChatContextWindow(
        &self,
        chatId: &str,
        currentWindowSize: i64,
        timestamp: i64,
    ) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET currentWindowSize = ?2, updatedAt = ?3 WHERE id = ?1",
            sqliteParams![chatId, currentWindowSize, timestamp],
        ).await
    }

    pub async fn updateChatTitle(
        &self,
        chatId: &str,
        title: String,
        timestamp: i64,
    ) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET title = ?2, updatedAt = ?3 WHERE id = ?1",
            sqliteParams![chatId, title, timestamp],
        ).await
    }

    pub async fn updateChatWorkspaceId(
        &self,
        chatId: &str,
        workspaceId: Option<String>,
        timestamp: i64,
    ) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET workspaceId = ?2, updatedAt = ?3 WHERE id = ?1",
            sqliteParams![chatId, workspaceId, timestamp],
        ).await
    }

    pub async fn updateChatTitleAndWorkspaceId(
        &self,
        chatId: &str,
        title: String,
        workspaceId: Option<String>,
        timestamp: i64,
    ) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET title = ?2, workspaceId = ?3, updatedAt = ?4 WHERE id = ?1",
            sqliteParams![chatId, title, workspaceId, timestamp],
        ).await
    }

    pub async fn updateChatLocked(
        &self,
        chatId: &str,
        locked: bool,
        timestamp: i64,
    ) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET locked = ?2, updatedAt = ?3 WHERE id = ?1",
            sqliteParams![chatId, locked, timestamp],
        ).await
    }

    pub async fn updateChatPinned(
        &self,
        chatId: &str,
        pinned: bool,
        timestamp: i64,
    ) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET pinned = ?2, updatedAt = ?3 WHERE id = ?1",
            sqliteParams![chatId, pinned, timestamp],
        ).await
    }

    /// Removes only the parent relationship of an existing conversation.
    pub async fn promoteChatToRoot(&self, chatId: &str, timestamp: i64) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET parentChatId = NULL, updatedAt = ?2 WHERE id = ?1",
            sqliteParams![chatId, timestamp],
        ).await
    }

    /// Promotes an active chat without changing its pin, workspace, or plugin namespaces.
    pub async fn moveChatToFront(&self, chatId: &str, timestamp: i64) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET displayOrder = MIN(-?2, (SELECT MIN(displayOrder) FROM chats) - 1), updatedAt = ?2 WHERE id = ?1",
            sqliteParams![chatId, timestamp],
        ).await
    }

    /// Updates only the ordering of one existing chat record.
    pub async fn updateChatOrder(&self, chatId: &str, displayOrder: i64) -> Result<(), SqliteStoreError> {
        self.execute(
            "UPDATE chats SET displayOrder = ?2 WHERE id = ?1",
            sqliteParams![chatId, displayOrder],
        ).await
    }

    /// Commits the affected sidebar slots together without overwriting concurrent message metadata.
    pub async fn updateChatPlacements(&self, chats: Vec<ChatEntity>) -> Result<(), SqliteStoreError> {
        self.store.transaction(|transaction| {
            for chat in chats {
                transaction.execute(
                    r#"UPDATE chats SET displayOrder = ?2, workspaceId = ?3, parentChatId = ?4, pinned = ?5, "group" = ?6 WHERE id = ?1"#,
                    sqliteParams![chat.id, chat.displayOrder, chat.workspaceId, chat.parentChatId, chat.pinned, chat.group],
                )?;
            }
            Ok(())
        }).await?;
        self.store.notifyInvalidated().await
    }

    /// Updates host-owned metadata without replacing any plugin extension namespace.
    pub async fn updateChats(&self, chats: Vec<ChatEntity>) -> Result<(), SqliteStoreError> {
        self.store.transaction(|transaction| {
            for chat in chats {
                transaction.execute(
                    "UPDATE chats SET title = ?2, createdAt = ?3, updatedAt = ?4, inputTokens = ?5, outputTokens = ?6, currentWindowSize = ?7, displayOrder = ?8, workspaceId = ?9, parentChatId = ?10, locked = ?11, pinned = ?12, \"group\" = ?13 WHERE id = ?1",
                    sqliteParams![chat.id, chat.title, chat.createdAt, chat.updatedAt, chat.inputTokens, chat.outputTokens, chat.currentWindowSize, chat.displayOrder, chat.workspaceId, chat.parentChatId, chat.locked, chat.pinned, chat.group],
                )?;
            }
            Ok(())
        }).await?;
        self.store.notifyInvalidated().await
    }

    pub async fn getBranchesByParentId(
        &self,
        parentChatId: &str,
    ) -> Result<Vec<ChatEntity>, SqliteStoreError> {
        self.selectChatsWithOne(
            "SELECT * FROM chats WHERE parentChatId = ?1 ORDER BY pinned DESC, displayOrder ASC",
            parentChatId,
        ).await
    }

    pub async fn getBranchesByParentIdFlow(
        &self,
        parentChatId: &str,
    ) -> Result<StateFlow<Vec<ChatEntity>>, SqliteStoreError> {
        self.observeChats(
            "SELECT * FROM chats WHERE parentChatId = ?1 ORDER BY pinned DESC, displayOrder ASC"
                .to_string(),
            vec![parentChatId.to_string()],
        ).await
    }

    pub async fn getMainChats(&self) -> Result<Vec<ChatEntity>, SqliteStoreError> {
        self.selectChats(
            "SELECT * FROM chats WHERE parentChatId IS NULL ORDER BY pinned DESC, displayOrder ASC",
            sqliteParams![],
        ).await
    }

    pub async fn getMainChatsFlow(&self) -> Result<StateFlow<Vec<ChatEntity>>, SqliteStoreError> {
        self.observeChats(
            "SELECT * FROM chats WHERE parentChatId IS NULL ORDER BY pinned DESC, displayOrder ASC"
                .to_string(),
            Vec::new(),
        ).await
    }

    async fn execute(&self, sql: &str, params: Vec<SqliteValue>) -> Result<(), SqliteStoreError> {
        self.store.execute(sql, params).await?;
        self.store.notifyInvalidated().await
    }

    async fn execute_count(&self, sql: &str, params: Vec<SqliteValue>) -> Result<i32, SqliteStoreError> {
        let count = self.store.execute(sql, params).await? as i32;
        self.store.notifyInvalidated().await?;
        Ok(count)
    }

    async fn selectChats(
        &self,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> Result<Vec<ChatEntity>, SqliteStoreError> {
        self.store
            .queryRows(sql, params).await?
            .into_iter()
            .map(|row| mapChatEntity(&row))
            .collect()
    }

    async fn selectChatsWithOne(
        &self,
        sql: &str,
        value: &str,
    ) -> Result<Vec<ChatEntity>, SqliteStoreError> {
        self.selectChats(sql, sqliteParams![value]).await
    }

    async fn execute_for_chat_ids(
        &self,
        sqlPrefix: &str,
        chatIds: Vec<String>,
        mut leadingParams: Vec<SqliteValue>,
    ) -> Result<i32, SqliteStoreError> {
        let placeholders = chatIds.iter().map(|_| "?").collect::<Vec<_>>().join(",");
        let sql = format!("{sqlPrefix} ({placeholders})");
        for chatId in &chatIds {
            leadingParams.push(toSqliteValue(chatId));
        }
        let count = self.store.execute(&sql, leadingParams).await? as i32;
        self.store.notifyInvalidated().await?;
        Ok(count)
    }

    async fn observeChats(
        &self,
        sql: String,
        values: Vec<String>,
    ) -> Result<StateFlow<Vec<ChatEntity>>, SqliteStoreError> {
        self.store.observeQuery(QueryScope::Chats, async move |store| ChatDao::new(store.clone()).selectChatsByValues(&sql, &values).await).await
    }

    async fn selectChatsByValues(
        &self,
        sql: &str,
        values: &[String],
    ) -> Result<Vec<ChatEntity>, SqliteStoreError> {
        self.store
            .queryRows(sql, values.iter().map(toSqliteValue).collect::<Vec<_>>()).await?
            .into_iter()
            .map(|row| mapChatEntity(&row))
            .collect()
    }
}

/// Decodes persisted host metadata and validated generic extension objects.
pub fn mapChatEntity(row: &SqliteRow) -> Result<ChatEntity, SqliteStoreError> {
    Ok(ChatEntity {
        id: row.get("id")?,
        title: row.get("title")?,
        group: row.get("group")?,
        pluginExtensions: decodePluginExtensions(&row.get::<_, String>("pluginExtensions")?)?,
        createdAt: row.get("createdAt")?,
        updatedAt: row.get("updatedAt")?,
        inputTokens: row.get("inputTokens")?,
        outputTokens: row.get("outputTokens")?,
        currentWindowSize: row.get("currentWindowSize")?,
        displayOrder: row.get("displayOrder")?,
        workspaceId: row.get("workspaceId")?,
        parentChatId: row.get("parentChatId")?,
        locked: row.get("locked")?,
        pinned: row.get("pinned")?,
    })
}

/// Returns the insert statement shared by the DAO and atomic chat draft commit.
pub(crate) fn chatInsertSql() -> &'static str {
    "INSERT INTO chats (id, title, createdAt, updatedAt, inputTokens, outputTokens, currentWindowSize, displayOrder, workspaceId, parentChatId, locked, pinned, pluginExtensions, \"group\") VALUES (?1, ?2, ?3, ?4, ?5, ?6, ?7, ?8, ?9, ?10, ?11, ?12, ?13, ?14)"
}

/// Serializes a complete chat draft without interpreting extension values.
pub(crate) fn chatInsertParams(chat: &ChatEntity) -> Result<Vec<SqliteValue>, SqliteStoreError> {
    Ok(sqliteParams![
        chat.id,
        chat.title,
        chat.createdAt,
        chat.updatedAt,
        chat.inputTokens,
        chat.outputTokens,
        chat.currentWindowSize,
        chat.displayOrder,
        chat.workspaceId,
        chat.parentChatId,
        chat.locked,
        chat.pinned,
        encodePluginExtensions(&chat.pluginExtensions)?,
        chat.group
    ])
}
