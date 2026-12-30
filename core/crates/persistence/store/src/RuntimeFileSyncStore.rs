#![allow(non_snake_case)]

use std::sync::Arc;

use operit_host_api::RuntimeStorageHost;
use operit_util::FileUtils::FileUtils;
use operit_util::RuntimeStorageLayout::{runtimeStorageOwnership, RuntimeStorageOwnership};
use serde::{Deserialize, Serialize};
use sha2::{Digest, Sha256};

use crate::Transaction::{compaction::Initialization, kernel::CorrectionFile, sql_snapshot, Owner, Snapshot};
use crate::SyncOperationStore::{
    NewSyncOperation, SyncOperation, SyncOperationSemantics, SyncOperationStore,
};

pub const RUNTIME_FILE_SYNC_DOMAIN: &str = "runtime_file";
const RUNTIME_FILE_SYNC_ENTITY_TYPE: &str = "file";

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

impl RuntimeFileSyncStore {
    /// Ordinary file operations are complete replacement states, including deletion tombstones.
    pub fn isCompleteState(operation: &SyncOperation) -> bool {
        operation.domain == RUNTIME_FILE_SYNC_DOMAIN && operation.entityType == RUNTIME_FILE_SYNC_ENTITY_TYPE
            && operation.semantics == SyncOperationSemantics::EntityState && matches!(operation.operation.as_str(), "upsert" | "delete")
    }

