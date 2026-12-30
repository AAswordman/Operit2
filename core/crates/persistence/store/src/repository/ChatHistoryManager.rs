use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Mutex, Weak};

use arc_swap::ArcSwapOption;

use crate::CoreNodeBindingStore::CoreNodeBindingStore;
use crate::PreferencesDataStore::{
    combine3, stringPreferencesKey, CoroutineScope, CoreNodeStateStore, PreferencesDataStoreError,
    PreferencesKey, SharingStarted, StateFlow,
};
use operit_host_api::RuntimeStorageHost;
use crate::RuntimeStorePaths::RuntimeStorePaths;
use thiserror::Error;
use uuid::Uuid;

use crate::dao::ChatDao::ChatDao;
use crate::dao::MessageDao::{insertMessageParams, insertMessageSql, mapMessageEntity, MessageDao, MessageSnapshot};
use crate::dao::MessagePartDao::MessagePartDao;
use crate::dao::MessageVariantDao::{insertVariantParams, insertVariantSql, MessageVariantDao};
use crate::db::AppDatabase::{AppDatabase, AppDatabaseError};
use crate::repository::WorkspacePreferenceStore::WorkspacePreferenceStore;
use crate::sqliteParams;
use crate::sync::SqlChatSyncStore::{ChatSyncPayload, SqlChatSyncStore, SqlChatSyncStoreError};
use crate::SqliteStore::{SqliteRowGet, SqliteStore, SqliteStoreError, SqliteValue};
use operit_model::ChatEntity::ChatEntity;
use operit_model::ChatHistory::ChatHistory;
use operit_model::ChatMessage::ChatMessage;
use operit_model::ChatMessageLocatorPreview::ChatMessageLocatorPreview;
use operit_model::ChatMessagePresentation::PRESENTATION_EXTENSION;
use operit_model::MessageEntity::MessageEntity;
use operit_model::MessagePart::MessagePart;
use operit_model::MessagePartEntity::MessagePartEntity;
use operit_model::MessageVariantEntity::MessageVariantEntity;
use operit_model::OperitChatArchive::{
    OperitArchivedChat, OperitArchivedMessage, OperitArchivedMessageVariant, OperitChatArchive,
    ARCHIVE_TYPE, CURRENT_FORMAT_VERSION,
};
use operit_model::PluginExtensionTarget::PluginExtensionTarget;
use operit_model::Workspace::{Workspace, WorkspaceFolder};
use serde::{Deserialize, Serialize};

/// Reserved conversation identity within an identity's synchronized chat store.
pub const MOSS_CHAT_ID: &str = "moss-main";
pub const MOSS_PROMPT_ROWS: i32 = 96;
#[path = "MossRecallIndex.rs"]
mod moss_recall;
const LOCATOR_PREVIEW_CHAR_COUNT: i32 = 48;
const CHAT_ARCHIVE_BATCH_SIZE: i32 = 64;

// CROSS JOIN keeps the single summary lookup outside the ordered message scan.
const MESSAGES_AFTER_SUMMARY_IN_RANGE_SQL: &str = r#"
            WITH latest AS (
                SELECT MAX(timestamp) AS timestamp FROM messages
                WHERE chatId = ?1 AND sender = 'summary'
                    AND (?2 IS NULL OR timestamp < ?2)
                    AND (?2 IS NOT NULL OR ?3 IS NULL OR timestamp <= ?3)
            )
            SELECT messages.* FROM latest CROSS JOIN messages
            WHERE chatId = ?1
                AND (latest.timestamp IS NULL OR messages.timestamp > latest.timestamp)
                AND (?2 IS NULL OR messages.timestamp < ?2)
                AND (?3 IS NULL OR messages.timestamp <= ?3)
            ORDER BY messages.timestamp ASC
            "#;

const RUNTIME_CHAT_MESSAGES_SQL: &str = r#"
            WITH latest AS (
                SELECT MAX(timestamp) AS timestamp FROM messages WHERE chatId = ?1 AND sender = 'summary'
            )
            SELECT messages.* FROM latest CROSS JOIN messages
            WHERE chatId = ?1 AND (latest.timestamp IS NULL OR messages.timestamp >= latest.timestamp)
            ORDER BY messages.timestamp ASC
            "#;

const RUNTIME_CHAT_MESSAGES_UP_TO_SQL: &str = r#"
            WITH latest AS (
                SELECT MAX(timestamp) AS timestamp FROM messages
                WHERE chatId = ?1 AND sender = 'summary' AND timestamp <= ?2
            )
            SELECT messages.* FROM latest CROSS JOIN messages
            WHERE chatId = ?1
                AND (latest.timestamp IS NULL OR messages.timestamp >= latest.timestamp)
                AND messages.timestamp <= ?2
            ORDER BY messages.timestamp ASC
            "#;

/// Compares the source revision of a summary while allowing later messages to be appended.
pub fn summarySnapshotStillCurrent(snapshot: &[ChatMessage], current: &[ChatMessage]) -> bool {
    snapshot.len() <= current.len()
        && snapshot.iter().zip(current).all(|(captured, live)| {
            captured.timestamp == live.timestamp
                && captured.sender == live.sender
                && captured.roleName == live.roleName
                && captured.parts == live.parts
                && captured.pluginExtensions == live.pluginExtensions
                && captured.selectedVariantIndex == live.selectedVariantIndex
                && captured.displayMode == live.displayMode
        })
}

/// Builds persistence rows for every part in one message revision.
fn messagePartEntities(
    chatId: &str,
    messageTimestamp: i64,
    variantIndex: i32,
    parts: &[MessagePart],
) -> Vec<MessagePartEntity> {
    let empty = [MessagePart::markdown("part-0".to_string(), 0, String::new())];
    let parts = if parts.is_empty() { &empty } else { parts };
    parts
        .iter()
        .cloned()
        .map(|part| {
            MessagePartEntity::fromMessagePart(
                chatId.to_string(),
                messageTimestamp,
                variantIndex,
                part,
            )
        })
        .collect()
}

/// Converts an archived message and its independent revisions into persistence rows.
fn archivedMessageRows(
    chatId: &str,
    orderIndex: i32,
    archivedMessage: OperitArchivedMessage,
    variants: &mut Vec<MessageVariantEntity>,
    parts: &mut Vec<MessagePartEntity>,
) -> MessageEntity {
    let base = archivedMessage.baseMessage;
    for variant in archivedMessage.variants {
        parts.extend(messagePartEntities(chatId, base.timestamp, variant.variantIndex, &variant.parts));
        variants.push(variant.toEntity(chatId.to_string(), base.timestamp));
    }
    parts.extend(messagePartEntities(chatId, base.timestamp, 0, &base.parts));
    MessageEntity::fromChatMessage(chatId.to_string(), base, orderIndex, 0)
}

/// Groups part rows by their owning message revision for repository persistence.
fn groupMessagePartEntities(
    parts: Vec<MessagePartEntity>,
) -> BTreeMap<(i64, i32), Vec<MessagePartEntity>> {
    let mut groups = BTreeMap::new();
    for part in parts {
        groups
            .entry((part.messageTimestamp, part.variantIndex))
            .or_insert_with(Vec::new)
            .push(part);
    }
    groups
}

