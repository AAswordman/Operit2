#![allow(non_snake_case)]

use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_util::FileUtils::FileUtils;
use operit_util::RuntimeStorageLayout::{runtimeStorageOwnership, RuntimeStorageOwnership};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::RuntimeStorageHost::{storageOperation, storageFuture};
use crate::Transaction::{compaction::Initialization, kernel::CorrectionFile, sql_snapshot, Owner, Snapshot};
use crate::SyncOperationStore::{
    NewSyncOperation, SyncOperation, SyncOperationSemantics, SyncOperationStore,
};

pub const RUNTIME_FILE_SYNC_DOMAIN: &str = "runtime_file";
const RUNTIME_FILE_SYNC_ENTITY_TYPE: &str = "file";

/// Reserve related destinations together, including directory moves and recursive deletions.
#[derive(Default)]
pub(crate) struct FileWriters(tokio::sync::Mutex<Vec<std::sync::Weak<FileWriter>>>);

pub(crate) struct FileWriter {
    paths: std::collections::BTreeSet<String>,
    parents: std::collections::BTreeSet<String>,
    finished: tokio::sync::watch::Sender<()>,
}

impl FileWriters {
    /// Acquire all destinations atomically. A blocked batch never owns a subset of its files.
    pub(crate) async fn reserve<'a>(&self, paths: impl IntoIterator<Item = &'a str>) -> Arc<FileWriter> {
        let paths = paths.into_iter().map(|path| path.trim_end_matches('/').to_lowercase())
            .collect::<std::collections::BTreeSet<_>>();
        let parents = paths.iter().flat_map(|path| path.match_indices('/').map(|(i, _)| path[..i].to_owned())).collect();
        let writer = Arc::new(FileWriter { paths, parents, finished: tokio::sync::watch::channel(()).0 });
        loop {
            let mut active = self.0.lock().await;
            active.retain(|entry| entry.strong_count() != 0);
            let conflict = active.iter().filter_map(std::sync::Weak::upgrade).find(|other| {
                !writer.paths.is_disjoint(&other.paths) || !writer.paths.is_disjoint(&other.parents)
                    || !writer.parents.is_disjoint(&other.paths)
            });
            let Some(other) = conflict else {
                active.push(Arc::downgrade(&writer));
                return writer;
            };
            let mut finished = other.finished.subscribe();
            drop(other);
            drop(active);
            // The last owner closes this channel after its commit or rollback, including on cancellation.
            let _ = finished.changed().await;
        }
    }
}

/// Separates unreadable scopes from observed absence while tracking filesystem mutations.
#[derive(Default)]
struct CapturedFiles {
    files: std::collections::BTreeMap<String, (i64, i64)>,
    skipped: std::collections::BTreeSet<String>,
}

impl CapturedFiles {
    /// Retains typed scan isolation and records the scope that must not publish deletions.
    fn read<T>(&mut self, path: &str, result: operit_host_api::HostResult<T>) -> Result<Option<T>, String> {
        operit_host_api::FileScan::read(result, |error| {
            self.skipped.insert(path.to_string());
            operit_util::AppLogger::AppLogger::w("RuntimeFileSyncStore", &format!("Skipping inaccessible path {path}: {error}"));
        }).map_err(|error| error.to_string())
    }

    /// Tests exact paths and descendants without conflating adjacent directory names.
    fn excludes(&self, path: &str) -> bool {
        self.skipped.iter().any(|scope| path == scope || path.starts_with(&format!("{scope}/")))
    }
}

pub use crate::SyncBlobIo::RuntimeFileSyncReference;
pub(crate) use crate::SyncBlobIo::{validateBlobReference,validateContentHash,verifyBlob};

/// One frame is also the checkpoint unit for a large, interrupted upload.
pub const SYNC_BLOB_CHUNK_BYTES: usize = 1024 * 1024;

/// Offsets belong to a single stream and never enter the durable transaction reference.
#[derive(Serialize, Deserialize)]
pub struct BlobTransfer {
    #[serde(flatten)]
    pub reference: RuntimeFileSyncReference,
    #[serde(default)]
    pub offset: i64,
}

impl BlobTransfer {
    /// The final block must always be sent and checked before publication.
    pub fn validate(&self) -> Result<(), String> {
        validateBlobReference(&self.reference)?;
        if self.offset < 0 || self.offset % SYNC_BLOB_CHUNK_BYTES as i64 != 0
            || (self.offset != 0 && self.offset >= self.reference.size) {
            return Err("Invalid synchronization blob resume offset".into());
        }
        Ok(())
    }
}

/// File state carries metadata separately from content-addressed transport references.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub(crate) struct RuntimeFileSnapshot {
    #[serde(flatten)]
    pub reference: RuntimeFileSyncReference,
    // Historical originals did not record a source modification time.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub modifiedAt: Option<i64>,
}

/// Records and applies synchronized snapshots for explicitly registered runtime files.
#[derive(Clone)]
pub struct RuntimeFileSyncStore {
    storageHost: Arc<dyn RuntimeStorageHost>,
    syncRootPath: String,
    syncOperationStore: SyncOperationStore,
}

/// Both live corrections and immutable initializations use the same snapshot transfer.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
pub enum SnapshotSource {
    Current { owner: Owner, token: String },
    Initialization { operation: SyncOperation },
}

/// The receiver advertises exact row partitions independently of history ownership.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileCoverage {
    pub owner: crate::Transaction::Owner,
    pub covered: std::collections::BTreeSet<String>,
    #[serde(skip_serializing_if = "Option::is_none")]
    pub partitions: Option<crate::Transaction::sql_snapshot::Partitions>,
    /// Private, immutable receiver rows for an initializer that can race live writes.
    #[serde(skip_serializing_if = "Option::is_none")]
    pub frozen: Option<RuntimeFileSyncReference>,
}

/// The winning file plus the losing history coverage it supersedes.
#[derive(Clone, Debug, serde::Serialize, serde::Deserialize)]
#[serde(deny_unknown_fields)]
pub struct FileCorrectionReference {
    pub source: RuntimeFileSyncReference,
    pub superseded: Option<RuntimeFileSyncReference>,
    /// Exact failed originals accepted by this correction, never a time cutoff.
    #[serde(default, skip_serializing_if = "std::collections::BTreeSet::is_empty")]
    pub skipped: std::collections::BTreeSet<String>,
}

/// Carries the async-admitted journal writer into an already synchronous SQL transaction.
pub(crate) struct TransactionBlobs {
    journal: tokio::sync::OwnedMappedMutexGuard<Option<crate::Transaction::Journal>, crate::Transaction::Journal>,
    files: RuntimeFileSyncStore,
}

impl TransactionBlobs {
    /// Protects a blob from collection before reading or publishing its carrier.
    fn leasePath(&mut self, reference: &RuntimeFileSyncReference) -> Result<String, String> {
        validateBlobReference(reference)?;
        self.journal.lease_blobs(&[&reference.contentHash]).map_err(|error| error.to_string())?;
        self.files.blobPath(&reference.contentHash)
    }

    /// Streams a verified SQL initializer without waiting inside the owner transaction.
    pub(crate) fn storeStream(&mut self, reference: &RuntimeFileSyncReference, reader: &mut dyn std::io::Read) -> Result<(), String> {
        let path = self.leasePath(reference)?;
        crate::SyncBlobIo::write_stream(self.files.storageHost.as_ref(), &path, reference, |writer| {
            std::io::copy(reader, writer).map(|_| ()).map_err(|error| error.to_string())
        })
    }

    /// Encodes a prehashed SQL snapshot while holding its durable journal lease.
    pub(crate) fn storeJsonBlobWithDigest<T: Serialize>(&mut self, value: &T, contentHash: String, size: u64)
        -> Result<RuntimeFileSyncReference, String> {
        let reference = RuntimeFileSyncReference { contentHash, size: i64::try_from(size).map_err(|_| "Synchronization blob is too large")? };
        let path = self.leasePath(&reference)?;
        self.files.writeJsonCarrier(&path, value, &reference)?;
        Ok(reference)
    }

    /// Decodes the exact leased snapshot using synchronous transaction operations.
    pub(crate) fn readStagedJson<T: serde::de::DeserializeOwned>(&mut self, reference: &RuntimeFileSyncReference, root: &[&str])
        -> Result<(T, Arc<crate::Transaction::sql_snapshot::SqlSnapshot>), String> {
        let path = self.leasePath(reference)?;
        if !self.files.storageHost.exists(&path).map_err(|error| error.to_string())? {
            let source = self.journal.file_sources(&reference.contentHash).map_err(|error| error.to_string())?.into_iter()
                .find(|source| source.current(self.files.storageHost.as_ref()).unwrap_or(false))
                .ok_or_else(|| format!("Synchronization blob is unavailable: {}", reference.contentHash))?;
            crate::SyncBlobIo::pin_file(self.files.storageHost.as_ref(), &path, &source.path, &source.reference, crate::SyncBlobIo::BlobFlush::All)?;
        }
        sql_snapshot::read_staged(self.files.storageHost.clone(), &path, reference, root)
    }
}

impl RuntimeFileSyncStore {
    /// Waits for the journal writer before entering the owner's synchronous SQL transaction.
    pub(crate) async fn lockTransactionBlobs(&self) -> Result<TransactionBlobs, String> {
        let journal = self.syncOperationStore.lockJournal().await.map_err(|error| error.to_string())?;
        Ok(TransactionBlobs { files: self.clone(), journal })
    }
    /// Ordinary file operations are complete replacement states, including deletion tombstones.
    pub fn isCompleteState(operation: &SyncOperation) -> bool {
        operation.domain == RUNTIME_FILE_SYNC_DOMAIN && operation.entityType == RUNTIME_FILE_SYNC_ENTITY_TYPE
            && operation.semantics == SyncOperationSemantics::EntityState && matches!(operation.operation.as_str(), "upsert" | "delete")
    }

    /// Observe durable originals once per page; failed file application remains pending.
    pub async fn prepareSyncedOperations(&self, operations: &[SyncOperation]) -> Result<(), String> {
        self.syncOperationStore.observeOperations(operations.iter().filter(|op| Self::isCompleteState(op)
            && requireSpaceFile(&op.entityId).is_ok() && FileUtils::isPortableFilePath(&op.entityId)
            && Self::requiredBlob(op).is_ok())).await.map_err(|e|e.to_string())
    }

