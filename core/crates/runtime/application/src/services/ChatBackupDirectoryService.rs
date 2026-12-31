#![allow(non_snake_case)]

use super::FileSelectionService::{selectionPath, selectionStoragePath};
use operit_host_api::HostManager::{defaultHostRuntimeTaskSchedulerHost, HostManager};
use operit_host_api::{RuntimeSqliteHost, RuntimeStorageHost};
use operit_store::db::AppDatabase::AppDatabase;
use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
use operit_store::sync::SqlChatSyncStore::SqlChatSyncStore;
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_store::SqliteStore::SqliteStoreError;
use operit_vfs::MountRegistry::MountRegistry;
use operit_vfs::VisualFileSystem::VisualFileSystem;
use serde::{Deserialize, Serialize};
use flate2::write::{GzDecoder, GzEncoder};
use flate2::Compression;
use std::io::{self, BufWriter, Write};
use std::sync::Arc;

const CHUNK: usize = 1024 * 1024;

/// Appends buffered codec output through the mounted filesystem.
struct BackupWriter<'a> {
    files: &'a VisualFileSystem,
    path: &'a str,
}

impl Write for BackupWriter<'_> {
    /// Publishes a complete chunk or propagates the host error.
    fn write(&mut self, bytes: &[u8]) -> io::Result<usize> {
        self.files.appendFileBytes(self.path, bytes).map_err(io::Error::other)?;
        Ok(bytes.len())
    }

    /// The host completes each append before returning.
    fn flush(&mut self) -> io::Result<()> {
        Ok(())
    }
}

/// Identifies a database backup by its filename and timestamp.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatBackupSnapshot {
    pub name: String,
    pub createdAt: i64,
}

/// Reports the exact contents of the staged backup before confirmation.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ChatBackupPreview {
    pub chats: i32,
    pub messages: i32,
    pub bytes: i64,
}

/// Copies database files through the selected folder's filesystem Host.
#[derive(Clone)]
pub struct ChatBackupDirectoryService {
    storage: Arc<dyn RuntimeStorageHost>,
    sqlite: Arc<dyn RuntimeSqliteHost>,
    files: VisualFileSystem,
    database: Arc<AppDatabase>,
}

impl ChatBackupDirectoryService {
    /// Binds directory operations to the local runtime's storage and VFS.
    pub async fn getInstance(host: &HostManager) -> Result<Self, String> {
        let sqlite = host.runtimeSqliteHost.clone().ok_or("Backup SQLite Host is unavailable")?;
        let database = AppDatabase::getDatabaseWithStorage(
            sqlite.clone(),
            RuntimeStorePaths::default(),
        ).await.map_err(|error| error.to_string())?;
        Ok(Self {
            database,
            sqlite,
            storage: host
                .runtimeStorageHost
                .clone()
                .ok_or("Backup storage Host is unavailable")?,
            files: host.vfs()?,
        })
    }

    /// Verifies listing, writing, reading and cleanup without recreating a missing directory.
    pub fn checkDirectory(&self, directory: String) -> Result<(), String> {
        let root = self.directory(&directory)?;
        self.files.listFiles(&root)?;
        let name = format!(".operit-backup-probe-{}", uuid::Uuid::new_v4().simple());
        let path = format!("{root}/{name}");
        let checked = (|| {
            self.files.writeFile(&path, &name, false)?;
            if self.files.readFile(&path)? != name {
                return Err("Backup directory write verification failed".into());
            }
            Ok(())
        })();
        if self.files.fileExists(&path)?.exists {
            self.files.deleteFile(&path, false)?;
        }
        checked
    }

    /// Keeps snapshot creation, compression and directory I/O off the request worker.
    pub async fn createBackup(
        &self,
        directory: String,
        name: String,
    ) -> Result<ChatBackupSnapshot, String> {
        let service = self.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeBlockingAsyncTask(
            "chat-backup",
            Box::new(move || Box::pin(async move {
                let _ = sender.send(service.writeBackup(directory, name));
            })),
        ).map_err(|error| error.to_string())?;
        receiver.await.map_err(|error| error.to_string())?
    }

    /// Compresses a standalone snapshot while the live chat database stays open.
    fn writeBackup(&self, directory: String, name: String) -> Result<ChatBackupSnapshot, String> {
        validateName(&name)?;
        let info = snapshot(name.clone())?;
        let destination = format!("{}/{}", self.directory(&directory)?, name);
        if self.files.fileExists(&destination)?.exists {
            return Err("Backup filename already exists".into());
        }
        let frozen = selectionPath("snapshot.sqlite")?;
        let key = selectionStoragePath(&frozen)?;
        let partial = format!("{destination}.{}.part", uuid::Uuid::new_v4().simple());
        let result = self.database.store().backupTo(&key).map_err(|e| e.to_string()).and_then(|_| {
            let mut encoder = GzEncoder::new(self.output(&partial)?, Compression::fast());
            self.streamFile(&frozen, &mut encoder)?;
            encoder.finish().and_then(|mut writer| writer.flush()).map_err(|e| e.to_string())?;
            self.files.moveFile(&partial, &destination)
        });
        self.removeTemporary(&frozen);
        if result.is_err() {
            self.removeTemporary(&partial);
        }
        result.map(|_| info)
    }

