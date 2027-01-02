use std::collections::{BTreeMap, HashMap, HashSet};
use std::sync::{Arc, Weak};

use arc_swap::ArcSwapOption;
use tokio::sync::{mpsc, oneshot, OnceCell};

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
use crate::SqliteStore::{MessageChange, SqliteRowGet, SqliteStore, SqliteStoreError, SqliteValue};
use operit_model::ChatEntity::ChatEntity;
use operit_model::ChatHistory::ChatHistory;
use operit_model::ChatHistoryListItem::ChatHistoryListItem;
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
async fn deleteMessageVariantRevision(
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
    }).await?;
    Ok(())
}

type Checkpoint = (String, ChatMessage, oneshot::Sender<ChatHistoryManagerResult<MessageChange>>);
type CheckpointSender = mpsc::UnboundedSender<Checkpoint>;

/// Repository for chats, messages, variants, branches, and sync recording.
#[derive(Clone)]
pub struct ChatHistoryManager {
    database: Arc<AppDatabase>,
    chatDao: ChatDao,
    workspaceStore: WorkspacePreferenceStore,
    messageDao: MessageDao,
    messageVariantDao: MessageVariantDao,
    syncStore: SqlChatSyncStore,
    checkpoints: Arc<OnceCell<CheckpointSender>>,
    bindingStore: CoreNodeBindingStore,
    chatHistoriesFlow: StateFlow<Vec<ChatHistory>>,
    currentChatIdDataStore: CoreNodeStateStore,
    storageHost: Arc<dyn RuntimeStorageHost>,
    pub currentChatIdFlow: StateFlow<Option<String>>,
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
    pub async fn getInstanceWithStorage(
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
        let manager = Self::createWithStorage(storageHost, sqliteHost, paths).await?;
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
    async fn create(paths: RuntimeStorePaths) -> ChatHistoryManagerResult<Self> {
        Self::createWithStorage(
            crate::RuntimeStorageHost::defaultRuntimeStorageHost(),
            crate::RuntimeStorageHost::defaultRuntimeSqliteHost(),
            paths,
        ).await
    }

    /// Opens database handles and the persisted current-chat selection flow.
    async fn createWithStorage(
        storageHost: Arc<dyn RuntimeStorageHost>,
        sqliteHost: Arc<dyn operit_host_api::RuntimeSqliteHost>,
        paths: RuntimeStorePaths,
    ) -> ChatHistoryManagerResult<Self> {
        let currentChatIdDataStore = CoreNodeStateStore::newWithStorage(
            storageHost.clone(),
            crate::RuntimeStorageHost::runtimeStoragePath(&paths.current_chat_id_preferences_path()),
        );
        let database = AppDatabase::getDatabaseWithStorage(sqliteHost, paths.clone()).await?;
        let chatDao = database.chatDao();
        let workspaceStore = WorkspacePreferenceStore::withStorage(storageHost.clone());
        let messageDao = database.messageDao();
        let messageVariantDao = database.messageVariantDao();
        let syncStore = SqlChatSyncStore::newWithStorage(storageHost.clone(), paths.clone(), &database).await?;
        let bindingStore =
            CoreNodeBindingStore::new(storageHost.clone()).await.map_err(ChatHistoryManagerError::IllegalState)?;
        let workspacesFlow = workspaceStore.allWorkspacesFlow();
        let workspaceStateFlow = workspacesFlow.stateIn(
            CoroutineScope,
            SharingStarted::Lazily,
            workspaceStore.getAll().await?,
        );
        let chatHistoriesFlow = combine3(
            &chatDao.getAllChats().await?,
            &workspaceStateFlow,
            &chatDao.getMessageCountsByChatId().await?,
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
            checkpoints: Default::default(),
            bindingStore,
            chatHistoriesFlow,
            currentChatIdDataStore,
            storageHost,
            currentChatIdFlow,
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
    async fn loadMessagesSnapshot(
        &self,
        chatId: &str,
        sql: &str,
        params: Vec<SqliteValue>,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        let snapshot = operit_host_api::anr::observe(
            "chat.readMessageSnapshot",
            self.messageDao.getSnapshot(chatId, sql, params),
        ).await?;
        operit_host_api::anr::run("chat.hydrateMessages", || {
            self.hydrateMessages(snapshot.messages, snapshot.variants, snapshot.parts)
        })
    }

    /// Converts one chat and its messages into an archive entry.
    async fn buildOperitArchivedChat(
        &self,
        chatHistory: ChatHistory,
    ) -> ChatHistoryManagerResult<OperitArchivedChat> {
        let snapshot = self.messageDao.getSnapshot(&chatHistory.id,
            "SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp ASC",
            sqliteParams![chatHistory.id]).await?;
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
    pub async fn loadChatHistories(&self) -> ChatHistoryManagerResult<Vec<ChatHistory>> {
        let messageCounts = self.chatDao.getMessageCountsByChatIdDirectly().await?;
        Ok(attachWorkspaceNames(
            self.workspaceStore.getAll().await?,
            self.chatDao.getAllChatsDirectly().await?,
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
    pub async fn loadChatHistory(&self, chatId: String) -> ChatHistoryManagerResult<Option<ChatHistory>> {
        let chat = self.chatDao.getChatById(&chatId).await?;
        if chat.is_some() { self.ensureOutputDirectory(&chatId).await?; self.fileDirectoryForChat(&chatId).await?; }
        Ok(chat.map(|chatEntity| chatEntity.toChatHistory(Vec::new())))
    }

    /// Persists inherited output bindings independently of mutable parent links.
    pub async fn ensureOutputDirectory(&self, chatId: &str) -> ChatHistoryManagerResult<String> {
        use crate::ChatOutputStore::{ChatOutputBindingError, ChatOutputStore};

        ChatOutputStore::new(self.storageHost.clone())
            .resolveDirectoryForChat(&self.chatDao, chatId, None)
            .await
            .map_err(|error| match error {
                ChatOutputBindingError::Sqlite(error) => error.into(),
                ChatOutputBindingError::ChatNotFound(id) => {
                    ChatHistoryManagerError::IllegalArgument(format!("Chat not found: {id}"))
                }
                ChatOutputBindingError::Binding(error) => ChatHistoryManagerError::IllegalState(error),
            })
    }

    /// Returns the actual relative-path base without treating outputs as a workspace.
    pub async fn fileDirectoryForChat(&self, chatId: &str) -> ChatHistoryManagerResult<String> {
        let chat = self.chatDao.getChatById(chatId).await?.ok_or_else(|| ChatHistoryManagerError::IllegalArgument("Chat does not exist".into()))?;
        if let Some(id) = chat.workspaceId.as_deref() {
            if let Some(workspace) = self.getWorkspace(id).await? {
                let path = workspace.primaryFolder().path.clone();
                if let Some(storage) = operit_vfs::VfsPath::managedStoragePath(&path) {
                    crate::FileSyncPolicy::FileSyncPolicy::ensure(self.storageHost.as_ref(), &storage)
                        .map_err(ChatHistoryManagerError::IllegalState)?;
                }
                return Ok(path);
            }
        }
        let directory = self.ensureOutputDirectory(chatId).await?;
        crate::ChatOutputStore::ChatOutputStore::new(self.storageHost.clone()).prepare(chatId)
            .map_err(ChatHistoryManagerError::IllegalState)?;
        Ok(directory)
    }

    /// Counts all stored chats.
    pub async fn getTotalChatCount(&self) -> ChatHistoryManagerResult<i32> {
        Ok(self.chatDao.getTotalChatCount().await?)
    }

    /// Counts all stored messages.
    pub async fn getTotalMessageCount(&self) -> ChatHistoryManagerResult<i32> {
        Ok(self.messageDao.getTotalMessageCount().await?)
    }

    /// Counts messages across the complete chat directory.
    pub async fn getMessageCountsByChatId(&self) -> ChatHistoryManagerResult<HashMap<String, i32>> {
        Ok(self
            .messageDao
            .getMessageCountsByChatId().await?
            .into_iter()
            .map(|count| (count.chatId, count.count))
            .collect())
    }

    /// Loads only explicitly selected metadata records without materializing message histories.
    pub async fn getMessageCountsForChats(
        &self,
        ids: &[String],
    ) -> ChatHistoryManagerResult<HashMap<String, i32>> {
        Ok(self
            .messageDao
            .getMessageCountsForChats(ids).await?
            .into_iter()
            .map(|count| (count.chatId, count.count))
            .collect())
    }

    /// Loads only explicitly selected metadata records without materializing message histories.
    pub async fn loadChatHistoriesByIds(
        &self,
        ids: &[String],
    ) -> ChatHistoryManagerResult<Vec<ChatHistory>> {
        Ok(self
            .chatDao
            .getChatsByIds(ids).await?
            .into_iter()
            .map(|chat| chat.toChatHistory(Vec::new()))
            .collect())
    }

    /// Reads the persisted current chat id.
    pub fn currentChatIdFlow(&self) -> ChatHistoryManagerResult<Option<String>> {
        Ok(self.currentChatIdFlow.first()?)
    }

    /// Reads the most recently updated remaining conversation without loading message histories.
    pub async fn mostRecentChatId(&self) -> ChatHistoryManagerResult<Option<String>> {
        Ok(self.chatDao.getMostRecentChatId().await?)
    }

    /// Saves host metadata and message edits without overwriting live namespaces or deleting independent variants.
    async fn saveChatHistoryInternal(&self, history: ChatHistory) -> ChatHistoryManagerResult<()> {
        if self.chatDao.getChatById(&history.id).await?.is_some() {
            self.chatDao
                .updateChats(vec![ChatEntity::fromChatHistory(&history)]).await?;
            for message in history.messages {
                self.updateMessage(history.id.clone(), message).await?;
            }
        } else {
            self.syncStore.commitChatDraft(&history, None).await?;
        }
        Ok(())
    }

    /// Draft creation and individual edits already journal their own message bodies.
    pub async fn saveChatHistory(&self, history: ChatHistory) -> ChatHistoryManagerResult<()> {
        let chatId = history.id.clone();
        let isNewChat = self.chatDao.getChatById(&chatId).await?.is_none();
        self.saveChatHistoryInternal(history).await?;
        if isNewChat {
            self.createBinding(&chatId).await?;
        } else {
            self.recordChatMetadata(&chatId).await?;
        }
        Ok(())
    }

    /// Streams every base message and its variants from one SQLite snapshot in timestamp order.
    /// The emitter runs inside the transaction and must not access the same chat database.
    pub async fn exportChatMessages(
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
        }).await.map_err(|error| error.to_string())
    }

    /// Imports a timestamp-ordered stream into a new chat with bounded message and sync batches.
    /// The reader runs inside the transaction and must not access the same chat database.
    pub async fn importChatMessages(
        &self,
        title: String,
        read: impl FnOnce(&mut dyn FnMut(OperitArchivedMessage) -> Result<(), String>) -> Result<(), String>,
    ) -> Result<String, String> {
        let chat = ChatEntity::create(title);
        self.writeMessageStream(&chat, false, read).await?;
        self.finishChatImport().await;
        Ok(chat.id)
    }

    /// Import a standalone conversation and refresh observers after its commit.
    pub async fn importArchivedChatStream(
        &self, metadata: &OperitArchivedChat,
        read: impl FnOnce(&mut dyn FnMut(OperitArchivedMessage) -> Result<(), String>) -> Result<(), String>,
    ) -> Result<(), String> {
        let result = self.appendArchivedChatStream(metadata, read).await;
        self.finishChatImport().await;
        result
    }

    /// Stream one archive entry. The importer calls finishChatImport after all independent commits.
    pub async fn appendArchivedChatStream(
        &self,
        metadata: &OperitArchivedChat,
        read: impl FnOnce(&mut dyn FnMut(OperitArchivedMessage) -> Result<(), String>) -> Result<(), String>,
    ) -> Result<(), String> {
        if !metadata.messages.is_empty() {
            return Err("Streamed import requires metadata without message bodies".into());
        }
        let chat = ChatEntity::fromChatHistory(&metadata.toChatHistory()?);
        if self.writeMessageStream(&chat, true, read).await? {
            self.createBinding(&chat.id).await.map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// Refresh the sidebar and grouped counts once for the completed import, including partial success.
    pub async fn finishChatImport(&self) {
        if let Err(error) = self.database.store().notifyInvalidated().await {
            operit_util::AppLogger::AppLogger::e("ChatHistoryManager", &format!("Failed to refresh imported chats: {error}"));
        }
    }

    /// Flush message batches and report whether the transaction created the chat.
    async fn writeMessageStream(
        &self,
        chat: &ChatEntity,
        restore: bool,
        read: impl FnOnce(&mut dyn FnMut(OperitArchivedMessage) -> Result<(), String>) -> Result<(), String>,
    ) -> Result<bool, String> {
        let binding = if restore { None } else { Some(self.bindingStore.prepareLocalCreation(&chat.id).await?) };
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
            if let Some(commit) = binding { commit().map_err(SqliteStoreError::Message)?; }
            Ok(())
        }).await.map_err(|error| error.to_string())
    }

    #[allow(non_snake_case)]
    /// Exports all chats and messages as an Operit chat archive.
    pub async fn exportChatHistoriesToJson(&self) -> ChatHistoryManagerResult<String> {
        let mut chats = Vec::new();
        for chatHistory in self.loadChatHistories().await? {
            chats.push(self.buildOperitArchivedChat(chatHistory).await?);
        }
        let workspaceIds = chats
            .iter()
            .filter_map(|chat| chat.workspaceId.clone())
            .collect::<HashSet<_>>();
        let workspaces = self
            .workspaceStore
            .getAll().await?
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
    pub async fn importChatHistoriesFromJson(
        &self,
        jsonString: String,
    ) -> ChatHistoryManagerResult<ChatImportResult> {
        let archive: OperitChatArchive = serde_json::from_str(&jsonString)
            .map_err(|error| ChatHistoryManagerError::IllegalArgument(error.to_string()))?;
        self.importChatArchive(archive, |_, _, _| {}, |_, error| Err(error)).await
    }

    /// Imports one validated chat archive and reports each persisted chat.
    pub async fn importChatArchiveWithProgress<F>(
        &self,
        archive: OperitChatArchive,
        onChatPersisted: F,
    ) -> ChatHistoryManagerResult<ChatImportResult>
    where
        F: FnMut(usize, usize, usize),
    {
        self.importChatArchive(archive, onChatPersisted, |_, error| Err(error)).await
    }

    /// Imports independent chats in one pass and reports failed chats without interrupting later records.
    pub async fn importChatArchiveWithSkipped<F, S>(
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
        }).await
    }

    /// Validates and imports a chat archive while invoking its persistence callback.
    async fn importChatArchive<F, S>(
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
            .loadChatHistories().await?
            .into_iter()
            .map(|chat| chat.id)
            .collect::<HashSet<_>>();
        let mut counters = ImportCounters {
            newCount: 0,
            updatedCount: 0,
            skippedCount: 0,
        };
        for workspace in archive.workspaces {
            self.upsertWorkspace(workspace).await?;
        }
        let totalChatCount = archive.chats.len();
        let mut processedChatCount = 0;
        for archivedChat in archive.chats {
            let messageCount = archivedChat.messages.len();
            processedChatCount += 1;
            let id = archivedChat.id.clone();
            let isNewChat = !existingIds.contains(&id);
            if let Err(error) = self.saveArchivedChat(archivedChat, isNewChat).await {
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
    async fn saveArchivedChat(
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
            .commitImportedChatRecords(chatEntity, messages, variants, partEntities).await?;
        if createBinding {
            self.createBinding(&chatId).await?;
        }
        Ok(())
    }

    /// Updates the locked state of a chat and records sync metadata.
    pub async fn updateChatLocked(&self, chatId: String, locked: bool) -> ChatHistoryManagerResult<()> {
        self.chatDao
            .updateChatLocked(&chatId, locked, currentTimeMillis()).await?;
        self.recordChatMetadata(&chatId).await?;
        Ok(())
    }

    /// Updates the pinned state of a chat and records sync metadata.
    pub async fn updateChatPinned(&self, chatId: String, pinned: bool) -> ChatHistoryManagerResult<()> {
        self.chatDao
            .updateChatPinned(&chatId, pinned, currentTimeMillis()).await?;
        self.recordChatMetadata(&chatId).await?;
        Ok(())
    }

    /// Detaches a conversation from its parent and publishes the canonical metadata change.
    pub async fn promoteChatToRoot(&self, chatId: String) -> ChatHistoryManagerResult<()> {
        if !self.chatExists(chatId.clone()).await? {
            return Err(ChatHistoryManagerError::IllegalArgument(format!(
                "Chat does not exist: {chatId}"
            )));
        }
        self.ensureOutputDirectory(&chatId).await?;
        self.chatDao.promoteChatToRoot(&chatId, currentTimeMillis()).await?;
        self.recordChatMetadata(&chatId).await?;
        Ok(())
    }

    /// Keeps relative references bound to their saved message revision in every write path.
    async fn bindMessageFileContext(&self, chatId: &str, messageToPersist: &mut ChatMessage) -> ChatHistoryManagerResult<()> {
        let timestamp = messageToPersist.timestamp;
        let variantIndex = messageToPersist.selectedVariantIndex;
        let oldContext = self.database.messagePartDao().fileContext(chatId, timestamp, variantIndex).await?;
        let (base, node) = match oldContext {
            Some(context) => context,
            None => (self.fileDirectoryForChat(chatId).await?, None),
        };
        let node = node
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
    async fn persistMessageLocked(&self, chatId: &str, message: ChatMessage) -> ChatHistoryManagerResult<ChatMessage> {
        self.persistMessageIfHistoryUnchanged(chatId, message, None).await?
            .ok_or_else(|| ChatHistoryManagerError::IllegalState("Unconditional message persistence was skipped".into()))
    }

    /// Persists message metadata, revision parts, chat ordering, and sync state atomically.
    async fn persistMessageIfHistoryUnchanged(
        &self,
        chatId: &str,
        mut messageToPersist: ChatMessage,
        expectedHistory: Option<&[ChatMessage]>,
    ) -> ChatHistoryManagerResult<Option<ChatMessage>> {
        self.prepareMessage(chatId, &mut messageToPersist).await?;
        let persisted = self.syncStore.mutateMessage(chatId, messageToPersist.timestamp, |tx| {
            self.writeMessage(tx, chatId, &mut messageToPersist, expectedHistory)
        }).await?;
        Ok(persisted.map(|()| messageToPersist))
    }

    /// Resolve the file context outside the SQLite writer.
    async fn prepareMessage(&self, chatId: &str, message: &mut ChatMessage) -> ChatHistoryManagerResult<()> {
        if message.selectedVariantIndex < 0 {
            return Err(ChatHistoryManagerError::IllegalArgument("Variant index must be nonnegative".into()));
        }
        self.bindMessageFileContext(chatId, message).await
    }

    /// Apply the same guarded row and part changes to ordinary saves and streaming checkpoints.
    fn writeMessage(&self, transaction: &mut crate::SqliteStore::SqliteTransaction<'_>, chatId: &str,
        message: &mut ChatMessage, expectedHistory: Option<&[ChatMessage]>,
    ) -> Result<Option<((), MessageChange, Vec<MessagePartEntity>)>, SqliteStoreError> {
        let timestamp = message.timestamp;
        let variantIndex = message.selectedVariantIndex;
        let updatedAt = currentTimeMillis();
        let messageParts = std::mem::take(&mut message.parts);
        let messageToPersist = &*message;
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
            let mut entity = MessageEntity::fromChatMessage(chatId.to_string(), messageToPersist.clone(), 0, 0);
            if let Some(saved) = &existing {
                entity.orderIndex = saved.orderIndex;
                entity.messageId = saved.messageId;
                entity.pluginExtensions = saved.pluginExtensions.clone();
            }
            if existing.as_ref() != Some(&entity) {
                transaction.execute(insertMessageSql(false), insertMessageParams(&entity, false)?)?;
            }
            // Ordinary upserts preserve plugin-owned data. Merge only the two editable
            // prompt strings into the current switch row in this same sync transaction.
            if let Some(mut live) = existing.as_ref().filter(|m| m.sender == "switch" && messageToPersist.sender == "switch")
                .map(|m| m.pluginExtensions.clone())
            {
                use operit_model::ChatMessage::{SWITCH_EXTENSION, ENVIRONMENT_EXTENSION};
                for key in [SWITCH_EXTENSION, ENVIRONMENT_EXTENSION] {
                    if let (Some(saved), Some(prompt)) = (live.get_mut(key), messageToPersist.pluginExtensions.get(key).and_then(|v| v.get("prompt")).and_then(|v| v.as_str())) {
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
        let parts = messagePartEntities(chatId, timestamp, variantIndex, &messageParts);
        MessagePartDao::replacePartsInTransaction(transaction, chatId, timestamp, variantIndex, &parts)?;
        let change = if existing.is_none() && messageToPersist.sender == "user" {
            transaction.execute(
                "UPDATE chats SET displayOrder = MIN(-?2, (SELECT MIN(displayOrder) FROM chats) - 1), updatedAt = ?2 WHERE id = ?1",
                sqliteParams![chatId, updatedAt],
            )?;
            MessageChange::Inserted
        } else if existing.is_none() || messageToPersist.sender != "ai" || messageToPersist.completedAt > 0 || variantIndex > 0 {
            transaction.execute("UPDATE chats SET updatedAt = ?2 WHERE id = ?1", sqliteParams![chatId, updatedAt])?;
            if existing.is_none() { MessageChange::Inserted } else { MessageChange::ChatMetadata }
        } else {
            MessageChange::Content
        };
        message.parts = messageParts;
        Ok(Some(((), change, parts)))
    }

    /// Resolves an anchored message timestamp against the current stored neighbors.
    async fn resolveAnchoredMessageLocked(
        &self,
        chatId: &str,
        message: ChatMessage,
        beforeTimestamp: Option<i64>,
        afterTimestamp: Option<i64>,
    ) -> ChatHistoryManagerResult<Option<ChatMessage>> {
        if beforeTimestamp.is_none() && afterTimestamp.is_none() {
            let hasAnyMessages = !self.messageDao.getMessagesForChatAsc(chatId, 1).await?.is_empty();
            return if hasAnyMessages {
                Ok(None)
            } else {
                Ok(Some(message))
            };
        }

        let beforeMessage = if let Some(beforeTimestamp) = beforeTimestamp {
            self.messageDao
                .getMessageByTimestamp(chatId, beforeTimestamp).await?
        } else if let Some(afterTimestamp) = afterTimestamp {
            self.messageDao
                .getMessagesForChatBeforeTimestampExclusiveDesc(chatId, afterTimestamp, 1).await?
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
                ).await?
                .into_iter()
                .next()
        } else if let Some(afterTimestamp) = afterTimestamp {
            self.messageDao
                .getMessageByTimestamp(chatId, afterTimestamp).await?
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
    pub async fn addSummaryMessageBetweenSliceNeighbors(
        &self,
        chatId: String,
        message: ChatMessage,
        beforeTimestamp: Option<i64>,
        afterTimestamp: Option<i64>,
        expectedHistory: Option<&[ChatMessage]>,
    ) -> ChatHistoryManagerResult<Option<ChatMessage>> {
        let beforeMessage = if let Some(beforeTimestamp) = beforeTimestamp {
            self.messageDao
                .getMessageByTimestamp(&chatId, beforeTimestamp).await?
        } else if let Some(afterTimestamp) = afterTimestamp {
            self.messageDao
                .getMessagesForChatBeforeTimestampExclusiveDesc(&chatId, afterTimestamp, 1).await?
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
                ).await?
                .into_iter()
                .next()
        } else if let Some(afterTimestamp) = afterTimestamp {
            self.messageDao
                .getMessageByTimestamp(&chatId, afterTimestamp).await?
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
            self.resolveAnchoredMessageLocked(&chatId, message, beforeTimestamp, afterTimestamp).await?;
        if let Some(messageToPersist) = messageToPersist {
            self.persistMessageIfHistoryUnchanged(&chatId, messageToPersist, expectedHistory).await
        } else {
            Ok(None)
        }
    }

    /// Adds or replaces a message in a chat and records message sync state.
    pub async fn addMessage(
        &self,
        chatId: String,
        message: ChatMessage,
    ) -> ChatHistoryManagerResult<ChatMessage> {
        self.persistMessageLocked(&chatId, message).await
    }

    /// Tool callers only update display order.
    pub async fn updateChatOrder(&self, chatIds: Vec<String>) -> ChatHistoryManagerResult<()> {
        self.updateChatOrderWithMove(chatIds, None).await.map(|_| ())
    }

    /// Persists ordering and the moved row's placement in one batch. All other
    /// fields come from storage, including the full (possibly collapsed) branch.
    pub async fn updateChatOrderWithMove(
        &self,
        chatIds: Vec<String>,
        moved: Option<&ChatHistoryListItem>,
    ) -> ChatHistoryManagerResult<Vec<String>> {
        let rows = self.chatDao.getAllChatsDirectly().await?;
        self.applyChatOrder(rows, chatIds, moved.as_slice()).await
    }

    /// Exchanges both slots from the same persisted snapshot, keeping each branch intact.
    pub async fn swapChatPositions(&self, chatId: &str, targetId: &str) -> ChatHistoryManagerResult<Vec<String>> {
        use ChatHistoryManagerError::IllegalArgument;
        if chatId == targetId {
            return Err(IllegalArgument("Cannot swap a chat with itself".into()));
        }
        let rows = self.chatDao.getAllChatsDirectly().await?;
        let index = |id: &str| rows.iter().position(|chat| chat.id == id)
            .ok_or_else(|| IllegalArgument(format!("Chat does not exist: {id}")));
        let (from, to) = (index(chatId)?, index(targetId)?);
        let mut ids: Vec<_> = rows.iter().map(|chat| chat.id.clone()).collect();
        ids.swap(from, to);
        let mut first = ChatHistoryListItem::fromChatHistory(&rows[from].toChatHistory(Vec::new()));
        let mut second = ChatHistoryListItem::fromChatHistory(&rows[to].toChatHistory(Vec::new()));
        std::mem::swap(&mut first.id, &mut second.id);
        self.applyChatOrder(rows, ids, &[&first, &second]).await
    }

    /// Validates destinations against the original tree before changing either branch.
    async fn applyChatOrder(
        &self,
        rows: Vec<ChatEntity>,
        chatIds: Vec<String>,
        placements: &[&ChatHistoryListItem],
    ) -> ChatHistoryManagerResult<Vec<String>> {
        use ChatHistoryManagerError::IllegalArgument;
        let mut chats: HashMap<_, _> = rows.into_iter().map(|chat| (chat.id.clone(), chat)).collect();
        let mut dirty = HashSet::new();
        let mut seen = HashSet::new();
        for (index, id) in chatIds.iter().enumerate() {
            if !seen.insert(id) {
                return Err(IllegalArgument(format!("Duplicate chat id in order: {id}")));
            }
            let chat = chats.get_mut(id)
                .ok_or_else(|| IllegalArgument(format!("Chat does not exist: {id}")))?;
            if chat.displayOrder != index as i64 {
                chat.displayOrder = index as i64;
                dirty.insert(id.clone());
            }
        }
        let mut rebound = Vec::new();
        for &item in placements {
            if !seen.contains(&item.id) {
                return Err(IllegalArgument("Moved chat is absent from the order".into()));
            }
            let mut ancestor = item.parentChatId.as_ref();
            let mut visited = HashSet::new();
            while let Some(id) = ancestor {
                if id == &item.id || !visited.insert(id) {
                    return Err(IllegalArgument("Cyclic conversation parent".into()));
                }
                let parent = chats.get(id);
                if Some(id) == item.parentChatId.as_ref()
                    && !parent.is_some_and(|chat| chat.workspaceId == item.workspaceId) {
                    return Err(IllegalArgument("Parent is missing from the destination workspace".into()));
                }
                ancestor = parent.and_then(|chat| chat.parentChatId.as_ref());
            }
        }
        for &item in placements {
            let old_workspace = chats[&item.id].workspaceId.clone();
            if old_workspace != item.workspaceId {
                if let Some(id) = &item.workspaceId {
                    self.workspaceStore.getById(id).await?
                        .ok_or_else(|| IllegalArgument(format!("Workspace does not exist: {id}")))?
                        .validate().map_err(IllegalArgument)?;
                }
                let mut children = HashMap::<String, Vec<String>>::new();
                for chat in chats.values().filter(|chat| chat.workspaceId == old_workspace) {
                    if let Some(parent) = &chat.parentChatId {
                        children.entry(parent.clone()).or_default().push(chat.id.clone());
                    }
                }
                let mut pending = vec![item.id.clone()];
                while let Some(id) = pending.pop() {
                    pending.extend(children.remove(&id).unwrap_or_default());
                    chats.get_mut(&id).unwrap().workspaceId = item.workspaceId.clone();
                    dirty.insert(id.clone());
                    rebound.push(id);
                }
            }
            let chat = chats.get_mut(&item.id).unwrap();
            if chat.parentChatId != item.parentChatId {
                self.ensureOutputDirectory(&item.id).await?;
                chat.parentChatId = item.parentChatId.clone();
            }
            chat.group = item.group.clone();
            chat.pinned = item.pinned;
            dirty.insert(item.id.clone());
        }
        self.chatDao.updateChatPlacements(dirty.iter().map(|id| chats.remove(id).unwrap()).collect()).await?;
        for id in dirty {
            self.recordChatMetadata(&id).await?;
        }
        Ok(rebound)
    }

    /// Changes native folder membership atomically without touching plugin namespaces.
    pub async fn updateChatGroups(&self, chatIds: Vec<String>, groupName: Option<String>) -> ChatHistoryManagerResult<()> {
        let name = groupName.map(|name| name.trim().to_string()).filter(|name| !name.is_empty());
        let mut chats = Vec::new();
        for id in &chatIds {
            let mut chat = self.chatDao.getChatById(id).await?.ok_or_else(|| ChatHistoryManagerError::IllegalArgument(format!("Chat does not exist: {id}")))?;
            chat.group = name.clone();
            chat.updatedAt = currentTimeMillis();
            chats.push(chat);
        }
        self.chatDao.updateChats(chats).await?;
        for id in chatIds { self.recordChatMetadata(&id).await?; }
        Ok(())
    }

    /// Reuses the SQL store initialized with this runtime's chat database.
    pub fn into_sync_store(self) -> SqlChatSyncStore {
        self.syncStore
    }

    /// Returns the persistent synchronization clock observed by this chat store.
    #[allow(non_snake_case)]
    pub async fn syncClock(&self) -> ChatHistoryManagerResult<crate::SyncOperationStore::SyncClock> {
        Ok(self.syncStore.localClock().await?)
    }

    /// Deletes one message and records sync deletion state.
    pub async fn deleteMessage(&self, chatId: String, timestamp: i64) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordMessageDeletion(&chatId, timestamp).await?;
        Ok(())
    }

    /// Deletes one message variant and keeps selected variant state valid.
    pub async fn deleteMessageVariant(
        &self,
        chatId: String,
        messageTimestamp: i64,
        variantIndex: i32,
    ) -> ChatHistoryManagerResult<()> {
        let baseMessage = self
            .messageDao
            .getMessageByTimestamp(&chatId, messageTimestamp).await?
            .ok_or_else(|| {
                ChatHistoryManagerError::IllegalArgument(format!(
                    "Message {messageTimestamp} does not exist in chat {chatId}"
                ))
            })?;
        let variants = self
            .messageVariantDao
            .getVariantsForMessage(&chatId, messageTimestamp).await?;
        deleteMessageVariantRevision(self.database.store(), &baseMessage, &variants, variantIndex).await?;
        self.touchChatMetadata(&chatId).await?;
        self.recordMessageSnapshot(&chatId, messageTimestamp).await?;
        Ok(())
    }

    /// Start a single consumer per manager. Its private copy must not keep its own sender alive.
    async fn checkpointSender(&self) -> ChatHistoryManagerResult<&CheckpointSender> {
        self.checkpoints.get_or_try_init(|| async {
            let (sender, pending) = mpsc::unbounded_channel();
            let worker = Self { checkpoints: Default::default(), ..self.clone() };
            operit_host_api::HostManager::defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeAsyncTask(
                "chat-stream-checkpoints", Box::new(move || Box::pin(worker.receiveCheckpoints(pending))),
            ).map_err(SqliteStoreError::from)?;
            Ok(sender)
        }).await
    }

    /// Include drafts arriving during the first lookup, then close the batch before further I/O.
    async fn receiveCheckpoints(self, mut pending: mpsc::UnboundedReceiver<Checkpoint>) {
        while let Some(first) = pending.recv().await {
            let mut batch = Vec::new();
            self.prepareCheckpoint(first, &mut batch).await;
            for _ in 0..pending.len() {
                let Ok(next) = pending.try_recv() else { break; };
                self.prepareCheckpoint(next, &mut batch).await;
            }
            if !batch.is_empty() { self.commitCheckpoints(batch).await; }
        }
    }

    /// Resolve file context before reserving the writer and report preparation errors individually.
    async fn prepareCheckpoint(&self, (chat, mut draft, reply): Checkpoint, batch: &mut Vec<Checkpoint>) {
        if reply.is_closed() { return; }
        match self.prepareMessage(&chat, &mut draft).await {
            Ok(()) => batch.push((chat, draft, reply)),
            Err(error) => { let _ = reply.send(Err(error)); }
        }
    }

    /// Keep request accounting and recovery drafts together until the response task exits.
    pub fn beginStreamTurn(&self) -> crate::SyncOperationStore::StreamTurn {
        self.syncStore.syncOperationStore.beginStreamTurn()
    }

    /// Enqueue without waiting for a previous batch's file context lookup or SQLite write.
    pub async fn saveStreamingCheckpoint(&self, chatId: &str, message: ChatMessage) -> ChatHistoryManagerResult<()> {
        let (reply, result) = oneshot::channel();
        self.checkpointSender().await?.send((chatId.into(), message, reply))
            .map_err(|e| ChatHistoryManagerError::IllegalState(e.to_string()))?;
        let change = result.await.map_err(|e| ChatHistoryManagerError::IllegalState(e.to_string()))??;
        Ok(self.database.store().notifyChanges(Some(change)).await?)
    }

    /// Share one WAL commit, preserving a separate savepoint and acknowledgment for each draft.
    async fn commitCheckpoints(&self, batch: Vec<Checkpoint>) {
        let manager = self.clone();
        let (drafts, replies): (Vec<_>, Vec<_>) = batch.into_iter()
            .map(|(chat, draft, reply)| ((chat, draft), reply)).unzip();
        let replies = Arc::new(replies);
        let live = replies.clone();
        let commit = self.database.store().runTransaction(move |tx| {
            let mut outcomes = Vec::with_capacity(drafts.len());
            for ((chat, mut draft), reply) in drafts.into_iter().zip(live.iter()) {
                if reply.is_closed() { outcomes.push(None); continue; }
                tx.execute("SAVEPOINT draft", vec![])?;
                let outcome = manager.writeMessage(tx, &chat, &mut draft, None).and_then(|written| {
                    let (_, change, parts) = written.ok_or_else(|| SqliteStoreError::Message("Checkpoint skipped".into()))?;
                    Ok((change, manager.syncStore.recordMessageWrite(tx, &chat, draft.timestamp, parts)?))
                });
                if outcome.is_err() { tx.execute("ROLLBACK TO draft", vec![])?; }
                tx.execute("RELEASE draft", vec![])?;
                outcomes.push(Some(outcome));
            }
            Ok(outcomes)
        }).await;
        let replies = Arc::into_inner(replies).expect("completed transaction releases the checkpoint replies");
        match commit {
            Ok(outcomes) => for (reply, outcome) in replies.into_iter().zip(outcomes) {
                if let Some(outcome) = outcome {
                    let _ = reply.send(outcome.map(|(change, operation)| {
                        self.syncStore.syncOperationStore.recordStreamCheckpoint(&operation);
                        change
                    }).map_err(Into::into));
                }
            },
            Err(error) => for reply in replies {
                let _ = reply.send(Err(ChatHistoryManagerError::IllegalState(error.to_string())));
            },
        }
    }

    /// Updates message content and selected variant metadata.
    pub async fn updateMessage(
        &self,
        chatId: String,
        message: ChatMessage,
    ) -> ChatHistoryManagerResult<()> {
        self.persistMessageLocked(&chatId, message).await?;
        Ok(())
    }

    /// Atomically commits an assistant segment, its usage delta, optional context window, and sync state.
    pub async fn commitAssistantMessageSegment(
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
            .getMessageByTimestamp(&chatId, message.timestamp).await?
            .ok_or_else(|| {
                ChatHistoryManagerError::IllegalState(format!(
                    "Assistant placeholder {} does not exist in chat {chatId}",
                    message.timestamp
                ))
            })?;
        let mut chat = self.chatDao.getChatById(&chatId).await?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!("Chat does not exist: {chatId}"))
        })?;
        chat.updatedAt = currentTimeMillis();
        self.bindMessageFileContext(&chatId, &mut message).await?;
        let timestamp = message.timestamp;
        let partEntities = messagePartEntities(&chatId, timestamp, 0, &message.parts);
        let messageEntity = MessageEntity::fromChatMessage(
            chatId.clone(),
            message,
            existingMessage.orderIndex,
            existingMessage.messageId,
        );
        Ok(self
            .syncStore
            .commitAssistantMessageSegment(chat, messageEntity, partEntities, currentWindowSize).await?)
    }

    /// Updates favorite state for a message and its selected variant.
    pub async fn setMessageFavorite(
        &self,
        chatId: String,
        timestamp: i64,
        isFavorite: bool,
    ) -> ChatHistoryManagerResult<()> {
        let existingMessage = self.messageDao.getMessageByTimestamp(&chatId, timestamp).await?;
        if let Some(existingMessage) = existingMessage {
            if existingMessage.isFavorite != isFavorite {
                self.messageDao
                    .updateMessageFavorite(&chatId, timestamp, isFavorite).await?;
                self.recordMessageSnapshot(&chatId, timestamp).await?;
            }
        }
        Ok(())
    }

    /// Adds an alternate AI message variant.
    pub async fn addMessageVariant(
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
            MessagePartDao::replacePartsInTransaction(transaction, &chatId, messageTimestamp, nextVariantIndex, &parts)?;
            transaction.execute(
                "UPDATE messages SET selectedVariantIndex = ?3 WHERE chatId = ?1 AND timestamp = ?2",
                sqliteParams![chatId, messageTimestamp, nextVariantIndex],
            )?;
            transaction.execute("UPDATE chats SET updatedAt = ?2 WHERE id = ?1", sqliteParams![chatId, updatedAt])?;
            Ok(Some((nextVariantIndex, MessageChange::ChatMetadata, parts)))
        }).await?.ok_or_else(|| ChatHistoryManagerError::IllegalState("Variant insertion was skipped".into()))?)
    }

    /// Selects the active variant for one message.
    pub async fn selectMessageVariant(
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
            Ok(Some(((), MessageChange::Content, Vec::new())))
        }).await?;
        Ok(())
    }

    /// Deletes messages from a timestamp onward and records sync deletions.
    pub async fn deleteMessagesFrom(
        &self,
        chatId: String,
        timestamp: i64,
    ) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordMessagesFromDeletion(&chatId, timestamp).await?;
        Ok(())
    }

    /// Deletes every message and variant in a chat.
    pub async fn clearChatMessages(&self, chatId: String) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordAllMessagesForChatDeletion(&chatId).await?;
        Ok(())
    }

    /// Updates a chat title and records chat metadata for sync.
    pub async fn updateChatTitle(&self, chatId: String, title: String) -> ChatHistoryManagerResult<()> {
        self.chatDao
            .updateChatTitle(&chatId, title, currentTimeMillis()).await?;
        self.recordChatMetadata(&chatId).await?;
        Ok(())
    }

    /// Updates cached token counts for a chat.
    pub async fn updateChatTokenCounts(
        &self,
        chatId: String,
        inputTokens: i64,
        outputTokens: i64,
        currentWindowSize: i64,
    ) -> ChatHistoryManagerResult<()> {
        if let Some(chat) = self.chatDao.getChatById(&chatId).await? {
            self.chatDao.updateChatMetadata(
                &chatId,
                chat.title,
                currentTimeMillis(),
                inputTokens,
                outputTokens,
                currentWindowSize,
            ).await?;
            self.recordChatMetadata(&chatId).await?;
        }
        Ok(())
    }

    /// Persists summary compaction without overwriting totals recorded by a concurrent reply.
    pub async fn updateChatContextWindow(
        &self,
        chatId: String,
        currentWindowSize: i64,
    ) -> ChatHistoryManagerResult<ChatHistory> {
        self.chatDao.updateChatContextWindow(&chatId, currentWindowSize, currentTimeMillis()).await?;
        self.recordChatMetadata(&chatId).await?;
        self.loadChatHistory(chatId.clone()).await?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!("Chat does not exist: {chatId}"))
        })
    }

    /// Persists the active chat id.
    pub async fn setCurrentChatId(&self, chatId: String) -> ChatHistoryManagerResult<()> {
        self.currentChatIdDataStore.edit(|preferences| {
            preferences.set(&PreferencesKeys::CURRENT_CHAT_ID(), chatId);
        }).await?;
        Ok(())
    }

    /// Clears the persisted active chat id.
    pub async fn clearCurrentChatId(&self) -> ChatHistoryManagerResult<()> {
        self.currentChatIdDataStore.edit(|preferences| {
            preferences.remove(&PreferencesKeys::CURRENT_CHAT_ID());
        }).await?;
        Ok(())
    }

    /// Returns whether a chat id exists.
    pub async fn chatExists(&self, chatId: String) -> ChatHistoryManagerResult<bool> {
        Ok(self.chatDao.getChatById(&chatId).await?.is_some())
    }

    /// Checks one conversation's committed deletion fact through its indexed lifecycle key.
    pub async fn chatIsDeleted(&self, chatId: &str) -> ChatHistoryManagerResult<bool> {
        Ok(self.syncStore.chatIsDeleted(chatId).await?)
    }

    /// Selects only terminal identities from the current import batch.
    pub async fn deletedChatIds(&self, ids: &[&str]) -> ChatHistoryManagerResult<std::collections::BTreeSet<String>> {
        Ok(self.syncStore.deletedChatIds(ids).await?)
    }

    /// Resolves the complete deletion scope independently of sidebar visibility.
    pub async fn chatDeletionIds(&self, chatId: &str) -> ChatHistoryManagerResult<Vec<String>> {
        Ok(self.syncStore.chatDeletionIds(chatId).await?)
    }

    /// Checks the lock policy for the entire subtree before starting any cleanup.
    pub async fn canDeleteChatHistory(&self, chatId: String) -> ChatHistoryManagerResult<bool> {
        Ok(!self.chatDeletionIds(&chatId).await?.is_empty())
    }

    /// Deletes one conversation subtree and its associated routing state.
    pub async fn deleteChatHistory(&self, chatId: String) -> ChatHistoryManagerResult<bool> {
        let ids = self.chatDeletionIds(&chatId).await?;
        self.deleteChatTree(&ids).await
    }

    /// Releases only bindings and selection covered by a successful subtree commit.
    pub async fn deleteChatTree(&self, ids: &[String]) -> ChatHistoryManagerResult<bool> {
        if !self.syncStore.deleteChatTree(ids).await? {
            return Ok(false);
        }
        for id in ids {
            self.deleteBinding(id).await?;
        }
        if self.currentChatIdFlow()?.is_some_and(|id| ids.contains(&id)) {
            self.clearCurrentChatId().await?;
        }
        Ok(true)
    }

    /// Lists disposable message-free drafts in one workspace without changing their identities or order.
    pub async fn emptyChatDraftIds(&self, workspaceId: Option<&str>) -> ChatHistoryManagerResult<Vec<String>> {
        let messageCounts = self.chatDao.getMessageCountsByChatIdDirectly().await?;
        let chats = self.chatDao.getAllChatsDirectly().await?;
        let parents: HashSet<&str> = chats.iter().filter_map(|chat| chat.parentChatId.as_deref()).collect();
        Ok(chats.iter()
            .filter(|chat| matches!(chat.title.trim(), "" | "New Chat")
                && !messageCounts.contains_key(&chat.id)
                && chat.workspaceId.as_deref() == workspaceId
                && !chat.locked && !chat.pinned
                && !parents.contains(chat.id.as_str()))
            .map(|chat| chat.id.clone())
            .collect())
    }

    /// Publishes a single chat's new activity and sidebar position without rewriting its contents.
    pub async fn moveChatToFront(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        self.chatDao.moveChatToFront(chatId, currentTimeMillis()).await?;
        self.recordChatMetadata(chatId).await
    }

    /// Builds an unpersisted chat draft with explicit plugin namespace objects.
    pub async fn newChatDraft(
        &self,
        title: String,
        pluginExtensions: BTreeMap<String, serde_json::Value>,
        workspaceId: Option<String>,
        parentChatId: Option<String>,
    ) -> ChatHistoryManagerResult<ChatHistory> {
        crate::PluginExtensions::validatePluginExtensions(&pluginExtensions)?;
        if let Some(workspaceId) = &workspaceId {
            if self.workspaceStore.getById(workspaceId).await?.is_none() {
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

    /// Commits the draft and binds branches to their source executor and new chats to this node.
    pub async fn commitChatDraft(
        &self,
        draft: ChatHistory,
        source: Option<(&str, Option<i64>)>,
    ) -> ChatHistoryManagerResult<ChatHistory> {
        let sourceBinding = source
            .map(|(id, _)| self.bindingStore.binding(id))
            .transpose()
            .map_err(ChatHistoryManagerError::IllegalState)?;
        self.syncStore.commitChatDraft(&draft, source).await?;
        let inherited = draft.parentChatId.as_deref().or_else(|| source.map(|(id, _)| id));
        let directory = match inherited {
            Some(id) => Some(self.ensureOutputDirectory(id).await?),
            None => None,
        };
        crate::ChatOutputStore::ChatOutputStore::new(self.storageHost.clone())
            .bind(&draft.id, draft.createdAt.parse().map_err(|_| ChatHistoryManagerError::IllegalArgument("Invalid creation time".into()))?, directory.as_deref())
            .await
            .map_err(ChatHistoryManagerError::IllegalState)?;
        match sourceBinding {
            Some(binding) => self.bindingStore.create(&draft.id, &binding.nodeId).await,
            None => self.bindingStore.createLocal(&draft.id).await,
        }
        .map_err(ChatHistoryManagerError::IllegalState)?;
        self.loadChatHistory(draft.id.clone()).await?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalState("Committed draft chat was not found".to_string())
        })
    }

    /// Materializes metadata on the executor after Space has installed the
    /// Binding. Reconnects reuse the same chat without changing UI selection.
    pub async fn ensureRoutedChat(&self, chatId: String) -> ChatHistoryManagerResult<()> {
        self.bindingStore
            .binding(&chatId)
            .map_err(ChatHistoryManagerError::IllegalState)?;
        if self.chatDao.getChatById(&chatId).await?.is_none() {
            self.createChatWithId(chatId, "Edge Chat".into(), false).await?;
        }
        Ok(())
    }

    /// Creates only executor routing metadata using a real host-supplied chat id.
    async fn createChatWithId(
        &self,
        chatId: String,
        title: String,
        createBinding: bool,
    ) -> ChatHistoryManagerResult<ChatHistory> {
        let draft = ChatEntity::new(chatId, title, currentTimeMillis()).toChatHistory(Vec::new());
        self.syncStore.commitChatDraft(&draft, None).await?;
        if createBinding {
            self.createBinding(&draft.id).await?;
        }
        Ok(draft)
    }

    /// Updates the workspace id bound to a chat.
    pub async fn updateChatWorkspaceId(
        &self,
        chatId: String,
        workspaceId: Option<String>,
    ) -> ChatHistoryManagerResult<()> {
        if let Some(workspaceId) = workspaceId.as_ref() {
            let workspace = self.workspaceStore.getById(workspaceId).await?.ok_or_else(|| {
                ChatHistoryManagerError::IllegalArgument(format!(
                    "workspace does not exist: {workspaceId}"
                ))
            })?;
            workspace
                .validate()
                .map_err(ChatHistoryManagerError::IllegalArgument)?;
        }
        self.chatDao
            .updateChatWorkspaceId(&chatId, workspaceId, currentTimeMillis()).await?;
        self.recordChatMetadata(&chatId).await?;
        Ok(())
    }

    /// Loads every persisted workspace.
    pub async fn listWorkspaces(&self) -> ChatHistoryManagerResult<Vec<Workspace>> {
        Ok(self.workspaceStore.getAll().await?)
    }

    /// Loads one workspace by id.
    pub async fn getWorkspace(&self, workspaceId: &str) -> ChatHistoryManagerResult<Option<Workspace>> {
        Ok(self.workspaceStore.getById(workspaceId).await?)
    }

    /// Loads the workspace bound to a chat.
    pub async fn getWorkspaceForChat(&self, chatId: &str) -> ChatHistoryManagerResult<Option<Workspace>> {
        let chat = self.chatDao.getChatById(chatId).await?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!("Chat does not exist: {chatId}"))
        })?;
        let Some(workspaceId) = chat.workspaceId else {
            return Ok(None);
        };
        Ok(self.workspaceStore.getById(&workspaceId).await?)
    }

    /// Creates a named workspace with the supplied folders.
    pub async fn createWorkspace(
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
        Ok(self.workspaceStore.upsert(workspace).await?)
    }

    /// Persists an existing workspace record.
    pub async fn upsertWorkspace(&self, workspace: Workspace) -> ChatHistoryManagerResult<Workspace> {
        workspace
            .validate()
            .map_err(ChatHistoryManagerError::IllegalArgument)?;
        Ok(self.workspaceStore.upsert(workspace).await?)
    }

    /// Renames a workspace.
    pub async fn renameWorkspace(
        &self,
        workspaceId: String,
        name: String,
    ) -> ChatHistoryManagerResult<Workspace> {
        let mut workspace = self.workspaceStore.getById(&workspaceId).await?.ok_or_else(|| {
            ChatHistoryManagerError::IllegalArgument(format!(
                "workspace does not exist: {workspaceId}"
            ))
        })?;
        workspace.name = name;
        workspace.updatedAt = currentTimeMillis();
        workspace
            .validate()
            .map_err(ChatHistoryManagerError::IllegalArgument)?;
        Ok(self.workspaceStore.upsert(workspace).await?)
    }

    /// Adds a folder to an existing workspace.
    ///
    /// Mounting stays idempotent: a path that is already mounted under another
    /// name leaves the workspace untouched, and a known folder name whose path
    /// changed is rebound instead of failing validation with a duplicate name.
    pub async fn addWorkspaceFolder(
        &self,
        workspaceId: String,
        folder: WorkspaceFolder,
    ) -> ChatHistoryManagerResult<Workspace> {
        let mut workspace = self.workspaceStore.getById(&workspaceId).await?.ok_or_else(|| {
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
        Ok(self.workspaceStore.upsert(workspace).await?)
    }

    /// Removes a folder from an existing workspace.
    pub async fn removeWorkspaceFolder(
        &self,
        workspaceId: String,
        folderName: String,
    ) -> ChatHistoryManagerResult<Workspace> {
        let mut workspace = self.workspaceStore.getById(&workspaceId).await?.ok_or_else(|| {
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
        Ok(self.workspaceStore.upsert(workspace).await?)
    }

    /// Selects the first working directory without changing folder identities or mounts.
    pub async fn setPrimaryWorkspaceFolder(
        &self,
        workspaceId: String,
        folderName: String,
    ) -> ChatHistoryManagerResult<Workspace> {
        let mut workspace = self.workspaceStore.getById(&workspaceId).await?.ok_or_else(|| {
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
        self.upsertWorkspace(workspace).await
    }

    /// Deletes a workspace that is not bound to any chat.
    pub async fn deleteWorkspace(&self, workspaceId: String) -> ChatHistoryManagerResult<()> {
        let bound = self
            .chatDao
            .getAllChatsDirectly().await?
            .into_iter()
            .any(|chat| chat.workspaceId.as_deref() == Some(workspaceId.as_str()));
        if bound {
            return Err(ChatHistoryManagerError::IllegalArgument(format!(
                "workspace is bound to a chat: {workspaceId}"
            )));
        }
        self.workspaceStore.delete(&workspaceId).await?;
        Ok(())
    }

    /// Loads the title for a chat id.
    pub async fn getChatTitle(&self, chatId: String) -> ChatHistoryManagerResult<Option<String>> {
        Ok(self.chatDao.getChatById(&chatId).await?.map(|chat| chat.title))
    }

    /// Reads a validated tool page without loading inactive revisions or private part data.
    pub async fn loadChatTranscriptRange(
        &self, chatId: &str, descending: bool, offset: i32, limit: i32,
        filter: crate::dao::MessageDao::TranscriptFilter,
    ) -> ChatHistoryManagerResult<Vec<crate::dao::MessageDao::MessageTranscriptRow>> {
        Ok(self.messageDao.transcriptRange(chatId, descending, offset, limit, filter).await?)
    }

    /// Loads hydrated messages inside an inclusive zero-based index range.
    pub async fn loadChatMessagesRange(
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
        self.loadMessagesSnapshot(&chatId, &sql, sqliteParams![chatId, limit, start]).await
    }

    /// Searches message content and returns matching chat ids.
    pub async fn searchChatIdsByContent(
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
            .searchChatIdsByContent(&escapedQuery).await?
            .into_iter()
            .collect())
    }

    /// Loads branch chats for a parent chat id.
    pub async fn getBranches(&self, parentChatId: String) -> ChatHistoryManagerResult<Vec<ChatHistory>> {
        Ok(self
            .chatDao
            .getBranchesByParentId(&parentChatId).await?
            .into_iter()
            .map(|entity| entity.toChatHistory(Vec::new()))
            .collect())
    }

    /// Reads branch chat histories for a parent chat id.
    pub async fn getBranchesFlow(
        &self,
        parentChatId: String,
    ) -> ChatHistoryManagerResult<Vec<ChatHistory>> {
        self.getBranches(parentChatId).await
    }

    /// Returns the latest summary-message timestamp in a chat.
    pub async fn getLatestSummaryTimestamp(
        &self,
        chatId: String,
    ) -> ChatHistoryManagerResult<Option<i64>> {
        Ok(self.messageDao.getLatestSummaryTimestamp(&chatId).await?)
    }

    /// Loads non-summary messages after the latest summary in a timestamp range.
    pub async fn loadMessagesAfterLatestSummaryInRange(
        &self,
        chatId: String,
        beforeTimestampExclusive: Option<i64>,
        upToTimestampInclusive: Option<i64>,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(
            &chatId,
            MESSAGES_AFTER_SUMMARY_IN_RANGE_SQL,
            sqliteParams![chatId, beforeTimestampExclusive, upToTimestampInclusive],
        ).await
    }

    /// Returns whether a chat contains at least one user message.
    pub async fn hasUserMessage(&self, chatId: String) -> ChatHistoryManagerResult<bool> {
        Ok(self.messageDao.existsUserMessage(&chatId).await?)
    }

    /// Checks for a newer committed user turn without loading conversation messages.
    pub async fn hasUserMessageAfter(&self, chatId: &str, timestamp: i64) -> ChatHistoryManagerResult<bool> {
        Ok(self.messageDao.existsUserMessageAfterTimestamp(chatId, timestamp).await?)
    }

    /// Loads runtime-visible messages for model context.
    pub async fn loadRuntimeChatMessages(
        &self,
        chatId: String,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(&chatId,
            RUNTIME_CHAT_MESSAGES_SQL,
            sqliteParams![chatId]).await
    }

    /// Loads model context through a historical message, including the summary at that point.
    pub async fn loadRuntimeChatMessagesUpTo(
        &self,
        chatId: String,
        upToTimestampInclusive: i64,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(&chatId,
            RUNTIME_CHAT_MESSAGES_UP_TO_SQL,
            sqliteParams![chatId, upToTimestampInclusive]).await
    }

    /// Counts later persisted messages without hydrating previews, parts or variants.
    pub async fn loadChatMessageDepths(&self, chatId: &str, timestamps: &[i64]) -> ChatHistoryManagerResult<Vec<i32>> {
        let mut depths = Vec::with_capacity(timestamps.len());
        for timestamp in timestamps {
            depths.push(self.messageDao.countMessagesAfterTimestamp(chatId, *timestamp).await?);
        }
        Ok(depths)
    }

    /// Reads the global message index with bounded previews and no hydrated message bodies.
    pub async fn loadChatMessageLocatorPreviews(
        &self,
        chatId: String,
        query: String,
    ) -> ChatHistoryManagerResult<Vec<ChatMessageLocatorPreview>> {
        Ok(self.messageDao.getMessageLocatorIndex(
            &chatId, query.trim(), LOCATOR_PREVIEW_CHAR_COUNT,
        ).await?)
    }

    /// Resolves one exact persisted message position without reading its body.
    pub async fn loadChatMessageIndexPosition(&self, chatId: &str, timestamp: i64) -> ChatHistoryManagerResult<Option<i32>> {
        Ok(self.messageDao.getMessageIndexPosition(chatId, timestamp).await?)
    }

    /// Loads hydrated messages after a timestamp in ascending order.
    pub async fn loadChatMessagesAscAfter(
        &self,
        chatId: String,
        afterTimestampExclusive: i64,
        limit: i32,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(&chatId,
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp > ?2 ORDER BY timestamp ASC LIMIT ?3",
            sqliteParams![chatId, afterTimestampExclusive, limit]).await
    }

    /// Loads older messages before a timestamp for paged history views.
    pub async fn loadOlderChatMessages(
        &self,
        chatId: String,
        beforeTimestampExclusive: i64,
        limit: i32,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        let mut messages = self.loadMessagesSnapshot(&chatId,
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp < ?2 ORDER BY timestamp DESC LIMIT ?3",
            sqliteParams![chatId, beforeTimestampExclusive, limit]).await?;
        messages.reverse();
        Ok(messages)
    }

    /// Returns whether a chat has messages before a timestamp.
    pub async fn hasMessagesBefore(
        &self,
        chatId: String,
        beforeTimestampExclusive: i64,
    ) -> ChatHistoryManagerResult<bool> {
        Ok(self
            .messageDao
            .existsMessagesBeforeTimestamp(&chatId, beforeTimestampExclusive).await?)
    }

    /// Returns whether a chat has messages after a timestamp.
    pub async fn hasMessagesAfter(
        &self,
        chatId: String,
        afterTimestampExclusive: i64,
    ) -> ChatHistoryManagerResult<bool> {
        Ok(self
            .messageDao
            .existsMessagesAfterTimestamp(&chatId, afterTimestampExclusive).await?)
    }

    /// Loads messages in descending timestamp order.
    pub async fn loadChatMessagesDesc(
        &self,
        chatId: String,
        limit: i32,
        beforeTimestampExclusive: Option<i64>,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        match beforeTimestampExclusive {
            Some(timestamp) => self.loadMessagesSnapshot(&chatId,
                "SELECT * FROM messages WHERE chatId = ?1 AND timestamp < ?2 ORDER BY timestamp DESC LIMIT ?3",
                sqliteParams![chatId, timestamp, limit]).await,
            None => self.loadMessagesSnapshot(&chatId,
                "SELECT * FROM messages WHERE chatId = ?1 ORDER BY timestamp DESC LIMIT ?2",
                sqliteParams![chatId, limit]).await,
        }
    }

    /// Loads messages in descending order up to an inclusive timestamp.
    pub async fn loadChatMessagesDescUpTo(
        &self,
        chatId: String,
        maxTimestampInclusive: i64,
        limit: i32,
    ) -> ChatHistoryManagerResult<Vec<ChatMessage>> {
        self.loadMessagesSnapshot(&chatId,
            "SELECT * FROM messages WHERE chatId = ?1 AND timestamp <= ?2 ORDER BY timestamp DESC LIMIT ?3",
            sqliteParams![chatId, maxTimestampInclusive, limit]).await
    }

    /// Renames role names stored in message rows.
    pub async fn renameRoleNameInMessages(
        &self,
        oldName: String,
        newName: String,
    ) -> ChatHistoryManagerResult<i32> {
        Ok(self.messageDao.renameRoleName(&oldName, &newName).await?)
    }

    /// Sums persisted input and cached input tokens across measured messages in a chat.
    pub async fn getChatCachedTokenTotals(
        &self,
        chatId: &str,
    ) -> ChatHistoryManagerResult<(i64, i64)> {
        Ok(self.messageDao.getChatCachedTokenTotals(chatId).await?)
    }

    async fn touchChatMetadata(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        if let Some(chat) = self.chatDao.getChatById(chatId).await? {
            self.chatDao.updateChatMetadata(
                chatId,
                chat.title,
                currentTimeMillis(),
                chat.inputTokens,
                chat.outputTokens,
                chat.currentWindowSize,
            ).await?;
        }
        Ok(())
    }

    async fn recordChatMetadata(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordChatMetadata(chatId).await?;
        Ok(())
    }

    /// Creates the local initial Binding for one newly created chat key.
    async fn createBinding(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        self.bindingStore
            .createLocal(chatId).await
            .map_err(ChatHistoryManagerError::IllegalState)?;
        Ok(())
    }

    /// Deletes the Binding associated with one deleted chat key.
    async fn deleteBinding(&self, chatId: &str) -> ChatHistoryManagerResult<()> {
        self.bindingStore
            .delete(chatId).await
            .map_err(ChatHistoryManagerError::IllegalState)?;
        Ok(())
    }

    /// Records the current synchronized snapshot of one persisted message.
    async fn recordMessageSnapshot(&self, chatId: &str, timestamp: i64) -> ChatHistoryManagerResult<()> {
        self.syncStore.recordMessageSnapshot(chatId, timestamp).await?;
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