    /// Creates a runtime file synchronization store over one host and operation root.
    pub fn new(storageHost: Arc<dyn RuntimeStorageHost>, syncRootPath: impl Into<String>) -> Self {
        let syncRootPath = syncRootPath.into();
        Self {
            syncOperationStore: SyncOperationStore::new(storageHost.clone(), syncRootPath.clone()),
            storageHost,
            syncRootPath,
        }
    }

    /// Keep a started mutation, its journal publication and the destination reservation together.
    async fn mutateFiles<'a, T: Send + 'static>(&self, paths: impl IntoIterator<Item = &'a str>,
        work: impl std::future::Future<Output = Result<T, String>> + Send + 'static) -> Result<T, String> {
        let notices = crate::SyncOperationStore::CommitNotices::new();
        let writer = self.syncOperationStore.fileWriters().reserve(paths).await;
        let owner = self.syncOperationStore.clone();
        notices.scope(storageFuture(self.storageHost.as_ref(), "publish synchronization files", async move {
            let result = work.await;
            drop(writer);
            drop(owner);
            result
        })).await.map_err(|error| error.to_string())?
    }

    /// Write managed content after admission, or record an ordinary file directly.
    pub async fn writeBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            self.requireFileOwner(storagePath)?;
            return crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(self.storageHost.clone(), self.syncRootPath.clone())
                .inventory().await.trackPaths(&[storagePath], || self.storageHost.writeBytes(storagePath, content).map_err(|e| e.to_string())).await;
        }
        self.writeOrdinaryBytes(storagePath, content).await
    }

    /// Publish an explicit change from an ordinary file owner.
    pub async fn writeOrdinaryBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        self.writeSnapshot(storagePath, content, false).await
    }

    /// Seed an ordinary file below user edits and deletion tombstones.
    pub async fn initializeOrdinaryBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        self.writeSnapshot(storagePath, content, true).await
    }

    /// Seed only files with no prior synchronized version.
    pub async fn initializeBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            if self.hasSnapshot(storagePath).await? { return Ok(()); }
            return self.writeBytes(storagePath, content).await;
        }
        self.initializeOrdinaryBytes(storagePath, content).await
    }

    /// Reports whether this file has synchronized state, even when it has been deleted.
    pub async fn hasSnapshot(&self, storagePath: &str) -> Result<bool, String> {
        self.syncOperationStore.hasEntityVersion(RUNTIME_FILE_SYNC_DOMAIN, RUNTIME_FILE_SYNC_ENTITY_TYPE, storagePath).await
            .map_err(|error| error.to_string())
    }

    /// Excludes files whose database owner journals its own records.
    fn requireFileOwner(&self, storagePath: &str) -> Result<(), String> {
        requireSpaceFile(storagePath)?;
        if crate::PluginStorage::ownsFile(self.storageHost.clone(),storagePath).map_err(|e|e.to_string())? {
            return Err("Registered database files require record-level storage operations".into());
        }
        Ok(())
    }

    /// Writes explicit changes and initial seeds through the same file synchronization path.
    async fn writeSnapshot(&self, storagePath: &str, content: &[u8], initial: bool) -> Result<(), String> {
        requireSpaceFile(storagePath)?;
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            return Err("Managed file requires workspace admission".into());
        }
        let files = self.clone();
        let path = storagePath.to_owned();
        let content = content.to_vec();
        self.mutateFiles([storagePath], async move {
            if initial && files.hasSnapshot(&path).await? { return Ok(()); }
            files.requireFileOwner(&path)?;
            files.storageHost.writeBytes(&path, &content).map_err(|error| error.to_string())?;
            if FileUtils::isPortableFilePath(&path) { files.recordSnapshot(&path, Some(&content), initial).await?; }
            Ok(())
        }).await
    }

    /// Hashes the live file in bounded Host reads without retaining its contents.
    async fn liveReference(&self, storagePath: &str) -> Result<RuntimeFileSyncReference, String> {
        let path = storagePath.to_owned();
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "hash live synchronization file", move || {
            let mut digest = Sha256::new();
            let mut size = 0;
            loop {
                let chunk = host.readBytesRange(&path, size, SYNC_BLOB_CHUNK_BYTES).map_err(|e| e.to_string())?;
                if chunk.is_empty() { break; }
                size += chunk.len() as u64;
                digest.update(chunk);
            }
            Ok(RuntimeFileSyncReference { contentHash: format!("{:x}", digest.finalize()), size: i64::try_from(size).map_err(|_| "File is too large")? })
        }).await.map_err(|e| e.to_string())?
    }

    /// Publish edits made outside the VFS before selecting delivery candidates.
    pub(crate) async fn reconcileExternalEdits(&self) -> Result<usize, String> {
        let files = self.clone();
        storageFuture(self.storageHost.as_ref(), "observe external synchronization edits", async move {
            files.observeFileSources().await
        }).await.map_err(|e| e.to_string())?
    }

    /// Observe one live path at a time and revalidate its indexed revision before publication.
    async fn observeFileSources(&self) -> Result<usize, String> {
        // Pending replay changes which sources may originate edits, so observe it in writer order.
        let sources = self.syncOperationStore.writeJournal(move |journal| journal.tracked_file_sources()).await.map_err(|e| e.to_string())?;
        let mut changes = 0;
        let mut scan = CapturedFiles::default();
        for source in sources {
            let path = source.path.as_str();
            if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(path)
                || !FileUtils::isPortableFilePath(path) || requireSpaceFile(path).is_err() { continue; }
            let _writer = self.syncOperationStore.fileWriters().reserve([path]).await;
            let Some(exists) = scan.read(path, self.storageHost.exists(path))? else { continue; };
            let modified = if exists {
                let Some(time) = scan.read(path, self.storageHost.modifiedAt(path))? else { continue; };
                if time == source.modified_at { continue; }
                Some(time)
            } else { None };
            if crate::PluginStorage::ownsFile(self.storageHost.clone(), path).map_err(|e| e.to_string())? { continue; }
            let observed = if modified.is_some() { Some(self.liveReference(path).await?) } else { None };
            // A simultaneous application or local write invalidates this observation.
            let indexed = source.clone();
            let current = self.syncOperationStore.writeJournal(move |journal| {
                Ok(journal.file_sources(&indexed.reference.contentHash)?.into_iter()
                    .any(|entry| entry.path == indexed.path && entry.modified_at == indexed.modified_at))
            }).await.map_err(|e| e.to_string())?;
            if !current { continue; }
            if let (Some(reference), Some(time)) = (observed, modified) {
                if scan.read(path, self.storageHost.modifiedAt(path))? != Some(time) { continue; }
                if reference == source.reference {
                    self.indexMaterializedFiles(&[(path, Some((&reference, Some(time))))]).await?;
                    continue;
                }
                self.publishSnapshot(path, reference, time, false).await?;
            } else {
                if scan.read(path, self.storageHost.exists(path))? != Some(false) { continue; }
                self.recordDeletion(path).await?;
            }
            changes += 1;
        }
        Ok(changes)
    }

    /// Records observed bytes without rewriting an externally edited workspace file.
    pub(crate) async fn recordSnapshot(&self, storagePath: &str, content: Option<&[u8]>, initial: bool) -> Result<RuntimeFileSyncReference, String> {
        self.requireFileOwner(storagePath)?;
        let reference = match content {
            Some(content) => fileReference(content)?,
            None => self.liveReference(storagePath).await?,
        };
        self.recordObservedSnapshot(storagePath, reference, initial).await
    }

    /// Records a prehashed observation using the current source timestamp.
    async fn recordObservedSnapshot(&self, path: &str, reference: RuntimeFileSyncReference, initial: bool) -> Result<RuntimeFileSyncReference, String> {
        self.publishSnapshot(path, reference, self.storageHost.modifiedAt(path).map_err(|e| e.to_string())?, initial).await
    }

    /// Commit the observed timestamp with the matching content reference.
    async fn publishSnapshot(&self, storagePath: &str, reference: RuntimeFileSyncReference, modified: i64, initial: bool) -> Result<RuntimeFileSyncReference, String> {
        let mut deviceId = self.syncOperationStore.localDeviceId().await.map_err(|error| error.to_string())?;
        let modifiedAt = Some(modified);
        let mut payload = serde_json::to_value(RuntimeFileSnapshot { reference: reference.clone(), modifiedAt }).map_err(|e| e.to_string())?;
        if initial {
            deviceId.push_str(":initial");
            payload["initial"] = true.into();
        }
        self.commitFileChange(&deviceId, NewSyncOperation {
            domain: RUNTIME_FILE_SYNC_DOMAIN.to_string(),
            entityType: RUNTIME_FILE_SYNC_ENTITY_TYPE.to_string(),
            entityId: storagePath.to_string(),
            operation: "upsert".to_string(),
            semantics: SyncOperationSemantics::EntityState,
            payload,
        }).await?;
        Ok(reference)
    }

    /// Republishes current bytes and tombstones before retiring the captured file history.
    pub(crate) async fn resetTransactions(&self, managed: &crate::WorkspaceFileSyncStore::WorkspaceInventory) -> Result<usize, String> {
        managed.prepareTrackedPaths::<&str>(&[]).await?;
        // Capture the reset boundary after preceding journal mutations finish.
        let originals = self.syncOperationStore.writeJournal(move |journal| {
            Ok(journal.headers(None)?.into_iter().filter(|record| record.domain == RUNTIME_FILE_SYNC_DOMAIN)
                .map(|record| (record.entity_id, record.op_id)).collect::<Vec<_>>())
        }).await.map_err(|e| e.to_string())?;
        let paths = originals.iter().map(|(path, _)| path.clone()).collect::<std::collections::BTreeSet<_>>();
        let mut replaced = std::collections::BTreeSet::new();
        for path in paths {
            if !FileUtils::isPortableFilePath(&path) || requireSpaceFile(&path).is_err() || crate::PluginStorage::ownsFile(self.storageHost.clone(),&path).map_err(|e|e.to_string())? { continue; }
            let _writer = self.syncOperationStore.fileWriters().reserve([path.as_str()]).await;
            let limit = if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(&path) {
                match managed.captureLimit(&path)? { Some(limit) => Some(limit), None => continue }
            } else { None };
            if self.storageHost.exists(&path).map_err(|e|e.to_string())? {
                let host = self.storageHost.clone();
                let captured = path.clone();
                let reference = storageOperation(self.storageHost.as_ref(), "capture file for synchronization reset", move || {
                    let bytes = match limit {
                        Some(limit) => crate::FileSyncPolicy::readLimited(host.as_ref(), &captured, limit)?,
                        None => host.readBytes(&captured).map_err(|e| e.to_string())?,
                    };
                    fileReference(&bytes)
                }).await.map_err(|e| e.to_string())??;
                self.requireFileOwner(&path)?;
                self.recordObservedSnapshot(&path, reference, false).await?;
            } else { self.recordDeletion(&path).await?; }
            replaced.insert(path);
        }
        let count = replaced.len();
        self.syncOperationStore.writeJournal(move |journal| journal.transaction(|tx| crate::Transaction::Journal::retire_ids(tx,
            originals.into_iter().filter(|(path, _)| replaced.contains(path)).map(|(_, id)| id))))
            .await.map_err(|e| e.to_string())?;
        Ok(count)
    }

    /// Appends bytes to a Space file and records the resulting complete snapshot.
    pub async fn appendBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        self.requireFileOwner(storagePath)?;
        self.trackChanges(&[storagePath.into()], || self.storageHost.appendBytes(storagePath, content).map_err(|e| e.to_string())).await
    }

    /// Lists synchronized paths without reading their contents.
    pub async fn liveFilePaths(&self, directory: &str) -> Result<std::collections::BTreeSet<String>, String> {
        let directory = directory.to_owned();
        self.syncOperationStore.readJournalTask(move |journal| journal.live_file_paths(&directory)).await
            .map_err(|error| error.to_string())
    }

    /// Deletes a Space file and records a synchronized tombstone.
    pub async fn delete(&self, storagePath: &str) -> Result<(), String> {
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            self.requireFileOwner(storagePath)?;
            return crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(self.storageHost.clone(), self.syncRootPath.clone())
                .inventory().await.trackPaths(&[storagePath], || self.removeFile(storagePath)).await;
        }
        self.deleteOrdinary(storagePath).await
    }

    /// Remove ordinary file content before publishing its tombstone.
    pub async fn deleteOrdinary(&self, storagePath: &str) -> Result<(), String> {
        requireSpaceFile(storagePath)?;
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            return Err("Managed file requires workspace admission".into());
        }
        let files = self.clone();
        let path = storagePath.to_owned();
        self.mutateFiles([storagePath], async move {
            files.requireFileOwner(&path)?;
            files.removeFile(&path)?;
            files.recordDeletion(&path).await
        }).await
    }

    /// Preserve idempotent deletion for both managed and ordinary files.
    fn removeFile(&self, storagePath: &str) -> Result<(), String> {
        if self.storageHost.exists(storagePath).map_err(|e| e.to_string())? {
            self.storageHost.delete(storagePath, false).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Records an observed deletion without deleting a possibly recreated local file.
    pub(crate) async fn recordDeletion(&self, storagePath: &str) -> Result<(), String> {
        requireSpaceFile(storagePath)?;
        if !FileUtils::isPortableFilePath(storagePath) { return Ok(()); }
        if crate::PluginStorage::ownsFile(self.storageHost.clone(),storagePath).map_err(|e|e.to_string())? {
            return Err("Registered database files require record-level storage operations".into());
        }
        let deviceId = self.syncOperationStore.localDeviceId().await.map_err(|e|e.to_string())?;
        self.commitFileChange(&deviceId, NewSyncOperation {
            domain: RUNTIME_FILE_SYNC_DOMAIN.to_string(),
            entityType: RUNTIME_FILE_SYNC_ENTITY_TYPE.to_string(),
            entityId: storagePath.to_string(),
            operation: "delete".to_string(),
            semantics: SyncOperationSemantics::EntityState,
            payload: serde_json::Value::Null,
        }).await
    }

    /// Defers publishing a committed change until the surrounding inventory releases admission.
    async fn commitFileChange(&self, deviceId: &str, operation: NewSyncOperation) -> Result<(), String> {
        self.syncOperationStore.commitLocalOperation(deviceId, false, || Ok((operation, ())), |_, ()| {})
            .await.map_err(|error| error.to_string())?;
        Ok(())
    }

    /// Yield after a page without retaining the chat database or a journal lease.
    pub(crate) fn yieldStorageTurn(&self) -> operit_host_api::HostRuntimeTurnFuture {
        self.storageHost.yieldStorageTurn()
    }

    /// Tracks VFS mutations using declared storage ownership, without knowledge of file consumers.
    /// Capturing before the operation preserves tombstones for recursive deletion and moves.
    pub async fn trackChanges<T>(&self, paths: &[String], change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let managed = paths.iter().filter(|path| crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::affectedBy(path)).collect::<Vec<_>>();
        if !managed.is_empty() {
            let inventory = crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(self.storageHost.clone(), self.syncRootPath.clone()).inventory().await;
            inventory.withCommitNotices(async {
                inventory.prepareTrackedPaths(&managed).await?;
                self.captureChanges(paths, async move || change()).await
            }).await
        } else {
            self.captureChanges(paths, async move || change()).await
        }
    }

    /// Capture changes to dedicated ordinary storage roots such as installed skills.
    pub async fn trackOrdinaryChanges<T>(&self, paths: &[String], change: impl AsyncFnOnce() -> Result<T, String>) -> Result<T, String> {
        if paths.iter().any(|path| crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::affectedBy(path)) {
            return Err("Managed file requires workspace admission".into());
        }
        self.captureChanges(paths, change).await
    }

    /// Compare ordinary files around a single mutation, including mixed path sets.
    async fn captureChanges<T>(&self, paths: &[String], change: impl AsyncFnOnce() -> Result<T, String>) -> Result<T, String> {
        let notices = crate::SyncOperationStore::CommitNotices::new();
        let _writer = self.syncOperationStore.fileWriters().reserve(paths.iter().map(String::as_str)).await;
        notices.scope(self.captureReservedChanges(paths, change)).await
    }

    /// Record both successful writes and partial changes before releasing the affected paths.
    async fn captureReservedChanges<T>(&self, paths: &[String], change: impl AsyncFnOnce() -> Result<T, String>) -> Result<T, String> {
        let before = self.captureFiles(paths).await?;
        let result = change().await;
        let mut after = self.captureFiles(paths).await?;
        let changed = after.files.iter().filter(|(path, stamp)| before.files.get(*path) != Some(*stamp))
            .map(|(path, _)| path.clone()).collect::<Vec<_>>();
        for path in changed {
            let host = self.storageHost.clone();
            let captured = path.clone();
            let observed = storageOperation(self.storageHost.as_ref(), "capture changed file", move || {
                host.readBytes(&captured).map(|bytes| fileReference(&bytes))
            }).await.map_err(|e| e.to_string())?;
            let Some(reference) = after.read(&path, observed)? else { continue; };
            self.requireFileOwner(&path)?;
            self.recordObservedSnapshot(&path, reference?, false).await?;
        }
        for path in before.files.keys() {
            if after.files.contains_key(path) || after.excludes(path) { continue; }
            if after.read(path, self.storageHost.exists(path))? == Some(false) {
                self.recordDeletion(path).await?;
            }
        }
        result
    }

    /// Scans the requested VFS paths on the Host queue.
    async fn captureFiles(&self, paths: &[String]) -> Result<CapturedFiles, String> {
        let paths = paths.to_vec();
        let files = self.clone();
        storageOperation(self.storageHost.as_ref(), "scan synchronization files", move || {
            files.scanFiles(&paths)
        }).await.map_err(|e| e.to_string())?
    }

    /// Captures metadata for registered files under the requested VFS paths.
    fn scanFiles(&self, paths: &[String]) -> Result<CapturedFiles, String> {
        let mut files = CapturedFiles::default();
        for path in paths {
            if !FileUtils::isPortableFilePath(path) { continue; }
            if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(path) { continue; }
            if files.read(path, self.storageHost.exists(path))? != Some(true) { continue; }
            let Some((parent, _)) = path.rsplit_once('/') else {
                let Some(entries) = files.read(path, self.storageHost.list(path))? else { continue; };
                for entry in entries { self.captureEntry(entry, &mut files)?; }
                continue;
            };
            let Some(entries) = files.read(parent, self.storageHost.list(parent))? else { continue; };
            let Some(entry) = entries.into_iter().find(|entry| entry.path == *path) else {
                files.skipped.insert(path.clone());
                continue;
            };
            self.captureEntry(entry, &mut files)?;
        }
        Ok(files)
    }

    /// Visits each listed entry once, excluding registered databases and device-local files.
    fn captureEntry(&self, entry: operit_host_api::RuntimeStorageEntry, files: &mut CapturedFiles) -> Result<(), String> {
        let path = &entry.path;
        if !FileUtils::isPortableFilePath(path) { return Ok(()); }
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(path) { return Ok(()); }
        if crate::PluginStorage::ownsFile(self.storageHost.clone(), path).map_err(|e|e.to_string())? { return Ok(()); }
        if entry.isDirectory {
            let Some(entries) = files.read(path, self.storageHost.list(path))? else { return Ok(()); };
            for child in entries {
                if !child.path.starts_with(&format!("{path}/")) { return Err("Storage entry escaped directory".into()); }
                self.captureEntry(child, files)?;
            }
        } else if runtimeStorageOwnership(path) == Ok(RuntimeStorageOwnership::Space) {
            if let Some(modified) = files.read(path, self.storageHost.modifiedAt(path))? {
                files.files.insert(path.clone(), (entry.size, modified));
            }
        }
        Ok(())
    }

    /// Applies one validated runtime file operation without recording another local mutation.
    pub async fn applySyncedOperation(
        storageHost: Arc<dyn RuntimeStorageHost>,
        syncRootPath: impl Into<String>,
        storagePath: &str,
        operation: &str,
        payload: serde_json::Value,
    ) -> Result<(), String> {
        if !crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            return Self::applyOrdinaryOperation(storageHost, syncRootPath, storagePath, operation, payload).await;
        }
        requireSpaceFile(storagePath)?;
        if !FileUtils::isPortableFilePath(storagePath) { return Ok(()); }
        if crate::PluginStorage::ownsFile(storageHost.clone(),storagePath).map_err(|e|e.to_string())? {
            return Err("Registered database files require record-level storage operations".into());
        }
        crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(storageHost, syncRootPath)
            .inventory().await.apply(storagePath, operation, payload).await
    }

    /// Apply a non-workspace record after the owner registry has routed managed files.
    pub async fn applyOrdinaryOperation(
        storageHost: Arc<dyn RuntimeStorageHost>,
        syncRootPath: impl Into<String>,
        storagePath: &str,
        operation: &str,
        payload: serde_json::Value,
    ) -> Result<(), String> {
        requireSpaceFile(storagePath)?;
        if !FileUtils::isPortableFilePath(storagePath) { return Ok(()); }
        if crate::PluginStorage::ownsFile(storageHost.clone(),storagePath).map_err(|e|e.to_string())? {
            return Err("Registered database files require record-level storage operations".into());
        }
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            return Err("Managed file requires a workspace inventory".into());
        }
        let store = Self::new(storageHost, syncRootPath);
        let files = store.clone();
        let path = storagePath.to_owned();
        let operation = operation.to_owned();
        store.mutateFiles([storagePath], async move {
            let source = files.prepareMaterialization(&path, &operation, &payload).await?;
            let reference = files.materializeFile(&path, source.as_ref()).await?;
            files.indexMaterializedFile(&path, reference.as_ref()).await
        }).await
    }

    /// Publishes independent ordinary files, then commits successful indices and versions once.
    pub async fn materializeFiles(&self, operations: &[SyncOperation]) -> Result<std::collections::BTreeMap<String, Result<(), String>>, String> {
        let files = self.clone();
        let batch = operations.to_vec();
        self.mutateFiles(operations.iter().map(|op| op.entityId.as_str()), async move {
            files.materializeReservedFiles(&batch).await
        }).await
    }

    /// Decide winners only after all earlier local edits to the destinations have committed.
    async fn materializeReservedFiles(&self, operations: &[SyncOperation]) -> Result<std::collections::BTreeMap<String, Result<(), String>>, String> {
        let decisions = self.syncOperationStore.shouldApplyOperations(operations).await.map_err(|error| error.to_string())?;
        let mut outcomes = std::collections::BTreeMap::new();
        let mut committed = Vec::new();
        let mut references = Vec::new();
        let mut start = 0;
        while start < operations.len() {
            // Pin all independent sources before publishing a destination that may replace one.
            // Deletes, marker changes and overlapping destinations remain ordered.
            let mut paths = std::collections::BTreeSet::new();
            let mut parents = std::collections::BTreeSet::new();
            let count = operations[start..].iter().take_while(|op| {
                if op.operation != "upsert" || !op.payload["size"].as_u64().is_some_and(|size| size <= SYNC_BLOB_CHUNK_BYTES as u64) {
                    return false;
                }
                let path = op.entityId.to_lowercase();
                if path.ends_with(".operit-storage.json") || parents.contains(&path) { return false; }
                for (end, _) in path.match_indices('/') {
                    if paths.contains(&path[..end]) { return false; }
                    parents.insert(path[..end].to_owned());
                }
                paths.insert(path)
            }).count().max(1);
            let batch = &operations[start..start + count];
            // A later batch resolves its carriers only after the preceding writes finish.
            let mut sources = Vec::with_capacity(count);
            for (index, operation) in batch.iter().enumerate() {
                let source = if !Self::isCompleteState(operation) {
                    Err("Ordinary file batch requires complete file states".into())
                } else if !decisions[start + index] {
                    Ok(None)
                } else {
                    self.prepareMaterialization(&operation.entityId, &operation.operation, &operation.payload).await.map(Some)
                };
                sources.push(source);
            }
            for (operation, source) in batch.iter().zip(sources) {
                let result = match source {
                    Ok(Some(source)) => self.materializeFile(&operation.entityId, source.as_ref()).await.map(Some),
                    Ok(None) => Ok(None),
                    Err(error) => Err(error),
                };
                outcomes.insert(operation.opId.clone(), result.map(|applied| {
                    if let Some(reference) = applied {
                        references.push((operation.entityId.as_str(), reference));
                        committed.push(operation.clone());
                    }
                }));
            }
            start += count;
        }
        self.indexMaterializedFiles(&references.iter().map(|(path, reference)|
            (*path, reference.as_ref().map(|reference| (reference, None)))).collect::<Vec<_>>()).await?;
        self.syncOperationStore.recordAppliedOperations(&committed).await.map_err(|error| error.to_string())?;
        Ok(outcomes)
    }

    /// Validates ownership and pins an immutable carrier before writing the destination.
    async fn prepareMaterialization(&self, storagePath: &str, operation: &str, payload: &serde_json::Value)
        -> Result<Option<(RuntimeFileSnapshot, String)>, String> {
        requireSpaceFile(storagePath)?;
        if !FileUtils::isPortableFilePath(storagePath) || crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath)
            || crate::PluginStorage::ownsFile(self.storageHost.clone(), storagePath).map_err(|error| error.to_string())? {
            return Err("File requires its registered synchronization owner".into());
        }
        match operation {
            "upsert" => {
                let snapshot = RuntimeFileSnapshot::deserialize(payload).map_err(|e| e.to_string())?;
                validateBlobReference(&snapshot.reference)?;
                let path = self.blobReadPath(&snapshot.reference.contentHash).await?;
                Ok(Some((snapshot, path)))
            }
            "delete" => Ok(None),
            other => Err(format!("unsupported runtime file sync operation: {other}")),
        }
    }

    /// Writes one ordinary file without advancing its durable replay or source index.
    async fn materializeFile(&self, storagePath: &str, source: Option<&(RuntimeFileSnapshot, String)>)
        -> Result<Option<RuntimeFileSyncReference>, String> {
        let storageHost = &self.storageHost;
        if let Some((snapshot, path)) = source {
            let content = self.readVerifiedBlobAt(&snapshot.reference, path).await?;
            // A plugin can register its database while a carrier is being verified.
            self.requireFileOwner(storagePath)?;
            storageHost.writeSyncedFile(storagePath, &content, snapshot.modifiedAt)
                .map_err(|error| error.to_string())?;
            return Ok(Some(snapshot.reference.clone()));
        }
        self.requireFileOwner(storagePath)?;
        self.removeFile(storagePath)?;
        Ok(None)
    }

    /// Returns the content blob required by a transported operation or runtime-file upsert.
    pub fn requiredBlob(operation: &SyncOperation) -> Result<Option<RuntimeFileSyncReference>, String> {
        if operation.domain == RUNTIME_FILE_SYNC_DOMAIN && !FileUtils::isPortableFilePath(&operation.entityId) { return Ok(None); }
        let reference = crate::SyncBlobIo::transaction_reference(operation)?;
        if reference.is_some() || operation.domain != RUNTIME_FILE_SYNC_DOMAIN {
            return Ok(reference);
        }
        if runtimeStorageOwnership(&operation.entityId) != Ok(RuntimeStorageOwnership::Space) { return Ok(None); }
        if operation.entityType != RUNTIME_FILE_SYNC_ENTITY_TYPE {
            return Err(format!("unsupported runtime file entity type: {}", operation.entityType));
        }
        match operation.operation.as_str() {
            "upsert" => RuntimeFileSyncReference::deserialize(&operation.payload).map(Some).map_err(|error| error.to_string()),
            "delete" => Ok(None),
            other => Err(format!("unsupported runtime file sync operation: {other}")),
        }
    }

    /// A chat block manifest is itself the immutable header, not one monolithic blob.
    pub fn chatBlockReferences(operation: &SyncOperation) -> Result<Option<Vec<RuntimeFileSyncReference>>, String> {
        crate::Transaction::chat_blocks::references(operation)
    }

    /// Leases each distinct hash before publication and flushes the batch before indexing it.
    pub(crate) async fn storeChatBlocks(&self, blocks: Vec<Vec<u8>>) -> Result<Vec<RuntimeFileSyncReference>, String> {
        if blocks.is_empty() { return Ok(Vec::new()); }
        let (refs, blocks) = storageOperation(self.storageHost.as_ref(), "hash chat blocks", move || {
            let refs = blocks.iter().map(|bytes| RuntimeFileSyncReference {
                contentHash: contentHash(bytes), size: bytes.len() as i64,
            }).collect::<Vec<_>>();
            (refs, blocks)
        }).await.map_err(|e| e.to_string())?;
        let mut seen = std::collections::BTreeSet::new();
        let unique = refs.iter().zip(blocks).filter(|(reference, _)| seen.insert(reference.contentHash.as_str())).collect::<Vec<_>>();
        let hashes = seen.into_iter().collect::<Vec<_>>();
        self.leaseBlobHashes(&hashes).await?;
        let carriers = unique.into_iter().map(|(reference, bytes)| Ok((self.blobPath(&reference.contentHash)?, bytes)))
            .collect::<Result<Vec<_>, String>>()?;
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "write chat blocks", move || -> Result<(), String> {
            let mut paths = Vec::with_capacity(carriers.len());
            for (path, bytes) in carriers {
                if !host.exists(&path).map_err(|e| e.to_string())? {
                    let mut writer = host.openWriteSession(&path).map_err(|e| e.to_string())?
                        .ok_or("Storage host cannot stream synchronization blobs")?;
                    writer.writeChunk(&bytes).map_err(|e| e.to_string())?;
                    writer.commitFile().map_err(|e| e.to_string())?;
                }
                paths.push(path);
            }
            host.flushDirectories(&paths.iter().map(String::as_str).collect::<Vec<_>>()).map_err(|e| e.to_string())
        }).await.map_err(|e| e.to_string())??;
        Ok(refs)
    }

    /// Sends large immutable originals through the existing verified blob transport.
    pub async fn prepareTransactionForTransport(&self, mut operation: SyncOperation) -> Result<SyncOperation,String> {
        if crate::Transaction::chat_blocks::is_manifest(&operation) { return Ok(operation); }
        // Ordinary files can change as soon as the page leaves the exporter. Pin the
        // verified bytes now; managed files transfer only on subscription demand.
        if Self::isCompleteState(&operation) && !crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(&operation) {
            if let Some(reference) = Self::requiredBlob(&operation)? {
                self.blobReadPath(&reference.contentHash).await?;
            }
        }
        if crate::SyncBlobIo::transaction_reference(&operation)?.is_none() {
            let (original, hash, size) = storageOperation(self.storageHost.as_ref(), "encode transaction digest", move || -> Result<_, String> {
                operation.payload.sort_all_objects();
                let (hash, size) = crate::Transaction::serialized_digest(&operation)?;
                Ok((operation, hash, size))
            }).await.map_err(|e| e.to_string())??;
            if size > 32 * 1024 {
                operation = original.with_payload(serde_json::Value::Null);
                let reference = self.storeJsonBlobWithDigest(original, hash, size).await?;
                operation.payload = serde_json::json!({"transactionBlob":reference});
            } else {
                operation = original;
            }
        }
        Ok(operation)
    }

    /// Restores the verified original, leaving SQL initializers to their streaming reader.
    pub async fn hydrateTransaction(&self, operation: SyncOperation) -> Result<SyncOperation,String> {
        if operation.domain == RUNTIME_FILE_SYNC_DOMAIN && !FileUtils::isPortableFilePath(&operation.entityId) { return Ok(operation); }
        let Some(reference) = crate::SyncBlobIo::transaction_reference(&operation)? else { return Ok(operation); };
        let initialization = operation.operation == "initialize" && operation.entityType == "initialization";
        if initialization && operation.isSqlOwned() { return Ok(operation); }
        let path = self.blobReadPath(&reference.contentHash).await?;
        let header = operation.with_payload(());
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "hydrate transaction", move || {
            let original: SyncOperation = crate::SyncBlobIo::read_json(host.as_ref(), &path, &reference)?;
            if original.with_payload(()) != header || (initialization && !Initialization::validate_identity(&original)?) {
                return Err("Transaction blob differs from its envelope".into());
            }
            Ok(original)
        }).await.map_err(|e| e.to_string())?
    }

    /// Streams SQL tables and replay identities only at the declared snapshot root.
    pub async fn readStagedJson<T: serde::de::DeserializeOwned + Send + 'static>(&self, reference: &RuntimeFileSyncReference, root: &[&str])
        -> Result<(T, Arc<sql_snapshot::SqlSnapshot>), String> {
        validateBlobReference(reference)?;
        let path = self.blobReadPath(&reference.contentHash).await?;
        let reference = reference.clone();
        let root = root.iter().map(|segment| (*segment).to_owned()).collect::<Vec<_>>();
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "read staged SQL JSON", move || {
            let root = root.iter().map(String::as_str).collect::<Vec<_>>();
            sql_snapshot::read_staged(host, &path, &reference, &root)
        }).await.map_err(|e| e.to_string())?
    }

    /// Keep an installation-only view of the leased file, without copying it into a private database.
    pub(crate) async fn sqlInitializationForInstall(&self, operation: &SyncOperation) -> Result<Initialization, String> {
        let reference = Self::requiredBlob(operation)?.ok_or("Missing SQL initialization blob")?;
        let path = self.blobReadPath(&reference.contentHash).await?;
        let header = operation.with_payload(serde_json::Value::Null);
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "read SQL installation", move || {
            sql_snapshot::read_installation(host, path, &header, &reference, &mut None)
        }).await.map_err(|e| e.to_string())?
    }

    /// Return the same validated initialization used for partition export.
    pub async fn readSqlInitialization(&self, operation: &SyncOperation) -> Result<Initialization, String> {
        if crate::Transaction::chat_blocks::is_manifest(operation) {
            return crate::Transaction::chat_blocks::decode(self.storageHost.clone(), operation).await;
        }
        self.readSealedInitialization(operation).await.map(|(original, _)| original)
    }

    /// Keep the original payload flag alongside the validated SQL initialization.
    async fn readSealedInitialization(&self, operation: &SyncOperation)
        -> Result<(Initialization, bool), String> {
        let reference = Self::requiredBlob(operation)?.ok_or("Missing SQL initialization blob")?;
        let path = self.blobReadPath(&reference.contentHash).await?;
        let header = operation.with_payload(serde_json::Value::Null);
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "read sealed SQL initialization", move || {
            let (original, rows) = sql_snapshot::read_staged(host, &path, &reference, &["payload", "initialization"])?;
            sql_snapshot::validate_initialization(&header, original, rows)
        }).await.map_err(|e| e.to_string())?
    }

    /// Only corrections seal the receiving history. Initializers reuse rows without adopting any IDs.
    pub async fn snapshotCoverage(&self, snapshot: Snapshot, initialization: bool) -> Result<Option<RuntimeFileSyncReference>, String> {
        // An empty database contributes no partitions. Request the sealed original directly.
        let checked = storageOperation(self.storageHost.as_ref(), "read SQL snapshot coverage", move || -> Result<_, String> {
            let partitions = match &snapshot.data.sql {
                Some(sql) if snapshot.damage.is_none() => {
                    if initialization && !sql.has_rows()? { return Ok(None); }
                    Some(snapshot.sql_partitions()?)
                }
                _ if initialization => return Ok(None),
                _ => None,
            };
            Ok(Some((snapshot, partitions)))
        }).await.map_err(|e| e.to_string())??;
        let Some((mut snapshot, partitions)) = checked else { return Ok(None); };
        let (owner, covered, frozen) = if initialization {
            let owner = snapshot.data.owner.clone();
            snapshot.covered.clear();
            (owner, Default::default(), Some(self.storeJsonBlob(snapshot).await?))
        } else { (snapshot.data.owner, snapshot.covered, None) };
        self.storeJsonBlob(FileCoverage { owner, covered, partitions, frozen }).await.map(Some)
    }

    /// Bind every delta to the advertised coverage and preserve the original SQL row identity.
    pub async fn exportSnapshot(&self, mut file: CorrectionFile, coverage: Option<&RuntimeFileSyncReference>)
        -> Result<RuntimeFileSyncReference, String> {
        if let Some(reference) = coverage {
            let peer: FileCoverage = self.readJsonBlob(reference).await?;
            let owner = &file.snapshot.data.owner;
            match (&peer.frozen, file.initialization_encrypted) {
                (None, None) if peer.owner == *owner => file.snapshot.covered.retain(|id| !peer.covered.contains(id)),
                (Some(_), Some(_)) if peer.owner.path == owner.path && peer.owner.backend == owner.backend => {}
                _ => return Err("Snapshot coverage belongs to a different transfer".into()),
            }
            file.base = Some(reference.contentHash.clone());
            if let Some(parts) = peer.partitions {
                file = storageOperation(self.storageHost.as_ref(), "stage changed SQL partitions", move || -> Result<_, String> {
                    file.reuse = Some(file.snapshot.retain_changed_partitions(&parts)?);
                    Ok(file)
                }).await.map_err(|e| e.to_string())??;
            } else {
                file.reuse = None;
            }
        }
        self.storeJsonBlob(file).await
    }

    /// Decode the disk-backed carrier and require its exact coverage before using any rows.
    pub async fn readSnapshot(&self, reference: &RuntimeFileSyncReference, sql: bool,
        coverage: Option<&RuntimeFileSyncReference>) -> Result<CorrectionFile, String> {
        let file = if sql {
            let (mut file, rows) = self.readStagedJson::<CorrectionFile>(reference, &["snapshot"]).await?;
            file.snapshot.data.sql = Some(rows);
            file
        } else { self.readJsonBlob(reference).await? };
        if file.base.as_ref() != coverage.map(|base| &base.contentHash) {
            return Err("Snapshot coverage base differs".into());
        }
        Ok(file)
    }

    /// Export the original sealed SQL data, never a later state of the live database.
    pub async fn exportInitialization(&self, operation: &SyncOperation, coverage: &RuntimeFileSyncReference)
        -> Result<RuntimeFileSyncReference, String> {
        let (original, encrypted) = self.readSealedInitialization(operation).await?;
        self.exportSnapshot(CorrectionFile {
            snapshot: original.snapshot("", 0), definition: original.definition, content: None,
            base: None, reuse: None, initialization_encrypted: Some(encrypted),
        }, Some(coverage)).await
    }

    /// Rebuild the canonical blob before normal journal admission and uncovered-operation replay.
    pub async fn stageInitialization(&self, operation: &SyncOperation, coverage: &RuntimeFileSyncReference,
        delta: &RuntimeFileSyncReference) -> Result<(), String> {
        let mut file = self.readSnapshot(delta, true, Some(coverage)).await?;
        let peer: FileCoverage = self.readJsonBlob(coverage).await?;
        if !peer.covered.is_empty() || peer.owner.path != operation.entityId || file.snapshot.data.owner.path != operation.entityId {
            return Err("Invalid initialization coverage".into());
        }
        let frozen = peer.frozen.ok_or("Missing initialization base")?;
        let (mut base, rows) = self.readStagedJson::<Snapshot>(&frozen, &[]).await?;
        base.data.sql = Some(rows);
        if base.data.owner != peer.owner { return Err("Initialization base owner differs".into()); }
        let (original, encrypted) = storageOperation(self.storageHost.as_ref(), "complete SQL initialization partitions", move || -> Result<_, String> {
            file.reuse.ok_or("Missing SQL partition plan")?.complete(&mut file.snapshot, &base)?;
            let mut original = Initialization::from_snapshot(file.snapshot);
            original.definition = file.definition;
            let encrypted = file.initialization_encrypted.ok_or("Missing initialization payload flag")?;
            Ok((original, encrypted))
        }).await.map_err(|e| e.to_string())??;
        sql_snapshot::publish_initialization(operation, original, encrypted, self).await
    }

    /// Verify the reconstructed envelope while streaming it to private storage.
    pub(crate) async fn writeInitializationBlob(&self, original: impl Serialize + Send + 'static, reference: &RuntimeFileSyncReference) -> Result<(), String> {
        let path = self.blobStoragePath(reference).await?;
        let reference = reference.clone();
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "write SQL initialization", move || {
            crate::SyncBlobIo::write_json(host.as_ref(), &path, &original, &reference)
        }).await.map_err(|e| e.to_string())?
    }

    /// Keep incomplete uploads outside the published blob namespace.
    pub fn partialBlobDirectory(&self, reference: &RuntimeFileSyncReference) -> Result<String, String> {
        validateBlobReference(reference)?;
        Ok(format!("{}/partial/{}-{}", self.syncRootPath, reference.contentHash, reference.size))
    }

    /// Only a live writer can advance beyond a block boundary while a resume is in flight.
    pub fn blobCheckpoint(&self, reference: &RuntimeFileSyncReference, isLive: impl Fn(&str) -> bool)
        -> Result<Option<(i64, String)>, String> {
        let directory = self.partialBlobDirectory(reference)?;
        let block = SYNC_BLOB_CHUNK_BYTES as i64;
        if reference.size <= block { return Ok(None); }
        Ok(self.storageHost.list(&directory).map_err(|e| e.to_string())?.into_iter()
            .filter(|entry| !entry.isDirectory && entry.path.ends_with(".part"))
            .filter(|e| e.size >= block && e.size <= reference.size)
            // Older receivers could leave a suffix in a .part file. Never round it down to a prefix.
            .filter(|e| (e.size < reference.size && e.size % block == 0) || isLive(&e.path))
            .map(|e| (e.size, e.path)).max())
    }

    /// Advertise only complete, non-final blocks.
    pub fn blobResumeOffset(&self, reference: &RuntimeFileSyncReference) -> Result<i64, String> {
        Ok(self.blobCheckpoint(reference, |_| false)?.map_or(0, |(size, _)| size))
    }

    /// Keep manifest ordering while allowing foreground work between checkpoint batches.
    pub async fn blobResumeOffsets(&self, references: &[RuntimeFileSyncReference]) -> Result<Vec<i64>, String> {
        let mut offsets = Vec::with_capacity(references.len());
        for (index, batch) in references.chunks(64).enumerate() {
            if index > 0 { self.yieldStorageTurn().await.map_err(|e| e.to_string())?; }
            let batch = batch.to_vec();
            let files = self.clone();
            let values = storageOperation(self.storageHost.as_ref(), "read blob resume offsets", move || {
                batch.iter().map(|reference| files.blobResumeOffset(reference)).collect::<Result<Vec<_>, String>>()
            }).await.map_err(|e| e.to_string())??;
            offsets.extend(values);
        }
        Ok(offsets)
    }

    /// Validate per file and acquire the valid transfer leases in a single journal commit.
    pub async fn blobPresence(&self, references: &[RuntimeFileSyncReference]) -> Result<Vec<Result<bool, String>>, String> {
        let checked = references.iter().map(|reference| validateBlobReference(reference)
            .map(|_| reference.contentHash.as_str())).collect::<Vec<_>>();
        let hashes = checked.iter().filter_map(|result| result.as_ref().ok().copied()).collect::<Vec<_>>();
        self.leaseBlobHashes(&hashes).await?;
        let mut presence = Vec::with_capacity(checked.len());
        for hash in checked {
            presence.push(match hash {
                Ok(hash) => self.hasLeasedBlob(hash).await,
                Err(error) => Err(error),
            });
        }
        Ok(presence)
    }

    /// Checks cached bytes or a live source, verifying sources whose metadata changed.
    pub async fn hasBlob(&self, reference: &RuntimeFileSyncReference) -> Result<bool, String> {
        validateBlobReference(reference)?;
        let hash = reference.contentHash.as_str();
        self.leaseBlobHashes(&[hash]).await?;
        self.hasLeasedBlob(hash).await
    }

    /// Only inspect the backing file after protecting the carrier from collection.
    async fn hasLeasedBlob(&self, hash: &str) -> Result<bool, String> {
        Ok(self.storageHost.exists(&self.blobPath(hash)?).map_err(|e|e.to_string())? || self.fileSource(hash).await?.is_some())
    }

    /// Reads one bounded range from a verified content-addressed blob.
    pub async fn readBlobChunk(&self, contentHash: &str, offset: i64, length: i64) -> Result<Vec<u8>, String> {
        let offset = u64::try_from(offset).map_err(|_| "blob chunk offset must not be negative")?;
        let length = usize::try_from(length).map_err(|_| "blob chunk length must not be negative or overflow")?;
        let path = self.blobReadPath(contentHash).await?;
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "read blob chunk", move || {
            host.readBytesRange(&path, offset, length).map_err(|e| e.to_string())
        }).await.map_err(|e| e.to_string())?
    }

    /// Verifies and persists one complete content-addressed blob.
    pub async fn writeBlob(&self, reference: &RuntimeFileSyncReference, content: Vec<u8>) -> Result<(), String> {
        validateBlobReference(reference)?;
        let expected = reference.clone();
        let content = storageOperation(self.storageHost.as_ref(), "verify blob bytes", move || -> Result<_, String> {
            verifyBlob(&expected, &content)?;
            Ok(content)
        }).await.map_err(|e| e.to_string())??;
        self.writeLeasedBlob(reference, content).await
    }

    /// Publishes verified bytes atomically under a durable transfer lease.
    async fn writeLeasedBlob(&self, reference: &RuntimeFileSyncReference, content: Vec<u8>) -> Result<(), String> {
        let path = self.blobStoragePath(reference).await?;
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "write blob bytes", move || {
            host.writeBytes(&path, &content).map_err(|e| e.to_string())
        }).await.map_err(|e| e.to_string())?
    }

    /// Renews transfer leases in writer order before accessing any carrier.
    async fn leaseBlobHashes(&self, hashes: &[&str]) -> Result<(), String> {
        let hashes = hashes.iter().map(|hash| (*hash).to_owned()).collect::<Vec<_>>();
        self.syncOperationStore.writeJournal(move |journal| {
            let hashes = hashes.iter().map(String::as_str).collect::<Vec<_>>();
            journal.lease_blobs(&hashes)
        }).await.map_err(|e| e.to_string())
    }

    /// Resolves the verified host storage path for one content-addressed blob.
    pub async fn blobStoragePath(&self, reference: &RuntimeFileSyncReference) -> Result<String, String> {
        validateBlobReference(reference)?;
        self.leaseBlobHashes(&[&reference.contentHash]).await?;
        self.blobPath(&reference.contentHash)
    }

    /// Persists local bytes and returns their verified content identity.
    pub async fn storeBlob(&self, content: Vec<u8>) -> Result<RuntimeFileSyncReference, String> {
        let size = i64::try_from(content.len()).map_err(|_| "runtime file size does not fit i64")?;
        let (reference, content) = storageOperation(self.storageHost.as_ref(), "hash blob bytes", move || {
            (RuntimeFileSyncReference { contentHash: contentHash(&content), size }, content)
        }).await.map_err(|e| e.to_string())?;
        self.writeLeasedBlob(&reference, content).await?;
        Ok(reference)
    }

    /// Publishes a single verified encoding of a relational outbox record.
    pub(crate) fn capture_original(&self, fingerprint: &str, value: &impl Serialize) -> Result<Option<serde_json::Value>, String> {
        crate::SyncBlobIo::capture_original(self.storageHost.as_ref(), &self.blobPath(fingerprint)?, fingerprint, value)
    }

    /// Encodes directly into a private host file instead of constructing a second JSON buffer.
    pub async fn storeJsonBlob<T: Serialize + Send + 'static>(&self, value: T) -> Result<RuntimeFileSyncReference, String> {
        self.storeJsonBlobRetainingValue(value).await.map(|(reference, _)| reference)
    }

    /// Returns the original value for callers that also need its decoded metadata.
    pub(crate) async fn storeJsonBlobRetainingValue<T: Serialize + Send + 'static>(&self, value: T)
        -> Result<(RuntimeFileSyncReference, T), String> {
        let (value, hash, size) = storageOperation(self.storageHost.as_ref(), "hash JSON blob", move || -> Result<_, String> {
            let (hash, size) = crate::Transaction::serialized_digest(&value)?;
            Ok((value, hash, size))
        }).await.map_err(|e| e.to_string())??;
        self.writeHashedJsonBlob(value, hash, size).await
    }

    /// Publishes owned JSON using its computed size and digest.
    pub(crate) async fn storeJsonBlobWithDigest<T: Serialize + Send + 'static>(&self, value: T, contentHash: String, size: u64) -> Result<RuntimeFileSyncReference, String> {
        self.writeHashedJsonBlob(value, contentHash, size).await.map(|(reference, _)| reference)
    }

    /// Writes a prehashed carrier and returns its input without copying it.
    async fn writeHashedJsonBlob<T: Serialize + Send + 'static>(&self, value: T, contentHash: String, size: u64)
        -> Result<(RuntimeFileSyncReference, T), String> {
        let reference = RuntimeFileSyncReference { contentHash, size: i64::try_from(size).map_err(|_|"Synchronization blob is too large")? };
        let path = self.blobStoragePath(&reference).await?;
        let files = self.clone();
        storageOperation(self.storageHost.as_ref(), "write JSON blob", move || {
            files.writeJsonCarrier(&path, &value, &reference)?;
            Ok((reference, value))
        }).await.map_err(|e| e.to_string())?
    }

    /// Writes a verified JSON carrier after the caller has leased its reference.
    fn writeJsonCarrier<T: Serialize>(&self, path: &str, value: &T, reference: &RuntimeFileSyncReference) -> Result<(), String> {
        if !self.storageHost.exists(path).map_err(|error| error.to_string())? {
            crate::SyncBlobIo::write_json(self.storageHost.as_ref(), path, value, reference)?;
        }
        Ok(())
    }

    /// Runs a domain decoder against a verified content-addressed stream.
    pub(crate) async fn decodeBlob<T: Send + 'static>(&self, reference: &RuntimeFileSyncReference,
        decode: impl FnOnce(&mut dyn std::io::Read) -> Result<T, String> + Send + 'static) -> Result<T, String> {
        validateBlobReference(reference)?;
        let path = self.blobReadPath(&reference.contentHash).await?;
        let reference = reference.clone();
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "decode blob", move || {
            let mut reader = crate::SyncBlobIo::reader(host.as_ref(), &path, &reference);
            let result = decode(&mut reader)?;
            crate::SyncBlobIo::verify_reader(reader, &reference)?;
            Ok(result)
        }).await.map_err(|e| e.to_string())?
    }

    /// Verifies all source bytes while decoding; only the decoded object and a fixed I/O buffer coexist.
    pub async fn readJsonBlob<T: serde::de::DeserializeOwned + Send + 'static>(&self, reference: &RuntimeFileSyncReference) -> Result<T, String> {
        validateBlobReference(reference)?;
        let path = self.blobReadPath(&reference.contentHash).await?;
        let reference = reference.clone();
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "read JSON blob", move || {
            crate::SyncBlobIo::read_json(host.as_ref(), &path, &reference)
        }).await.map_err(|e| e.to_string())?
    }

    /// Reads and verifies one complete content-addressed blob.
    pub async fn readBlob(&self, reference: &RuntimeFileSyncReference) -> Result<Vec<u8>, String> {
        validateBlobReference(reference)?;
        let path = self.blobReadPath(&reference.contentHash).await?;
        self.readVerifiedBlobAt(reference, &path).await
    }

    /// Reads a deferred body once after acquiring its transfer lease.
    pub(crate) async fn readAvailableBlob(&self, reference: &RuntimeFileSyncReference) -> Result<Option<Vec<u8>>, String> {
        let path = self.blobStoragePath(reference).await?;
        let Some(path) = self.pinBlobReadPath(path, &reference.contentHash, crate::SyncBlobIo::BlobFlush::All).await? else {
            return Ok(None);
        };
        self.readVerifiedBlobAt(reference, &path).await.map(Some)
    }

    /// Verifies size and hash before handing bytes to the destination writer.
    async fn readVerifiedBlobAt(&self, reference: &RuntimeFileSyncReference, path: &str) -> Result<Vec<u8>, String> {
        let reference = reference.clone();
        let path = path.to_owned();
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "read verified blob", move || {
            let mut content = Vec::new();
            let mut reader = crate::SyncBlobIo::reader(host.as_ref(), &path, &reference);
            let mut buffer = vec![0; (reference.size as u64 + 1).min(SYNC_BLOB_CHUNK_BYTES as u64) as usize];
            loop {
                let count = std::io::Read::read(&mut reader, &mut buffer)
                    .map_err(|error| format!("blob {}: {error}", reference.contentHash))?;
                if count == 0 { break; }
                content.extend_from_slice(&buffer[..count]);
            }
            crate::SyncBlobIo::verify_reader(reader, &reference)?;
            Ok(content)
        }).await.map_err(|e| e.to_string())?
    }

    /// Materialized remote bytes replace their temporary blob with the same live-file index.
    async fn indexMaterializedFile(&self, path: &str, reference: Option<&RuntimeFileSyncReference>) -> Result<(), String> {
        self.indexMaterializedFiles(&[(path, reference.map(|reference| (reference, None)))]).await
    }

    /// Indexes committed bytes, reusing the observed destination timestamp when supplied.
    pub(crate) async fn indexMaterializedFiles(&self, files: &[(&str, Option<(&RuntimeFileSyncReference, Option<i64>)>)]) -> Result<(), String> {
        if files.is_empty() { return Ok(()); }
        let inputs = files.iter().map(|(path, reference)| {
            ((*path).to_owned(), reference.map(|(reference, observed)| (reference.clone(), observed)))
        }).collect::<Vec<_>>();
        let host = self.storageHost.clone();
        let sources = storageOperation(self.storageHost.as_ref(), "read materialized file metadata", move || {
            inputs.into_iter().map(|(path, reference)| {
                requireSpaceFile(&path)?;
                let source = reference.map(|(reference, observed)| {
                    let modified_at = match observed {
                        Some(modified_at) => modified_at,
                        None => host.modifiedAt(&path).map_err(|error| error.to_string())?,
                    };
                    Ok::<_, String>(crate::Transaction::FileSource { path: path.clone(), reference, modified_at })
                }).transpose()?;
                Ok((path, source))
            }).collect::<Result<Vec<_>, String>>()
        }).await.map_err(|e| e.to_string())??;
        self.syncOperationStore.writeJournal(move |journal| journal.transaction(|tx| {
            for (path, source) in sources {
                match source {
                    Some(source) => crate::Transaction::Journal::index_file(tx, &source)?,
                    None => crate::Transaction::Journal::unindex_file(tx, &path)?,
                }
            }
            Ok(())
        })).await.map_err(|e| e.to_string())?;
        Ok(())
    }

    /// Resolves a live carrier only while its content identity remains valid.
    async fn fileSource(&self, hash: &str) -> Result<Option<crate::Transaction::FileSource>, String> {
        let hash = hash.to_owned();
        let sources = self.syncOperationStore.writeJournal(move |journal| journal.file_sources(&hash)).await.map_err(|e| e.to_string())?;
        if sources.is_empty() { return Ok(None); }
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "verify live blob source", move || {
            sources.into_iter().find(|source| source.current(host.as_ref()).unwrap_or(false))
        }).await.map_err(|e| e.to_string())
    }

    /// Pins the sender's carriers with durable file contents and one shared directory flush.
    pub async fn prepareBlobReads(&self, references: &[&RuntimeFileSyncReference]) -> Result<(), String> {
        let mut hashes = std::collections::BTreeSet::new();
        for reference in references {
            validateBlobReference(reference)?;
            hashes.insert(reference.contentHash.as_str());
        }
        let hashes = hashes.into_iter().collect::<Vec<_>>();
        self.leaseBlobHashes(&hashes).await?;
        let mut carriers = Vec::with_capacity(hashes.len());
        for hash in hashes {
            let path = self.blobPath(hash)?;
            let source = match self.storageHost.exists(&path) {
                Ok(true) => Ok(None),
                Ok(false) => self.fileSource(hash).await,
                Err(error) => Err(error.to_string()),
            };
            carriers.push(source.map(|source| (path, source)));
        }
        let mut paths = Vec::with_capacity(carriers.len());
        for carrier in carriers {
            let (path, source) = carrier?;
            if let Some(source) = source {
                self.pinFileSource(&path, source, crate::SyncBlobIo::BlobFlush::File).await?;
            }
            paths.push(path);
        }
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "flush blob directories", move || {
            host.flushDirectories(&paths.iter().map(String::as_str).collect::<Vec<_>>()).map_err(|e| e.to_string())
        }).await.map_err(|e| e.to_string())?
    }

    /// Pins verified live bytes in the leased immutable carrier before any range is served.
    pub(crate) async fn blobReadPath(&self, hash: &str) -> Result<String, String> {
        let path = self.blobPath(hash)?;
        self.leaseBlobHashes(&[hash]).await?;
        self.pinBlobReadPath(path, hash, crate::SyncBlobIo::BlobFlush::All).await?
            .ok_or_else(|| format!("Synchronization blob is unavailable: {hash}"))
    }

    /// Finds or atomically publishes an immutable carrier under an existing lease.
    async fn pinBlobReadPath(&self, path: String, hash: &str, flush: crate::SyncBlobIo::BlobFlush) -> Result<Option<String>, String> {
        if self.storageHost.exists(&path).map_err(|error| error.to_string())? { return Ok(Some(path)); }
        let Some(source) = self.fileSource(hash).await? else { return Ok(None); };
        self.pinFileSource(&path, source, flush).await?;
        Ok(Some(path))
    }

    /// Copies a verified live source into its leased immutable carrier.
    async fn pinFileSource(&self, path: &str, source: crate::Transaction::FileSource, flush: crate::SyncBlobIo::BlobFlush) -> Result<(), String> {
        let path = path.to_owned();
        let host = self.storageHost.clone();
        storageOperation(self.storageHost.as_ref(), "pin blob source", move || {
            crate::SyncBlobIo::pin_file(host.as_ref(), &path, &source.path, &source.reference, flush)
        }).await.map_err(|e| e.to_string())?
    }

    /// Resolves one validated blob hash below the private synchronization root.
    fn blobPath(&self, contentHash: &str) -> Result<String, String> {
        validateContentHash(contentHash)?;
        Ok(format!("{}/blobs/{contentHash}", self.syncRootPath))
    }
}