    /// Creates an empty output and batches filesystem calls for large databases.
    fn output<'a>(&'a self, path: &'a str) -> Result<BufWriter<BackupWriter<'a>>, String> {
        self.files.writeFileBytes(path, &[])?;
        Ok(BufWriter::with_capacity(CHUNK, BackupWriter { files: &self.files, path }))
    }

    /// Feeds an immutable VFS file to a codec without loading the whole database.
    fn streamFile(&self, path: &str, writer: &mut impl Write) -> Result<(), String> {
        let size = self.files.fileExists(path)?.size;
        if size <= 0 {
            return Err("Empty backup source".into());
        }
        let mut offset = 0u64;
        while offset < size as u64 {
            let count = (size as u64 - offset).min(CHUNK as u64) as usize;
            let bytes = self.files.readFileBytesRange(path, offset, count)?;
            if bytes.is_empty() || bytes.len() > count {
                return Err("Invalid backup read length".into());
            }
            writer.write_all(&bytes).map_err(|e| e.to_string())?;
            offset += bytes.len() as u64;
        }
        Ok(())
    }

    /// Replaces only the private selection after validating the gzip trailer.
    fn unpackSelection(&self, path: &str) -> Result<(), String> {
        selectionStoragePath(path)?;
        let temp = selectionPath("unpacked.sqlite")?;
        let result = (|| {
            let mut decoder = GzDecoder::new(self.output(&temp)?);
            self.streamFile(path, &mut decoder)?;
            decoder.finish().and_then(|mut writer| writer.flush()).map_err(|e| e.to_string())?;
            self.files.moveFile(&temp, path)
        })();
        if result.is_err() {
            self.removeTemporary(&temp);
        }
        result
    }

    /// Lists direct files without opening or scanning any database.
    pub fn listBackups(&self, directory: String) -> Result<Vec<String>, String> {
        Ok(self
            .files
            .listFiles(&self.directory(&directory)?)?
            .into_iter()
            .filter(|entry| !entry.isDirectory)
            .map(|entry| entry.name)
            .collect())
    }

    /// Freezes a mounted backup in the same private selection area as a picked file.
    pub fn stageBackup(&self, directory: String, name: String) -> Result<String, String> {
        validateName(&name)?;
        let source = format!("{}/{}", self.directory(&directory)?, name);
        let path = selectionPath(&name)?;
        if let Err(error) = self.files.copyFile(&source, &path, false) {
            self.removeTemporary(&path);
            return Err(error);
        }
        Ok(path)
    }

    /// Resolves only private picker files. Opening a missing path would create a blank SQLite file.
    async fn openBackup(&self, path: &str) -> Result<(AppDatabase, i64), String> {
        let key = selectionStoragePath(path)?;
        let file = self.files.fileExists(path)?;
        let lower = path.to_ascii_lowercase();
        if !file.exists || file.isDirectory || file.size == 0 || !(lower.ends_with(".sqlite") || lower.ends_with(".gz")) {
            return Err("Select a non-empty Operit database backup (.sqlite or .sqlite.gz)".into());
        }
        let database = AppDatabase::openBackup(self.sqlite.clone(), &key).await.map_err(|e| e.to_string())?;
        Ok((database, file.size))
    }

    /// Reads the original counts without scanning or migrating the file on cancellation.
    pub async fn inspectBackup(&self, path: String) -> Result<ChatBackupPreview, String> {
        if path.to_ascii_lowercase().ends_with(".gz") {
            self.unpackSelection(&path)?;
        }
        let (database, bytes) = self.openBackup(&path).await?;
        let (chats, messages) = database.chatCounts().await.map_err(|e| e.to_string())?;
        Ok(ChatBackupPreview { chats, messages, bytes })
    }

