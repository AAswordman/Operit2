use crate::core::application::NodeIdentityReplacement;
use std::io::{Seek, Write};
use std::sync::Arc;

use operit_data_rescue::secrets::{PortableSecrets, SYSTEM_SECRETS};
use operit_data_rescue::{archive, secrets, RescueFile, RescueManifest};

use operit_host_api::{HostSecretStore, RuntimeStorageHost, RuntimeStorageWriteHost};
use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;
use operit_util::RuntimeStorageLayout;
use serde::{Deserialize, Serialize};
use zip::ZipArchive;

use crate::data::archive::ArchiveSource::{ArchiveSource, ArchiveSourceReader};

use operit_data_rescue::snapshot::{self, LAYOUT as SNAPSHOT_LAYOUT};

/// Describes the contents and format version of a raw runtime snapshot archive.
#[derive(Clone, Debug, Deserialize, PartialEq, Eq, Serialize)]
pub struct RawSnapshotManifest {
    pub formatVersion: i32,
    pub createdAt: i64,
    pub includes: Vec<String>,
    /// CoreNode id that produced the snapshot, when the archive records it.
    /// Older snapshots leave this empty, which callers treat as "unknown".
    pub sourceNodeId: Option<String>,
}

/// Exports, restores, and inspects raw runtime storage snapshots.
#[derive(Clone)]
pub struct RawSnapshotBackupManager {
    storageHost: Arc<dyn RuntimeStorageHost>,
    storageWriteHost: Arc<dyn RuntimeStorageWriteHost>,
    secretStore: Option<Arc<dyn HostSecretStore>>,
}

impl RawSnapshotBackupManager {
    /// Creates a snapshot manager over the supplied runtime storage host.
    pub fn new(
        storageHost: Arc<dyn RuntimeStorageHost>,
        storageWriteHost: Arc<dyn RuntimeStorageWriteHost>,
        secretStore: Option<Arc<dyn HostSecretStore>>,
    ) -> Self {
        Self {
            storageHost,
            storageWriteHost,
            secretStore,
        }
    }

    /// Copies accessible runtime files and records omitted paths without aborting the snapshot.
    #[allow(non_snake_case)]
    pub(crate) fn exportSnapshot<W: Write + Seek>(&self, output: W) -> Result<(), String> {
        let secretBytes = serde_json::to_vec(&secrets::read_secrets(self.secretStore.as_deref())?)
            .map_err(|error| error.to_string())?;
        let mut skipped = Vec::new();
        let mut files = snapshot::collect(
            self.storageHost.as_ref(), RuntimeStorageLayout::RUNTIME_ROOT_DIR_PATH, &mut skipped,
        )?;
        files.push(RescueFile {
            path: SYSTEM_SECRETS.into(),
            byte_length: secretBytes.len() as u64,
            sha256: String::new(),
        });
        // Identity is host-private and optional for portable exports from offline storage.
        let sourceNodeId = CoreNodeIdentityStore::new(self.storageHost.clone()).identity().ok().map(|id| id.nodeId);
        archive::write_archive_with_skips(
            output,
            SNAPSHOT_LAYOUT,
            |_| Ok(serde_json::json!({
                "createdAt": operit_host_api::TimeUtils::currentTimeMillis(),
                "skippedFiles": skipped,
                "sourceNodeId": sourceNodeId,
            })),
            files,
            |path, offset, length| {
                if path == SYSTEM_SECRETS {
                    let start = usize::try_from(offset)
                        .map_err(|error| archive::ArchiveReadError::Fatal(error.to_string()))?
                        .min(secretBytes.len());
                    let end = start.saturating_add(length).min(secretBytes.len());
                    return Ok(secretBytes[start..end].to_vec());
                }
                self.storageHost
                    .readBytesRange(path, offset, length)
                    .map_err(|error| {
                        if operit_host_api::FileScan::isSkippable(&error) {
                            operit_util::AppLogger::AppLogger::w("RawSnapshotBackupManager",
                                &format!("Skipping inaccessible snapshot file {path}: {error}"));
                            archive::ArchiveReadError::Skip(error.to_string())
                        } else { archive::ArchiveReadError::Fatal(error.to_string()) }
                    })
            },
            |_| Ok(None),
            |_| {},
        )?;
        Ok(())
    }

    /// Replaces runtime storage contents from a range-readable snapshot archive source.
    pub(crate) async fn restoreSnapshotSource(
        &self,
        source: Arc<dyn ArchiveSource>,
    ) -> Result<(), String> {
        self.restoreWithIdentity(source, false).await
    }