    /// Observe durable originals once per page; failed file application remains pending.
    pub fn prepareSyncedOperations(&self, operations: &[SyncOperation]) -> Result<(), String> {
        self.syncOperationStore.observeOperations(operations.iter().filter(|op| Self::isCompleteState(op)
            && requireSpaceFile(&op.entityId).is_ok() && FileUtils::isPortableFilePath(&op.entityId)
            && Self::requiredBlob(op).is_ok())).map_err(|e|e.to_string())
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

    /// Write managed content after admission, or record an ordinary file directly.
    pub async fn writeBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            self.requireFileOwner(storagePath)?;
            return crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(self.storageHost.clone(), self.syncRootPath.clone())
                .inventory().await.trackPaths(&[storagePath], || self.storageHost.writeBytes(storagePath, content).map_err(|e| e.to_string()));
        }
        self.writeOrdinaryBytes(storagePath, content)
    }

    /// Publish an explicit change from an ordinary file owner.
    pub fn writeOrdinaryBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        self.writeSnapshot(storagePath, content, false)
    }

    /// Seed an ordinary file below user edits and deletion tombstones.
    pub fn initializeOrdinaryBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        self.writeSnapshot(storagePath, content, true)
    }

    /// Seed only files with no prior synchronized version.
    pub async fn initializeBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            if self.hasSnapshot(storagePath)? { return Ok(()); }
            return self.writeBytes(storagePath, content).await;
        }
        self.initializeOrdinaryBytes(storagePath, content)
    }

    /// Reports whether this file has synchronized state, even when it has been deleted.
    pub fn hasSnapshot(&self, storagePath: &str) -> Result<bool, String> {
        self.syncOperationStore.hasEntityVersion(RUNTIME_FILE_SYNC_DOMAIN, RUNTIME_FILE_SYNC_ENTITY_TYPE, storagePath)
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
    fn writeSnapshot(&self, storagePath: &str, content: &[u8], initial: bool) -> Result<(), String> {
        if initial && self.hasSnapshot(storagePath)? { return Ok(()); }
        self.requireFileOwner(storagePath)?;
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            return Err("Managed file requires workspace admission".into());
        }
        self.storageHost.writeBytes(storagePath, content).map_err(|error| error.to_string())?;
        if FileUtils::isPortableFilePath(storagePath) { self.recordSnapshot(storagePath, Some(content), initial)?; }
        Ok(())
    }

    /// Hash the live file without retaining its contents in memory.
    fn liveReference(&self, storagePath: &str) -> Result<RuntimeFileSyncReference, String> {
        let mut digest = Sha256::new();
        let mut size = 0;
        loop {
            let chunk = self.storageHost.readBytesRange(storagePath, size, 1024 * 1024).map_err(|e| e.to_string())?;
            if chunk.is_empty() { break; }
            size += chunk.len() as u64;
            digest.update(chunk);
        }
        Ok(RuntimeFileSyncReference { contentHash: format!("{:x}", digest.finalize()), size: i64::try_from(size).map_err(|_| "File is too large")? })
    }

    /// Publish edits made outside the VFS before selecting delivery candidates.
    pub(crate) fn reconcileExternalEdits(&self) -> Result<usize, String> {
        let sources = self.syncOperationStore.withJournal(|journal| journal.tracked_file_sources()).map_err(|e| e.to_string())?;
        let mut changes = 0;
        let mut scan = CapturedFiles::default();
        for source in sources {
            let path = source.path.as_str();
            if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(path)
                || !FileUtils::isPortableFilePath(path) || requireSpaceFile(path).is_err() { continue; }
            let Some(exists) = scan.read(path, self.storageHost.exists(path))? else { continue; };
            let modified = if exists {
                let Some(time) = scan.read(path, self.storageHost.modifiedAt(path))? else { continue; };
                if time == source.modified_at { continue; }
                Some(time)
            } else { None };
            if crate::PluginStorage::ownsFile(self.storageHost.clone(), path).map_err(|e| e.to_string())? { continue; }
            let observed = modified.map(|_| self.liveReference(path)).transpose()?;
            // A simultaneous application or local write invalidates this observation.
            let current = self.syncOperationStore.withJournal(|journal| journal.file_sources(&source.reference.contentHash))
                .map_err(|e| e.to_string())?.into_iter().any(|s| s.path == path && s.modified_at == source.modified_at);
            if !current { continue; }
            if let (Some(reference), Some(time)) = (observed, modified) {
                if scan.read(path, self.storageHost.modifiedAt(path))? != Some(time) { continue; }
                if reference == source.reference {
                    self.indexMaterializedFiles(&[(path, Some((&reference, Some(time))))])?;
                    continue;
                }
                self.publishSnapshot(path, reference, time, false)?;
            } else {
                if scan.read(path, self.storageHost.exists(path))? != Some(false) { continue; }
                self.recordDeletion(path)?;
            }
            changes += 1;
        }
        Ok(changes)
    }

    /// Records observed bytes without rewriting an externally edited workspace file.
    pub(crate) fn recordSnapshot(&self, storagePath: &str, content: Option<&[u8]>, initial: bool) -> Result<RuntimeFileSyncReference, String> {
        self.requireFileOwner(storagePath)?;
        let reference = match content {
            Some(content) => RuntimeFileSyncReference { contentHash: contentHash(content), size: i64::try_from(content.len()).map_err(|_| "File is too large")? },
            None => self.liveReference(storagePath)?,
        };
        self.publishSnapshot(storagePath, reference, self.storageHost.modifiedAt(storagePath).map_err(|e|e.to_string())?, initial)
    }

    /// Commit the observed timestamp with the matching content reference.
    fn publishSnapshot(&self, storagePath: &str, reference: RuntimeFileSyncReference, modified: i64, initial: bool) -> Result<RuntimeFileSyncReference, String> {
        let mut deviceId = self.syncOperationStore.localDeviceId().map_err(|error| error.to_string())?;
        let modifiedAt = Some(modified);
        let mut payload = serde_json::to_value(RuntimeFileSnapshot { reference: reference.clone(), modifiedAt }).map_err(|e| e.to_string())?;
        if initial {
            deviceId.push_str(":initial");
            payload["initial"] = true.into();
        }
        self.syncOperationStore.appendLocalOperation(&deviceId, NewSyncOperation {
            domain: RUNTIME_FILE_SYNC_DOMAIN.to_string(),
            entityType: RUNTIME_FILE_SYNC_ENTITY_TYPE.to_string(),
            entityId: storagePath.to_string(),
            operation: "upsert".to_string(),
            semantics: SyncOperationSemantics::EntityState,
            payload,
        }).map_err(|e|e.to_string())?;
        Ok(reference)
    }

    /// Republishes current bytes and tombstones before retiring the captured file history.
    pub(crate) fn resetTransactions(&self, managed: &crate::WorkspaceFileSyncStore::WorkspaceInventory) -> Result<usize, String> {
        managed.track(|| {
            let originals = self.syncOperationStore.withJournal(|journal|journal.headers(None)).map_err(|e|e.to_string())?
                .into_iter().filter(|record|record.domain == RUNTIME_FILE_SYNC_DOMAIN).collect::<Vec<_>>();
            let paths = originals.iter().map(|record|record.entity_id.clone()).collect::<std::collections::BTreeSet<_>>();
            let mut replaced = std::collections::BTreeSet::new();
            for path in paths {
                if !FileUtils::isPortableFilePath(&path) || requireSpaceFile(&path).is_err() || crate::PluginStorage::ownsFile(self.storageHost.clone(),&path).map_err(|e|e.to_string())? { continue; }
                let limit = if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(&path) {
                    match managed.captureLimit(&path)? { Some(limit) => Some(limit), None => continue }
                } else { None };
                if self.storageHost.exists(&path).map_err(|e|e.to_string())? {
                    let bytes = match limit {
                        Some(limit) => crate::FileSyncPolicy::readLimited(self.storageHost.as_ref(), &path, limit)?,
                        None => self.storageHost.readBytes(&path).map_err(|e|e.to_string())?,
                    };
                    self.recordSnapshot(&path, Some(&bytes), false)?;
                } else { self.recordDeletion(&path)?; }
                replaced.insert(path);
            }
            self.syncOperationStore.withJournal(|journal|journal.transaction(|tx|crate::Transaction::Journal::retire_ids(tx,
                originals.into_iter().filter(|record| replaced.contains(&record.entity_id)).map(|record|record.op_id)))).map_err(|e|e.to_string())?;
            Ok(replaced.len())
        })
    }

    /// Appends bytes to a Space file and records the resulting complete snapshot.
    pub async fn appendBytes(&self, storagePath: &str, content: &[u8]) -> Result<(), String> {
        self.requireFileOwner(storagePath)?;
        self.trackChanges(&[storagePath.into()], || self.storageHost.appendBytes(storagePath, content).map_err(|e| e.to_string())).await
    }

    /// Lists synchronized paths without reading their contents.
    pub fn liveFilePaths(&self, directory: &str) -> Result<std::collections::BTreeSet<String>, String> {
        self.syncOperationStore.withJournal(|journal| journal.live_file_paths(directory))
            .map_err(|error| error.to_string())
    }

    /// Deletes a Space file and records a synchronized tombstone.
    pub async fn delete(&self, storagePath: &str) -> Result<(), String> {
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            self.requireFileOwner(storagePath)?;
            return crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(self.storageHost.clone(), self.syncRootPath.clone())
                .inventory().await.trackPaths(&[storagePath], || self.removeFile(storagePath));
        }
        self.deleteOrdinary(storagePath)
    }

    /// Remove ordinary file content before publishing its tombstone.
    pub fn deleteOrdinary(&self, storagePath: &str) -> Result<(), String> {
        self.requireFileOwner(storagePath)?;
        if crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath) {
            return Err("Managed file requires workspace admission".into());
        }
        self.removeFile(storagePath)?;
        self.recordDeletion(storagePath)
    }

    /// Preserve idempotent deletion for both managed and ordinary files.
    fn removeFile(&self, storagePath: &str) -> Result<(), String> {
        if self.storageHost.exists(storagePath).map_err(|e| e.to_string())? {
            self.storageHost.delete(storagePath, false).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Records an observed deletion without deleting a possibly recreated local file.
    pub(crate) fn recordDeletion(&self, storagePath: &str) -> Result<(), String> {
        requireSpaceFile(storagePath)?;
        if !FileUtils::isPortableFilePath(storagePath) { return Ok(()); }
        if crate::PluginStorage::ownsFile(self.storageHost.clone(),storagePath).map_err(|e|e.to_string())? {
            return Err("Registered database files require record-level storage operations".into());
        }
        let deviceId = self.syncOperationStore.localDeviceId().map_err(|e|e.to_string())?;
        self.syncOperationStore.appendLocalOperation(&deviceId, NewSyncOperation {
            domain: RUNTIME_FILE_SYNC_DOMAIN.to_string(),
            entityType: RUNTIME_FILE_SYNC_ENTITY_TYPE.to_string(),
            entityId: storagePath.to_string(),
            operation: "delete".to_string(),
            semantics: SyncOperationSemantics::EntityState,
            payload: serde_json::Value::Null,
        }).map(|_|()).map_err(|e|e.to_string())
    }

    /// Tracks VFS mutations using declared storage ownership, without knowledge of file consumers.
    /// Capturing before the operation preserves tombstones for recursive deletion and moves.
    pub async fn trackChanges<T>(&self, paths: &[String], change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let tracked = || self.captureChanges(paths, change);
        let managed = paths.iter().filter(|path| crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::affectedBy(path)).collect::<Vec<_>>();
        if !managed.is_empty() {
            crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(self.storageHost.clone(), self.syncRootPath.clone()).inventory().await.trackPaths(&managed, tracked)
        } else {
            tracked()
        }
    }

    /// Capture changes to dedicated ordinary storage roots such as installed skills.
    pub fn trackOrdinaryChanges<T>(&self, paths: &[String], change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        if paths.iter().any(|path| crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::affectedBy(path)) {
            return Err("Managed file requires workspace admission".into());
        }
        self.captureChanges(paths, change)
    }

    /// Compare ordinary files around a single mutation, including mixed path sets.
    fn captureChanges<T>(&self, paths: &[String], change: impl FnOnce() -> Result<T, String>) -> Result<T, String> {
        let before = self.captureFiles(paths)?;
        let result = change();
        let mut after = self.captureFiles(paths)?;
        let changed = after.files.iter().filter(|(path, stamp)| before.files.get(*path) != Some(*stamp))
            .map(|(path, _)| path.clone()).collect::<Vec<_>>();
        for path in changed {
            let Some(bytes) = after.read(&path, self.storageHost.readBytes(&path))? else { continue; };
            self.recordSnapshot(&path, Some(&bytes), false)?;
        }
        for path in before.files.keys() {
            if after.files.contains_key(path) || after.excludes(path) { continue; }
            if after.read(path, self.storageHost.exists(path))? == Some(false) {
                self.recordDeletion(path)?;
            }
        }
        result
    }

    /// Captures metadata for registered files under the requested VFS paths.
    fn captureFiles(&self, paths: &[String]) -> Result<CapturedFiles, String> {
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
            return Self::applyOrdinaryOperation(storageHost, syncRootPath, storagePath, operation, payload);
        }
        requireSpaceFile(storagePath)?;
        if !FileUtils::isPortableFilePath(storagePath) { return Ok(()); }
        if crate::PluginStorage::ownsFile(storageHost.clone(),storagePath).map_err(|e|e.to_string())? {
            return Err("Registered database files require record-level storage operations".into());
        }
        crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(storageHost, syncRootPath)
            .inventory().await.apply(storagePath, operation, payload)
    }

    /// Apply a non-workspace record after the owner registry has routed managed files.
    pub fn applyOrdinaryOperation(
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
        let store = Self::new(storageHost.clone(), syncRootPath);
        let reference = store.materializeFile(storagePath, operation, payload)?;
        store.indexMaterializedFile(storagePath, reference.as_ref())
    }

    /// Keep results in input order while the storage host schedules independent I/O.
    fn mapIndependentFiles<T: Sync, U: Send>(&self, files: &[T],
        process: impl Fn(usize, &T) -> Result<U, String> + Sync,
    ) -> Result<Vec<Result<U, String>>, String> {
        let mut results = Vec::with_capacity(files.len());
        results.resize_with(files.len(), || None);
        let process = &process;
        let mut tasks = files.iter().zip(&mut results).enumerate().map(|(index, (file, slot))| {
            Box::new(move || { *slot = Some(process(index, file)); }) as Box<dyn FnMut() + Send + '_>
        }).collect::<Vec<_>>();
        self.storageHost.runFileBatch(&mut tasks).map_err(|error| error.to_string())?;
        drop(tasks);
        results.into_iter().map(|result| result.ok_or_else(|| "Incomplete storage file batch".to_string())).collect()
    }

    /// Publishes independent ordinary files, then commits successful indices and versions once.
    pub fn materializeFiles(&self, operations: &[SyncOperation]) -> Result<std::collections::BTreeMap<String, Result<(), String>>, String> {
        let decisions = self.syncOperationStore.shouldApplyOperations(operations).map_err(|error| error.to_string())?;
        let mut outcomes = std::collections::BTreeMap::new();
        let mut committed = Vec::new();
        let mut references = Vec::new();
        let mut start = 0;
        while start < operations.len() {
            // Deletes, marker changes and large bodies remain ordered. Bound the extra memory
            // per concurrent read to one transfer block, even for a multi-gigabyte page.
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
            let results = self.mapIndependentFiles(batch, |index, operation| {
                if !Self::isCompleteState(operation) {
                    return Err("Ordinary file batch requires complete file states".into());
                }
                if !decisions[start + index] { return Ok(None); }
                self.materializeFile(&operation.entityId, &operation.operation, operation.payload.clone()).map(Some)
            })?;
            for (operation, result) in batch.iter().zip(results) {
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
            (*path, reference.as_ref().map(|reference| (reference, None)))).collect::<Vec<_>>())?;
        self.syncOperationStore.recordAppliedOperations(&committed).map_err(|error| error.to_string())?;
        Ok(outcomes)
    }

    /// Writes one ordinary file without advancing its durable replay or source index.
    fn materializeFile(&self, storagePath: &str, operation: &str, payload: serde_json::Value) -> Result<Option<RuntimeFileSyncReference>, String> {
        requireSpaceFile(storagePath)?;
        if !FileUtils::isPortableFilePath(storagePath) || crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::manages(storagePath)
            || crate::PluginStorage::ownsFile(self.storageHost.clone(), storagePath).map_err(|error| error.to_string())? {
            return Err("File requires its registered synchronization owner".into());
        }
        let storageHost = &self.storageHost;
        match operation {
            "upsert" => {
                let snapshot: RuntimeFileSnapshot = serde_json::from_value(payload).map_err(|e| e.to_string())?;
                let content = self.readBlob(&snapshot.reference)?;
                storageHost.writeSyncedFile(storagePath, &content, snapshot.modifiedAt)
                    .map_err(|error| error.to_string())?;
                Ok(Some(snapshot.reference))
            }
            "delete" => {
                if storageHost.exists(storagePath).map_err(|e|e.to_string())? {
                    storageHost.delete(storagePath, false).map_err(|e|e.to_string())?;
                }
                Ok(None)
            }
            other => Err(format!("unsupported runtime file sync operation: {other}")),
        }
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

    /// Lease each distinct hash before publication and flush the batch before indexing it.
    pub(crate) fn storeChatBlocks(&self, blocks: &[Vec<u8>]) -> Result<Vec<RuntimeFileSyncReference>, String> {
        if blocks.is_empty() { return Ok(Vec::new()); }
        let refs: Vec<_> = blocks.iter().map(|bytes| RuntimeFileSyncReference {
            contentHash: contentHash(bytes), size: bytes.len() as i64,
        }).collect();
        let mut seen = std::collections::BTreeSet::new();
        let unique: Vec<_> = refs.iter().zip(blocks).filter(|(r, _)| seen.insert(r.contentHash.as_str())).collect();
        let hashes = seen.into_iter().collect::<Vec<_>>();
        self.syncOperationStore.withJournal(|journal| journal.lease_blobs(&hashes)).map_err(|e| e.to_string())?;
        let paths = self.mapIndependentFiles(&unique, |_, (reference, bytes)| {
            let path = self.blobPath(&reference.contentHash)?;
            if !self.storageHost.exists(&path).map_err(|e| e.to_string())? {
                let mut writer = self.storageHost.openWriteSession(&path).map_err(|e| e.to_string())?
                    .ok_or("Storage host cannot stream synchronization blobs")?;
                writer.writeChunk(bytes).map_err(|e| e.to_string())?;
                writer.commitFile().map_err(|e| e.to_string())?;
            }
            Ok(path)
        })?.into_iter().collect::<Result<Vec<_>, _>>()?;
        self.storageHost.flushDirectories(&paths.iter().map(String::as_str).collect::<Vec<_>>()).map_err(|e| e.to_string())?;
        Ok(refs)
    }

    /// Sends large immutable originals through the existing verified blob transport.
    pub fn prepareTransactionForTransport(&self, mut operation: SyncOperation) -> Result<SyncOperation,String> {
        if crate::Transaction::chat_blocks::is_manifest(&operation) { return Ok(operation); }
        // Ordinary files can change as soon as the page leaves the exporter. Pin the
        // verified bytes now; managed files transfer only on subscription demand.
        if Self::isCompleteState(&operation) && !crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::owns(&operation) {
            if let Some(reference) = Self::requiredBlob(&operation)? {
                self.blobReadPath(&reference.contentHash)?;
            }
        }
        if crate::SyncBlobIo::transaction_reference(&operation)?.is_none() {
            operation.payload.sort_all_objects();
            let (hash, size) = crate::Transaction::serialized_digest(&operation)?;
            if size > 32 * 1024 {
                let reference = self.storeJsonBlobWithDigest(&operation, hash, size)?;
                operation.payload = serde_json::json!({"transactionBlob":reference});
            }
        }
        Ok(operation)
    }

    /// Restores the verified original, leaving SQL initializers to their streaming reader.
    pub fn hydrateTransaction(&self, operation: SyncOperation) -> Result<SyncOperation,String> {
        if operation.domain == RUNTIME_FILE_SYNC_DOMAIN && !FileUtils::isPortableFilePath(&operation.entityId) { return Ok(operation); }
        let Some(reference) = crate::SyncBlobIo::transaction_reference(&operation)? else { return Ok(operation); };
        let initialization = operation.operation == "initialize" && operation.entityType == "initialization";
        if initialization && operation.isSqlOwned() { return Ok(operation); }
        let original: SyncOperation = self.readJsonBlob(&reference)?;
        if original.with_payload(()) != operation.with_payload(()) || (initialization && !crate::Transaction::compaction::Initialization::validate_identity(&original)?) {
            return Err("Transaction blob differs from its envelope".into());
        }
        Ok(original)
    }

    pub(crate) fn storeStream(&self,reference:&RuntimeFileSyncReference,reader:&mut dyn std::io::Read)->Result<(),String> {
        crate::SyncBlobIo::write_stream(self.storageHost.as_ref(),&self.blobStoragePath(reference)?,reference,|writer|{
            std::io::copy(reader,writer).map(|_|()).map_err(|e|e.to_string())
        })
    }

    /// Streams SQL tables and replay identities only at the declared snapshot root.
    pub fn readStagedJson<T:serde::de::DeserializeOwned>(&self, reference:&RuntimeFileSyncReference, root:&[&str]) -> Result<(T,std::sync::Arc<crate::Transaction::sql_snapshot::SqlSnapshot>),String> {
        validateBlobReference(reference)?;
        crate::Transaction::sql_snapshot::read_staged(self.storageHost.clone(),&self.blobReadPath(&reference.contentHash)?,reference,root)
    }

    /// Keep an installation-only view of the leased file, without copying it into a private database.
    pub(crate) fn sqlInitializationForInstall(&self, operation: &SyncOperation) -> Result<Initialization, String> {
        let reference = Self::requiredBlob(operation)?.ok_or("Missing SQL initialization blob")?;
        sql_snapshot::read_installation(self.storageHost.clone(), self.blobReadPath(&reference.contentHash)?, operation, &reference, &mut None)
    }

    /// Return the same validated initialization used for partition export.
    pub fn readSqlInitialization(&self, operation: &SyncOperation) -> Result<Initialization, String> {
        if crate::Transaction::chat_blocks::is_manifest(operation) {
            return crate::Transaction::chat_blocks::decode(self.storageHost.clone(), operation);
        }
        self.readSealedInitialization(operation).map(|(original, _)| original)
    }

    /// Keep the original payload flag alongside the validated SQL initialization.
    fn readSealedInitialization(&self, operation: &SyncOperation)
        -> Result<(Initialization, bool), String> {
        let reference = Self::requiredBlob(operation)?.ok_or("Missing SQL initialization blob")?;
        let (original, rows) = self.readStagedJson(&reference, &["payload", "initialization"])?;
        sql_snapshot::validate_initialization(operation, original, rows)
    }

    /// Only corrections seal the receiving history. Initializers reuse rows without adopting any IDs.
    pub fn snapshotCoverage(&self, mut snapshot: Snapshot, initialization: bool) -> Result<Option<RuntimeFileSyncReference>, String> {
        // An empty database contributes no partitions. Request the sealed original directly.
        let partitions = match &snapshot.data.sql {
            Some(sql) if snapshot.damage.is_none() => {
                if initialization && !sql.has_rows()? { return Ok(None); }
                Some(snapshot.sql_partitions()?)
            }
            _ if initialization => return Ok(None),
            _ => None,
        };
        let frozen = if initialization {
            snapshot.covered.clear();
            Some(self.storeJsonBlob(&snapshot)?)
        } else { None };
        self.storeJsonBlob(&FileCoverage { owner: snapshot.data.owner, covered: snapshot.covered, partitions, frozen }).map(Some)
    }

    /// Bind every delta to the advertised coverage and preserve the original SQL row identity.
    pub fn exportSnapshot(&self, mut file: CorrectionFile, coverage: Option<&RuntimeFileSyncReference>)
        -> Result<RuntimeFileSyncReference, String> {
        if let Some(reference) = coverage {
            let peer: FileCoverage = self.readJsonBlob(reference)?;
            let owner = &file.snapshot.data.owner;
            match (&peer.frozen, file.initialization_encrypted) {
                (None, None) if peer.owner == *owner => file.snapshot.covered.retain(|id| !peer.covered.contains(id)),
                (Some(_), Some(_)) if peer.owner.path == owner.path && peer.owner.backend == owner.backend => {}
                _ => return Err("Snapshot coverage belongs to a different transfer".into()),
            }
            file.base = Some(reference.contentHash.clone());
            file.reuse = peer.partitions.as_ref().map(|parts| file.snapshot.retain_changed_partitions(parts)).transpose()?;
        }
        self.storeJsonBlob(&file)
    }

    /// Decode the disk-backed carrier and require its exact coverage before using any rows.
    pub fn readSnapshot(&self, reference: &RuntimeFileSyncReference, sql: bool,
        coverage: Option<&RuntimeFileSyncReference>) -> Result<CorrectionFile, String> {
        let file = if sql {
            let (mut file, rows) = self.readStagedJson::<CorrectionFile>(reference, &["snapshot"])?;
            file.snapshot.data.sql = Some(rows);
            file
        } else { self.readJsonBlob(reference)? };
        if file.base.as_ref() != coverage.map(|base| &base.contentHash) {
            return Err("Snapshot coverage base differs".into());
        }
        Ok(file)
    }

    /// Export the original sealed SQL data, never a later state of the live database.
    pub fn exportInitialization(&self, operation: &SyncOperation, coverage: &RuntimeFileSyncReference)
        -> Result<RuntimeFileSyncReference, String> {
        let (original, encrypted) = self.readSealedInitialization(operation)?;
        self.exportSnapshot(CorrectionFile {
            snapshot: original.snapshot("", 0), definition: original.definition, content: None,
            base: None, reuse: None, initialization_encrypted: Some(encrypted),
        }, Some(coverage))
    }

    /// Rebuild the canonical blob before normal journal admission and uncovered-operation replay.
    pub fn stageInitialization(&self, operation: &SyncOperation, coverage: &RuntimeFileSyncReference,
        delta: &RuntimeFileSyncReference) -> Result<(), String> {
        let mut file = self.readSnapshot(delta, true, Some(coverage))?;
        let peer: FileCoverage = self.readJsonBlob(coverage)?;
        if !peer.covered.is_empty() || peer.owner.path != operation.entityId || file.snapshot.data.owner.path != operation.entityId {
            return Err("Invalid initialization coverage".into());
        }
        let frozen = peer.frozen.ok_or("Missing initialization base")?;
        let (mut base, rows) = self.readStagedJson::<Snapshot>(&frozen, &[])?;
        base.data.sql = Some(rows);
        if base.data.owner != peer.owner { return Err("Initialization base owner differs".into()); }
        file.reuse.ok_or("Missing SQL partition plan")?.complete(&mut file.snapshot, &base)?;
        let mut original = Initialization::from_snapshot(file.snapshot);
        original.definition = file.definition;
        let encrypted = file.initialization_encrypted.ok_or("Missing initialization payload flag")?;
        sql_snapshot::publish_initialization(operation, &original, encrypted, self)
    }

    /// Verify the reconstructed envelope while streaming it to private storage.
    pub(crate) fn writeInitializationBlob(&self, original: &impl Serialize, reference: &RuntimeFileSyncReference) -> Result<(), String> {
        crate::SyncBlobIo::write_json(self.storageHost.as_ref(), &self.blobStoragePath(reference)?, original, reference)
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

    /// Validate per file and acquire the valid transfer leases in a single journal commit.
    pub fn blobPresence(&self, references: &[RuntimeFileSyncReference]) -> Result<Vec<Result<bool, String>>, String> {
        let checked = references.iter().map(|reference| validateBlobReference(reference)
            .map(|_| reference.contentHash.as_str())).collect::<Vec<_>>();
        let hashes = checked.iter().filter_map(|result| result.as_ref().ok().copied()).collect::<Vec<_>>();
        self.syncOperationStore.withJournal(|journal| journal.lease_blobs(&hashes)).map_err(|e| e.to_string())?;
        Ok(checked.into_iter().map(|hash| self.hasLeasedBlob(hash?)).collect())
    }

    /// Checks cached bytes or a live source, verifying sources whose metadata changed.
    pub fn hasBlob(&self, reference: &RuntimeFileSyncReference) -> Result<bool, String> {
        validateBlobReference(reference)?;
        let hash = reference.contentHash.as_str();
        self.syncOperationStore.withJournal(|journal| journal.lease_blobs(&[hash])).map_err(|e|e.to_string())?;
        self.hasLeasedBlob(hash)
    }

    /// Only inspect the backing file after protecting the carrier from collection.
    fn hasLeasedBlob(&self, hash: &str) -> Result<bool, String> {
        Ok(self.storageHost.exists(&self.blobPath(hash)?).map_err(|e|e.to_string())? || self.fileSource(hash)?.is_some())
    }

    /// Reads one bounded range from a verified content-addressed blob.
    pub fn readBlobChunk(&self, contentHash: &str, offset: i64, length: i64) -> Result<Vec<u8>, String> {
        let offset = u64::try_from(offset).map_err(|_| "blob chunk offset must not be negative")?;
        let length = usize::try_from(length).map_err(|_| "blob chunk length must not be negative or overflow")?;
        self.storageHost.readBytesRange(&self.blobReadPath(contentHash)?, offset, length).map_err(|e|e.to_string())
    }

    /// Verifies and persists one complete content-addressed blob.
    pub fn writeBlob(&self, reference: &RuntimeFileSyncReference, content: &[u8]) -> Result<(), String> {
        verifyBlob(reference, content)?;
        self.storageHost.writeBytes(&self.blobPath(&reference.contentHash)?, content).map_err(|error| error.to_string())
    }

    /// Resolves the verified host storage path for one content-addressed blob.
    pub fn blobStoragePath(&self, reference: &RuntimeFileSyncReference) -> Result<String, String> {
        validateBlobReference(reference)?;
        self.syncOperationStore.withJournal(|journal|journal.lease_blobs(&[&reference.contentHash])).map_err(|e|e.to_string())?;
        self.blobPath(&reference.contentHash)
    }

    /// Persists local bytes and returns their verified content identity.
    pub fn storeBlob(&self, content: &[u8]) -> Result<RuntimeFileSyncReference, String> {
        let size = i64::try_from(content.len()).map_err(|_| "runtime file size does not fit i64")?;
        let reference = RuntimeFileSyncReference { contentHash: contentHash(content), size };
        // Locally captured bytes already define this hash; remote writes still verify their references.
        self.storageHost.writeBytes(&self.blobPath(&reference.contentHash)?, content).map_err(|e|e.to_string())?;
        Ok(reference)
    }

    /// Publishes a single verified encoding of a relational outbox record.
    pub(crate) fn capture_original(&self, fingerprint: &str, value: &impl Serialize) -> Result<Option<serde_json::Value>, String> {
        crate::SyncBlobIo::capture_original(self.storageHost.as_ref(), &self.blobPath(fingerprint)?, fingerprint, value)
    }

    /// Encodes directly into a private host file instead of constructing a second JSON buffer.
    pub fn storeJsonBlob<T: serde::Serialize>(&self, value: &T) -> Result<RuntimeFileSyncReference, String> {
        let (hash,size) = crate::Transaction::serialized_digest(value)?;
        self.storeJsonBlobWithDigest(value,hash,size)
    }

    pub(crate) fn storeJsonBlobWithDigest<T: serde::Serialize>(&self, value: &T, contentHash: String, size: u64) -> Result<RuntimeFileSyncReference, String> {
        let reference = RuntimeFileSyncReference { contentHash, size: i64::try_from(size).map_err(|_|"Synchronization blob is too large")? };
        let path = self.blobStoragePath(&reference)?;
        if !self.storageHost.exists(&path).map_err(|error| error.to_string())? {
            crate::SyncBlobIo::write_json(self.storageHost.as_ref(), &path, value, &reference)?;
        }
        Ok(reference)
    }

    /// Runs a domain decoder against a verified content-addressed stream.
    pub(crate) fn decodeBlob<T>(&self, reference: &RuntimeFileSyncReference,
        decode: impl FnOnce(&mut dyn std::io::Read) -> Result<T, String>) -> Result<T, String> {
        validateBlobReference(reference)?;
        let path = self.blobReadPath(&reference.contentHash)?;
        let mut reader = crate::SyncBlobIo::reader(self.storageHost.as_ref(), &path, reference);
        let result = decode(&mut reader)?;
        crate::SyncBlobIo::verify_reader(reader, reference)?;
        Ok(result)
    }

    /// Verifies all source bytes while decoding; only the decoded object and a fixed I/O buffer coexist.
    pub fn readJsonBlob<T: serde::de::DeserializeOwned>(&self, reference: &RuntimeFileSyncReference) -> Result<T, String> {
        validateBlobReference(reference)?;
        crate::SyncBlobIo::read_json(self.storageHost.as_ref(), &self.blobReadPath(&reference.contentHash)?, reference)
    }

    /// Reads and verifies one complete content-addressed blob.
    pub fn readBlob(&self, reference: &RuntimeFileSyncReference) -> Result<Vec<u8>, String> {
        validateBlobReference(reference)?;
        let path = self.blobReadPath(&reference.contentHash)?;
        self.readVerifiedBlobAt(reference, &path)
    }

    /// Reads a deferred body once after acquiring its transfer lease.
    pub(crate) fn readAvailableBlob(&self, reference: &RuntimeFileSyncReference) -> Result<Option<Vec<u8>>, String> {
        let path = self.blobStoragePath(reference)?;
        let Some(path) = self.pinBlobReadPath(path, &reference.contentHash, crate::SyncBlobIo::BlobFlush::All)? else {
            return Ok(None);
        };
        self.readVerifiedBlobAt(reference, &path).map(Some)
    }

    /// Verifies size and hash before handing bytes to the destination writer.
    fn readVerifiedBlobAt(&self, reference: &RuntimeFileSyncReference, path: &str) -> Result<Vec<u8>, String> {
        let content = self.storageHost.readBytes(path)
            .map_err(|error| format!("blob {}: {error}", reference.contentHash))?;
        verifyBlob(reference, &content)?;
        Ok(content)
    }

    /// Materialized remote bytes replace their temporary blob with the same live-file index.
    fn indexMaterializedFile(&self, path: &str, reference: Option<&RuntimeFileSyncReference>) -> Result<(), String> {
        self.indexMaterializedFiles(&[(path, reference.map(|reference| (reference, None)))])
    }

    /// Indexes committed bytes, reusing the observed destination timestamp when supplied.
    pub(crate) fn indexMaterializedFiles(&self, files: &[(&str, Option<(&RuntimeFileSyncReference, Option<i64>)>)]) -> Result<(), String> {
        if files.is_empty() { return Ok(()); }
        let sources = files.iter().map(|(path, reference)| {
            requireSpaceFile(path)?;
            reference.map(|(reference, observed)| {
                let modified_at = match observed {
                    Some(modified_at) => modified_at,
                    None => self.storageHost.modifiedAt(path).map_err(|error| error.to_string())?,
                };
                Ok(crate::Transaction::FileSource { path: (*path).into(), reference: reference.clone(), modified_at })
            }).transpose()
        }).collect::<Result<Vec<_>, String>>()?;
        self.syncOperationStore.withJournal(|journal| journal.transaction(|tx| {
            for ((path, _), source) in files.iter().zip(&sources) {
                match source {
                    Some(source) => crate::Transaction::Journal::index_file(tx, source)?,
                    None => crate::Transaction::Journal::unindex_file(tx, path)?,
                }
            }
            Ok(())
        })).map_err(|e|e.to_string())?;
        Ok(())
    }

    /// Resolves a live carrier only while its content identity remains valid.
    fn fileSource(&self, hash: &str) -> Result<Option<crate::Transaction::FileSource>, String> {
        Ok(self.syncOperationStore.withJournal(|journal| journal.file_sources(hash)).map_err(|e|e.to_string())?
            .into_iter().find(|source| source.current(self.storageHost.as_ref()).unwrap_or(false)))
    }

    /// Pins the sender's carriers with durable file contents and one shared directory flush.
    pub fn prepareBlobReads(&self, references: &[&RuntimeFileSyncReference]) -> Result<(), String> {
        let mut hashes = std::collections::BTreeSet::new();
        for reference in references {
            validateBlobReference(reference)?;
            hashes.insert(reference.contentHash.as_str());
        }
        let hashes = hashes.into_iter().collect::<Vec<_>>();
        self.syncOperationStore.withJournal(|journal| journal.lease_blobs(&hashes)).map_err(|e| e.to_string())?;
        let paths = self.mapIndependentFiles(&hashes, |_, hash| {
            let path = self.blobPath(hash)?;
            self.pinBlobReadPath(path.clone(), hash, crate::SyncBlobIo::BlobFlush::File)?;
            Ok(path)
        })?.into_iter().collect::<Result<Vec<_>, _>>()?;
        self.storageHost.flushDirectories(&paths.iter().map(String::as_str).collect::<Vec<_>>()).map_err(|e|e.to_string())
    }

    /// Pins verified live bytes in the leased immutable carrier before any range is served.
    pub(crate) fn blobReadPath(&self, hash: &str) -> Result<String, String> {
        let path = self.blobPath(hash)?;
        self.syncOperationStore.withJournal(|journal| journal.lease_blobs(&[hash])).map_err(|e| e.to_string())?;
        self.pinBlobReadPath(path, hash, crate::SyncBlobIo::BlobFlush::All)?
            .ok_or_else(|| format!("Synchronization blob is unavailable: {hash}"))
    }

    /// Finds or atomically publishes an immutable carrier under an existing lease.
    fn pinBlobReadPath(&self, path: String, hash: &str, flush: crate::SyncBlobIo::BlobFlush) -> Result<Option<String>, String> {
        if self.storageHost.exists(&path).map_err(|error| error.to_string())? { return Ok(Some(path)); }
        let Some(source) = self.fileSource(hash)? else { return Ok(None); };
        let verified = crate::SyncBlobIo::write_stream_with_flush(self.storageHost.as_ref(), &path, &source.reference, flush, |writer| {
            // A Host range may reopen the file. Read one transfer block per call and include
            // one byte past the declared size so a growing source cannot be published.
            let end = source.reference.size as u64 + 1;
            let mut offset = 0;
            while offset < end {
                let length = (end - offset).min(SYNC_BLOB_CHUNK_BYTES as u64) as usize;
                let bytes = self.storageHost.readBytesRange(&source.path, offset, length).map_err(|e| e.to_string())?;
                if bytes.len() > length { return Err("Host returned more blob bytes than requested".into()); }
                if bytes.is_empty() { break; }
                writer.write_all(&bytes).map_err(|e| e.to_string())?;
                offset += bytes.len() as u64;
            }
            Ok(())
        })?;
        if !verified { return Err("Synchronization blob changed during serialization".into()); }
        Ok(Some(path))
    }

    /// Resolves one validated blob hash below the private synchronization root.
    fn blobPath(&self, contentHash: &str) -> Result<String, String> {
        validateContentHash(contentHash)?;
        Ok(format!("{}/blobs/{contentHash}", self.syncRootPath))
    }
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
    #[test]
    fn ordinary_file_batch_preserves_independent_failure_and_retry() {
        let (_source_directory, source) = storage();
        let (_target_directory, target) = storage();
        let files = RuntimeFileSyncStore::new(source.clone(), RUNTIME_SYNC_DIR_PATH);
        let first = RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH;
        let second = operit_util::RuntimeStorageLayout::RUNTIME_WEBSESSION_BROWSER_BOOKMARKS_PATH;
        files.writeOrdinaryBytes(first, b"first").unwrap();
        files.writeOrdinaryBytes(second, b"second").unwrap();
        let source_journal = SyncOperationStore::new(source, RUNTIME_SYNC_DIR_PATH);
        let operations = source_journal.operationsSince(&SyncClock::empty(), &[], 16).unwrap();
        let receiver = RuntimeFileSyncStore::new(target.clone(), RUNTIME_SYNC_DIR_PATH);
        let target_journal = SyncOperationStore::new(target.clone(), RUNTIME_SYNC_DIR_PATH);
        target_journal.receiveOperations(&operations).unwrap();
        for operation in &operations {
            if operation.entityId == first {
                let reference = RuntimeFileSyncStore::requiredBlob(operation).unwrap().unwrap();
                receiver.writeBlob(&reference, &files.readBlob(&reference).unwrap()).unwrap();
            }
        }
        let outcomes = receiver.materializeFiles(&operations).unwrap();
        for operation in &operations {
            assert_eq!(outcomes[&operation.opId].is_ok(), operation.entityId == first);
        }
        assert_eq!(target.readBytes(first).unwrap(), b"first");
        assert!(!target.exists(second).unwrap());
        assert_eq!(target_journal.shouldApplyOperations(&operations).unwrap(),
            operations.iter().map(|operation| operation.entityId != first).collect::<Vec<_>>());
        for operation in &operations {
            let reference = RuntimeFileSyncStore::requiredBlob(operation).unwrap().unwrap();
            receiver.writeBlob(&reference, &files.readBlob(&reference).unwrap()).unwrap();
        }
        assert!(receiver.materializeFiles(&operations).unwrap().values().all(Result::is_ok));
        assert_eq!(target.readBytes(second).unwrap(), b"second");
        assert!(target_journal.shouldApplyOperations(&operations).unwrap().iter().all(|apply| !apply));
    }

    #[tokio::test]
    async fn reset_file_transactions_recaptures_current_bytes_and_deletions() {
        let (_directory, host) = storage();
        let files = RuntimeFileSyncStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        let deleted = operit_util::RuntimeStorageLayout::RUNTIME_WEBSESSION_BROWSER_BOOKMARKS_PATH;
        files.writeOrdinaryBytes(RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH,b"old").unwrap();
        files.writeOrdinaryBytes(deleted,b"deleted").unwrap();
        files.deleteOrdinary(deleted).unwrap();
        host.writeBytes(RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH,b"current external content").unwrap();
        let journal = SyncOperationStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        let before = journal.operationsSince(&SyncClock::empty(),&[],usize::MAX).unwrap();
        assert_eq!(crate::WorkspaceFileSyncStore::WorkspaceFileSyncStore::new(files.storageHost.clone(), files.syncRootPath.clone()).inventory().await.resetTransactions().unwrap(),2);
        let after = journal.operationsSince(&SyncClock::empty(),&[],usize::MAX).unwrap();
        assert_eq!(after.len(),2);
        assert!(before.iter().all(|old|after.iter().all(|new|old.opId != new.opId)));
        let upsert = after.iter().find(|op|op.operation == "upsert").unwrap();
        assert_eq!(files.readBlob(&RuntimeFileSyncStore::requiredBlob(upsert).unwrap().unwrap()).unwrap(),b"current external content");
        assert!(after.iter().any(|op|op.entityId == deleted && op.operation == "delete"));
        assert_eq!(host.readBytes(RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH).unwrap(),b"current external content");
        journal.receiveOperations(&before).unwrap();
        assert!(journal.pendingOperations().unwrap().is_empty());
    }

    /// Verifies upsert and delete operations reproduce the same registered file on another host.
    #[tokio::test]
    async fn synchronizes_registered_file_snapshots_and_tombstones() {
        let (_source_directory, source) = storage();
        let (_target_directory, target) = storage();
        let path = RUNTIME_WEBSESSION_BROWSER_HISTORY_PATH;
        let sourceStore = RuntimeFileSyncStore::new(source.clone(), RUNTIME_SYNC_DIR_PATH);
        sourceStore
            .writeOrdinaryBytes(path, b"[{\"url\":\"https://operit.app\"}]")
            .unwrap();

        let operationStore = SyncOperationStore::new(source, RUNTIME_SYNC_DIR_PATH);
        let operations = operationStore
            .operationsSince(
                &SyncClock::empty(),
                &[RUNTIME_FILE_SYNC_DOMAIN.to_string()],
                16,
            )
            .unwrap();
        assert_eq!(operations.len(), 1);
        let reference = RuntimeFileSyncStore::requiredBlob(&operations[0])
            .unwrap()
            .expect("runtime file upsert must reference a blob");
        let content = sourceStore.readBlob(&reference).unwrap();
        RuntimeFileSyncStore::new(target.clone(), RUNTIME_SYNC_DIR_PATH)
            .writeBlob(&reference, &content)
            .unwrap();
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

        sourceStore.deleteOrdinary(path).unwrap();
        let deleteOperation = operationStore
            .operationsSince(
                &SyncClock::empty(),
                &[RUNTIME_FILE_SYNC_DOMAIN.to_string()],
                16,
            )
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
    #[test]
    fn rejects_node_local_files() {
        let (_directory, host) = storage();
        let store = RuntimeFileSyncStore::new(host, RUNTIME_SYNC_DIR_PATH);
        assert!(store.writeOrdinaryBytes(RUNTIME_CLIENT_LOG_PATH, b"log").is_err());
    }
    /// A large first original must reach blob preparation without poisoning the rest of its batch.
    #[test]
    fn journal_export_streams_large_originals_alongside_small_edits() {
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
        journal.appendUnobservedOperations(&edits).unwrap();
        // An active writer must not prevent a large export from reading its committed snapshot.
        journal.withJournal(|writer| writer.transaction(|_| {
            let mut reader = crate::Transaction::Journal::open_reader(files.storageHost.as_ref(), RUNTIME_SYNC_DIR_PATH)?;
            assert_eq!(reader.read_large_original(&edits[0].opId)?.opId, edits[0].opId);
            Ok(())
        })).unwrap();
        let plan = journal.planOperationsSinceWithInventory(&SyncClock::empty(), &[], 2, None).unwrap();
        let (page, errors) = readPlannedSyncOperations(plan, 2, 4096, |op| files.prepareTransactionForTransport(op)).unwrap();
        assert!(errors.is_empty(), "{errors:?}");
        assert_eq!(page.len(), 2);
        assert_eq!(page[1], edits[1]);
        let blob = RuntimeFileSyncStore::requiredBlob(&page[0]).unwrap().unwrap();
        assert!(blob.size > 9 * 1024 * 1024);
        assert_eq!(files.hydrateTransaction(page[0].clone()).unwrap(), edits[0]);
    }

    /// Blob transport preserves ordinary and initialization identities under corrupt or forged delivery.
    #[test]
    fn large_operations_use_verified_blobs_and_preserve_their_immutable_envelope() {
        use crate::Transaction::{Backend,Owner,Data,Snapshot,compaction::Initialization};
        let (_source_directory, source_host) = storage();
        let (_target_directory, target_host) = storage();
        let source = RuntimeFileSyncStore::new(source_host,RUNTIME_SYNC_DIR_PATH);
        let target = RuntimeFileSyncStore::new(target_host,RUNTIME_SYNC_DIR_PATH);
        let mut data = Data::empty(Owner {backend:Backend::DataStore,path:"runtime/config/preferences/blob.preferences.json".into(),format:1,layout:1});
        data.values.insert("large".into(),serde_json::json!("content".repeat(20_000)));
        let original = Initialization::from_snapshot(&Snapshot {damage:None,node:"a".into(),data,covered:Default::default(),generation:0}).operation("preferences",false).unwrap();
        let mut chat = original.clone();
        chat.domain = "chat".into(); chat.entityType = "message".into(); chat.operation = "upsert".into();
        let mut plugin = chat.clone(); plugin.domain = "plugin_storage".into();
        for original in [original, chat, plugin] {
            let wire = source.prepareTransactionForTransport(original.clone()).unwrap();
            assert_eq!(source.prepareTransactionForTransport(wire.clone()).unwrap(), wire);
            assert_eq!(crate::Transaction::operation_digest(&wire).unwrap(), crate::Transaction::operation_digest(&original).unwrap());
            assert!(serde_json::to_vec(&wire).unwrap().len() < 1024);
            let reference = RuntimeFileSyncStore::requiredBlob(&wire).unwrap().unwrap();
            assert!(target.hydrateTransaction(wire.clone()).is_err());
            target.writeBlob(&reference,&source.readBlob(&reference).unwrap()).unwrap();
            assert_eq!(target.hydrateTransaction(wire.clone()).unwrap(),original);
            let path = target.blobStoragePath(&reference).unwrap();
            let bytes = source.readBlob(&reference).unwrap();
            for corrupt in [bytes[..bytes.len()-1].to_vec(), [bytes.as_slice(), b" "].concat(), [bytes.as_slice(), b"{}"].concat()] {
                target.storageHost.writeBytes(&path, &corrupt).unwrap();
                assert!(target.hydrateTransaction(wire.clone()).is_err());
            }
            target.writeBlob(&reference,&bytes).unwrap();
            let mut forged = wire; forged.createdAt += 1;
            assert!(target.hydrateTransaction(forged).is_err());
            target.storageHost.writeBytes(&target.blobStoragePath(&reference).unwrap(), &vec![0; reference.size as usize]).unwrap();
            assert!(target.hasBlob(&reference).unwrap());
            assert!(target.readBlob(&reference).is_err());
        }
    }

    #[test]
    fn changing_json_never_publishes_a_partial_blob() {
        struct Changing(std::cell::Cell<bool>);
        impl serde::Serialize for Changing {
            fn serialize<S: serde::Serializer>(&self, serializer: S) -> Result<S::Ok,S::Error> {
                serializer.serialize_str(&if self.0.replace(true) { "b" } else { "a" }.repeat(128 * 1024))
            }
        }
        let (_directory, host) = storage();
        let files = RuntimeFileSyncStore::new(host.clone(), RUNTIME_SYNC_DIR_PATH);
        assert!(files.storeJsonBlob(&Changing(std::cell::Cell::new(false))).is_err());
        assert!(host.list(&format!("{RUNTIME_SYNC_DIR_PATH}/blobs")).unwrap().is_empty());
    }

}

#[cfg(test)]
#[path = "tests/FileContentIndexTests.rs"]
mod file_content_index_tests;