/// Describes observed file bytes without retaining the file body.
fn fileReference(content: &[u8]) -> Result<RuntimeFileSyncReference, String> {
    Ok(RuntimeFileSyncReference { contentHash: contentHash(content), size: i64::try_from(content.len()).map_err(|_| "File is too large")? })
}

/// Computes the lowercase SHA-256 identity of one byte sequence.
fn contentHash(content: &[u8]) -> String {
    format!("{:x}", Sha256::digest(content))
}


/// Rejects an operation whose entity is outside the explicit Space file registry.
pub(crate) fn requireSpaceFile(storagePath: &str) -> Result<(), String> {
    if runtimeStorageOwnership(storagePath)? != RuntimeStorageOwnership::Space {
        return Err(format!(
            "runtime file is not registered for Space synchronization: {storagePath}"
        ));
    }
    Ok(())
}


#[cfg(test)]
mod tests {
    #[test]
    fn local_model_files_cannot_enter_space_file_sync() {
        for path in ["runtime/models/local/chat/llama_cpp/qwen/model.gguf", "runtime/models/local/chat/mnn/qwen/llm.mnn.weight", operit_util::RuntimeStorageLayout::RUNTIME_LOCAL_MODEL_REGISTRY_PATH] {
            assert!(super::requireSpaceFile(path).is_err(), "{path}");
        }
    }

