//! Stable, inheritable output bindings; folder names are allocated once, never per day.
#![allow(non_snake_case)]
use crate::{
    dao::ChatDao::ChatDao,
    SqliteStore::SqliteStoreError,
    FileSyncPolicy::{readLimited, FileSyncPolicy},
    RuntimeFileSyncStore::RuntimeFileSyncStore,
};
use operit_host_api::RuntimeStorageHost;
use operit_util::RuntimeStorageLayout::{
    RUNTIME_CHAT_OUTPUTS_DIR_PATH, RUNTIME_CHAT_OUTPUT_BINDINGS_DIR_PATH, RUNTIME_SYNC_DIR_PATH, VFS_OUTPUT_ROOT,
};
use serde::{Deserialize, Serialize};
use std::sync::Arc;

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
struct Binding {
    version: u32,
    directory: String,
}
#[derive(Clone)]
pub struct ChatOutputStore {
    host: Arc<dyn RuntimeStorageHost>,
}
/// Errors encountered while resolving an inherited chat output directory.
#[derive(Debug, thiserror::Error)]
pub(crate) enum ChatOutputBindingError {
    #[error(transparent)]
    Sqlite(#[from] SqliteStoreError),
    #[error("Chat not found: {0}")]
    ChatNotFound(String),
    #[error("{0}")]
    Binding(String),
}

impl ChatOutputStore {
    pub fn new(host: Arc<dyn RuntimeStorageHost>) -> Self {
        Self { host }
    }
    fn bindingPath(chatId: &str) -> Result<String, String> {
        if chatId.is_empty() || chatId.contains(['/', '\\', '\0']) || matches!(chatId, "." | "..") {
            return Err("Invalid chat output binding id".into());
        }
        Ok(format!(
            "{RUNTIME_CHAT_OUTPUT_BINDINGS_DIR_PATH}/{chatId}.json"
        ))
    }
    pub fn directory(&self, chatId: &str) -> Result<Option<String>, String> {
        let path = Self::bindingPath(chatId)?;
        if !self.host.exists(&path).map_err(|e| e.to_string())? {
            return Ok(None);
        }
        let binding: Binding =
            serde_json::from_slice(&readLimited(self.host.as_ref(), &path, 4096)?)
                .map_err(|e| format!("Invalid output binding: {e}"))?;
        if binding.version != 1 {
            return Err("Unsupported output binding version".into());
        }
        Self::storagePath(&binding.directory)?;
        Ok(Some(binding.directory))
    }
    /// Stores the chat output directory, inheriting an existing directory when supplied.
    pub async fn bind(
        &self,
        chatId: &str,
        createdAt: i64,
        inherited: Option<&str>,
    ) -> Result<String, String> {
        if let Some(directory) = self.directory(chatId)? {
            return Ok(directory);
        }
        let directory = match inherited {
            Some(path) => {
                Self::storagePath(path)?;
                path.to_string()
            }
            None => {
                let date = chrono::DateTime::from_timestamp_millis(createdAt)
                    .ok_or("Invalid conversation creation time")?
                    .with_timezone(&chrono::Local);
                format!(
                    "{VFS_OUTPUT_ROOT}/{}",
                    date.format("%Y-%m-%d_%H-%M-%S-%3f")
                )
            }
        };
        let bytes = serde_json::to_vec(&Binding {
            version: 1,
            directory: directory.clone(),
        })
        .map_err(|e| e.to_string())?;
        RuntimeFileSyncStore::new(self.host.clone(), RUNTIME_SYNC_DIR_PATH)
            .writeOrdinaryBytes(&Self::bindingPath(chatId)?, &bytes).await?;
        Ok(directory)
    }
    /// Resolves inherited output bindings with asynchronous parent lookups.
    pub async fn ensureDirectoryForChat(
        &self,
        chatDao: &ChatDao,
        chat: operit_model::ChatEntity::ChatEntity,
    ) -> Result<String, String> {
        let chatId = chat.id.clone();
        self.resolveDirectoryForChat(chatDao, &chatId, Some(chat))
            .await
            .map_err(|error| error.to_string())
    }

    /// Reuses an existing binding or creates bindings from the oldest ancestor down.
    pub(crate) async fn resolveDirectoryForChat(
        &self,
        chatDao: &ChatDao,
        chatId: &str,
        chat: Option<operit_model::ChatEntity::ChatEntity>,
    ) -> Result<String, ChatOutputBindingError> {
        if let Some(directory) = self.directory(chatId).map_err(ChatOutputBindingError::Binding)? {
            return Ok(directory);
        }
        let mut chat = match chat {
            Some(chat) => chat,
            None => chatDao.getChatById(chatId).await?
                .ok_or_else(|| ChatOutputBindingError::ChatNotFound(chatId.to_string()))?,
        };
        let mut visited = std::collections::HashSet::from([chat.id.clone()]);
        let mut chain = Vec::new();
        let mut directory = loop {
            let parent = match &chat.parentChatId {
                Some(parent) => chatDao.getChatById(parent).await?,
                None => None,
            };
            chain.push(chat);
            let Some(parent) = parent else { break None; };
            if !visited.insert(parent.id.clone()) {
                return Err(ChatOutputBindingError::Binding("Cyclic parent conversations".into()));
            }
            if let Some(directory) = self.directory(&parent.id).map_err(ChatOutputBindingError::Binding)? {
                break Some(directory);
            }
            chat = parent;
        };
        for chat in chain.iter().rev() {
            directory = Some(self.bind(&chat.id, chat.createdAt, directory.as_deref())
                .await
                .map_err(ChatOutputBindingError::Binding)?);
        }
        directory.ok_or_else(|| ChatOutputBindingError::Binding("Missing output directory".into()))
    }

    /// Prepares a chat's bound output directory on this storage host.
    pub fn prepare(&self, chatId: &str) -> Result<Option<String>, String> {
        let directory = self.directory(chatId)?;
        if let Some(directory) = &directory {
            self.prepareDirectory(directory)?;
        }
        Ok(directory)
    }
    /// Prepares an explicit output directory on its executing device without allocating a binding.
    pub fn prepareDirectory(&self, directory: &str) -> Result<(), String> {
        FileSyncPolicy::ensure(self.host.as_ref(), &Self::storagePath(directory)?)
    }
    pub fn storagePath(directory: &str) -> Result<String, String> {
        let name = directory
            .strip_prefix(&format!("{VFS_OUTPUT_ROOT}/"))
            .ok_or("Invalid conversation output directory")?;
        if name.is_empty() || name.contains(['/', '\\', '\0']) || matches!(name, "." | "..") {
            return Err("Invalid conversation output directory name".into());
        }
        Ok(format!("{RUNTIME_CHAT_OUTPUTS_DIR_PATH}/{name}"))
    }
}