    /// Installs the confirmed private copy and verifies it before publishing a sync baseline.
    pub async fn restoreSelectedFile(&self, path: String, preview: ChatBackupPreview) -> Result<(), String> {
        let (backup, bytes) = self.openBackup(&path).await?;
        if bytes != preview.bytes {
            return Err("The selected backup changed during confirmation".into());
        }
        backup.prepareRestore().await.map_err(|e| e.to_string())?;
        drop(backup);
        let database = &self.database;
        let store = database.store();
        let live = store.path().to_string_lossy();
        let saved = format!("{live}.previous-{}", uuid::Uuid::new_v4().simple());
        let sync = || SqlChatSyncStore::newWithStorage(self.storage.clone(), RuntimeStorePaths::default(), database);
        let previous = sync().await.map_err(|e| e.to_string())?.restoration().await.map_err(|e| e.to_string())?;
        store.withIdleConversations(|| async {
            let mut preserved = false;
            let result = store.withDatabaseFile(|| {
                self.files.copyFile(&live, &saved, false).map_err(SqliteStoreError::Message)?;
                preserved = true;
                self.files.moveFile(&path, &live).map_err(SqliteStoreError::Message)
            }).await;
            let result = async {
                result?;
                if database.chatCounts().await? != (preview.chats, preview.messages) {
                    return Err(SqliteStoreError::Message("Restored database counts do not match the backup".into()));
                }
                sync().await.map_err(|e| SqliteStoreError::Message(e.to_string()))?
                    .establishRestoreBaseline(previous).await
                    .map_err(|e| SqliteStoreError::Message(e.to_string()))
            }.await;
            if let Err(error) = result {
                if preserved {
                    store.undoFileReplacement(|| self.files.moveFile(&saved, &live).map_err(SqliteStoreError::Message)).await
                        .map_err(|undo| SqliteStoreError::Message(format!("{error}; cannot restore original database from {saved}: {undo}")))?;
                } else {
                    self.removeTemporary(&saved);
                }
                return Err(error);
            }
            self.removeTemporary(&saved);
            Ok(())
        }).await.map_err(|e| e.to_string())?;
        store.notifyInvalidated().await.map_err(|e| e.to_string())?;
        self.clearUnavailableCurrentChatSelection().await
    }

    /// Retires a private copy without reporting an already committed restore as failed.
    fn removeTemporary(&self, path: &str) {
        if let Err(error) = self.files.fileExists(path).and_then(|file| {
            if file.exists { self.files.deleteFile(path, false)?; }
            Ok(())
        }) {
            operit_host_api::logHostError("ChatBackup", &error);
        }
    }

    /// Clears a missing selection in the restored runtime, matching history startup.
    async fn clearUnavailableCurrentChatSelection(&self) -> Result<(), String> {
        let manager = ChatHistoryManager::getInstanceWithStorage(
            self.storage.clone(), self.sqlite.clone(), RuntimeStorePaths::default(),
        ).await.map_err(|e| e.to_string())?;
        if let Some(chatId) = manager.currentChatIdFlow().map_err(|e| e.to_string())? {
            if !manager.chatExists(chatId).await.map_err(|e| e.to_string())? {
                manager.clearCurrentChatId().await.map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    /// Removes one backup file selected by the retention policy.
    pub fn removeBackup(&self, directory: String, name: String) -> Result<(), String> {
        validateName(&name)?;
        self.files
            .deleteFile(&format!("{}/{}", self.directory(&directory)?, name), false)
    }

    /// Resolves an existing external mount outside live application storage.
    fn directory(&self, directory: &str) -> Result<String, String> {
        let mount = MountRegistry::withStorage(self.storage.clone())
            .list()?
            .into_iter()
            .find(|mount| mount.vfsPath() == directory)
            .ok_or("Select an external folder and mount it as the backup directory")?;
        let root = mount.vfsPath();
        for live in ["/operitapp/data", "/operitapp/workspaces"] {
            if self.files.isWithin(live, &root)? {
                return Err(
                    "Choose a backup directory outside application data and workspaces".into(),
                );
            }
        }
        let metadata = self.files.fileExists(&root)?;
        if !metadata.exists {
            return Err("The selected backup directory no longer exists".into());
        }
        if !metadata.isDirectory {
            return Err("Select the folder containing the database backups".into());
        }
        Ok(root)
    }
}

/// Restricts file operations to direct backup filenames.
fn validateName(name: &str) -> Result<(), String> {
    if !name.starts_with("operit-chats-")
        || !(name.ends_with(".sqlite") || name.ends_with(".sqlite.gz"))
        || name.chars().any(|value| matches!(value, '/' | '\\' | '\0'))
    {
        return Err("Invalid chat backup filename".into());
    }
    Ok(())
}

/// Reads the creation timestamp from the backup filename without accessing its contents.
fn snapshot(name: String) -> Result<ChatBackupSnapshot, String> {
    let createdAt = name
        .strip_suffix(".sqlite.gz")
        .and_then(|stem| stem.rsplit('-').next())
        .ok_or("Backup timestamp is missing")?
        .parse::<i64>()
        .map_err(|e| e.to_string())?;
    Ok(ChatBackupSnapshot { name, createdAt })
}