    use std::sync::Arc;
    use operit_util::RuntimeStorageLayout::{
        RUNTIME_CLIENT_LOG_PATH, RUNTIME_SYNC_DIR_PATH, RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH,
    };
    use super::*;
    use crate::SyncOperationStore::SyncClock;

    // Real range reads and atomic staging are part of the blob memory contract.
    struct TestDirectory(std::path::PathBuf);
    impl Drop for TestDirectory {
        fn drop(&mut self) { let _ = std::fs::remove_dir_all(&self.0); }
    }
    fn storage() -> (TestDirectory, Arc<operit_host_native_storage::NativeRuntimeStorageHost>) {
        let root = std::env::temp_dir().join(format!("operit-file-sync-{}", uuid::Uuid::new_v4()));
        let host = Arc::new(operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")));
        (TestDirectory(root), host)
    }

    /// A missing blob leaves only that file pending while successful versions survive a retry.
    #[tokio::test]
    async fn ordinary_file_batch_preserves_independent_failure_and_retry() {
        let (_source_directory, source) = storage();
        let (_target_directory, target) = storage();
        let files = RuntimeFileSyncStore::new(source.clone(), RUNTIME_SYNC_DIR_PATH);
        let first = RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH;
        let second = operit_util::RuntimeStorageLayout::RUNTIME_WEBSESSION_BROWSER_BOOKMARKS_PATH;
        files.writeOrdinaryBytes(first, b"first").await.unwrap();
        files.writeOrdinaryBytes(second, b"second").await.unwrap();
        let source_journal = SyncOperationStore::new(source, RUNTIME_SYNC_DIR_PATH);
        let operations = source_journal.operationsSince(&SyncClock::empty(), &[], 16).await.unwrap();
        let receiver = RuntimeFileSyncStore::new(target.clone(), RUNTIME_SYNC_DIR_PATH);
        let target_journal = SyncOperationStore::new(target.clone(), RUNTIME_SYNC_DIR_PATH);
        target_journal.receiveOperations(&operations).await.unwrap();
        for operation in &operations {
            if operation.entityId == first {
                let reference = RuntimeFileSyncStore::requiredBlob(operation).unwrap().unwrap();
                receiver.writeBlob(&reference, files.readBlob(&reference).await.unwrap()).await.unwrap();
            }
        }
        let outcomes = receiver.materializeFiles(&operations).await.unwrap();
        for operation in &operations {
            assert_eq!(outcomes[&operation.opId].is_ok(), operation.entityId == first);
        }
        assert_eq!(target.readBytes(first).unwrap(), b"first");
        assert!(!target.exists(second).unwrap());
        assert_eq!(target_journal.shouldApplyOperations(&operations).await.unwrap(),
            operations.iter().map(|operation| operation.entityId != first).collect::<Vec<_>>());
        for operation in &operations {
            let reference = RuntimeFileSyncStore::requiredBlob(operation).unwrap().unwrap();
            receiver.writeBlob(&reference, files.readBlob(&reference).await.unwrap()).await.unwrap();
        }
        assert!(receiver.materializeFiles(&operations).await.unwrap().values().all(Result::is_ok));
        assert_eq!(target.readBytes(second).unwrap(), b"second");
        assert!(target_journal.shouldApplyOperations(&operations).await.unwrap().iter().all(|apply| !apply));
    }

    #[tokio::test]
    async fn reset_file_transactions_recaptures_current_bytes_and_deletions() {
        let (_directory, host) = storage();
        let files = RuntimeFileSyncStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        let deleted = operit_util::RuntimeStorageLayout::RUNTIME_WEBSESSION_BROWSER_BOOKMARKS_PATH;
        files.writeOrdinaryBytes(RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH,b"old").await.unwrap();
        files.writeOrdinaryBytes(deleted,b"deleted").await.unwrap();
        files.deleteOrdinary(deleted).await.unwrap();
        host.writeBytes(RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH,b"current external content").unwrap();
        let journal = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        let before = journal.operationsSince(&SyncClock::empty(),&[],usize::MAX).await.unwrap();
        assert_eq!(crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(files.storageHost.clone(), files.syncRootPath.clone()).inventory().await.resetTransactions().await.unwrap(),2);
        let after = journal.operationsSince(&SyncClock::empty(),&[],usize::MAX).await.unwrap();
        assert_eq!(after.len(),2);
        assert!(before.iter().all(|old|after.iter().all(|new|old.opId != new.opId)));
        let upsert = after.iter().find(|op|op.operation == "upsert").unwrap();
        assert_eq!(files.readBlob(&RuntimeFileSyncStore::requiredBlob(upsert).unwrap().unwrap()).await.unwrap(),b"current external content");
        assert!(after.iter().any(|op|op.entityId == deleted && op.operation == "delete"));
        assert_eq!(host.readBytes(RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH).unwrap(),b"current external content");
        journal.receiveOperations(&before).await.unwrap();
        assert!(journal.pendingOperations().await.unwrap().is_empty());
    }

    /// Verifies upsert and delete operations reproduce the same registered file on another host.
    #[tokio::test]
    async fn synchronizes_registered_file_snapshots_and_tombstones() {
        let (_source_directory, source) = storage();
        let (_target_directory, target) = storage();
        let path = RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH;
        let sourceStore = RuntimeFileSyncStore::new(source.clone(), RUNTIME_SYNC_DIR_PATH);
        sourceStore
            .writeOrdinaryBytes(path, b"[{\"url\":\"https://operit.app\"}]").await
            .unwrap();

        let operationStore = SyncOperationStore::new(source, RUNTIME_SYNC_DIR_PATH);
        let operations = operationStore
            .operationsSince(
                &SyncClock::empty(),
                &[RUNTIME_FILE_SYNC_DOMAIN.to_string()],
                16,
            ).await
            .unwrap();
        assert_eq!(operations.len(), 1);
        let reference = RuntimeFileSyncStore::requiredBlob(&operations[0])
            .unwrap()
            .expect("runtime file upsert must reference a blob");
        let content = sourceStore.readBlob(&reference).await.unwrap();
        RuntimeFileSyncStore::new(target.clone(), RUNTIME_SYNC_DIR_PATH)
            .writeBlob(&reference, content)
            .await.unwrap();
        RuntimeFileSyncStore::applySyncedOperation(
            target.clone(),
            RUNTIME_SYNC_DIR_PATH,
            &operations[0].entityId,
            &operations[0].operation,
            operations[0].payload.clone(),
        ).await
        .unwrap();
        assert_eq!(
            target.readBytes(path).unwrap(),
            b"[{\"url\":\"https://operit.app\"}]"
        );

        sourceStore.deleteOrdinary(path).await.unwrap();
        let deleteOperation = operationStore
            .operationsSince(
                &SyncClock::empty(),
                &[RUNTIME_FILE_SYNC_DOMAIN.to_string()],
                16,
            ).await
            .unwrap()
            .into_iter()
            .find(|operation| operation.operation == "delete")
            .expect("runtime file tombstone must be exported");
        RuntimeFileSyncStore::applySyncedOperation(
            target.clone(),
            RUNTIME_SYNC_DIR_PATH,
            &deleteOperation.entityId,
            &deleteOperation.operation,
            deleteOperation.payload,
        ).await
        .unwrap();
        assert!(!target.exists(path).unwrap());
    }

    /// Verifies a node-local file cannot enter the runtime file synchronization log.
    #[tokio::test]
    async fn rejects_node_local_files() {
        let (_directory, host) = storage();
        let store = RuntimeFileSyncStore::new(host, RUNTIME_SYNC_DIR_PATH);
        assert!(store.writeOrdinaryBytes(RUNTIME_CLIENT_LOG_PATH, b"log").await.is_err());
    }
    /// A large first original must reach blob preparation without poisoning the rest of its batch.
    #[tokio::test]
    async fn journal_export_streams_large_originals_alongside_small_edits() {
        use crate::SyncOperationStore::readPlannedSyncOperations;
        let (_directory, host) = storage();
        let files = RuntimeFileSyncStore::new(host, RUNTIME_SYNC_DIR_PATH);
        let journal = &files.syncOperationStore;
        let edit = |sequence, payload| SyncOperation {
            opId: format!("source:{sequence}"), originDeviceId: "source".into(), sequence,
            domain: "usage_statistics".into(), entityType: "transaction".into(), entityId: "test".into(),
            operation: "commit".into(), semantics: SyncOperationSemantics::Transaction,
            payload, createdAt: sequence, schemaVersion: 1,
        };
        let edits = [edit(1, serde_json::json!("大".repeat(3 * 1024 * 1024))), edit(2, serde_json::json!(42))];
        journal.appendUnobservedOperations(&edits).await.unwrap();
        // An active writer must not prevent a large export from reading its committed snapshot.
        journal.withJournal(|writer| writer.transaction(|_| {
            let mut reader = crate::Transaction::Journal::open_reader(files.storageHost.as_ref(), RUNTIME_SYNC_DIR_PATH)?;
            assert_eq!(reader.read_large_original(&edits[0].opId)?.opId, edits[0].opId);
            Ok(())
        })).await.unwrap();
        let plan = journal.planOperationsSinceWithInventory(&SyncClock::empty(), &[], 2, None).await.unwrap();
        let (page, errors) = readPlannedSyncOperations(plan, 2, 4096, async |op| files.prepareTransactionForTransport(op).await).await.unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(page.len(), 2);
        assert_eq!(page[1], edits[1]);
        let blob = RuntimeFileSyncStore::requiredBlob(&page[0]).unwrap().unwrap();
        assert!(blob.size > 9 * 1024 * 1024);
        assert_eq!(files.hydrateTransaction(page[0].clone()).await.unwrap(), edits[0]);
    }

    /// Blob transport preserves ordinary and initialization identities under corrupt or forged delivery.
    #[tokio::test]
    async fn large_operations_use_verified_blobs_and_preserve_their_immutable_envelope() {
        use crate::Transaction::{Backend,Owner,Data,Snapshot,compaction::Initialization};
        let (_source_directory, source_host) = storage();
        let (_target_directory, target_host) = storage();
        let source = RuntimeFileSyncStore::new(source_host,RUNTIME_SYNC_DIR_PATH);
        let target = RuntimeFileSyncStore::new(target_host,RUNTIME_SYNC_DIR_PATH);
        let mut data = Data::empty(Owner {backend:Backend::DataStore,path:"runtime/config/preferences/blob.preferences.json".into(),format:1,layout:1});
        data.values.insert("large".into(),serde_json::json!("content".repeat(20_000)));
        let original = Initialization::from_snapshot(&Snapshot {damage:None,node:"a".into(),data,covered:Default::default(),generation:0}).inline_operation("preferences",false).unwrap();
        let mut chat = original.clone();
        chat.domain = "chat".into(); chat.entityType = "message".into(); chat.operation = "upsert".into();
        let mut plugin = chat.clone(); plugin.domain = "plugin_storage".into();
        for original in [original, chat, plugin] {
            let wire = source.prepareTransactionForTransport(original.clone()).await.unwrap();
            assert_eq!(source.prepareTransactionForTransport(wire.clone()).await.unwrap(), wire);
            assert_eq!(crate::Transaction::operation_digest(&wire).unwrap(), crate::Transaction::operation_digest(&original).unwrap());
            assert!(serde_json::to_vec(&wire).unwrap().len() < 1024);
            let reference = RuntimeFileSyncStore::requiredBlob(&wire).unwrap().unwrap();
            assert!(target.hydrateTransaction(wire.clone()).await.is_err());
            target.writeBlob(&reference, source.readBlob(&reference).await.unwrap()).await.unwrap();
            assert_eq!(target.hydrateTransaction(wire.clone()).await.unwrap(),original);
            let path = target.blobStoragePath(&reference).await.unwrap();
            let bytes = source.readBlob(&reference).await.unwrap();
            for corrupt in [bytes[..bytes.len()-1].to_vec(), [bytes.as_slice(), b" "].concat(), [bytes.as_slice(), b"{}"].concat()] {
                target.storageHost.writeBytes(&path, &corrupt).unwrap();
                assert!(target.hydrateTransaction(wire.clone()).await.is_err());
            }
            target.writeBlob(&reference, bytes).await.unwrap();
            let mut forged = wire; forged.createdAt += 1;
            assert!(target.hydrateTransaction(forged).await.is_err());
            target.storageHost.writeBytes(&target.blobStoragePath(&reference).await.unwrap(), &vec![0; reference.size as usize]).unwrap();
            assert!(target.hasBlob(&reference).await.unwrap());
            assert!(target.readBlob(&reference).await.is_err());
        }
    }

    #[tokio::test]
    async fn changing_json_never_publishes_a_partial_blob() {
        struct Changing(std::cell::Cell<bool>);
        impl serde::Serialize for Changing {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok,S::Error> {
                serializer.serialize_str(&if self.0.replace(true) { "b" } else { "a" }.repeat(128 * 1024))
            }
        }
        let (_directory, host) = storage();
        let files = RuntimeFileSyncStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        assert!(files.storeJsonBlob(Changing(std::cell::Cell::new(false))).await.is_err());
        assert!(host.list(&format!("{RUNTIME_SYNC_DIR_PATH}/blobs")).unwrap().is_empty());
    }

}

#[cfg(test)]
#[path = "tests/FileContentIndexTests.rs"]
mod file_content_index_tests;