/// Error surface for chat history persistence and import/export operations.
#[derive(Debug, Error)]
pub enum ChatHistoryManagerError {
    #[error(transparent)]
    Database(#[from] AppDatabaseError),
    #[error(transparent)]
    Store(#[from] crate::SqliteStore::SqliteStoreError),
    #[error(transparent)]
    Preferences(#[from] PreferencesDataStoreError),
    #[error(transparent)]
    Sync(#[from] SqlChatSyncStoreError),
    #[error("{0}")]
    IllegalArgument(String),
    #[error("{0}")]
    IllegalState(String),
}

/// Result alias used by chat history repository operations.
pub type ChatHistoryManagerResult<T> = Result<T, ChatHistoryManagerError>;

/// Deletes a revision atomically using the Kotlin promotion and adjacent-selection rules.
fn deleteMessageVariantRevision(
    store: &SqliteStore,
    baseMessage: &MessageEntity,
    variants: &[MessageVariantEntity],
    variantIndex: i32,
) -> ChatHistoryManagerResult<()> {
    if baseMessage.sender != "ai" {
        return Err(ChatHistoryManagerError::IllegalArgument(
            "Only AI messages can delete variants".to_string(),
        ));
    }
    let firstVariant = variants.first().ok_or_else(|| {
        ChatHistoryManagerError::IllegalState(format!(
            "Message {} has no deletable variants",
            baseMessage.timestamp
        ))
    })?;
    let targetVariant = if variantIndex == 0 {
        firstVariant
    } else {
        variants
            .iter()
            .find(|variant| variant.variantIndex == variantIndex)
            .ok_or_else(|| {
                ChatHistoryManagerError::IllegalArgument(format!(
                    "Variant {variantIndex} does not exist for message {}",
                    baseMessage.timestamp
                ))
            })?
    };
    let selectedVariantIndex = if variantIndex == 0 {
        0
    } else if variants
        .iter()
        .any(|variant| variant.variantIndex > targetVariant.variantIndex)
    {
        targetVariant.variantIndex
    } else {
        (targetVariant.variantIndex - 1).max(0)
    };
    let chatId = &baseMessage.chatId;
    let messageTimestamp = baseMessage.timestamp;
    store.transaction(|transaction| {
        if variantIndex == 0 {
            let mut promotedMessage = targetVariant.applyTo(
                baseMessage.toChatMessage(Vec::new()),
                Vec::new(),
                variants.len() as i32,
            );
            let extensionRow = transaction.queryOne("SELECT pluginExtensions FROM message_variants WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3", sqliteParams![chatId, messageTimestamp, targetVariant.variantIndex])?.ok_or_else(|| crate::SqliteStore::SqliteStoreError::Message("Promoted variant no longer exists".to_string()))?;
            promotedMessage.pluginExtensions = crate::PluginExtensions::decodePluginExtensions(&crate::SqliteStore::SqliteRowGet::get::<_, String>(&extensionRow, 0)?)?;
            transaction.execute(
                r#"
                UPDATE messages
                SET roleName = ?3, provider = ?4, modelName = ?5,
                    inputTokens = ?6, outputTokens = ?7, cachedInputTokens = ?8,
                    sentAt = ?9, outputDurationMs = ?10, waitDurationMs = ?11,
                    completedAt = ?12, pluginExtensions = ?13
                WHERE chatId = ?1 AND timestamp = ?2
                "#,
                sqliteParams![
                    chatId, messageTimestamp, promotedMessage.roleName,
                    promotedMessage.provider, promotedMessage.modelName,
                    promotedMessage.inputTokens, promotedMessage.outputTokens,
                    promotedMessage.cachedInputTokens, promotedMessage.sentAt,
                    promotedMessage.outputDurationMs, promotedMessage.waitDurationMs,
                    promotedMessage.completedAt,
                    crate::PluginExtensions::encodePluginExtensions(&promotedMessage.pluginExtensions)?,
                ],
            )?;
            transaction.execute(
                "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = 0",
                sqliteParams![chatId, messageTimestamp],
            )?;
            transaction.execute(
                "UPDATE message_parts SET variantIndex = 0 WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
                sqliteParams![chatId, messageTimestamp, targetVariant.variantIndex],
            )?;
        } else {
            transaction.execute(
                "DELETE FROM message_parts WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
                sqliteParams![chatId, messageTimestamp, targetVariant.variantIndex],
            )?;
        }
        transaction.execute(
            "DELETE FROM message_variants WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
            sqliteParams![chatId, messageTimestamp, targetVariant.variantIndex],
        )?;
        // Move revisions in ascending order so each unique destination has been vacated.
        for variant in variants
            .iter()
            .filter(|variant| variant.variantIndex > targetVariant.variantIndex)
        {
            transaction.execute(
                "UPDATE message_variants SET variantIndex = ?4 WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
                sqliteParams![chatId, messageTimestamp, variant.variantIndex, variant.variantIndex - 1],
            )?;
            transaction.execute(
                "UPDATE message_parts SET variantIndex = ?4 WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
                sqliteParams![chatId, messageTimestamp, variant.variantIndex, variant.variantIndex - 1],
            )?;
        }
        transaction.execute(
            "UPDATE messages SET selectedVariantIndex = ?3 WHERE chatId = ?1 AND timestamp = ?2",
            sqliteParams![chatId, messageTimestamp, selectedVariantIndex],
        )?;
        Ok(())
    })?;
    Ok(())
}

/// Repository for chats, messages, variants, branches, and sync recording.
#[derive(Clone)]
pub struct ChatHistoryManager {
    database: Arc<AppDatabase>,
    chatDao: ChatDao,
    workspaceStore: WorkspacePreferenceStore,
    messageDao: MessageDao,
    messageVariantDao: MessageVariantDao,
    syncStore: SqlChatSyncStore,
    bindingStore: CoreNodeBindingStore,
    chatHistoriesFlow: StateFlow<Vec<ChatHistory>>,
    currentChatIdDataStore: CoreNodeStateStore,
    storageHost: Arc<dyn RuntimeStorageHost>,
    pub currentChatIdFlow: StateFlow<Option<String>>,
    moss_recall: Arc<Mutex<moss_recall::Index>>,
}

/// Identifies one shared chat-history manager by its runtime storage host, so runtimes
/// bound to distinct identity roots never share one manager.
#[derive(Clone)]
struct ChatHistoryManagerRegistryKey {
    storageHost: Weak<dyn RuntimeStorageHost>,
}

impl PartialEq for ChatHistoryManagerRegistryKey {
    /// Compares registry keys by storage-host identity.
    fn eq(&self, other: &Self) -> bool {
        Weak::ptr_eq(&self.storageHost, &other.storageHost)
    }
}

impl Eq for ChatHistoryManagerRegistryKey {}

impl std::hash::Hash for ChatHistoryManagerRegistryKey {
    /// Hashes registry keys by storage-host identity.
    fn hash<H: std::hash::Hasher>(&self, state: &mut H) {
        (Weak::as_ptr(&self.storageHost) as *const () as usize).hash(state);
    }
}

static INSTANCES: ArcSwapOption<HashMap<ChatHistoryManagerRegistryKey, ChatHistoryManager>> =
    ArcSwapOption::const_empty();

/// Preference keys used by chat history state.
pub struct PreferencesKeys;

impl PreferencesKeys {
    /// Returns the key storing the current chat id.
    pub fn CURRENT_CHAT_ID() -> PreferencesKey {
        stringPreferencesKey("current_chat_id")
    }
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct ImportCounters {
    newCount: i32,
    updatedCount: i32,
    skippedCount: i32,
}

/// Gives a live preview and its persisted boundary the same ordered identity.
pub fn anchoredMessageTimestamp(before: Option<i64>, after: Option<i64>) -> Option<i64> {
    match (before, after) {
        (Some(left), Some(right)) if left < right => {
            let middle = left.midpoint(right);
            (left < middle && middle < right).then_some(middle)
        }
        (Some(left), None) => left.checked_add(1),
        (None, Some(right)) => right.checked_sub(1),
        _ => None,
    }
}

impl ChatHistoryManager {
    /// Returns (or creates) the shared manager bound to one explicit host pair.
    ///
    /// Managers are keyed by storage-host identity, so hosts bound to different identity
    /// roots each own a separate manager.
    pub fn getInstanceWithStorage(
        storageHost: Arc<dyn RuntimeStorageHost>,
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
        paths: RuntimeStorePaths,
    ) -> ChatHistoryManagerResult<Self> {
        let key = ChatHistoryManagerRegistryKey {
            storageHost: Arc::downgrade(&storageHost),
        };
        if let Some(manager) = INSTANCES.load().as_ref().and_then(|instances| instances.get(&key)) {
            return Ok(manager.clone());
        }
        // Schema imports have transactional completion markers. Build outside the
        // CAS so publication retries never rerun I/O or register another observer.
        let manager = Self::createWithStorage(storageHost, sqliteHost, paths)?;
        let previous = INSTANCES.rcu(|current| {
            if current.as_ref().is_some_and(|instances| instances.contains_key(&key)) {
                return current.clone();
            }
            let mut instances = current.as_deref().cloned().unwrap_or_default();
            instances.insert(key.clone(), manager.clone());
            Some(Arc::new(instances))
        });
        // Dropping an unpublished candidate detaches its flows from the database.
        Ok(previous.as_ref().and_then(|instances| instances.get(&key)).cloned().unwrap_or(manager))
    }

    /// Opens database handles and the persisted current-chat selection flow.
    ///
    /// Process-default entry retained for in-crate tests; see [`Self::getInstanceWithStorage`].
    #[cfg(test)]
    fn create(paths: RuntimeStorePaths) -> ChatHistoryManagerResult<Self> {
        Self::createWithStorage(
            crate::RuntimeStorageHost::defaultRuntimeStorageHost(),
            crate::RuntimeStorageHost::defaultRuntimeSqliteHost(),
            paths,
        )
    }

    /// Opens database handles and the persisted current-chat selection flow.
    fn createWithStorage(
        storageHost: Arc<dyn RuntimeStorageHost>,
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
        paths: RuntimeStorePaths,
    ) -> ChatHistoryManagerResult<Self> {
        let currentChatIdDataStore = CoreNodeStateStore::newWithStorage(
            storageHost.clone(),
            crate::RuntimeStorageHost::runtimeStoragePath(&paths.current_chat_id_preferences_path()),
        );
        let database = AppDatabase::getDatabaseWithStorage(sqliteHost, paths.clone())?;
        let chatDao = database.chatDao();
        let workspaceStore = WorkspacePreferenceStore::withStorage(storageHost.clone());
        let messageDao = database.messageDao();
        let messageVariantDao = database.messageVariantDao();
        let syncStore = SqlChatSyncStore::newWithStorage(storageHost.clone(), paths.clone(), &database)?;
        let bindingStore =
            CoreNodeBindingStore::new(storageHost.clone()).map_err(ChatHistoryManagerError::IllegalState)?;
        let workspacesFlow = workspaceStore.allWorkspacesFlow();
        let workspaceStateFlow = workspacesFlow.stateIn(
            CoroutineScope,
            SharingStarted::Lazily,
            workspacesFlow.first()?,
        );
        let chatHistoriesFlow = combine3(
            &chatDao.getAllChats()?,
            &workspaceStateFlow,
            &chatDao.getMessageCountsByChatId()?,
            |chatEntities, workspaces, messageCounts| {
                attachWorkspaceNames(workspaces, chatEntities, &messageCounts)
            },
        );
        let currentChatIdFlow = currentChatIdDataStore
            .dataFlow()
            .catch(|exception| match exception {
                PreferencesDataStoreError::Io(error)
                    if error.kind() == std::io::ErrorKind::NotFound =>
                {
                    Ok(crate::PreferencesDataStore::emptyPreferences())
                }
                error => Err(error),
            })
            .mapResult(|preferences| preferences.getTyped::<String>(&PreferencesKeys::CURRENT_CHAT_ID()))
            .stateIn(CoroutineScope, SharingStarted::Lazily, None);
        Ok(Self {
            database,
            chatDao,
            workspaceStore,
            messageDao,
            messageVariantDao,
            syncStore,
            bindingStore,
            chatHistoriesFlow,
            currentChatIdDataStore,
            storageHost,
            currentChatIdFlow,
            moss_recall: Default::default(),
        })
    }

    /// Hydrates message entities with selected variants into chat messages.
    fn hydrateMessages(
        &self,
        messageEntities: Vec<MessageEntity>,
        variants: Vec<MessageVariantEntity>,
        partEntities: Vec<MessagePartEntity>,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        let mut variantsByTimestamp = messageEntities
            .iter()
            .map(|message| (message.timestamp, Vec::<MessageVariantEntity>::new()))
            .collect::<HashMap<_, _>>();
        for variant in variants {
            variantsByTimestamp
                .entry(variant.messageTimestamp)
                .or_insert_with(Vec::new)
                .push(variant);
        }
        for variants in variantsByTimestamp.values_mut() {
            variants.sort_by_key(|variant| variant.variantIndex);
        }

        let mut partsByRevision = HashMap::<(i64, i32), Vec<MessagePart>>::new();
        for part in partEntities {
            partsByRevision
                .entry((part.messageTimestamp, part.variantIndex))
                .or_insert_with(Vec::new)
                .push(part.toMessagePart());
        }
        for parts in partsByRevision.values_mut() {
            parts.sort_by_key(|part| part.sequence);
        }

        messageEntities
            .into_iter()
            .map(|messageEntity| {
                let baseParts = partsByRevision
                    .remove(&(messageEntity.timestamp, 0))
                    .unwrap_or_default();
                let baseMessage = messageEntity.toChatMessage(baseParts);
                let messageVariants = variantsByTimestamp
                    .remove(&messageEntity.timestamp)
                    .expect("every message must initialize a variant list");
                let variantCount = messageVariants.len() as i32 + 1;
                if messageEntity.selectedVariantIndex == 0 {
                    Ok(ChatMessage {
                        selectedVariantIndex: 0,
                        variantCount,
                        ..baseMessage
                    })
                } else {
                    let selectedVariant = messageVariants
                        .iter()
                        .find(|variant| variant.variantIndex == messageEntity.selectedVariantIndex)
                        .ok_or_else(|| {
                            ChatHistoryManagerError::IllegalState(format!(
                                "Selected variant {} does not exist for message {}",
                                messageEntity.selectedVariantIndex, messageEntity.timestamp
                            ))
                        })?;
                    let selectedParts = partsByRevision
                        .remove(&(messageEntity.timestamp, selectedVariant.variantIndex))
                        .unwrap_or_default();
                    Ok(selectedVariant.applyTo(baseMessage, selectedParts, variantCount))
                }
            })
            .collect()
    }

    /// Loads and hydrates a message query from one consistent SQLite snapshot.
    fn loadMessagesSnapshot(
        &self,
        chatId: &str,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.read_snapshot(|| self.messageDao.getSnapshot(chatId, sql, params))
    }

    fn read_snapshot(
        &self,
        read: impl FnOnce() -> Result<MessageSnapshot, SqliteStoreError>,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        let snapshot = operit_host_api::anr::run("chat.readMessageSnapshot", read)?;
        operit_host_api::anr::run("chat.hydrateMessages", || {
            self.hydrateMessages(snapshot.messages, snapshot.variants, snapshot.parts)
        })
    }

    /// Converts one chat and its messages into an archive entry.
    fn buildOperitArchivedChat(
        &self,
        chatHistory: ChatHistory,
    ) -> ChatHistoryManagerResult<OperitArchivedChat> {
        let snapshot = self.messageDao.getSnapshot(&chatHistory.id,
            "SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp ASC",
            sqliteParams![chatHistory.id])?;
        let archivedMessages = Self::archiveMessageSnapshot(snapshot);
        OperitArchivedChat::fromChatHistory(chatHistory, archivedMessages)
            .map_err(ChatHistoryManagerError::IllegalState)
    }

    /// Maps stored base messages, variants, and ordered parts into archive records.
    fn archiveMessageSnapshot(snapshot: MessageSnapshot) -> Vec<OperitArchivedMessage> {
        let messageEntities = snapshot.messages;
        let mut partsByRevision = snapshot.parts
            .into_iter()
            .fold(
                HashMap::<(i64, i32), Vec<MessagePart>>::new(),
                |mut groups, part| {
                    groups
                        .entry((part.messageTimestamp, part.variantIndex))
                        .or_insert_with(Vec::new)
                        .push(part.toMessagePart());
                    groups
                },
            );
        for parts in partsByRevision.values_mut() {
            parts.sort_by_key(|part| part.sequence);
        }
        let mut variantsByTimestamp = messageEntities
            .iter()
            .map(|message| (message.timestamp, Vec::<MessageVariantEntity>::new()))
            .collect::<HashMap<_, _>>();
        for variant in snapshot.variants {
            variantsByTimestamp
                .get_mut(&variant.messageTimestamp)
                .expect("every variant must reference a base message")
                .push(variant);
        }
        for variants in variantsByTimestamp.values_mut() {
            variants.sort_by_key(|variant| variant.variantIndex);
        }
        messageEntities
            .into_iter()
            .map(|messageEntity| {
                let messageVariants = variantsByTimestamp
                    .remove(&messageEntity.timestamp)
                    .expect("every archived message must initialize a variant list");
                let baseParts = partsByRevision
                    .remove(&(messageEntity.timestamp, 0))
                    .unwrap_or_default();
                OperitArchivedMessage {
                    baseMessage: ChatMessage {
                        variantCount: messageVariants.len() as i32 + 1,
                        ..messageEntity.toChatMessage(baseParts)
                    },
                    variants: messageVariants
                        .into_iter()
                        .map(|variant| {
                            let parts = partsByRevision
                                .remove(&(messageEntity.timestamp, variant.variantIndex))
                                .unwrap_or_default();
                            OperitArchivedMessageVariant::fromEntity(variant, parts)
                        })
                        .collect(),
                }
            })
            .collect()
    }

    fn toChatHistory(&self, chatEntity: ChatEntity) -> ChatHistory {
        chatEntity.toChatHistory(Vec::new())
    }

    /// Returns the runtime storage host backing this manager, so callers in
    /// higher crates can open their own stores against the same identity root.
    pub fn storageHost(&self) -> Arc<dyn RuntimeStorageHost> {
        self.storageHost.clone()
    }

    /// Loads the current chat history list directly from persistent storage.
    pub fn loadChatHistories(&self) -> ChatHistoryManagerResult<Vec<ChatHistory>> {
        let messageCounts = self.chatDao.getMessageCountsByChatIdDirectly()?;
        Ok(attachWorkspaceNames(
            self.workspaceStore.getAll()?,
            self.chatDao.getAllChatsDirectly()?,
            &messageCounts,
        ))
    }

    #[allow(non_snake_case)]
    /// Returns the observable chat metadata list from persistent storage.
    pub fn chatHistoriesFlow(&self) -> ChatHistoryManagerResult<StateFlow<Vec<ChatHistory>>> {
        Ok(self.chatHistoriesFlow.clone())
    }

    /// Loads one persisted chat history metadata row.
    #[allow(non_snake_case)]
    pub fn loadChatHistory(&self, chatId: String) -> ChatHistoryManagerResult<Option<ChatHistory>> {
        let chat = self.chatDao.getChatById(&chatId)?;
        if chat.is_some() { self.ensureOutputDirectory(&chatId)?; self.fileDirectoryForChat(&chatId)?; }
        Ok(chat.map(|chatEntity| chatEntity.toChatHistory(Vec::new())))
    }

    /// Persists inherited output bindings independently of mutable parent links.
    pub fn ensureOutputDirectory(&self, chatId: &str) -> ChatHistoryManagerResult<String> {
        let outputs = crate::ChatOutputStore::ChatOutputStore::new(self.storageHost.clone());
        let mut chain = Vec::new();
        let mut visited = HashSet::new();
        let mut current = chatId.to_string();
        let mut directory = loop {
            if !visited.insert(current.clone()) { return Err(ChatHistoryManagerError::IllegalState("Cyclic parent conversations".into())); }
            if let Some(directory) = outputs.directory(&current).map_err(ChatHistoryManagerError::IllegalState)? { break Some(directory); }
            let chat = self.chatDao.getChatById(&current)?.ok_or_else(|| ChatHistoryManagerError::IllegalArgument(format!("Chat not found: {current}")))?;
            let parent = chat.parentChatId.clone();
            chain.push(chat);
            match parent { Some(parent) if self.chatDao.getChatById(&parent)?.is_some() => current = parent, _ => break None }
        };
        for chat in chain.iter().rev() {
            directory = Some(outputs.bind(&chat.id, chat.createdAt, directory.as_deref()).map_err(ChatHistoryManagerError::IllegalState)?);
        }
        directory.ok_or_else(|| ChatHistoryManagerError::IllegalState("Missing output directory".into()))
    }

    /// Returns the actual relative-path base without treating outputs as a workspace.
    pub fn fileDirectoryForChat(&self, chatId: &str) -> ChatHistoryManagerResult<String> {
        let chat = self.chatDao.getChatById(chatId)?.ok_or_else(|| ChatHistoryManagerError::IllegalArgument("Chat does not exist".into()))?;
        if let Some(id) = chat.workspaceId.as_deref() {
            if let Some(workspace) = self.getWorkspace(id)? {
                let path = workspace.primaryFolder().path.clone();
                if let Some(storage) = operit_vfs::VfsPath::managedStoragePath(&path) {
                    crate::FileSyncPolicy::FileSyncPolicy::ensure(self.storageHost.as_ref(), &storage)
                        .map_err(ChatHistoryManagerError::IllegalState)?;
                }
                return Ok(path);
            }
        }
        let directory = self.ensureOutputDirectory(chatId)?;
        crate::ChatOutputStore::ChatOutputStore::new(self.storageHost.clone()).prepare(chatId)
            .map_err(ChatHistoryManagerError::IllegalState)?;
        Ok(directory)
    }

    /// Counts all stored chats.
    pub fn getTotalChatCount(&self) -> ChatHistoryManagerResult<i32> {
        Ok(self.chatDao.getTotalChatCount()?)
    }

    /// Counts all stored messages.
    pub fn getTotalMessageCount(&self) -> ChatHistoryManagerResult<i32> {
        Ok(self.messageDao.getTotalMessageCount()?)
    }

    /// Counts messages across the complete chat directory.
    pub fn getMessageCountsByChatId(&self) -> ChatHistoryManagerResult<HashMap<String, i32>> {
        Ok(self
            .messageDao
            .getMessageCountsByChatId()?
            .into_iter()
            .map(|count| (count.chatId, count.count))
            .collect())
    }

    /// Loads only explicitly selected metadata records without materializing message histories.
    pub fn getMessageCountsForChats(
        &self,
        ids: &[String],
    ) -> ChatHistoryManagerResult<HashMap<String, i32>> {
        Ok(self
            .messageDao
            .getMessageCountsForChats(ids)?
            .into_iter()
            .map(|count| (count.chatId, count.count))
            .collect())
    }

    /// Loads only explicitly selected metadata records without materializing message histories.
    pub fn loadChatHistoriesByIds(
        &self,
        ids: &[String],
    ) -> ChatHistoryManagerResult<Vec<ChatHistory>> {
        Ok(self
            .chatDao
            .getChatsByIds(ids)?
            .into_iter()
            .map(|chat| chat.toChatHistory(Vec::new()))
            .collect())
    }

    /// Reads the persisted current chat id.
    pub fn currentChatIdFlow(&self) -> ChatHistoryManagerResult<Option<String>> {
        Ok(self.currentChatIdFlow.first()?)
    }

    /// Reads the most recently updated remaining conversation without loading message histories.
    pub fn mostRecentChatId(&self) -> ChatHistoryManagerResult<Option<String>> {
        Ok(self.chatDao.getMostRecentChatId()?)
    }

    /// Only workspace conversations can become the next selection after deletion.
    pub fn mostRecentWorkspaceChatId(&self) -> ChatHistoryManagerResult<Option<String>> {
        Ok(self.chatDao.getMostRecentChatIdExcluding(Some(MOSS_CHAT_ID))?)
    }

    /// Saves host metadata and message edits without overwriting live namespaces or deleting independent variants.
    fn saveChatHistoryInternal(&self, history: ChatHistory) -> ChatHistoryManagerResult<()> {
        if self.chatDao.getChatById(&history.id)?.is_some() {
            self.chatDao
                .updateChats(vec![ChatEntity::fromChatHistory(&history)])?;
            for message in history.messages {
                self.updateMessage(history.id.clone(), message)?;
            }
        } else {
            self.syncStore.commitChatDraft(&history, None)?;
        }
        Ok(())
    }

    /// Draft creation and individual edits already journal their own message bodies.
    pub fn saveChatHistory(&self, history: ChatHistory) -> ChatHistoryManagerResult<()> {
        let chatId = history.id.clone();
        let isNewChat = self.chatDao.getChatById(&chatId)?.is_none();
        self.saveChatHistoryInternal(history)?;
        if isNewChat {
            self.createBinding(&chatId)?;
        } else {
            self.recordChatMetadata(&chatId)?;
        }
        Ok(())
    }

    /// Streams every base message and its variants from one SQLite snapshot in timestamp order.
    /// The emitter runs inside the transaction and must not access the same chat database.
    pub fn exportChatMessages(
        &self,
        chatId: &str,
        mut emit: impl FnMut(OperitArchivedMessage) -> Result<(), String>,
    ) -> Result<(), String> {
        self.database.store().transaction(|transaction| {
            if transaction.queryOne("SELECT 1 FROM chats WHERE id = ?1", sqliteParams![chatId])?.is_none() {
                return Err(SqliteStoreError::Message(format!("Chat does not exist: {chatId}")));
            }
            let mut after = None;
            loop {
                let (sql, params) = match after {
                    None => (
                        "SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp ASC LIMIT ?2",
                        sqliteParams![chatId, CHAT_ARCHIVE_BATCH_SIZE],
                    ),
                    Some(timestamp) => (
                        "SELECT * FROM messages WHERE chatId = ?1 AND timestamp > ?2 ORDER BY timestamp ASC LIMIT ?3",
                        sqliteParams![chatId, timestamp, CHAT_ARCHIVE_BATCH_SIZE],
                    ),
                };
                let snapshot = MessageDao::getSnapshotInTransaction(transaction, chatId, sql, params)?;
                let lastPage = snapshot.messages.len() < CHAT_ARCHIVE_BATCH_SIZE as usize;
                for message in Self::archiveMessageSnapshot(snapshot) {
                    after = Some(message.baseMessage.timestamp);
                    emit(message).map_err(SqliteStoreError::Message)?;
                }
                if lastPage {
                    return Ok(());
                }
            }
        }).map_err(|error| error.to_string())
    }

    /// Imports a timestamp-ordered stream into a new chat with bounded message and sync batches.
    /// The reader runs inside the transaction and must not access the same chat database.
    pub fn importChatMessages(
        &self,
        title: String,
        read: impl FnOnce(&mut dyn FnMut(OperitArchivedMessage) -> Result<(), String>) -> Result<(), String>,
    ) -> Result<String, String> {
        let chat = ChatEntity::create(title);
        self.writeMessageStream(&chat, false, read)?;
        Ok(chat.id)
    }

    /// Restore Room order and original chat metadata while streaming messages from a separate database.
    pub fn importArchivedChatStream(
        &self,
        metadata: &OperitArchivedChat,
        read: impl FnOnce(&mut dyn FnMut(OperitArchivedMessage) -> Result<(), String>) -> Result<(), String>,
    ) -> Result<(), String> {
        if !metadata.messages.is_empty() {
            return Err("Streamed import requires metadata without message bodies".into());
        }
        let chat = ChatEntity::fromChatHistory(&metadata.toChatHistory()?);
        let exists = self.chatExists(chat.id.clone()).map_err(|error| error.to_string())?;
        self.writeMessageStream(&chat, true, read)?;
        if !exists {
            self.createBinding(&chat.id).map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// Flush full batches without retaining previous messages or rereading the completed chat.
    fn writeMessageStream(
        &self,
        chat: &ChatEntity,
        restore: bool,
        read: impl FnOnce(&mut dyn FnMut(OperitArchivedMessage) -> Result<(), String>) -> Result<(), String>,
    ) -> Result<(), String> {
        self.syncStore.commitImportedChatMessageBatches(chat, restore, |writeBatch| {
            let mut batch = ChatSyncPayload::default();
            let mut messageCount = 0_i64;
            let mut previousTimestamp = None;
            let mut sinkError: Option<SqliteStoreError> = None;
            let readResult = read(&mut |message| {
                if let Some(error) = &sinkError {
                    return Err(error.to_string());
                }
                let result = (|| {
                    let timestamp = message.baseMessage.timestamp;
                    if !restore && previousTimestamp.is_some_and(|previous| timestamp <= previous) {
                        return Err(SqliteStoreError::Message(format!(
                            "Imported message timestamps must be strictly increasing: {timestamp}"
                        )));
                    }
                    let orderIndex = i32::try_from(messageCount).map_err(|_| {
                        SqliteStoreError::Message("Imported chat has too many messages".to_string())
                    })?;
                    batch.messageRows.push(archivedMessageRows(
                        &chat.id, orderIndex, message, &mut batch.variantRows, &mut batch.partRows,
                    ));
                    previousTimestamp = Some(timestamp);
                    messageCount += 1;
                    if batch.messageRows.len() == CHAT_ARCHIVE_BATCH_SIZE as usize {
                        writeBatch(std::mem::take(&mut batch))?;
                    }
                    Ok(())
                })();
                result.map_err(|error| {
                    let message = error.to_string();
                    sinkError = Some(error);
                    message
                })
            });
            if let Some(error) = sinkError {
                return Err(error);
            }
            readResult.map_err(SqliteStoreError::Message)?;
            if messageCount == 0 || !batch.messageRows.is_empty() {
                writeBatch(batch)?;
            }
            if !restore {
                self.createBinding(&chat.id).map_err(|error| SqliteStoreError::Message(error.to_string()))?;
            }
            Ok(())
        }).map_err(|error| error.to_string())
    }

    #[allow(non_snake_case)]
    /// Exports all chats and messages as an Operit chat archive.
    pub fn exportChatHistoriesToJson(&self) -> ChatHistoryManagerResult<String> {
        let chats = self
            .loadChatHistories()?
            .into_iter()
            .map(|chatHistory| self.buildOperitArchivedChat(chatHistory))
            .collect::<ChatHistoryManagerResult<Vec<_>>>()?;
        let workspaceIds = chats
            .iter()
            .filter_map(|chat| chat.workspaceId.clone())
            .collect::<HashSet<_>>();
        let workspaces = self
            .workspaceStore
            .getAll()?
            .into_iter()
            .filter(|workspace| workspaceIds.contains(&workspace.id))
            .collect::<Vec<_>>();
        let archive = OperitChatArchive {
            archiveType: ARCHIVE_TYPE.to_string(),
            formatVersion: CURRENT_FORMAT_VERSION,
            exportedAt: currentTimeMillis(),
            workspaces,
            chats,
        };
        serde_json::to_string_pretty(&archive)
            .map_err(|error| ChatHistoryManagerError::IllegalState(error.to_string()))
    }

    #[allow(non_snake_case)]
    /// Imports chats and messages from an Operit chat archive.
    pub fn importChatHistoriesFromJson(
        &self,
        jsonString: String,
    ) -> ChatHistoryManagerResult<ChatImportResult> {
        let archive: OperitChatArchive = serde_json::from_str(&jsonString)
            .map_err(|error| ChatHistoryManagerError::IllegalArgument(error.to_string()))?;
        self.importChatArchive(archive, |_, _, _| {}, |_, error| Err(error))
    }

    /// Imports one validated chat archive and reports each persisted chat.
    pub fn importChatArchiveWithProgress<F>(
        &self,
        archive: OperitChatArchive,
        onChatPersisted: F,
    ) -> ChatHistoryManagerResult<ChatImportResult>
    where
        F: FnMut(usize, usize, usize),
    {
        self.importChatArchive(archive, onChatPersisted, |_, error| Err(error))
    }

    /// Imports independent chats in one pass and reports failed chats without interrupting later records.
    pub fn importChatArchiveWithSkipped<F, S>(
        &self,
        archive: OperitChatArchive,
        onChatPersisted: F,
        mut onChatSkipped: S,
    ) -> ChatHistoryManagerResult<ChatImportResult>
    where
        F: FnMut(usize, usize, usize),
        S: FnMut(String, String),
    {
        self.importChatArchive(archive, onChatPersisted, |id, error| {
            onChatSkipped(id, error.to_string());
            Ok(())
        })
    }

    /// Validates and imports a chat archive while invoking its persistence callback.
    fn importChatArchive<F, S>(
        &self,
        archive: OperitChatArchive,
        mut onChatPersisted: F,
        mut onChatError: S,
    ) -> ChatHistoryManagerResult<ChatImportResult>
    where
        F: FnMut(usize, usize, usize),
        S: FnMut(String, ChatHistoryManagerError) -> ChatHistoryManagerResult<()>,
    {
        if archive.archiveType != ARCHIVE_TYPE {
            return Err(ChatHistoryManagerError::IllegalArgument(format!(
                "invalid archiveType: {}",
                archive.archiveType
            )));
        }
        if archive.formatVersion != CURRENT_FORMAT_VERSION {
            return Err(ChatHistoryManagerError::IllegalArgument(format!(
                "unsupported formatVersion: {}",
                archive.formatVersion
            )));
        }

        let mut existingIds = self
            .loadChatHistories()?
            .into_iter()
            .map(|chat| chat.id)
            .collect::<HashSet<_>>();
        let mut counters = ImportCounters {
            newCount: 0,
            updatedCount: 0,
            skippedCount: 0,
        };
        for workspace in archive.workspaces {
            self.upsertWorkspace(workspace)?;
        }
        let totalChatCount = archive.chats.len();
        let mut processedChatCount = 0;
        for archivedChat in archive.chats {
            let messageCount = archivedChat.messages.len();
            processedChatCount += 1;
            let id = archivedChat.id.clone();
            let isNewChat = !existingIds.contains(&id);
            if let Err(error) = self.saveArchivedChat(archivedChat, isNewChat) {
                onChatError(id, error)?;
                counters.skippedCount += 1;
                continue;
            }
            existingIds.insert(id);
            if !isNewChat {
                counters.updatedCount += 1;
            } else {
                counters.newCount += 1;
            }
            onChatPersisted(processedChatCount, totalChatCount, messageCount);
        }
        Ok(ChatImportResult {
            new: counters.newCount,
            updated: counters.updatedCount,
            skipped: counters.skippedCount,
        })
    }

    /// Persists one imported chat and optionally creates its initial Binding.
    #[allow(non_snake_case)]
    fn saveArchivedChat(
        &self,
        archivedChat: OperitArchivedChat,
        createBinding: bool,
    ) -> ChatHistoryManagerResult<()> {
        let chatId = archivedChat.id.clone();
        let history = archivedChat
            .toChatHistory()
            .map_err(ChatHistoryManagerError::IllegalArgument)?;
        let chatEntity = ChatEntity::fromChatHistory(&history);

        let mut variants = Vec::new();
        let mut partEntities = Vec::new();
        let messages = archivedChat
            .messages
            .into_iter()
            .enumerate()
            .map(|(index, archivedMessage)| {
                archivedMessageRows(
                    &chatId, index as i32, archivedMessage, &mut variants, &mut partEntities,
                )
            })
            .collect::<Vec<_>>();
        self.syncStore
            .commitImportedChatRecords(chatEntity, messages, variants, partEntities)?;
        if createBinding {
            self.createBinding(&chatId)?;
        }
        Ok(())
    }

    /// Updates the locked state of a chat and records sync metadata.
    pub fn updateChatLocked(&self, chatId: String, locked: bool) -> ChatHistoryManagerResult<()> {
        self.chatDao
            .updateChatLocked(&chatId, locked, currentTimeMillis())?;
        self.recordChatMetadata(&chatId)?;
        Ok(())
    }

    /// Updates the pinned state of a chat and records sync metadata.
    pub fn updateChatPinned(&self, chatId: String, pinned: bool) -> ChatHistoryManagerResult<()> {
        self.chatDao
            .updateChatPinned(&chatId, pinned, currentTimeMillis())?;
        self.recordChatMetadata(&chatId)?;
        Ok(())
    }

    /// Detaches a conversation from its parent and publishes the canonical metadata change.
    pub fn promoteChatToRoot(&self, chatId: String) -> ChatHistoryManagerResult<()> {
        if !self.chatExists(chatId.clone())? {
            return Err(ChatHistoryManagerError::IllegalArgument(format!(
                "Chat does not exist: {chatId}"
            )));
        }
        self.ensureOutputDirectory(&chatId)?;
        self.chatDao.promoteChatToRoot(&chatId, currentTimeMillis())?;
        self.recordChatMetadata(&chatId)?;
        Ok(())
    }

    /// Keeps relative references bound to their saved message revision in every write path.
    fn bindMessageFileContext(&self, chatId: &str, messageToPersist: &mut ChatMessage) -> ChatHistoryManagerResult<()> {
        let timestamp = messageToPersist.timestamp;
        let variantIndex = messageToPersist.selectedVariantIndex;
        let oldParts = self.database.messagePartDao().getPartsForMessage(chatId, timestamp, variantIndex)?;
        let oldContext = oldParts.iter().find(|part| part.attributes.contains_key("file_base_path"));
        let base = oldContext.and_then(|p| p.attributes.get("file_base_path")).cloned()
            .map(Ok).unwrap_or_else(|| self.fileDirectoryForChat(chatId))?;
        let node = oldContext.and_then(|p| p.attributes.get("file_node_id")).cloned()
            .or_else(|| crate::CoreNodeIdentityStore::CoreNodeIdentityStore::new(self.storageHost.clone()).identity().ok().map(|identity| identity.nodeId));
        for part in &mut messageToPersist.parts {
            if matches!(part.kind, operit_model::MessagePart::MessagePartKind::Markdown | operit_model::MessagePart::MessagePartKind::Thinking) {
                part.attributes.entry("file_base_path".into()).or_insert_with(|| base.clone());
                if let Some(node) = &node { part.attributes.entry("file_node_id".into()).or_insert_with(|| node.clone()); }
            }
        }
        Ok(())
    }

    /// Persists message metadata, revision parts, chat ordering, and sync state atomically.
    fn persistMessageLocked(&self, chatId: &str, message: ChatMessage) -> ChatHistoryManagerResult<ChatMessage> {
        self.persistMessageIfHistoryUnchanged(chatId, message, None)?
            .ok_or_else(|| ChatHistoryManagerError::IllegalState("Unconditional message persistence was skipped".into()))
    }

    /// Persists message metadata, revision parts, chat ordering, and sync state atomically.
    fn persistMessageIfHistoryUnchanged(
        &self,
        chatId: &str,
        mut messageToPersist: ChatMessage,
        expectedHistory: Option<&[ChatMessage]>,
    ) -> ChatHistoryManagerResult<Option<ChatMessage>> {
        if messageToPersist.selectedVariantIndex < 0 {
            return Err(ChatHistoryManagerError::IllegalArgument(
                "Variant index must be nonnegative".to_string(),
            ));
        }
        let timestamp = messageToPersist.timestamp;
        let variantIndex = messageToPersist.selectedVariantIndex;
        self.bindMessageFileContext(chatId, &mut messageToPersist)?;
        let updatedAt = currentTimeMillis();
        let persisted = self.syncStore.mutateMessage(chatId, timestamp, |transaction| {
            let existing = transaction.queryOne(
                "SELECT * FROM messages WHERE chatId = ?1 AND timestamp = ?2",
                sqliteParams![chatId, timestamp],
            )?.as_ref().map(mapMessageEntity).transpose()?;
            if let Some(expected) = expectedHistory {
                let snapshot = MessageDao::getSnapshotInTransaction(
                    transaction, chatId, RUNTIME_CHAT_MESSAGES_SQL, sqliteParams![chatId],
                )?;
                let current = self.hydrateMessages(snapshot.messages, snapshot.variants, snapshot.parts)
                    .map_err(|error| SqliteStoreError::Message(error.to_string()))?
                    .into_iter()
                    .filter(|message| message.displayMode != operit_model::ChatMessageDisplayMode::ChatMessageDisplayMode::HIDDEN_PLACEHOLDER)
                    .collect::<Vec<_>>();
                if !summarySnapshotStillCurrent(expected, &current) || existing.is_some() {
                    return Ok(None);
                }
            }
            if variantIndex > 0 {
                transaction.queryOne(
                    "SELECT variantId FROM message_variants WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
                    sqliteParams![chatId, timestamp, variantIndex],
                )?.ok_or_else(|| SqliteStoreError::Message(format!("Variant {variantIndex} does not exist for message {chatId}:{timestamp}")))?;
                let variant = MessageVariantEntity::fromChatMessage(
                    chatId.to_string(), timestamp, variantIndex, messageToPersist.clone(), 0,
                );
                transaction.execute(insertVariantSql(false), insertVariantParams(&variant, false)?)?;
                let changed = transaction.execute(
                    "UPDATE messages SET selectedVariantIndex = ?3 WHERE chatId = ?1 AND timestamp = ?2",
                    sqliteParams![chatId, timestamp, variantIndex],
                )?;
                if changed != 1 {
                    return Err(SqliteStoreError::Message(format!("Message {chatId}:{timestamp} does not exist")));
                }
            } else {
                let orderIndex = existing.as_ref().map_or(0, |message| message.orderIndex);
                let entity = MessageEntity::fromChatMessage(chatId.to_string(), messageToPersist.clone(), orderIndex, 0);
                transaction.execute(insertMessageSql(false), insertMessageParams(&entity, false)?)?;
                // Ordinary upserts preserve plugin-owned data. Merge only the two editable
                // prompt strings into the current switch row in this same sync transaction.
                if let Some(mut live) = existing.as_ref().filter(|m| m.sender == "switch" && messageToPersist.sender == "switch")
                    .map(|m| m.pluginExtensions.clone())
                {
                    use operit_model::ChatMessage::{SWITCH_EXTENSION, ENVIRONMENT_EXTENSION};
                    for key in [SWITCH_EXTENSION, ENVIRONMENT_EXTENSION] {
                        if let (Some(saved), Some(prompt)) = (live.get_mut(key), entity.pluginExtensions.get(key).and_then(|v| v.get("prompt")).and_then(|v| v.as_str())) {
                            if let Some(field) = saved.get_mut("prompt") { *field = prompt.into(); }
                        }
                    }
                    if existing.as_ref().is_some_and(|m| m.pluginExtensions != live) {
                        transaction.execute("UPDATE messages SET pluginExtensions = ?3 WHERE chatId = ?1 AND timestamp = ?2",
                            sqliteParams![chatId, timestamp, crate::PluginExtensions::encodePluginExtensions(&live)?])?;
                    }
                }
            }
            // A saved presentation describes only the parts of its own revision.
            if messageToPersist.sender == "ai"
                && !messageToPersist.pluginExtensions.contains_key(PRESENTATION_EXTENSION)
                && existing.as_ref().is_some_and(|row| {
                    variantIndex > 0 || row.pluginExtensions.contains_key(PRESENTATION_EXTENSION)
                })
            {
                let target = PluginExtensionTarget::Message {
                    chatId: chatId.into(), messageTimestamp: timestamp, variantIndex,
                };
                SqlChatSyncStore::setExtensionInTransaction(transaction, &target, PRESENTATION_EXTENSION, None)?;
            }
            MessagePartDao::replacePartsInTransaction(
                transaction, chatId, timestamp, variantIndex,
                messagePartEntities(chatId, timestamp, variantIndex, &messageToPersist.parts),
            )?;
            if existing.is_none() && messageToPersist.sender == "user" {
                transaction.execute(
                    "UPDATE chats SET displayOrder = MIN(-?2, (SELECT MIN(displayOrder) FROM chats) - 1), updatedAt = ?2 WHERE id = ?1",
                    sqliteParams![chatId, updatedAt],
                )?;
            } else if existing.is_none() || messageToPersist.sender != "ai" || messageToPersist.completedAt > 0 || variantIndex > 0 {
                transaction.execute("UPDATE chats SET updatedAt = ?2 WHERE id = ?1", sqliteParams![chatId, updatedAt])?;
            }
            Ok(Some(()))
        })?;
        Ok(persisted.map(|()| messageToPersist))
    }

    /// Resolves an anchored message timestamp against the current stored neighbors.
    fn resolveAnchoredMessageLocked(
        &self,
        chatId: &str,
        message: ChatMessage,
        beforeTimestamp: Option<i64>,
        afterTimestamp: Option<i64>,
    ) -> ChatHistoryManagerResult<Option<ChatMessage>> {
        if beforeTimestamp.is_none() && afterTimestamp.is_none() {
            let hasAnyMessages = !self.messageDao.getMessagesForChatAsc(chatId, 1)?.is_empty();
            return if hasAnyMessages {
                Ok(None)
            } else {
                Ok(Some(message))
            };
        }

        let beforeMessage = if let Some(beforeTimestamp) = beforeTimestamp {
            self.messageDao
                .getMessageByTimestamp(chatId, beforeTimestamp)?
        } else if let Some(afterTimestamp) = afterTimestamp {
            self.messageDao
                .getMessagesForChatBeforeTimestampExclusiveDesc(chatId, afterTimestamp, 1)?
                .into_iter()
                .next()
        } else {
            None
        };

        let afterMessage = if beforeTimestamp.is_some() && afterTimestamp.is_none() {
            self.messageDao
                .getMessagesForChatAfterTimestampExclusiveAsc(
                    chatId,
                    beforeTimestamp.expect("beforeTimestamp checked"),
                    1,
                )?
                .into_iter()
                .next()
        } else if let Some(afterTimestamp) = afterTimestamp {
            self.messageDao
                .getMessageByTimestamp(chatId, afterTimestamp)?
        } else {
            None
        };

        if beforeTimestamp.is_some() && beforeMessage.is_none() {
            return Ok(None);
        }
        if afterTimestamp.is_some() && afterMessage.is_none() {
            return Ok(None);
        }

        let actualBeforeTimestamp = beforeMessage.as_ref().map(|message| message.timestamp);
        let actualAfterTimestamp = afterMessage.as_ref().map(|message| message.timestamp);

        Ok(anchoredMessageTimestamp(actualBeforeTimestamp, actualAfterTimestamp)
            .map(|timestamp| ChatMessage { timestamp, ..message }))
    }

    /// Inserts a summary between slice anchors, validating any source snapshot in the write transaction.
    pub fn addSummaryMessageBetweenSliceNeighbors(
        &self,
        chatId: String,
        message: ChatMessage,
        beforeTimestamp: Option<i64>,
        afterTimestamp: Option<i64>,
        expectedHistory: Option<&[ChatMessage]>,
    ) -> ChatHistoryManagerResult<Option<ChatMessage>> {
        let beforeMessage = if let Some(beforeTimestamp) = beforeTimestamp {
            self.messageDao
                .getMessageByTimestamp(&chatId, beforeTimestamp)?
        } else if let Some(afterTimestamp) = afterTimestamp {
            self.messageDao
                .getMessagesForChatBeforeTimestampExclusiveDesc(&chatId, afterTimestamp, 1)?
                .into_iter()
                .next()
        } else {
            None
        };
        let afterMessage = if beforeTimestamp.is_some() && afterTimestamp.is_none() {
            self.messageDao
                .getMessagesForChatAfterTimestampExclusiveAsc(
                    &chatId,
                    beforeTimestamp.expect("beforeTimestamp checked"),
                    1,
                )?
                .into_iter()
                .next()
        } else if let Some(afterTimestamp) = afterTimestamp {
            self.messageDao
                .getMessageByTimestamp(&chatId, afterTimestamp)?
        } else {
            None
        };

        if beforeMessage
            .as_ref()
            .map(|message| message.sender.as_str())
            == Some("summary")
            || afterMessage.as_ref().map(|message| message.sender.as_str()) == Some("summary")
        {
            return Ok(None);
        }

        let messageToPersist =
            self.resolveAnchoredMessageLocked(&chatId, message, beforeTimestamp, afterTimestamp)?;
        if let Some(messageToPersist) = messageToPersist {
            self.persistMessageIfHistoryUnchanged(&chatId, messageToPersist, expectedHistory)
        } else {
            Ok(None)
        }
    }

    /// Adds or replaces a message in a chat and records message sync state.
    pub fn addMessage(
        &self,
        chatId: String,
        message: ChatMessage,
    ) -> ChatHistoryManagerResult<ChatMessage> {
        self.persistMessageLocked(&chatId, message)
    }

    /// Reorders only real chat identifiers and rejects duplicates or nonexistent rows before any write.
    pub fn updateChatOrder(&self, chatIds: Vec<String>) -> ChatHistoryManagerResult<()> {
        let mut seen = HashSet::new();
        let mut entities = Vec::new();
        for (index, chatId) in chatIds.iter().enumerate() {
            if !seen.insert(chatId.clone()) {
                return Err(ChatHistoryManagerError::IllegalArgument(format!(
                    "Duplicate chat id in order: {chatId}"
                )));
            }
            let mut entity = self.chatDao.getChatById(chatId)?.ok_or_else(|| {
                ChatHistoryManagerError::IllegalArgument(format!("Chat does not exist: {chatId}"))
            })?;
            entity.displayOrder = index as i64;
            entities.push(entity);
        }
        self.chatDao.updateChats(entities)?;
        for chatId in chatIds {
            self.recordChatMetadata(&chatId)?;
        }
        Ok(())
    }

    /// Changes native folder membership atomically without touching plugin namespaces.
    pub fn updateChatGroups(&self, chatIds: Vec<String>, groupName: Option<String>) -> ChatHistoryManagerResult<()> {
        let name = groupName.map(|name| name.trim().to_string()).filter(|name| !name.is_empty());
        let mut chats = Vec::new();
        for id in &chatIds {
            let mut chat = self.chatDao.getChatById(id)?.ok_or_else(|| ChatHistoryManagerError::IllegalArgument(format!("Chat does not exist: {id}")))?;
            chat.group = name.clone();
            chat.updatedAt = currentTimeMillis();
            chats.push(chat);
        }
        self.chatDao.updateChats(chats)?;
        for id in chatIds { self.recordChatMetadata(&id)?; }
        Ok(())
    }

    /// Reuses the SQL store initialized with this runtime's chat database.
    pub fn into_sync_store(self) -> SqlChatSyncStore {
        self.syncStore
    }

    /// Returns the persistent synchronization clock observed by this chat store.
    #[allow(non_snake_case)]
    pub fn syncClock(&self) -> ChatHistoryManagerResult<crate::SyncOperationStore::SyncClock> {
        Ok(self.syncStore.localClock()?)
    }

    /// Deletes one message and records sync deletion state.
    pub fn deleteMessage(&self, chatId: String, timestamp: i64) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordMessageDeletion(&chatId, timestamp)?;
        Ok(())
    }

    /// Deletes one message variant and keeps selected variant state valid.
    pub fn deleteMessageVariant(
        &self,
        chatId: String,
        messageTimestamp: i64,
        variantIndex: i32,
    ) -> ChatHistoryManagerResult<()> {
        let baseMessage = self
            .messageDao
            .getMessageByTimestamp(&chatId, messageTimestamp)?
            .ok_or_else(|| {
                ChatHistoryManagerError::IllegalArgument(format!(
                    "Message {messageTimestamp} does not exist in chat {chatId}"
                ))
            })?;
        let variants = self
            .messageVariantDao
            .getVariantsForMessage(&chatId, messageTimestamp)?;
        deleteMessageVariantRevision(self.database.store(), &baseMessage, &variants, variantIndex)?;
        self.touchChatMetadata(&chatId)?;
        self.recordMessageSnapshot(&chatId, messageTimestamp)?;
        Ok(())
    }

    /// Updates message content and selected variant metadata.
    pub fn updateMessage(
        &self,
        chatId: String,
        message: ChatMessage,
    ) -> ChatHistoryManagerResult<()> {
        self.persistMessageLocked(&chatId, message)?;
        Ok(())
    }

    /// Atomically commits an assistant segment, its usage delta, optional context window, and sync state.
    pub fn commitAssistantMessageSegment(
        &self,
        chatId: String,
        mut message: ChatMessage,
        currentWindowSize: Option<i64>,
    ) -> ChatHistoryManagerResult<crate::SyncOperationStore::SyncClock> {
        if message.sender != "ai" {
            return Err(ChatHistoryManagerError::IllegalArgument(format!(
                "assistant segment requires an ai message for chat {chatId}"
            )));
        }
        if message.selectedVariantIndex != 0 {
            return Err(ChatHistoryManagerError::IllegalArgument(format!(
                "assistant segment requires the base revision for chat {chatId}"
            )));
        }
        let existingMessage = self
            .messageDao
            .getMessageByTimestamp(&chatId, message.timestamp)?
            .ok_or_else(|| {
                ChatHistoryManagerError::IllegalState(format!(
                    "Assistant placeholder {} does not exist in chat {chatId}",
                    message.timestamp
                ))
            })?;
        let mut chat = self.chatDao.getChatById(&chatId)?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!("Chat does not exist: {chatId}"))
        })?;
        chat.updatedAt = currentTimeMillis();
        self.bindMessageFileContext(&chatId, &mut message)?;
        let timestamp = message.timestamp;
        let parts = message.parts.clone();
        let messageEntity = MessageEntity::fromChatMessage(
            chatId.clone(),
            message,
            existingMessage.orderIndex,
            existingMessage.messageId,
        );
        let partEntities = messagePartEntities(&chatId, timestamp, 0, &parts);
        Ok(self
            .syncStore
            .commitAssistantMessageSegment(chat, messageEntity, partEntities, currentWindowSize)?)
    }

    /// Updates favorite state for a message and its selected variant.
    pub fn setMessageFavorite(
        &self,
        chatId: String,
        timestamp: i64,
        isFavorite: bool,
    ) -> ChatHistoryManagerResult<()> {
        let existingMessage = self.messageDao.getMessageByTimestamp(&chatId, timestamp)?;
        if let Some(existingMessage) = existingMessage {
            if existingMessage.isFavorite != isFavorite {
                self.messageDao
                    .updateMessageFavorite(&chatId, timestamp, isFavorite)?;
                self.recordMessageSnapshot(&chatId, timestamp)?;
            }
        }
        Ok(())
    }

    /// Adds an alternate AI message variant.
    pub fn addMessageVariant(
        &self,
        chatId: String,
        messageTimestamp: i64,
        message: ChatMessage,
    ) -> ChatHistoryManagerResult<i32> {
        let updatedAt = currentTimeMillis();
        Ok(self.syncStore.mutateMessage(&chatId, messageTimestamp, |transaction| {
            let row = transaction.queryOne(
                "SELECT sender FROM messages WHERE chatId = ?1 AND timestamp = ?2",
                sqliteParams![chatId, messageTimestamp],
            )?.ok_or_else(|| SqliteStoreError::Message(format!("Message {chatId}:{messageTimestamp} does not exist")))?;
            if row.get::<_, String>(0)? != "ai" {
                return Err(SqliteStoreError::Message("Only AI messages can have regenerated variants".to_string()));
            }
            let row = transaction.queryOne(
                "SELECT COUNT(*) + 1 FROM message_variants WHERE chatId = ?1 AND messageTimestamp = ?2",
                sqliteParams![chatId, messageTimestamp],
            )?.expect("aggregate variant count must return one row");
            let nextVariantIndex: i32 = row.get(0)?;
            let parts = messagePartEntities(&chatId, messageTimestamp, nextVariantIndex, &message.parts);
            let variant = MessageVariantEntity::fromChatMessage(chatId.clone(), messageTimestamp, nextVariantIndex, message, 0);
            transaction.execute(insertVariantSql(false), insertVariantParams(&variant, false)?)?;
            MessagePartDao::replacePartsInTransaction(transaction, &chatId, messageTimestamp, nextVariantIndex, parts)?;
            transaction.execute(
                "UPDATE messages SET selectedVariantIndex = ?3 WHERE chatId = ?1 AND timestamp = ?2",
                sqliteParams![chatId, messageTimestamp, nextVariantIndex],
            )?;
            transaction.execute("UPDATE chats SET updatedAt = ?2 WHERE id = ?1", sqliteParams![chatId, updatedAt])?;
            Ok(Some(nextVariantIndex))
        })?.ok_or_else(|| ChatHistoryManagerError::IllegalState("Variant insertion was skipped".into()))?)
    }

    /// Selects the active variant for one message.
    pub fn selectMessageVariant(
        &self,
        chatId: String,
        messageTimestamp: i64,
        selectedVariantIndex: i32,
    ) -> ChatHistoryManagerResult<()> {
        if selectedVariantIndex < 0 {
            return Err(ChatHistoryManagerError::IllegalArgument(
                "Variant index must be nonnegative".to_string(),
            ));
        }
        self.syncStore.mutateMessage(&chatId, messageTimestamp, |transaction| {
            if selectedVariantIndex > 0 {
                transaction.queryOne(
                    "SELECT variantId FROM message_variants WHERE chatId = ?1 AND messageTimestamp = ?2 AND variantIndex = ?3",
                    sqliteParams![chatId, messageTimestamp, selectedVariantIndex],
                )?.ok_or_else(|| SqliteStoreError::Message(format!("Variant {selectedVariantIndex} does not exist for message {chatId}:{messageTimestamp}")))?;
            }
            let changed = transaction.execute(
                "UPDATE messages SET selectedVariantIndex = ?3 WHERE chatId = ?1 AND timestamp = ?2",
                sqliteParams![chatId, messageTimestamp, selectedVariantIndex],
            )?;
            if changed != 1 {
                return Err(SqliteStoreError::Message(format!("Message {chatId}:{messageTimestamp} does not exist")));
            }
            Ok(Some(()))
        })?;
        Ok(())
    }

    /// Deletes messages from a timestamp onward and records sync deletions.
    pub fn deleteMessagesFrom(
        &self,
        chatId: String,
        timestamp: i64,
    ) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordMessagesFromDeletion(&chatId, timestamp)?;
        Ok(())
    }

    /// Deletes every message and variant in a chat.
    pub fn clearChatMessages(&self, chatId: String) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordAllMessagesForChatDeletion(&chatId)?;
        Ok(())
    }

    /// Updates a chat title and records chat metadata for sync.
    pub fn updateChatTitle(&self, chatId: String, title: String) -> ChatHistoryManagerResult<()> {
        self.chatDao
            .updateChatTitle(&chatId, title, currentTimeMillis())?;
        self.recordChatMetadata(&chatId)?;
        Ok(())
    }

    /// Updates cached token counts for a chat.
    pub fn updateChatTokenCounts(
        &self,
        chatId: String,
        inputTokens: i64,
        outputTokens: i64,
        currentWindowSize: i64,
    ) -> ChatHistoryManagerResult<()> {
        if let Some(chat) = self.chatDao.getChatById(&chatId)? {
            self.chatDao.updateChatMetadata(
                &chatId,
                chat.title,
                currentTimeMillis(),
                inputTokens,
                outputTokens,
                currentWindowSize,
            )?;
            self.recordChatMetadata(&chatId)?;
        }
        Ok(())
    }

    /// Persists summary compaction without overwriting totals recorded by a concurrent reply.
    pub fn updateChatContextWindow(
        &self,
        chatId: String,
        currentWindowSize: i64,
    ) -> ChatHistoryManagerResult<ChatHistory> {
        self.chatDao.updateChatContextWindow(&chatId, currentWindowSize, currentTimeMillis())?;
        self.recordChatMetadata(&chatId)?;
        self.loadChatHistory(chatId.clone())?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!("Chat does not exist: {chatId}"))
        })
    }

    /// Persists the active chat id.
    pub fn setCurrentChatId(&self, chatId: String) -> ChatHistoryManagerResult<()> {
        self.currentChatIdDataStore.edit(|preferences| {
            preferences.set(&PreferencesKeys::CURRENT_CHAT_ID(), chatId);
        })?;
        Ok(())
    }

    /// Clears the persisted active chat id.
    pub fn clearCurrentChatId(&self) -> ChatHistoryManagerResult<()> {
        self.currentChatIdDataStore.edit(|preferences| {
            preferences.remove(&PreferencesKeys::CURRENT_CHAT_ID());
        })?;
        Ok(())
    }

    /// Returns whether a chat id exists.
    pub fn chatExists(&self, chatId: String) -> ChatHistoryManagerResult<bool> {
        Ok(self.chatDao.getChatById(&chatId)?.is_some())
    }

    /// Checks one conversation's committed deletion fact through its indexed lifecycle key.
    pub fn chatIsDeleted(&self, chatId: &str) -> ChatHistoryManagerResult<bool> {
        Ok(self.syncStore.chatIsDeleted(chatId)?)
    }

    /// Returns whether chat deletion is currently allowed.
    pub fn canDeleteChatHistory(&self, chatId: String) -> ChatHistoryManagerResult<bool> {
        match self.chatDao.getChatById(&chatId)? {
            Some(chat) => Ok(!chat.locked),
            None => Ok(self.syncStore.chatIsDeleted(&chatId)?),
        }
    }

    /// Deletes a chat when deletion policy allows it.
    pub fn deleteChatHistory(&self, chatId: String) -> ChatHistoryManagerResult<bool> {
        // Freeze child bindings before removing the row from which they inherit.
        for child in self.chatDao.getAllChatsDirectly()?.iter().filter(|chat| chat.parentChatId.as_deref() == Some(&chatId)) {
            self.ensureOutputDirectory(&child.id)?;
        }
        if !self.syncStore.deleteChat(&chatId)? {
            return Ok(false);
        }
        self.deleteBinding(&chatId)?;
        if self.currentChatIdFlow()?.as_deref() == Some(chatId.as_str()) {
            self.clearCurrentChatId()?;
        }
        Ok(true)
    }

    /// Lists disposable message-free drafts in one workspace without changing their identities or order.
    pub fn emptyChatDraftIds(&self, workspaceId: Option<&str>) -> ChatHistoryManagerResult<Vec<String>> {
        let messageCounts = self.chatDao.getMessageCountsByChatIdDirectly()?;
        let chats = self.chatDao.getAllChatsDirectly()?;
        let parents: HashSet<&str> = chats.iter().filter_map(|chat| chat.parentChatId.as_deref()).collect();
        Ok(chats.iter()
            .filter(|chat| chat.id != MOSS_CHAT_ID
                && matches!(chat.title.trim(), "" | "New Chat")
                && !messageCounts.contains_key(&chat.id)
                && chat.workspaceId.as_deref() == workspaceId
                && !chat.locked && !chat.pinned
                && !parents.contains(chat.id.as_str()))
            .map(|chat| chat.id.clone())
            .collect())
    }

    /// Publishes a single chat's new activity and sidebar position without rewriting its contents.
    pub fn moveChatToFront(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        self.chatDao.moveChatToFront(chatId, currentTimeMillis())?;
        self.recordChatMetadata(chatId)
    }

    /// Builds an unpersisted chat draft with explicit plugin namespace objects.
    pub fn newChatDraft(
        &self,
        title: String,
        pluginExtensions: BTreeMap<String, serde_json::Value>,
        workspaceId: Option<String>,
        parentChatId: Option<String>,
    ) -> ChatHistoryManagerResult<ChatHistory> {
        crate::PluginExtensions::validatePluginExtensions(&pluginExtensions)?;
        if let Some(workspaceId) = &workspaceId {
            if self.workspaceStore.getById(workspaceId)?.is_none() {
                return Err(ChatHistoryManagerError::IllegalArgument(format!(
                    "Workspace does not exist: {workspaceId}"
                )));
            }
        }
        let mut entity = ChatEntity::create(title);
        entity.pluginExtensions = pluginExtensions;
        entity.workspaceId = workspaceId;
        entity.parentChatId = parentChatId;
        Ok(entity.toChatHistory(Vec::new()))
    }

    /// Commits a resolved draft and initial messages or a true source branch in one SQLite transaction.
    pub fn commitChatDraft(
        &self,
        draft: ChatHistory,
        source: Option<(&str, Option<i64>)>,
    ) -> ChatHistoryManagerResult<ChatHistory> {
        self.commitChatDraftWithBinding(draft, source, None)
    }

    /// Resolves the executor before persisting the draft, independently of message cloning.
    pub fn commitChatDraftWithBinding(
        &self,
        draft: ChatHistory,
        source: Option<(&str, Option<i64>)>,
        bindingSourceChatId: Option<&str>,
    ) -> ChatHistoryManagerResult<ChatHistory> {
        let executor = bindingSourceChatId
            .map(|id| self.bindingStore.binding(id))
            .transpose()
            .map_err(ChatHistoryManagerError::IllegalState)?;
        self.syncStore.commitChatDraft(&draft, source)?;
        let inherited = draft.parentChatId.as_deref().or_else(|| source.map(|(id, _)| id));
        let directory = inherited.map(|id| self.ensureOutputDirectory(id)).transpose()?;
        crate::ChatOutputStore::ChatOutputStore::new(self.storageHost.clone())
            .bind(&draft.id, draft.createdAt.parse().map_err(|_| ChatHistoryManagerError::IllegalArgument("Invalid creation time".into()))?, directory.as_deref())
            .map_err(ChatHistoryManagerError::IllegalState)?;
        match executor {
            Some(binding) => self.bindingStore.create(&draft.id, &binding.nodeId),
            None => self.bindingStore.createLocal(&draft.id),
        }
        .map_err(ChatHistoryManagerError::IllegalState)?;
        self.loadChatHistory(draft.id.clone())?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalState("Committed draft chat was not found".to_string())
        })
    }

    /// Materializes metadata on the executor after Space has installed the
    /// Binding. Reconnects reuse the same chat without changing UI selection.
    pub fn ensureRoutedChat(&self, chatId: String) -> ChatHistoryManagerResult<()> {
        self.bindingStore
            .binding(&chatId)
            .map_err(ChatHistoryManagerError::IllegalState)?;
        if self.chatDao.getChatById(&chatId)?.is_none() {
            self.createChatWithId(chatId, "Edge Chat".into(), false)?;
        }
        Ok(())
    }

    /// Opens the local replica. Only the first creation selects a default worker.
    pub fn ensureMossChat(&self, nodeId: &str) -> ChatHistoryManagerResult<()> {
        let chatId = MOSS_CHAT_ID;
        if self.bindingStore.bindingOptional(chatId)
            .map_err(ChatHistoryManagerError::IllegalState)?.is_none() {
            self.bindingStore.create(chatId, nodeId)
                .map_err(ChatHistoryManagerError::IllegalState)?;
        }
        if self.chatDao.getChatById(chatId)?.is_none() {
            self.createChatWithId(chatId.to_string(), "moss".into(), false)?;
        }
        Ok(())
    }

    /// Creates only executor routing metadata using a real host-supplied chat id.
    fn createChatWithId(
        &self,
        chatId: String,
        title: String,
        createBinding: bool,
    ) -> ChatHistoryManagerResult<ChatHistory> {
        let draft = ChatEntity::new(chatId, title, currentTimeMillis()).toChatHistory(Vec::new());
        self.syncStore.commitChatDraft(&draft, None)?;
        if createBinding {
            self.createBinding(&draft.id)?;
        }
        Ok(draft)
    }

    /// Updates the workspace id bound to a chat.
    pub fn updateChatWorkspaceId(
        &self,
        chatId: String,
        workspaceId: Option<String>,
    ) -> ChatHistoryManagerResult<()> {
        if let Some(workspaceId) = workspaceId.as_ref() {
            let workspace = self.workspaceStore.getById(workspaceId)?.ok_or_else(|| {
                ChatHistoryManagerError::IllegalArgument(format!(
                    "workspace does not exist: {workspaceId}"
                ))
            })?;
            workspace
                .validate()
                .map_err(ChatHistoryManagerError::IllegalArgument)?;
        }
        self.chatDao
            .updateChatWorkspaceId(&chatId, workspaceId, currentTimeMillis())?;
        self.recordChatMetadata(&chatId)?;
        Ok(())
    }

    /// Loads every persisted workspace.
    pub fn listWorkspaces(&self) -> ChatHistoryManagerResult<Vec<Workspace>> {
        Ok(self.workspaceStore.getAll()?)
    }

    /// Loads one workspace by id.
    pub fn getWorkspace(&self, workspaceId: &str) -> ChatHistoryManagerResult<Option<Workspace>> {
        Ok(self.workspaceStore.getById(workspaceId)?)
    }

    /// Loads the workspace bound to a chat.
    pub fn getWorkspaceForChat(&self, chatId: &str) -> ChatHistoryManagerResult<Option<Workspace>> {
        let chat = self.chatDao.getChatById(chatId)?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!("Chat does not exist: {chatId}"))
        })?;
        let Some(workspaceId) = chat.workspaceId else {
            return Ok(None);
        };
        Ok(self.workspaceStore.getById(&workspaceId)?)
    }

    /// Creates a named workspace with the supplied folders.
    pub fn createWorkspace(
        &self,
        name: String,
        folders: Vec<WorkspaceFolder>,
    ) -> ChatHistoryManagerResult<Workspace> {
        let timestamp = currentTimeMillis();
        let workspace = Workspace {
            id: Uuid::new_v4().to_string(),
            name,
            folders,
            createdAt: timestamp,
            updatedAt: timestamp,
        };
        workspace
            .validate()
            .map_err(ChatHistoryManagerError::IllegalArgument)?;
        Ok(self.workspaceStore.upsert(workspace)?)
    }

    /// Persists an existing workspace record.
    pub fn upsertWorkspace(&self, workspace: Workspace) -> ChatHistoryManagerResult<Workspace> {
        workspace
            .validate()
            .map_err(ChatHistoryManagerError::IllegalArgument)?;
        Ok(self.workspaceStore.upsert(workspace)?)
    }

    /// Renames a workspace.
    pub fn renameWorkspace(
        &self,
        workspaceId: String,
        name: String,
    ) -> ChatHistoryManagerResult<Workspace> {
        let mut workspace = self.workspaceStore.getById(&workspaceId)?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!(
                "workspace does not exist: {workspaceId}"
            ))
        })?;
        workspace.name = name;
        workspace.updatedAt = currentTimeMillis();
        workspace
            .validate()
            .map_err(ChatHistoryManagerError::IllegalArgument)?;
        Ok(self.workspaceStore.upsert(workspace)?)
    }

    /// Adds a folder to an existing workspace.
    ///
    /// Mounting stays idempotent: a path that is already mounted under another
    /// name leaves the workspace untouched, and a known folder name whose path
    /// changed is rebound instead of failing validation with a duplicate name.
    pub fn addWorkspaceFolder(
        &self,
        workspaceId: String,
        folder: WorkspaceFolder,
    ) -> ChatHistoryManagerResult<Workspace> {
        let mut workspace = self.workspaceStore.getById(&workspaceId)?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!(
                "workspace does not exist: {workspaceId}"
            ))
        })?;
        if !workspace.mountFolder(folder) {
            return Ok(workspace);
        }
        workspace.updatedAt = currentTimeMillis();
        workspace
            .validate()
            .map_err(ChatHistoryManagerError::IllegalArgument)?;
        Ok(self.workspaceStore.upsert(workspace)?)
    }

    /// Removes a folder from an existing workspace.
    pub fn removeWorkspaceFolder(
        &self,
        workspaceId: String,
        folderName: String,
    ) -> ChatHistoryManagerResult<Workspace> {
        let mut workspace = self.workspaceStore.getById(&workspaceId)?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!(
                "workspace does not exist: {workspaceId}"
            ))
        })?;
        let originalLen = workspace.folders.len();
        workspace.folders.retain(|folder| folder.name != folderName);
        if workspace.folders.len() == originalLen {
            return Err(ChatHistoryManagerError::IllegalArgument(format!(
                "workspace folder not found: {folderName}"
            )));
        }
        workspace.updatedAt = currentTimeMillis();
        workspace
            .validate()
            .map_err(ChatHistoryManagerError::IllegalArgument)?;
        Ok(self.workspaceStore.upsert(workspace)?)
    }

    /// Selects the first working directory without changing folder identities or mounts.
    pub fn setPrimaryWorkspaceFolder(
        &self,
        workspaceId: String,
        folderName: String,
    ) -> ChatHistoryManagerResult<Workspace> {
        let mut workspace = self.workspaceStore.getById(&workspaceId)?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!(
                "workspace does not exist: {workspaceId}"
            ))
        })?;
        let index = workspace
            .folders
            .iter()
            .position(|folder| folder.name == folderName)
            .ok_or_else(|| {
                ChatHistoryManagerError::IllegalArgument(format!(
                    "workspace folder not found: {folderName}"
                ))
            })?;
        if index == 0 {
            return Ok(workspace);
        }
        let folder = workspace.folders.remove(index);
        workspace.folders.insert(0, folder);
        workspace.updatedAt = currentTimeMillis();
        self.upsertWorkspace(workspace)
    }

    /// Deletes a workspace that is not bound to any chat.
    pub fn deleteWorkspace(&self, workspaceId: String) -> ChatHistoryManagerResult<()> {
        let bound = self
            .chatDao
            .getAllChatsDirectly()?
            .into_iter()
            .any(|chat| chat.workspaceId.as_deref() == Some(workspaceId.as_str()));
        if bound {
            return Err(ChatHistoryManagerError::IllegalArgument(format!(
                "workspace is bound to a chat: {workspaceId}"
            )));
        }
        self.workspaceStore.delete(&workspaceId)?;
        Ok(())
    }

    /// Loads the title for a chat id.
    pub fn getChatTitle(&self, chatId: String) -> ChatHistoryManagerResult<Option<String>> {
        Ok(self.chatDao.getChatById(&chatId)?.map(|chat| chat.title))
    }

    /// Reads a validated tool page without loading inactive revisions or private part data.
    pub fn loadChatTranscriptRange(
        &self, chatId: &str, descending: bool, offset: i32, limit: i32,
        filter: crate::dao::MessageDao::TranscriptFilter,
    ) -> ChatHistoryManagerResult<Vec<crate::dao::MessageDao::MessageTranscriptRow>> {
        Ok(self.messageDao.transcriptRange(chatId, descending, offset, limit, filter)?)
    }

    /// Loads hydrated messages inside an inclusive zero-based index range.
    pub fn loadChatMessagesRange(
        &self,
        chatId: String,
        order: String,
        start: i32,
        end: i32,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        if start < 0 || end < start {
            return Err(ChatHistoryManagerError::IllegalArgument(
                "range requires 0 <= start <= end".to_string(),
            ));
        }
        let limit = end
            .checked_sub(start)
            .and_then(|value| value.checked_add(1))
            .ok_or_else(|| {
                ChatHistoryManagerError::IllegalArgument(
                    "range length exceeds supported integer limits".to_string(),
                )
            })?;
        let direction = match order.trim().to_lowercase().as_str() {
            "asc" => "ASC",
            "desc" => "DESC",
            value => {
                return Err(ChatHistoryManagerError::IllegalArgument(format!(
                    "order must be asc/desc, got {value}"
                )))
            }
        };
        let sql = format!("SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp {direction} LIMIT ?2 OFFSET ?3");
        self.loadMessagesSnapshot(&chatId, &sql, sqliteParams![chatId, limit, start])
    }

    /// Searches message content and returns matching chat ids.
    pub fn searchChatIdsByContent(
        &self,
        query: String,
    ) -> ChatHistoryManagerResult<HashSet<String>> {
        if query.trim().is_empty() {
            return Ok(HashSet::new());
        }
        let escapedQuery = query
            .trim()
            .replace('\\', "\\\\")
            .replace('%', "\\%")
            .replace('_', "\\_");
        Ok(self
            .messageDao
            .searchChatIdsByContent(&escapedQuery)?
            .into_iter()
            .collect())
    }

    /// Loads branch chats for a parent chat id.
    pub fn getBranches(&self, parentChatId: String) -> ChatHistoryManagerResult<Vec<ChatHistory>> {
        Ok(self
            .chatDao
            .getBranchesByParentId(&parentChatId)?
            .into_iter()
            .map(|entity| entity.toChatHistory(Vec::new()))
            .collect())
    }

    /// Reads branch chat histories for a parent chat id.
    pub fn getBranchesFlow(
        &self,
        parentChatId: String,
    ) -> ChatHistoryManagerResult<Vec<ChatHistory>> {
        self.getBranches(parentChatId)
    }

    /// Returns the latest summary-message timestamp in a chat.
    pub fn getLatestSummaryTimestamp(
        &self,
        chatId: String,
    ) -> ChatHistoryManagerResult<Option<i64>> {
        Ok(self.messageDao.getLatestSummaryTimestamp(&chatId)?)
    }

    /// Loads non-summary messages after the latest summary in a timestamp range.
    pub fn loadMessagesAfterLatestSummaryInRange(
        &self,
        chatId: String,
        beforeTimestampExclusive: Option<i64>,
        upToTimestampInclusive: Option<i64>,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(
            &chatId,
            MESSAGES_AFTER_SUMMARY_IN_RANGE_SQL,
            sqliteParams![chatId, beforeTimestampExclusive, upToTimestampInclusive],
        )
    }

    /// Returns whether a chat contains at least one user message.
    pub fn hasUserMessage(&self, chatId: String) -> ChatHistoryManagerResult<bool> {
        Ok(self.messageDao.existsUserMessage(&chatId)?)
    }

    /// Checks for a newer committed user turn without loading conversation messages.
    pub fn hasUserMessageAfter(&self, chatId: &str, timestamp: i64) -> ChatHistoryManagerResult<bool> {
        Ok(self.messageDao.existsUserMessageAfterTimestamp(chatId, timestamp)?)
    }

    /// A transport replay must find its original input even after other devices
    /// have appended messages. Check the native owner as well as the request ID.
    pub fn mossSubmissionTimestamp(&self, node: &str, id: &str) -> ChatHistoryManagerResult<Option<i64>> {
        let rows = self.database.store().queryRows(
            "SELECT timestamp, pluginExtensions FROM messages WHERE chatId = ?1 AND sender = 'user'
             AND instr(pluginExtensions, ?2) > 0 ORDER BY timestamp DESC",
            sqliteParams![MOSS_CHAT_ID, id],
        )?;
        for row in rows {
            let values = crate::PluginExtensions::decodePluginExtensions(&row.get::<_, String>(1)?)?;
            if values.get("host.moss.turn").is_some_and(|turn| turn["id"] == id && turn["worker"] == node) {
                return Ok(Some(row.get(0)?));
            }
        }
        Ok(None)
    }

    /// Page the selected MOSS deliveries without hydrating message parts, alternate
    /// replies, or tool logs. The cursor is exclusive so new replies do not move it.
    pub fn mossArtifactPage(
        &self, before: Option<i64>, limit: i32,
    ) -> ChatHistoryManagerResult<Vec<(i64, serde_json::Value)>> {
        let rows = self.database.store().queryRows(r#"
            WITH selected AS (
                SELECT m.timestamp AS at_ms,
                    CASE WHEN m.selectedVariantIndex = 0 THEN m.pluginExtensions
                         ELSE v.pluginExtensions END AS extensions
                FROM messages m LEFT JOIN message_variants v
                    ON v.chatId = m.chatId AND v.messageTimestamp = m.timestamp
                    AND v.variantIndex = m.selectedVariantIndex AND m.selectedVariantIndex > 0
                WHERE m.chatId = ?1 AND m.sender = 'ai' AND m.displayMode != 'HIDDEN_PLACEHOLDER'
                    AND m.timestamp < ?2
            )
            SELECT at_ms, json_extract(extensions, '$."host.moss.artifacts".items')
            FROM selected
            WHERE instr(extensions, 'host.moss.artifacts') > 0
                AND json_array_length(extensions, '$."host.moss.artifacts".items') > 0
            ORDER BY at_ms DESC LIMIT ?3"#,
            sqliteParams![MOSS_CHAT_ID, before.unwrap_or(i64::MAX), limit.clamp(1, 25)],
        )?;
        let mut page = Vec::with_capacity(rows.len());
        for row in rows {
            let items = serde_json::from_str(&row.get::<_, String>(1)?)
                .map_err(|e| ChatHistoryManagerError::IllegalState(e.to_string()))?;
            page.push((row.get(0)?, items));
        }
        Ok(page)
    }

    /// Only this device can settle an unfinished stream it owned before restart.
    pub fn interruptedMossMessages(&self, worker: &str) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        let rows = self.database.store().queryRows(
            "SELECT timestamp, pluginExtensions FROM messages WHERE chatId = ?1 AND sender = 'ai'
             AND completedAt = 0 AND selectedVariantIndex = 0 AND instr(pluginExtensions, 'host.moss.turn') > 0",
            sqliteParams![MOSS_CHAT_ID],
        )?;
        let mut timestamps = Vec::new();
        for row in rows {
            let values = crate::PluginExtensions::decodePluginExtensions(&row.get::<_, String>(1)?)?;
            if values.get("host.moss.turn").is_some_and(|turn| turn["worker"] == worker
                && matches!(turn["status"].as_str(), Some("streaming" | "settling"))) {
                timestamps.push(row.get(0)?);
            }
        }
        self.loadMessagesByTimestamp(MOSS_CHAT_ID, &timestamps)
    }

    /// Reads a bounded window of selected, visible replies without loading historical
    /// tool payloads, provider replay data, reasoning, or alternate revision bodies.
    pub fn loadMossPromptMessages(&self, through: i64, limit: i32) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.moss_window(through, limit.clamp(0, MOSS_PROMPT_ROWS), false)
    }

    fn moss_window(&self, through: i64, limit: i32, inputs_only: bool) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        let (messages, variants, parts) = self.database.store().transaction(|tx| {
            let rows = tx.queryRows(r#"
                WITH checkpoint AS (
                    SELECT MAX(timestamp) AS boundary FROM messages
                    WHERE chatId = ?1 AND sender = 'summary' AND timestamp <= ?2
                ), recent AS (
                    SELECT timestamp FROM messages CROSS JOIN checkpoint
                    WHERE chatId = ?1 AND timestamp <= ?2 AND displayMode != 'HIDDEN_PLACEHOLDER'
                        AND sender IN ('user', 'ai') AND (boundary IS NULL OR timestamp > boundary)
                    ORDER BY timestamp DESC LIMIT ?3
                )
                SELECT * FROM messages WHERE chatId = ?1 AND timestamp IN (
                    SELECT timestamp FROM recent UNION ALL SELECT boundary FROM checkpoint
                ) AND (?4 = 0 OR (sender = 'user' AND selectedVariantIndex = 0))
                ORDER BY timestamp"#, sqliteParams![MOSS_CHAT_ID, through, limit, i32::from(inputs_only)])?;
            let messages = rows.iter().map(mapMessageEntity).collect::<Result<Vec<_>, _>>()?;
            let mut variants = Vec::new();
            let mut parts = Vec::new();
            if !messages.is_empty() {
                let slots = vec!["?"; messages.len()].join(",");
                let mut params = sqliteParams![MOSS_CHAT_ID];
                params.extend(messages.iter().map(|m| crate::SqliteStore::toSqliteValue(&m.timestamp)));
                // Hydration needs the metadata count even when the user reselects
                // the base answer. Only the selected body is fetched below.
                if !inputs_only {
                    variants = tx.queryRows(&format!("SELECT * FROM message_variants
                        WHERE chatId = ? AND messageTimestamp IN ({slots})"), params.clone())?
                        .iter().map(crate::dao::MessageVariantDao::mapMessageVariantEntity)
                        .collect::<Result<Vec<_>, _>>()?;
                }
                // A tool can have preliminary speech before its last call. Keep only
                // the final answer, just like the Moss transcript.
                let rows = tx.queryRows(&format!("WITH selected AS (
                        SELECT timestamp, sender, selectedVariantIndex FROM messages
                        WHERE chatId = ?1 AND timestamp IN ({slots})
                    ), final AS (
                        SELECT m.timestamp, m.selectedVariantIndex,
                            CASE WHEN m.sender = 'ai' THEN (
                                SELECT MAX(t.sequence) FROM message_parts t
                                WHERE t.chatId = ?1 AND t.messageTimestamp = m.timestamp
                                    AND t.variantIndex = m.selectedVariantIndex
                                    AND t.kind IN ('tool_call', 'tool_result')
                            ) END AS boundary
                        FROM selected m
                    )
                    SELECT p.messageTimestamp, p.variantIndex, p.sequence, p.partId, p.content
                    FROM final f JOIN message_parts p ON p.chatId = ?1 AND p.messageTimestamp = f.timestamp
                        AND p.variantIndex = f.selectedVariantIndex
                    WHERE p.kind = 'markdown' AND p.incomplete = 0
                        AND (f.boundary IS NULL OR p.sequence > f.boundary)
                    ORDER BY p.messageTimestamp, p.sequence"), params)?;
                for row in rows {
                    let part = MessagePart::markdown(row.get(3)?, row.get(2)?, row.get(4)?);
                    parts.push(MessagePartEntity::fromMessagePart(
                        MOSS_CHAT_ID.into(), row.get(0)?, row.get(1)?, part,
                    ));
                }
            }
            Ok((messages, variants, parts))
        })?;
        self.hydrateMessages(messages, variants, parts)
    }

    /// Loads runtime-visible messages for model context.
    pub fn loadRuntimeChatMessages(
        &self,
        chatId: String,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(&chatId,
            RUNTIME_CHAT_MESSAGES_SQL,
            sqliteParams![chatId])
    }

    /// Loads model context through a historical message, including the summary at that point.
    pub fn loadRuntimeChatMessagesUpTo(
        &self,
        chatId: String,
        upToTimestampInclusive: i64,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(&chatId,
            RUNTIME_CHAT_MESSAGES_UP_TO_SQL,
            sqliteParams![chatId, upToTimestampInclusive])
    }

    /// Counts later persisted messages without hydrating previews, parts or variants.
    pub fn loadChatMessageDepths(&self, chatId: &str, timestamps: &[i64]) -> ChatHistoryManagerResult<Vec<i32>> {
        timestamps.iter().map(|timestamp| {
            Ok(self.messageDao.countMessagesAfterTimestamp(chatId, *timestamp)?)
        }).collect()
    }

    /// Reads the global message index with bounded previews and no hydrated message bodies.
    pub fn loadChatMessageLocatorPreviews(
        &self,
        chatId: String,
        query: String,
    ) -> ChatHistoryManagerResult<Vec<ChatMessageLocatorPreview>> {
        Ok(self.messageDao.getMessageLocatorIndex(
            &chatId, query.trim(), LOCATOR_PREVIEW_CHAR_COUNT,
        )?)
    }

    /// Resolves one exact persisted message position without reading its body.
    pub fn loadChatMessageIndexPosition(&self, chatId: &str, timestamp: i64) -> ChatHistoryManagerResult<Option<i32>> {
        Ok(self.messageDao.getMessageIndexPosition(chatId, timestamp)?)
    }

    /// Scans the timestamp index without hydrating message bodies. A replica
    /// can receive older messages after a later timestamp was already consumed.
    pub fn messageTimestampsInRange(
        &self, chatId: &str, after: i64, through: i64, limit: i32,
    ) -> ChatHistoryManagerResult<Vec<i64>> {
        let rows = self.database.store().queryRows(
            "SELECT timestamp FROM messages WHERE chatId = ?1 AND timestamp > ?2 AND timestamp <= ?3 ORDER BY timestamp LIMIT ?4",
            sqliteParams![chatId, after, through, limit],
        )?;
        Ok(rows.iter().map(|row| row.get(0)).collect::<Result<Vec<i64>, SqliteStoreError>>()?)
    }

    /// The foreground time extension only needs timestamps, including across a summary.
    pub fn mossRecentUserTimes(&self) -> ChatHistoryManagerResult<Vec<i64>> {
        let rows = self.database.store().queryRows(
            "SELECT timestamp FROM messages WHERE chatId = ?1 AND sender = 'user' AND displayMode != 'HIDDEN_PLACEHOLDER' ORDER BY timestamp DESC LIMIT 8",
            sqliteParams![MOSS_CHAT_ID],
        )?;
        Ok(rows.iter().map(|row| row.get(0)).collect::<Result<Vec<i64>, SqliteStoreError>>()?)
    }

    /// A narrow ToolPkg projection. Never materialize the message body or
    /// history page for a time-only consumer, even across long summaries.
    pub fn mossPluginUserTimes(&self, since: i64) -> ChatHistoryManagerResult<Vec<i64>> {
        let rows = self.database.store().queryRows(r#"
            SELECT timestamp FROM messages
            WHERE chatId = ?1 AND timestamp > ?2 AND sender = 'user'
              AND displayMode != 'HIDDEN_PLACEHOLDER' AND selectedVariantIndex = 0
              AND json_extract(pluginExtensions,'$."host.moss.turn".status') = 'accepted'
              AND json_extract(pluginExtensions,'$."host.moss.turn".userTimestamp') = timestamp
              AND length(json_extract(pluginExtensions,'$."host.moss.turn".id')) > 0
              AND length(json_extract(pluginExtensions,'$."host.moss.turn".worker')) > 0
              AND length(json_extract(pluginExtensions,'$."host.moss.turn".inputDigest')) = 64
              AND json_type(pluginExtensions,'$."host.moss.intervention"') IS NULL
            ORDER BY timestamp DESC LIMIT 2"#, sqliteParams![MOSS_CHAT_ID, since])?;
        Ok(rows.iter().map(|row|row.get(0)).collect::<Result<Vec<i64>, SqliteStoreError>>()?)
    }

    /// Loads just the selected identities in chronological order.
    pub fn loadMessagesByTimestamp(
        &self, chatId: &str, timestamps: &[i64],
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        if timestamps.is_empty() { return Ok(Vec::new()); }
        self.read_snapshot(|| self.messageDao.selected_snapshot(chatId, timestamps))
    }

    /// Loads hydrated messages after a timestamp in ascending order.
    pub fn loadChatMessagesAscAfter(
        &self,
        chatId: String,
        afterTimestampExclusive: i64,
        limit: i32,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(&chatId,
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp > ?2 ORDER BY timestamp ASC LIMIT ?3",
            sqliteParams![chatId, afterTimestampExclusive, limit])
    }

    /// Loads older messages before a timestamp for paged history views.
    pub fn loadOlderChatMessages(
        &self,
        chatId: String,
        beforeTimestampExclusive: i64,
        limit: i32,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        let mut messages = self.loadMessagesSnapshot(&chatId,
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp < ?2 ORDER BY timestamp DESC LIMIT ?3",
            sqliteParams![chatId, beforeTimestampExclusive, limit])?;
        messages.reverse();
        Ok(messages)
    }

    /// Returns whether a chat has messages before a timestamp.
    pub fn hasMessagesBefore(
        &self,
        chatId: String,
        beforeTimestampExclusive: i64,
    ) -> ChatHistoryManagerResult<bool> {
        Ok(self
            .messageDao
            .existsMessagesBeforeTimestamp(&chatId, beforeTimestampExclusive)?)
    }

    /// Returns whether a chat has messages after a timestamp.
    pub fn hasMessagesAfter(
        &self,
        chatId: String,
        afterTimestampExclusive: i64,
    ) -> ChatHistoryManagerResult<bool> {
        Ok(self
            .messageDao
            .existsMessagesAfterTimestamp(&chatId, afterTimestampExclusive)?)
    }

    /// Loads messages in descending timestamp order.
    pub fn loadChatMessagesDesc(
        &self,
        chatId: String,
        limit: i32,
        beforeTimestampExclusive: Option<i64>,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        match beforeTimestampExclusive {
            Some(timestamp) => self.loadMessagesSnapshot(&chatId,
                "SELECT * FROM messages WHERE chatId = ?1 AND timestamp < ?2 ORDER BY timestamp DESC LIMIT ?3",
                sqliteParams![chatId, timestamp, limit]),
            None => self.loadMessagesSnapshot(&chatId,
                "SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp DESC LIMIT ?2",
                sqliteParams![chatId, limit]),
        }
    }

    /// Loads messages in descending order up to an inclusive timestamp.
    pub fn loadChatMessagesDescUpTo(
        &self,
        chatId: String,
        maxTimestampInclusive: i64,
        limit: i32,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(&chatId,
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp <= ?2 ORDER BY timestamp DESC LIMIT ?3",
            sqliteParams![chatId, maxTimestampInclusive, limit])
    }

    /// Renames role names stored in message rows.
    pub fn renameRoleNameInMessages(
        &self,
        oldName: String,
        newName: String,
    ) -> ChatHistoryManagerResult<i32> {
        Ok(self.messageDao.renameRoleName(&oldName, &newName)?)
    }

    /// Sums persisted input and cached input tokens across measured messages in a chat.
    pub fn getChatCachedTokenTotals(
        &self,
        chatId: &str,
    ) -> ChatHistoryManagerResult<(i64, i64)> {
        Ok(self.messageDao.getChatCachedTokenTotals(chatId)?)
    }

    fn touchChatMetadata(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        if let Some(chat) = self.chatDao.getChatById(chatId)? {
            self.chatDao.updateChatMetadata(
                chatId,
                chat.title,
                currentTimeMillis(),
                chat.inputTokens,
                chat.outputTokens,
                chat.currentWindowSize,
            )?;
        }
        Ok(())
    }

    fn recordChatMetadata(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordChatMetadata(chatId)?;
        Ok(())
    }

    /// Creates the local initial Binding for one newly created chat key.
    fn createBinding(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        self.bindingStore
            .createLocal(chatId)
            .map_err(ChatHistoryManagerError::IllegalState)?;
        Ok(())
    }

    /// Deletes the Binding associated with one deleted chat key.
    fn deleteBinding(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        self.bindingStore
            .delete(chatId)
            .map_err(ChatHistoryManagerError::IllegalState)?;
        Ok(())
    }

    fn recordMessageSnapshot(&self, chatId: &str, timestamp: i64) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordMessageSnapshot(chatId, timestamp)?;
        Ok(())
    }

}

#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
/// Counts chat import outcomes by operation type.
pub struct ChatImportResult {
    pub new: i32,
    pub updated: i32,
    pub skipped: i32,
}

impl ChatImportResult {
    /// Returns the total number of imported, updated, and skipped chats.
    pub fn total(&self) -> i32 {
        self.new + self.updated
    }
}

fn currentTimeMillis() -> i64 {
    operit_host_api::TimeUtils::currentTimeMillis()
}

/// Projects workspace names and primary paths from the current workspace records.
fn attachWorkspaceNames(
    workspaces: Vec<Workspace>,
    chatEntities: Vec<ChatEntity>,
    messageCounts: &HashMap<String, i64>,
) -> Vec<ChatHistory> {
    let workspaces = workspaces
        .into_iter()
        .map(|workspace| (workspace.id.clone(), workspace))
        .collect::<HashMap<_, _>>();
    chatEntities
        .into_iter()
        .map(|chatEntity| {
            let workspace = chatEntity
                .workspaceId
                .as_ref()
                .and_then(|workspaceId| workspaces.get(workspaceId));
            let mut history = chatEntity.toChatHistory(Vec::new());
            history.workspaceName = workspace.map(|item| item.name.clone());
            history.workspacePrimaryPath = workspace.map(|item| item.primaryFolder().path.clone());
            history.messageCount = messageCounts.get(&chatEntity.id).copied().unwrap_or(0);
            history
        })
        .collect()
}

#[cfg(test)]
#[path = "ChatHistoryManagerTests.rs"]
mod tests;

#[path = "ChatHistoryExtensions.rs"]
mod plugin_extensions;

#[cfg(test)]
#[path = "ChatHistoryExtensionTests.rs"]
mod extension_tests;