    /// Validate the archive and destination before staging a restart or replacing files.
    pub(crate) async fn restoreWithIdentity(&self, source: Arc<dyn ArchiveSource>, rebind: bool) -> Result<(), String> {
        let (mut zip, manifest) = self.openSnapshot(source)?;
        let secretFile = manifest
            .files
            .iter()
            .find(|file| file.path == SYSTEM_SECRETS)
            .ok_or("Snapshot is missing its Host secret payload")?;
        if secretFile.byte_length > 16 * 1024 * 1024 {
            return Err("Host secret payload exceeds 16 MiB".into());
        }
        let mut bytes = Vec::new();
        archive::read_payload(&mut zip, secretFile, |chunk| {
            bytes.extend_from_slice(chunk);
            Ok(())
        })?;
        let imported: PortableSecrets =
            serde_json::from_slice(&bytes).map_err(|error| error.to_string())?;
        secrets::validate_destination(&imported, self.secretStore.as_deref())?;
        let shared = self.storageHost.sharesSnapshotSecrets().map_err(|error| error.to_string())?;
        if shared && imported != secrets::read_secrets(self.secretStore.as_deref())? {
            return Err("The snapshot's Host secrets differ from the secrets shared by other identities".into());
        }
        let journal = operit_store::SyncOperationStore::SyncOperationStore::new(
            self.storageHost.clone(), RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH);
        journal.snapshotInstallation(async {
            let identity = CoreNodeIdentityStore::new(self.storageHost.clone());
            if rebind {
                let owner = manifest.metadata.get("sourceNodeId").and_then(serde_json::Value::as_str)
                    .ok_or("Snapshot has no source node identity")?;
                NodeIdentityReplacement::prepareSnapshotRebind(self.storageHost.clone(), owner.to_owned()).await?;
            }
            let result = journal.restoreSnapshot(|| {
                self.installFiles(&mut zip, &manifest)?;
                if shared { Ok(()) } else { secrets::restore_secrets(&imported, self.secretStore.as_deref()) }
            }).await;
            if rebind && result.is_err() {
                NodeIdentityReplacement::clearSnapshotRebind(&identity).await?;
            }
            result
        }).await
    }

    /// Stream the validated files to destination storage while preserving host-private state.
    fn installFiles(&self, zip: &mut ZipArchive<ArchiveSourceReader>, manifest: &RescueManifest) -> Result<(), String> {
        self.clearSnapshotDirectory(RuntimeStorageLayout::RUNTIME_ROOT_DIR_PATH)?;
        for file in manifest
            .files
            .iter()
            .filter(|file| file.path != SYSTEM_SECRETS)
        {
            let mut writer = self
                .storageWriteHost
                .createWriteSession(&file.path)
                .map_err(|error| error.to_string())?;
            let result = archive::read_payload(zip, file, |chunk| {
                writer.writeChunk(chunk).map_err(|error| error.to_string())
            });
            if let Err(error) = result {
                writer.discard().map_err(|cleanup| {
                    format!("{error}; failed to discard incomplete runtime storage file: {cleanup}")
                })?;
                return Err(error);
            }
            writer.commit().map_err(|error| error.to_string())?;
        }
        Ok(())
    }

    /// Reads snapshot manifest metadata from a range-readable source without writing storage.
    pub(crate) fn inspectSnapshotSource(
        &self,
        source: Arc<dyn ArchiveSource>,
    ) -> Result<RawSnapshotManifest, String> {
        let (_, manifest) = self.openSnapshot(source)?;
        Ok(RawSnapshotManifest {
            formatVersion: manifest.version as i32,
            createdAt: manifest
                .metadata
                .get("createdAt")
                .and_then(serde_json::Value::as_i64)
                .ok_or("Snapshot is missing createdAt")?,
            includes: manifest
                .files
                .into_iter()
                .filter(|file| file.path != SYSTEM_SECRETS)
                .map(|file| file.path)
                .collect(),
            sourceNodeId: manifest
                .metadata
                .get("sourceNodeId")
                .and_then(serde_json::Value::as_str)
                .map(str::to_owned),
        })
    }

    /// Uses the shared archive verifier and enforces the runtime snapshot's storage scope.
    fn openSnapshot(
        &self,
        source: Arc<dyn ArchiveSource>,
    ) -> Result<(ZipArchive<ArchiveSourceReader>, RescueManifest), String> {
        let mut zip =
            ZipArchive::new(ArchiveSourceReader::new(source)).map_err(|error| error.to_string())?;
        let mut manifest = archive::inspect_archive(&mut zip, SNAPSHOT_LAYOUT, |_| {})?;
        snapshot::validate(&mut manifest, self.storageHost.as_ref())?;
        Ok((zip, manifest))
    }

    /// Removes replaced application data while retaining Host-owned entries and their ancestors.
    fn clearSnapshotDirectory(&self, prefix: &str) -> Result<bool, String> {
        let mut retained = false;
        for entry in self.storageHost.list(prefix).map_err(|error| error.to_string())? {
            if snapshot::preserved(self.storageHost.as_ref(), &entry.path)
                || (entry.isDirectory && self.clearSnapshotDirectory(&entry.path)?)
            {
                retained = true;
                continue;
            }
            self.storageHost.delete(&entry.path, true).map_err(|error| error.to_string())?;
        }
        Ok(retained)
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use base64::Engine;
    use operit_host_native_storage::{NativeFileSecretStore, NativeRuntimeStorageHost};
    use operit_store::PreferencesDataStore::{stringPreferencesKey, PreferencesDataStore};
    use operit_store::PreferencesEncryption::PreferencesEncryption;
    use operit_store::SyncOperationStore::{SyncClock, SyncOperationStore};
    use operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore;
    use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
    use serde_json::json;
    use std::io::{Cursor, Read, SeekFrom};
    use zip::{write::SimpleFileOptions, ZipWriter};

    struct BytesSource(Vec<u8>);
    impl ArchiveSource for BytesSource {
        /// Returns the immutable fixture archive length.
        fn len(&self) -> Result<u64, String> {
            Ok(self.0.len() as u64)
        }
        /// Reads only the exact requested fixture range.
        fn readAt(&self, offset: u64, length: usize) -> Result<Vec<u8>, String> {
            self.0
                .get(offset as usize..offset as usize + length)
                .map(<[u8]>::to_vec)
                .ok_or("Invalid fixture range".into())
        }
    }

    struct Fixture {
        root: std::path::PathBuf,
        host: Arc<NativeRuntimeStorageHost>,
        secrets: Arc<NativeFileSecretStore>,
    }
    impl Fixture {
        /// Creates isolated source or newly installed destination storage.
        fn new() -> Self {
            let root =
                std::env::temp_dir().join(format!("operit-snapshot-test-{}", uuid::Uuid::new_v4()));
            std::fs::create_dir_all(&root).unwrap();
            let root = std::fs::canonicalize(root).unwrap();
            Self {
                host: Arc::new(NativeRuntimeStorageHost::new(
                    root.join("runtime"),
                    root.join("workspaces"),
                )),
                secrets: Arc::new(NativeFileSecretStore(root.join("secrets"))),
                root,
            }
        }
        /// Uses the production snapshot manager over the isolated Host implementations.
        fn manager(&self) -> RawSnapshotBackupManager {
            RawSnapshotBackupManager::new(
                self.host.clone(),
                self.host.clone(),
                Some(self.secrets.clone()),
            )
        }
        /// Exports a complete snapshot through the shared production archive writer.
        fn export(&self) -> Vec<u8> {
            let mut output = Cursor::new(Vec::new());
            self.manager().exportSnapshot(&mut output).unwrap();
            output.into_inner()
        }
        /// Checks that a rejected restore preserves both destination data and secrets.
        async fn restoreError(
            &self, manager: RawSnapshotBackupManager, source: Arc<dyn ArchiveSource>,
        ) -> String {
            self.host.writeBytes("runtime/data/keep", b"keep").unwrap();
            self.secrets.writeSecret(secrets::SECRET_KEYS[0], b"existing-key").unwrap();
            let error = manager.restoreSnapshotSource(source).await.unwrap_err();
            assert_eq!(self.host.readBytes("runtime/data/keep").unwrap(), b"keep");
            assert_eq!(
                self.secrets.readSecret(secrets::SECRET_KEYS[0]).unwrap().unwrap(),
                b"existing-key"
            );
            error
        }
    }
    impl Drop for Fixture {
        /// Removes only the UUID-owned fixture directory after database calls have completed.
        fn drop(&mut self) {
            assert_eq!(
                self.root.parent(),
                Some(
                    std::fs::canonicalize(std::env::temp_dir())
                        .unwrap()
                        .as_path()
                )
            );
            assert!(self
                .root
                .file_name()
                .unwrap()
                .to_string_lossy()
                .starts_with("operit-snapshot-test-"));
            std::fs::remove_dir_all(&self.root).unwrap();
        }
    }

    /// Builds a registered preferences key with deterministic fixture material.
    fn key() -> Vec<u8> {
        serde_json::to_vec(&json!({"format":"operit.preferences.encryption.key","version":1,"algorithm":"XChaCha20Poly1305","keyId":"snapshot-test-key","key":base64::engine::general_purpose::STANDARD_NO_PAD.encode([9u8;32])})).unwrap()
    }

    #[tokio::test]
    async fn snapshot_restores_copied_markers_with_or_without_existing_sync_state() {
        for includeSync in [false, true] {
            let source = Fixture::new();
            let output = "runtime/data/chat_outputs/chat";
            let policy = format!("{output}/.operit/sync.json");
            let database =
                format!("{output}/identities/old/runtime/plugin_data/space/demo/example.sqlite");
            let marker = format!("{database}.operit-storage.json");
            let markerBytes = br#"{"path":"runtime/plugin_data/space/demo/example.sqlite","owner":"demo","kind":"sqlite","sync":true}"#;
            source.host.writeBytes(&database, b"copied file").unwrap();
            source.host.writeBytes(&marker, markerBytes).unwrap();
            assert!(!source.host.exists(&policy).unwrap());
            if includeSync {
                assert_eq!(WorkspaceFileSyncStore::new(source.host.clone(), RUNTIME_SYNC_DIR_PATH)
                    .inventory().await.scan().await.unwrap(), 2);
            }
            let destination = Fixture::new();
            destination.manager()
                .restoreSnapshotSource(Arc::new(BytesSource(source.export()))).await
                .unwrap();
            assert_eq!(destination.host.exists(RUNTIME_SYNC_DIR_PATH).unwrap(), includeSync);
            assert_eq!(destination.host.readBytes(&database).unwrap(), b"copied file");
            assert_eq!(destination.host.readBytes(&marker).unwrap(), markerBytes);

            let workspace =
                WorkspaceFileSyncStore::new(destination.host.clone(), RUNTIME_SYNC_DIR_PATH);
            // Archive restore assigns new file times; re-inventory once, then stay idle.
            assert_eq!(workspace.inventory().await.scan().await.unwrap(), 2);
            let journal = SyncOperationStore::new(destination.host.clone(), RUNTIME_SYNC_DIR_PATH);
            let operations = journal.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap();
            let versions = journal.shouldApplyOperations(&operations).await.unwrap();
            for _ in 0..5 {
                assert_eq!(WorkspaceFileSyncStore::new(destination.host.clone(), RUNTIME_SYNC_DIR_PATH)
                    .inventory().await.scan().await.unwrap(), 0);
            }
            assert_eq!(journal.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap(), operations);
            assert_eq!(journal.shouldApplyOperations(&operations).await.unwrap(), versions);

            // Subsequent application writes and another device restore use the same path.
            workspace.inventory().await.trackPaths(&[&database], || {
                destination.host.writeBytes(&database, b"edited copied file")
                    .map_err(|error| error.to_string())
            }).await.unwrap();
            let next = Fixture::new();
            next.manager()
                .restoreSnapshotSource(Arc::new(BytesSource(destination.export()))).await
                .unwrap();
            assert_eq!(next.host.readBytes(&database).unwrap(), b"edited copied file");
            assert_eq!(next.host.readBytes(&marker).unwrap(), markerBytes);
            assert!(!next.host.exists(&policy).unwrap());
            let restoredWorkspace = WorkspaceFileSyncStore::new(next.host.clone(), RUNTIME_SYNC_DIR_PATH);
            assert_eq!(restoredWorkspace.inventory().await.scan().await.unwrap(), 2);
            assert_eq!(restoredWorkspace.inventory().await.scan().await.unwrap(), 0);
        }
    }

    /// Exports portable data and preserves destination Host environments during replacement.
    #[tokio::test]
    async fn snapshot_excludes_host_storage_and_preserves_destination_environment() {
        let source = Fixture::new();
        let private = [
            "runtime/identity.json",
            "runtime/identities/a/terminal/rootfs/image/sdcard/file",
            "runtime/config/preferences/terminal_profiles.json",
            "runtime/sync/local_device_id",
            "runtime/identities/a/sync/local_device_id",
            "runtime/link_access/identity.preferences.json",
            "runtime/identities/a/link_access/outbound_sessions.preferences.json",
            "runtime/space/members/local.preferences.json",
            "runtime/data/local_workspaces/project/uncommitted.txt",
        ];
        source.host.writeBytes("runtime/terminal/rootfs/image/usr/lib/systemd/system/file", b"source").unwrap();
        for path in private { source.host.writeBytes(path, b"source Host bytes").unwrap(); }
        #[cfg(unix)]
        {
            let rootfs = source.root.join("runtime/terminal/rootfs/image");
            std::fs::write(rootfs.join("systemd\\x2dcryptsetup.slice"), b"nonportable filename").unwrap();
            std::os::unix::fs::symlink("/missing-guest-mount", rootfs.join("sdcard")).unwrap();
        }
        let portable = [
            "runtime/data/record", "runtime/terminal/rootfs-notes/record",
            "runtime/data/terminal/rootfs/record",
        ];
        for path in portable {
            source.host.writeBytes(path, b"portable data").unwrap();
        }
        let bytes = source.export();
        let mut zip = ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let manifest = archive::inspect_archive(&mut zip, SNAPSHOT_LAYOUT, |_| {}).unwrap();
        assert_eq!(manifest.files.len(), portable.len() + 1);
        for path in private { assert!(zip.by_name(&format!("payload/{path}")).is_err()); }

        let target = Fixture::new();
        let local = "runtime/terminal/rootfs/local/sdcard/record";
        target.host.writeBytes(local, b"target").unwrap();
        for path in private { target.host.writeBytes(path, b"target Host bytes").unwrap(); }
        target.host.writeBytes("runtime/data/stale", b"stale data").unwrap();
        target.manager().restoreSnapshotSource(Arc::new(BytesSource(bytes))).await.unwrap();
        assert!(!target.host.exists("runtime/data/stale").unwrap());
        assert!(!target.host.exists("runtime/terminal/rootfs/image").unwrap());
        assert_eq!(target.host.readBytes(local).unwrap(), b"target");
        assert_eq!(target.host.readBytes("runtime/data/record").unwrap(), b"portable data");
        for path in private {
            let bytes = target.host.readBytes(path).unwrap();
            if path == RuntimeStorageLayout::RUNTIME_SYNC_LOCAL_DEVICE_ID_PATH { assert!(bytes.starts_with(b"core-")); }
            else { assert_eq!(bytes, b"target Host bytes"); }
        }
    }

    /// Rejects a different application key before clearing the selected identity.
    #[tokio::test]
    async fn snapshot_preserves_other_identity_keys() {
        let source = Fixture::new();
        let target = Fixture::new();
        let identities = target.root.join("runtime/identities");
        std::fs::create_dir_all(identities.join("identity-b")).unwrap();
        let storage = Arc::new(NativeRuntimeStorageHost::new(identities.join("identity-a"), target.root.join("workspaces")));
        storage.writeBytes("runtime/data/current", b"keep").unwrap();
        target.secrets.writeSecret(secrets::SECRET_KEYS[0], b"shared").unwrap();
        let manager = RawSnapshotBackupManager::new(storage.clone(), storage.clone(), Some(target.secrets.clone()));
        let error = manager.restoreSnapshotSource(Arc::new(BytesSource(source.export()))).await.unwrap_err();
        assert!(error.contains("shared by other identities"));
        assert_eq!(storage.readBytes("runtime/data/current").unwrap(), b"keep");
        assert_eq!(target.secrets.readSecret(secrets::SECRET_KEYS[0]).unwrap().unwrap(), b"shared");
    }

    /// Restores old snapshots while ignoring source-device environments and launch profiles.
    #[tokio::test]
    async fn snapshot_import_ignores_archived_host_storage() {
        let node = RuntimeStorageLayout::RUNTIME_LINK_ACCESS_IDENTITY_PATH;
        let profiles = RuntimeStorageLayout::TERMINAL_PROFILES_PATH;
        let identity = RuntimeStorageLayout::RUNTIME_SYNC_LOCAL_DEVICE_ID_PATH;
        let payloads = [
            (node, b"source node".as_slice()),
            ("runtime/data/record", b"portable data".as_slice()),
            ("runtime/terminal/rootfs/source/bin/sh", b"source environment".as_slice()),
            (profiles, b"source profiles".as_slice()),
            (identity, b"source identity".as_slice()),
            (SYSTEM_SECRETS, b"{}".as_slice()),
        ];
        let mut output = Cursor::new(Vec::new());
        archive::write_archive(&mut output, SNAPSHOT_LAYOUT, json!({"createdAt":1}),
            payloads.iter().map(|(path, bytes)| RescueFile {
                path: (*path).into(), byte_length: bytes.len() as u64, sha256: String::new(),
            }).collect(),
            |path, offset, length| {
                let bytes = payloads.iter().find(|(name, _)| *name == path).unwrap().1;
                let start = (offset as usize).min(bytes.len());
                Ok(bytes[start..start.saturating_add(length).min(bytes.len())].to_vec())
            }, |_| Ok(None), |_| {}).unwrap();
        let target = Fixture::new();
        let private = [
            "runtime/identity.json",profiles, identity, node];
        for path in private { target.host.writeBytes(path, b"local").unwrap(); }
        let source = Arc::new(BytesSource(output.into_inner()));
        let manifest = target.manager().inspectSnapshotSource(source.clone()).unwrap();
        assert_eq!(manifest.includes, vec!["runtime/data/record"]);
        assert_eq!(manifest.sourceNodeId, None);
        assert!(target.manager().restoreWithIdentity(source.clone(), true).await.is_err());
        target.manager().restoreSnapshotSource(source.clone()).await.unwrap();
        assert_eq!(target.host.readBytes("runtime/data/record").unwrap(), b"portable data");
        for path in private {
            let bytes = target.host.readBytes(path).unwrap();
            if path == identity { assert!(bytes.starts_with(b"core-")); }
            else { assert_eq!(bytes, b"local"); }
        }
        assert!(!target.host.exists("runtime/terminal/rootfs/source").unwrap());

        let fresh = Fixture::new();
        fresh.manager().restoreSnapshotSource(source).await.unwrap();
        for path in private { assert!(!fresh.host.exists(path).unwrap()); }
        let origin = SyncOperationStore::new(fresh.host.clone(), RUNTIME_SYNC_DIR_PATH).localDeviceId().await.unwrap();
        assert_ne!(origin, "source identity");
        assert_eq!(SyncOperationStore::new(fresh.host.clone(), RUNTIME_SYNC_DIR_PATH).localDeviceId().await.unwrap(), origin);
    }

    /// Copies changing files and opaque configuration bytes without synchronizing writers.
    #[tokio::test]
    async fn snapshot_copies_live_files_with_path_exclusions() {
        struct MutatingOutput<'a> {
            output: Cursor<Vec<u8>>,
            mutate: Option<Box<dyn FnOnce() + 'a>>,
        }
        impl Write for MutatingOutput<'_> {
            /// Changes source files after enumeration and before payload copying.
            fn write(&mut self, bytes: &[u8]) -> std::io::Result<usize> {
                if let Some(mutate) = self.mutate.take() {
                    mutate();
                }
                self.output.write(bytes)
            }
            /// Flushes the in-memory archive output.
            fn flush(&mut self) -> std::io::Result<()> {
                self.output.flush()
            }
        }
        impl Seek for MutatingOutput<'_> {
            /// Supports ZIP header updates in the test output.
            fn seek(&mut self, position: SeekFrom) -> std::io::Result<u64> {
                self.output.seek(position)
            }
        }

        let source = Fixture::new();
        let log = "runtime/logs/operit.log";
        source.host.writeBytes(log, b"before").unwrap();
        source
            .host
            .writeBytes("runtime/logs/operit.log.manual-test.bak", b"old log")
            .unwrap();
        source
            .host
            .writeBytes("runtime/sync.rollback/old.sqlite", b"old journal")
            .unwrap();
        source
            .host
            .writeBytes("runtime/logs-extra/keep", b"user data")
            .unwrap();
        let versions = "runtime/sync/entity_versions.jsonl";
        let database = "runtime/data/database/operit2.sqlite";
        let preferences = RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH;
        let staging = "runtime/temp/clean_on_exit/raw_snapshot_export";
        let downloaded = "runtime/temp/clean_on_exit/workspace_downloads/device/release.apk";
        source.host.writeBytes(downloaded, b"cached file").unwrap();
        source.host.writeBytes(RuntimeStorageLayout::FILE_CACHE_LIMIT.path, b"512").unwrap();
        source.host.writeBytes(RuntimeStorageLayout::OPERIT1_SNAPSHOT_SQLITE_INSPECTION_PATH, b"staging").unwrap();
        for (path, bytes) in [
            (versions, b"original versions".as_slice()),
            (database, b"before".as_slice()),
            ("runtime/data/database/operit2.sqlite-wal", b"live WAL".as_slice()),
            (preferences, b"opaque, non-JSON preferences".as_slice()),
            ("runtime/sync/transactions.sqlite", b"opaque sync database".as_slice()),
            ("runtime/sync/transactions.sqlite-shm", b"excluded sidecar".as_slice()),
        ] {
            source.host.writeBytes(path, bytes).unwrap();
        }
        source.host.writeBytes(&format!("{staging}/old"), b"old staging").unwrap();

        let mut output = MutatingOutput {
            output: Cursor::new(Vec::new()),
            mutate: Some(Box::new(|| {
                source.host.appendBytes(log, b"after").unwrap();
                source.host.appendBytes(database, b"after").unwrap();
                source.host.writeBytes(versions, b"short").unwrap();
            })),
        };
        source.manager().exportSnapshot(&mut output).unwrap();
        assert_eq!(source.host.list(staging).unwrap().len(), 1);
        let archive = Arc::new(BytesSource(output.output.into_inner()));
        let destination = Fixture::new();
        destination
            .manager()
            .restoreSnapshotSource(archive).await
            .unwrap();
        for path in ["runtime/logs", "runtime/sync.rollback", staging, "runtime/sync/transactions.sqlite-shm",
            downloaded, RuntimeStorageLayout::FILE_CACHE_LIMIT.path, RuntimeStorageLayout::OPERIT1_STAGING.path] {
            assert!(
                !destination.host.exists(path).unwrap(),
                "unexpected restore: {path}"
            );
        }
        assert_eq!(
            destination
                .host
                .readBytes("runtime/logs-extra/keep")
                .unwrap(),
            b"user data"
        );
        assert_eq!(
            destination.host.readBytes(versions).unwrap(),
            b"short"
        );
        assert_eq!(destination.host.readBytes(database).unwrap(), b"beforeafter");
        assert_eq!(destination.host.readBytes(preferences).unwrap(), b"opaque, non-JSON preferences");
        assert_eq!(destination.host.readBytes("runtime/data/database/operit2.sqlite-wal").unwrap(), b"live WAL");
        assert_eq!(destination.host.readBytes("runtime/sync/transactions.sqlite").unwrap(), b"opaque sync database");
    }

    /// Replaces stale secrets, reads restored encrypted history, and writes another entry.
    #[tokio::test]
    async fn snapshot_fresh_install_restores_key_and_encrypted_history() {
        let source = Fixture::new();
        let key = key();
        source
            .secrets
            .writeSecret(secrets::SECRET_KEYS[0], &key)
            .unwrap();
        operit_store::setDefaultHostSecretStore(source.secrets.clone());
        let path = RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH;
        let store = PreferencesDataStore::newEncryptedWithStorage(source.host.clone(), path);
        store
            .edit(|values| values.set(&stringPreferencesKey("api_key"), "portable-snapshot-token")).await
            .unwrap();
        let ciphertext = source.host.readBytes(path).unwrap();
        source
            .host
            .writeBytes("runtime/data/large.bin", &vec![23; 140_000])
            .unwrap();
        source.host.writeBytes("runtime/data/empty", b"").unwrap();
        let expected = SyncOperationStore::new(source.host.clone(), "runtime/sync")
            .operationsSince(&SyncClock::empty(), &[], 100).await
            .unwrap();
        assert!(!expected.is_empty());
        let bytes = source.export();
        let mut zip = ZipArchive::new(Cursor::new(&bytes)).unwrap();
        let portable = archive::inspect_archive(&mut zip, SNAPSHOT_LAYOUT, |_| {}).unwrap();
        assert!(portable
            .files
            .iter()
            .any(|file| file.path == SYSTEM_SECRETS));
        let mut actual = Vec::new();
        zip.by_name(&format!("payload/{path}"))
            .unwrap()
            .read_to_end(&mut actual)
            .unwrap();
        assert_eq!(actual, ciphertext);
        assert_eq!(source.host.readBytes(path).unwrap(), ciphertext);
        source
            .secrets
            .deleteSecret(secrets::SECRET_KEYS[0])
            .unwrap();
        for existingSecrets in [false, true] {
            let destination = Fixture::new();
            operit_store::setDefaultHostSecretStore(destination.secrets.clone());
            assert!(PreferencesEncryption::load_existing().is_err());
            if existingSecrets {
                destination.secrets.writeSecret(secrets::SECRET_KEYS[0], b"old-key").unwrap();
                destination.secrets.writeSecret(secrets::SECRET_KEYS[1], b"stale-oauth").unwrap();
            }
            let archiveSource = Arc::new(BytesSource(bytes.clone()));
            let preview = destination
                .manager()
                .inspectSnapshotSource(archiveSource.clone())
                .unwrap();
            assert_eq!(preview.formatVersion, 1);
            let journal = SyncOperationStore::new(destination.host.clone(), RUNTIME_SYNC_DIR_PATH);
            let old = journal.localDeviceId().await.unwrap();
            destination
                .manager()
                .restoreSnapshotSource(archiveSource).await
                .unwrap();
            assert_eq!(
                destination
                    .secrets
                    .readSecret(secrets::SECRET_KEYS[0])
                    .unwrap(),
                Some(key.clone())
            );
            assert!(destination.secrets.readSecret(secrets::SECRET_KEYS[1]).unwrap().is_none());
            assert_eq!(
                destination
                    .host
                    .readBytes("runtime/data/large.bin")
                    .unwrap(),
                vec![23; 140_000]
            );
            assert_eq!(
                destination.host.readBytes("runtime/data/empty").unwrap(),
                b""
            );
            assert_eq!(journal.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap(), expected);
            let restored =
                PreferencesDataStore::newEncryptedWithStorage(destination.host.clone(), path);
            restored
                .edit(|values| values.set(&stringPreferencesKey("provider_new"), "new-provider")).await
                .unwrap();
            assert_eq!(
                restored
                    .data().await
                    .unwrap()
                    .get(&stringPreferencesKey("provider_new"))
                    .unwrap(),
                &json!("new-provider")
            );
            let author = journal.localDeviceId().await.unwrap();
            assert_ne!(author, old);
            let operations = journal.operationsSince(&SyncClock::empty(), &[], 100).await.unwrap();
            assert!(operations.iter().any(|op| op.originDeviceId == format!("{author}:preferences")));
        }
    }

    /// Rewrites a ZIP payload with a valid CRC but keeps its original SHA-256 manifest.
    fn change_payload(bytes: Vec<u8>, target: &str, replacement: &[u8]) -> Vec<u8> {
        let mut input = ZipArchive::new(Cursor::new(bytes)).unwrap();
        let mut output = ZipWriter::new(Cursor::new(Vec::new()));
        for index in 0..input.len() {
            let mut file = input.by_index(index).unwrap();
            output
                .start_file(file.name(), SimpleFileOptions::default())
                .unwrap();
            if file.name() == target {
                output.write_all(replacement).unwrap();
            } else {
                std::io::copy(&mut file, &mut output).unwrap();
            }
        }
        output.finish().unwrap().into_inner()
    }

    /// Fails before deleting destination files or replacing secrets when hashes disagree.
    #[tokio::test]
    async fn snapshot_corrupt_payload_preserves_destination() {
        let source = Fixture::new();
        source
            .host
            .writeBytes("runtime/data/file", b"original")
            .unwrap();
        let bytes = change_payload(source.export(), "payload/runtime/data/file", b"tampered");
        let destination = Fixture::new();
        let error = destination.restoreError(destination.manager(), Arc::new(BytesSource(bytes))).await;
        assert!(error.contains("integrity check failed"), "{error}");
    }

    /// Rejects destinations without secret storage before replacing any existing files.
    #[tokio::test]
    async fn snapshot_requires_destination_secret_capability() {
        let source = Fixture::new();
        source
            .secrets
            .writeSecret(secrets::SECRET_KEYS[0], &key())
            .unwrap();
        let destination = Fixture::new();
        let manager =
            RawSnapshotBackupManager::new(destination.host.clone(), destination.host.clone(), None);
        let error = destination.restoreError(manager, Arc::new(BytesSource(source.export()))).await;
        assert!(error.contains("does not support"), "{error}");
    }

    /// Records the exporting CoreNode id so a restore can detect a changed identity.
    #[tokio::test]
    async fn snapshot_records_source_node_identity() {
        let source = Fixture::new();
        let nodeId = CoreNodeIdentityStore::new(source.host.clone())
            .initialize().await
            .unwrap()
            .nodeId;
        let manifest = source
            .manager()
            .inspectSnapshotSource(Arc::new(BytesSource(source.export())))
            .unwrap();
        assert_eq!(manifest.sourceNodeId.as_deref(), Some(nodeId.as_str()));
    }

    /// Restore a real archive, restart, then read the same routing and VFS owners used by tools.
    #[tokio::test]
    async fn snapshot_rebind_preserves_destination_identity_and_peer_routes() {
        use operit_store::CoreNodeBindingStore::CoreNodeBindingStore;
        use operit_store::repository::WorkspacePreferenceStore::WorkspacePreferenceStore;
        let source = Fixture::new();
        let origin = CoreNodeIdentityStore::new(source.host.clone()).initialize().await.unwrap().nodeId;
        let bindings = CoreNodeBindingStore::new(source.host.clone()).await.unwrap();
        bindings.create("local-chat", &origin).await.unwrap();
        bindings.create("peer-chat", "core-peer").await.unwrap();
        let workspace = operit_model::Workspace::Workspace::fromSingleFolder(
            "Mount".into(), "Mount".into(), operit_vfs::VfsPath::nodePath(&origin, "/virtual/local/project"), 1);
        WorkspacePreferenceStore::withStorage(source.host.clone()).upsert(workspace.clone()).await.unwrap();
        drop(bindings);
        let target = Fixture::new();
        let local = CoreNodeIdentityStore::new(target.host.clone()).initialize().await.unwrap().nodeId;
        let control = operit_store::NetworkControlStore::NetworkControlStore::new(target.host.clone()).unwrap();
        control.initializeCurrentSpace().await.unwrap();
        let prior = control.currentSpaceOperations().unwrap();
        let routes = CoreNodeBindingStore::new(target.host.clone()).await.unwrap();
        let journal = SyncOperationStore::new(target.host.clone(), RUNTIME_SYNC_DIR_PATH);
        let author = journal.localDeviceId().await.unwrap();
        let mut stale = prior[0].clone();
        stale.createdAt += 1;
        operit_store::NetworkControlStore::NetworkControlStore::projectionStore(target.host.clone()).setTypedEntry(&stale.opId, &stale).await.unwrap();
        assert!(control.currentSpaceOperations().is_err());
        target.manager().restoreWithIdentity(Arc::new(BytesSource(source.export())), true).await.unwrap();
        assert_ne!(journal.localDeviceId().await.unwrap(), author);
        assert_eq!(routes.binding("local-chat").unwrap().nodeId, origin);
        NodeIdentityReplacement::completeSnapshotRebind(target.host.clone()).await.unwrap();
        assert_eq!(journal.currentLocalClock().unwrap().sequenceFor(&origin), 2);
        control.applyBootstrapOperation(&prior[0]).await.unwrap();
        assert_eq!(control.currentSpaceOperations().unwrap(), prior);
        assert_eq!(routes.binding("local-chat").unwrap().nodeId, local);
        assert_eq!(routes.binding("peer-chat").unwrap().nodeId, "core-peer");
        let mount = WorkspacePreferenceStore::withStorage(target.host.clone()).getById(&workspace.id).await.unwrap().unwrap();
        assert_eq!(operit_vfs::VfsPath::localPath(&mount.folders[0].path, Some(&local)), Some("/virtual/local/project"));
    }

    #[tokio::test]
    async fn snapshot_rejects_legacy_format_before_restore() {
        let destination = Fixture::new();
        let path = RuntimeStorageLayout::MODEL_CONFIGS_PREFERENCES_PATH;
        let mut zip = ZipWriter::new(Cursor::new(Vec::new()));
        zip.start_file("manifest.json", SimpleFileOptions::default())
            .unwrap();
        serde_json::to_writer(
            &mut zip,
            &json!({"formatVersion":1,"createdAt":1,"includes":[path]}),
        )
        .unwrap();
        zip.start_file(format!("payload/{path}"), SimpleFileOptions::default())
            .unwrap();
        zip.write_all(br#"{"provider":"legacy"}"#).unwrap();
        let source = Arc::new(BytesSource(zip.finish().unwrap().into_inner()));
        assert!(destination
            .manager()
            .inspectSnapshotSource(source.clone())
            .is_err());
        destination.restoreError(destination.manager(), source).await;
    }
}
