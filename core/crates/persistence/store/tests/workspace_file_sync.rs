use operit_host_api::{HostResult, RuntimeStorageEntry, RuntimeStorageHost};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::RuntimeFileSyncStore::{RuntimeFileSyncStore, RUNTIME_FILE_SYNC_DOMAIN};
use operit_store::SyncOperationStore::{SyncClock, SyncOperation, SyncOperationKnowledge, SyncOperationStore};
use operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore;
use std::path::PathBuf;
use std::sync::atomic::{AtomicUsize, Ordering};
use std::sync::Arc;

const SYNC: &str = "runtime/sync";
struct Node {
    root: std::path::PathBuf,
    host: Arc<NativeRuntimeStorageHost>,
}
impl Node {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("operit-ws-sync-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("workspaces")).unwrap();
        let host = Arc::new(NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        Self { root, host }
    }
    fn workspace(&self) -> WorkspaceFileSyncStore {
        WorkspaceFileSyncStore::new(self.host.clone(), SYNC)
    }
    fn log(&self) -> SyncOperationStore {
        SyncOperationStore::new(self.host.clone(), SYNC)
    }
    async fn ops(&self) -> Vec<SyncOperation> {
        self.log()
            .operationsSince(
                &SyncClock::empty(),
                &[RUNTIME_FILE_SYNC_DOMAIN.into()],
                1000,
            ).await
            .unwrap()
    }
    async fn send(&self, to: &Node) {
        let clock = to.log().localClock().await.unwrap();
        let ops = self
            .log()
            .operationsSince(&clock, &[RUNTIME_FILE_SYNC_DOMAIN.into()], 1000).await
            .unwrap();
        for op in ops {
            self.deliver(to, &op).await;
        }
    }
    async fn deliver(&self, to: &Node, op: &SyncOperation) {
        // Existing replication cases model directories already opened on this device.
        if WorkspaceFileSyncStore::owns(op) {
            to.workspace().inventory().await.subscribe(&[operit_store::WorkspaceFileSyncStore::managedDirectory(&op.entityId).unwrap()]).unwrap();
        }
        if let Some(reference) = RuntimeFileSyncStore::requiredBlob(op).unwrap() {
            let source = RuntimeFileSyncStore::new(self.host.clone(), SYNC);
            RuntimeFileSyncStore::new(to.host.clone(), SYNC)
                .writeBlob(&reference, source.readBlob(&reference).await.unwrap()).await
                .unwrap();
        }
        if WorkspaceFileSyncStore::owns(op) {
            to.workspace().inventory().await.applyOperation(op, false).await.unwrap();
        } else {
            if to.log().shouldApplyOperation(op).await.unwrap() {
                RuntimeFileSyncStore::applySyncedOperation(
                    to.host.clone(), SYNC, &op.entityId, &op.operation, op.payload.clone(),
                ).await.unwrap();
                to.log().recordAppliedOperation(op).await.unwrap();
            }
            to.log().appendOperation(op).await.unwrap();
        }
    }
    fn write(&self, path: &str, bytes: &[u8]) {
        self.host.writeBytes(path, bytes).unwrap();
    }
}
impl Drop for Node {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// Opening a chat activates only downloads below the threshold, through durable
/// subscriptions and the normal deferred-blob/materialization path.
#[tokio::test]
async fn opening_chat_downloads_respects_activation_threshold_and_persists_subscriptions() {
    use operit_util::RuntimeStorageLayout::CHAT_FILE_SYNC_AUTO_ACTIVATION_BYTES;

    let threshold = CHAT_FILE_SYNC_AUTO_ACTIVATION_BYTES as usize;
    for size in [0, threshold - 1, threshold, threshold + 1] {
        let source = Node::new();
        let target = Node::new();
        let roots = vec!["workspaces/project".to_string()];
        let path = "workspaces/project/report.bin";
        // Opening before metadata arrives must not pre-approve unknown files.
        assert!(!target.workspace().inventory().await.prepareDownload(&roots).await.unwrap().requiresActivation);
        assert!(target.workspace().subscribedRoots().unwrap().is_empty());
        let content = vec![42; size];
        source.write(path, &content);
        source.write("runtime/data/chat_outputs/unopened/note.txt", b"unopened");
        source.workspace().inventory().await.scan().await.unwrap();
        for operation in source.ops().await {
            target.workspace().inventory().await.applyOperation(&operation, false).await.unwrap();
        }
        // Estimates remain read-only, including for tiny or empty downloads.
        let summary = target.workspace().downloadSummary(&roots).await.unwrap();
        assert!(summary.requiresActivation);
        assert_eq!(summary.downloadBytes, size as u64);
        assert!(target.workspace().subscribedRoots().unwrap().is_empty());
        assert!(target.workspace().deferredBlobs().await.unwrap().is_empty());
        let before = target.log().synchronizationSummary(Ok(Default::default())).await.unwrap();
        let summary = target.workspace().inventory().await.prepareDownload(&roots).await.unwrap();
        assert_eq!(summary.downloadBytes, size as u64);
        assert_eq!(summary.requiresActivation, size >= threshold);
        if size >= threshold {
            assert!(target.workspace().subscribedRoots().unwrap().is_empty());
            assert!(target.workspace().deferredBlobs().await.unwrap().is_empty());
            assert_eq!(before, target.log().synchronizationSummary(Ok(Default::default())).await.unwrap());
            assert!(!target.host.exists(path).unwrap());
            // Larger downloads still proceed after explicit confirmation.
            target.workspace().inventory().await.subscribe(&roots).unwrap();
        }
        assert_ne!(before, target.log().synchronizationSummary(Ok(Default::default())).await.unwrap());
        let enabled: std::collections::BTreeSet<String> = serde_json::from_slice(
            &target.host.readBytes("runtime/sync/workspace_subscriptions.json").unwrap()).unwrap();
        assert_eq!(enabled, roots.iter().cloned().collect());
        assert_eq!(target.workspace().subscribedRoots().unwrap(), enabled);
        assert!(!target.workspace().inventory().await.prepareDownload(&roots).await.unwrap().requiresActivation);
        let revision = target.workspace().materializedFilesRevisionFlow();
        assert_eq!(revision.value(), 0);
        let references = target.workspace().deferredBlobs().await.unwrap();
        assert_eq!(references.len(), 1);
        for reference in references {
            let bytes = RuntimeFileSyncStore::new(source.host.clone(), SYNC).readBlob(&reference).await.unwrap();
            RuntimeFileSyncStore::new(target.host.clone(), SYNC).writeBlob(&reference, bytes).await.unwrap();
        }
        target.workspace().inventory().await.scan().await.unwrap();
        assert_eq!(target.host.readBytes(path).unwrap(), content);
        assert_eq!(target.workspace().pendingFileCount(&roots).unwrap(), 0);
        assert_eq!(revision.value(), 1);
        assert!(!target.host.exists("runtime/data/chat_outputs/unopened/note.txt").unwrap());
    }
}

/// Activation uses the chat's combined missing bytes, deduplicated by blob hash,
/// rather than applying the threshold to each individual file or directory.
#[tokio::test]
async fn opening_chat_downloads_aggregates_roots_and_deduplicates_blobs() {
    use operit_util::RuntimeStorageLayout::CHAT_FILE_SYNC_AUTO_ACTIVATION_BYTES;

    let half = CHAT_FILE_SYNC_AUTO_ACTIVATION_BYTES as usize / 2;
    for duplicate in [false, true] {
        let source = Node::new();
        let target = Node::new();
        let roots = vec!["workspaces/project".to_string(), "runtime/data/chat_outputs/chat".to_string()];
        source.write("workspaces/project/a.bin", &vec![1; half]);
        source.write("runtime/data/chat_outputs/chat/b.bin", &vec![if duplicate { 1 } else { 2 }; half]);
        source.workspace().inventory().await.scan().await.unwrap();
        for operation in source.ops().await {
            target.workspace().inventory().await.applyOperation(&operation, false).await.unwrap();
        }
        let summary = target.workspace().inventory().await.prepareDownload(&roots).await.unwrap();
        assert_eq!(summary.fileCount, 2);
        assert_eq!(summary.downloadBytes, if duplicate { half as u64 } else { CHAT_FILE_SYNC_AUTO_ACTIVATION_BYTES });
        assert_eq!(summary.requiresActivation, !duplicate);
        assert_eq!(target.workspace().subscribedRoots().unwrap(),
            if duplicate { roots.into_iter().collect() } else { Default::default() });
    }
}

/// Extracted database trees are ordinary files through capture, delivery and later edits.
#[tokio::test]
async fn copied_database_trees_sync_without_policy_or_repeated_inventory_changes() {
    let a = Node::new();
    let b = Node::new();
    let mut copied_files = Vec::new();
    for root in [
        "workspaces/project",
        "runtime/data/chat_outputs/chat",
        "runtime/data/chat_attachments/chat",
    ] {
        let database = format!("{root}/identities/old/runtime/plugin_data/space/demo/records.sqlite");
        let marker = format!("{database}.operit-storage.json");
        let metadata = br#"{"path":"runtime/plugin_data/space/demo/records.sqlite","owner":"demo","kind":"sqlite","sync":true}"#;
        for (path, bytes) in [
            (database, b"copied database".as_slice()),
            (marker, metadata.as_slice()),
            (format!("{root}/broken.sqlite"), b"another copied file".as_slice()),
            (format!("{root}/broken.sqlite.operit-storage.json"), b"invalid copied metadata".as_slice()),
        ] {
            a.write(&path, bytes);
            copied_files.push((path, bytes.to_vec()));
        }
        assert!(!a.host.exists(&format!("{root}/.operit/sync.json")).unwrap());
    }
    a.write("workspaces/healthy/note.txt", b"independent user file");
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), copied_files.len() + 1);
    a.send(&b).await;
    for (path, bytes) in &copied_files {
        assert_eq!(b.host.readBytes(path).unwrap(), *bytes, "{path}");
    }
    assert_eq!(b.host.readBytes("workspaces/healthy/note.txt").unwrap(), b"independent user file");
    for node in [&a, &b] {
        let history = node.ops().await;
        let versions = node.log().shouldApplyOperations(&history).await.unwrap();
        for _ in 0..5 {
            // Each call creates a fresh store, including reloading its durable inventory.
            assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 0);
        }
        assert_eq!(node.ops().await, history);
        assert_eq!(node.log().shouldApplyOperations(&history).await.unwrap(), versions);
    }

    let path = &copied_files[0].0;
    b.workspace().inventory().await.trackPaths(&[path], || {
        b.host.writeBytes(path, b"edited copy").map_err(|error| error.to_string())
    }).await.unwrap();
    b.workspace().inventory().await.scan().await.unwrap();
    b.send(&a).await;
    assert_eq!(a.host.readBytes(path).unwrap(), b"edited copy");
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 0);
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 0);

    let output = "runtime/data/chat_outputs/chat/identities";
    a.workspace().inventory().await.trackPaths(&[output], || {
        a.host.delete(output, true).map_err(|error| error.to_string())
    }).await.unwrap();
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    for suffix in ["records.sqlite", "records.sqlite.operit-storage.json"] {
        let path = format!("{output}/old/runtime/plugin_data/space/demo/{suffix}");
        assert!(!a.host.exists(&path).unwrap());
        assert!(!b.host.exists(&path).unwrap());
    }
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 0);
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 0);
}

#[tokio::test]
async fn bidirectional_binary_empty_and_no_echo() {
    let a = Node::new();
    let b = Node::new();
    a.write("workspaces/project/中文.txt", b"hello");
    a.write("workspaces/project/image.bin", &[0, 255, 17, 32]);
    a.write("workspaces/project/empty.txt", b"");
    a.host.setModifiedAt("workspaces/project/image.bin", 1_800_000_000_123_456).unwrap();
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 3);
    a.send(&b).await;
    assert_eq!(a.host.modifiedAt("workspaces/project/image.bin").unwrap(), b.host.modifiedAt("workspaces/project/image.bin").unwrap());
    assert_eq!(
        b.host.readBytes("workspaces/project/image.bin").unwrap(),
        [0, 255, 17, 32]
    );
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 0);
    assert_eq!(b.ops().await.len(), 3);
    tokio::time::sleep(std::time::Duration::from_millis(2)).await;
    b.write("workspaces/project/中文.txt", b"phones");
    b.workspace().inventory().await.scan().await.unwrap();
    b.send(&a).await;
    assert_eq!(
        a.host.readBytes("workspaces/project/中文.txt").unwrap(),
        b"phones"
    );
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 0);
    assert_eq!(a.ops().await.len(), 4);
}

#[tokio::test]
async fn offline_rename_recursive_delete_and_restart_inventory() {
    let a = Node::new();
    let b = Node::new();
    a.write("workspaces/project/sub/a.txt", b"one");
    a.write("workspaces/project/sub/b.txt", b"two");
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    // No service instance survives these external edits.
    std::fs::rename(
        a.root.join("workspaces/project/sub/a.txt"),
        a.root.join("workspaces/project/renamed.txt"),
    )
    .unwrap();
    std::fs::remove_dir_all(a.root.join("workspaces/project/sub")).unwrap();
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 3);
    a.send(&b).await;
    assert_eq!(
        b.host.readBytes("workspaces/project/renamed.txt").unwrap(),
        b"one"
    );
    assert!(!b.host.exists("workspaces/project/sub/a.txt").unwrap());
    assert!(!b.host.exists("workspaces/project/sub/b.txt").unwrap());
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 0);
}

#[tokio::test]
async fn simultaneous_changes_converge_and_external_mount_is_excluded() {
    let a = Node::new();
    let b = Node::new();
    a.write("runtime/local.txt", b"not shared");
    a.write("workspaces/project/main.txt", b"desktop");
    b.write("workspaces/project/main.txt", b"phone");
    a.workspace().inventory().await.scan().await.unwrap();
    b.workspace().inventory().await.scan().await.unwrap();
    let a_op = a.ops().await.pop().unwrap();
    let b_op = b.ops().await.pop().unwrap();
    a.deliver(&b, &a_op).await;
    b.deliver(&a, &b_op).await;
    assert_eq!(
        a.host.readBytes("workspaces/project/main.txt").unwrap(),
        b.host.readBytes("workspaces/project/main.txt").unwrap()
    );
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 0);
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 0);
    assert!(!b.host.exists("runtime/local.txt").unwrap());
    assert_eq!(a.ops().await.len(), 2);
}

#[cfg(unix)]
#[tokio::test]
async fn links_are_not_uploaded_and_remote_writes_cannot_follow_links() {
    use std::os::unix::fs::symlink;
    let a = Node::new();
    let b = Node::new();
    let outside = a.root.join("outside");
    std::fs::create_dir_all(&outside).unwrap();
    std::fs::write(outside.join("secret.txt"), b"private").unwrap();
    std::fs::create_dir_all(a.root.join("workspaces/project")).unwrap();
    symlink(&outside, a.root.join("workspaces/project/mount")).unwrap();
    symlink(
        a.root.join("workspaces/project"),
        a.root.join("workspaces/project/loop"),
    )
    .unwrap();
    symlink(
        outside.join("secret.txt"),
        a.root.join("workspaces/project/file-link"),
    )
    .unwrap();
    symlink(
        outside.join("missing"),
        a.root.join("workspaces/project/broken"),
    )
    .unwrap();
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 0);
    assert!(a.ops().await.is_empty());
    b.write("workspaces/project/broken", b"must not escape");
    b.workspace().inventory().await.scan().await.unwrap();
    let op = b.ops().await.pop().unwrap();
    let reference = RuntimeFileSyncStore::requiredBlob(&op).unwrap().unwrap();
    RuntimeFileSyncStore::new(a.host.clone(), SYNC)
        .writeBlob(&reference, b"must not escape".to_vec()).await
        .unwrap();
    a.workspace().inventory().await.subscribe(&["workspaces/project".into()]).unwrap();
    assert!(a.workspace().inventory().await.applyOperation(&op, false).await.is_err());
    assert!(!outside.join("missing").exists());
    assert_eq!(
        std::fs::read(outside.join("secret.txt")).unwrap(),
        b"private"
    );
}

#[tokio::test]
async fn invalid_paths_are_rejected() {
    let a = Node::new();
    for path in [
        "workspaces/../outside",
        "workspaces/x/../../secret",
        "/virtual/macos/file",
        "workspaces/x\\outside",
        "workspaces/x//file",
    ] {
        assert!(
            a.workspace()
                .inventory().await.apply(path, "delete", serde_json::Value::Null).await
                .is_err(),
            "{path}"
        );
    }
}

#[tokio::test]
async fn space_join_reexports_existing_local_files_without_deleting_them() {
    let a = Node::new();
    let b = Node::new();
    a.write("workspaces/phone/notes.txt", b"keep me");
    a.workspace().inventory().await.scan().await.unwrap();
    a.log().markLocalOperationsUnexportable().await.unwrap();
    assert!(a.ops().await.is_empty());
    a.workspace().inventory().await.prepareSpaceJoin().await.unwrap();
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    assert_eq!(
        b.host.readBytes("workspaces/phone/notes.txt").unwrap(),
        b"keep me"
    );
}

#[tokio::test]
async fn missing_root_does_not_publish_mass_deletions() {
    let a = Node::new();
    a.write("workspaces/project/keep.txt", b"keep me");
    a.workspace().inventory().await.scan().await.unwrap();
    std::fs::rename(a.root.join("workspaces"), a.root.join("unavailable")).unwrap();
    assert!(a.workspace().inventory().await.scan().await.is_err());
    assert_eq!(a.ops().await.len(), 1);
}

#[tokio::test]
async fn direct_workspace_repository_writes_do_not_echo_or_duplicate() {
    let a = Node::new();
    let b = Node::new();
    let files = RuntimeFileSyncStore::new(a.host.clone(), SYNC);
    files
        .writeBytes("workspaces/project/direct.txt", b"one").await
        .unwrap();
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 1);
    a.send(&b).await;
    files
        .appendBytes("workspaces/project/direct.txt", b" two").await
        .unwrap();
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    assert_eq!(
        b.host.readBytes("workspaces/project/direct.txt").unwrap(),
        b"one two"
    );
    files.delete("workspaces/project/direct.txt").await.unwrap();
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    assert!(!b.host.exists("workspaces/project/direct.txt").unwrap());
    // operationsSince compacts superseded states of the same entity.
    assert_eq!(a.ops().await.len(), 1);
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 0);
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 0);
}

#[tokio::test]
async fn application_batch_does_not_skip_other_domains_before_a_workspace_operation() {
    use operit_store::SyncOperationStore::{NewSyncOperation, SyncOperationSemantics};
    let a = Node::new();
    let b = Node::new();
    let preferences = a
        .log()
        .appendLocalOperation(
            &a.log().localDeviceId().await.unwrap(),
            NewSyncOperation {
                domain: "preferences".into(),
                entityType: "test".into(),
                entityId: "preferences-before-workspace".into(),
                operation: "set".into(),
                semantics: SyncOperationSemantics::EntityState,
                payload: serde_json::Value::Null,
            },
        ).await
        .unwrap();
    a.write("workspaces/project/one.txt", b"one");
    a.workspace().inventory().await.scan().await.unwrap();
    let file = a.ops().await.pop().unwrap();
    let reference = RuntimeFileSyncStore::requiredBlob(&file).unwrap().unwrap();
    RuntimeFileSyncStore::new(b.host.clone(), SYNC)
        .writeBlob(&reference, b"one".to_vec()).await
        .unwrap();
    b.workspace().inventory().await.materializeOperation(&file, false).await.unwrap();
    assert_eq!(
        b.log()
            .localClock().await
            .unwrap()
            .sequenceFor(&file.originDeviceId),
        0
    );
    b.log().appendOperations(&[preferences, file]).await.unwrap();
    let operations = b
        .log()
        .operationsSince(&SyncClock::empty(), &[], 100).await
        .unwrap();
    assert_eq!(operations.len(), 2);
}

#[tokio::test]
async fn file_to_directory_and_back_replicate_in_order() {
    let a = Node::new();
    let b = Node::new();
    a.write("workspaces/project/item", b"file");
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    a.host.delete("workspaces/project/item", false).unwrap();
    a.write("workspaces/project/item/child", b"child");
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    assert_eq!(
        b.host.readBytes("workspaces/project/item/child").unwrap(),
        b"child"
    );
    a.host.delete("workspaces/project/item", true).unwrap();
    a.write("workspaces/project/item", b"file again");
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    assert_eq!(
        b.host.readBytes("workspaces/project/item").unwrap(),
        b"file again"
    );
}

/// Counts workspace file reads so tests can assert what a scan actually read.
struct CountingHost {
    inner: Arc<NativeRuntimeStorageHost>,
    workspaceReads: AtomicUsize,
    subscriptionReads: AtomicUsize,
    subscriptionChecks: AtomicUsize,
    policyChecks: AtomicUsize,
    ignoreChecks: AtomicUsize,
    inventoryWrites: AtomicUsize,
    failInventoryAt: AtomicUsize,
    failFlush: std::sync::atomic::AtomicBool,
    batchFlushes: AtomicUsize,
    directoryListings: std::sync::Mutex<Vec<String>>,
    removeBeforeMetadata: std::sync::Mutex<Option<String>>,
    deniedReads: std::sync::Mutex<std::collections::BTreeSet<String>>,
    deniedReadAttempts: AtomicUsize,
    deniedExists: std::sync::Mutex<std::collections::BTreeSet<String>>,
    deniedListings: std::sync::Mutex<std::collections::BTreeSet<String>>,
}

impl RuntimeStorageHost for CountingHost {
    fn openTransactionDatabase(&self, path: &str) -> HostResult<Box<dyn operit_host_api::RuntimeSqliteConnection>> {
        self.inner.openTransactionDatabase(path)
    }

    fn runtimeRootDir(&self) -> Option<PathBuf> {
        self.inner.runtimeRootDir()
    }
    fn workspaceRootDir(&self) -> Option<PathBuf> {
        self.inner.workspaceRootDir()
    }
    fn readBytes(&self, path: &str) -> HostResult<Vec<u8>> {
        if path == "runtime/sync/workspace_subscriptions.json" {
            self.subscriptionReads.fetch_add(1, Ordering::SeqCst);
        }
        if path.starts_with("workspaces/") {
            self.workspaceReads.fetch_add(1, Ordering::SeqCst);
        }
        self.inner.readBytes(path)
    }
    fn readBytesRange(&self, path: &str, offset: u64, length: usize) -> HostResult<Vec<u8>> {
        if self.deniedReads.lock().unwrap().contains(path) {
            self.deniedReadAttempts.fetch_add(1, Ordering::SeqCst);
            return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into());
        }
        if path.starts_with("workspaces/") && offset == 0 { self.workspaceReads.fetch_add(1, Ordering::SeqCst); }
        self.inner.readBytesRange(path, offset, length)
    }
    fn writeBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        self.inner.writeBytes(path, content)
    }
    /// Reads metadata without counting a content read.
    fn modifiedAt(&self, path: &str) -> HostResult<i64> {
        let mut pending = self.removeBeforeMetadata.lock().unwrap();
        if pending.as_deref() == Some(path) {
            pending.take();
            self.inner.delete(path, false)?;
        }
        self.inner.modifiedAt(path)
    }
    /// Preserves source metadata.
    fn setModifiedAt(&self, path: &str, time: i64) -> HostResult<()> { self.inner.setModifiedAt(path, time) }
    fn writeBytesAtomically(&self, path: &str, content: &[u8]) -> HostResult<()> {
        if path.ends_with("/workspace_inventory.json") {
            let write = self.inventoryWrites.fetch_add(1, Ordering::SeqCst) + 1;
            if write == self.failInventoryAt.load(Ordering::SeqCst) {
                return Err(operit_host_api::HostError::new("injected inventory checkpoint failure"));
            }
        }
        self.inner.writeBytesAtomically(path, content)
    }
    fn appendBytes(&self, path: &str, content: &[u8]) -> HostResult<()> {
        self.inner.appendBytes(path, content)
    }
    fn flushFile(&self, path: &str) -> HostResult<()> {
        self.inner.flushFile(path)
    }
    fn flushFiles(&self, paths: &[&str]) -> HostResult<()> {
        self.batchFlushes.fetch_add(1, Ordering::SeqCst);
        if self.failFlush.load(Ordering::SeqCst) {
            return Err(operit_host_api::HostError::new("injected file flush failure"));
        }
        self.inner.flushFiles(paths)
    }
    fn delete(&self, path: &str, recursive: bool) -> HostResult<()> {
        self.inner.delete(path, recursive)
    }
    fn exists(&self, path: &str) -> HostResult<bool> {
        if path == "runtime/sync/workspace_subscriptions.json" {
            self.subscriptionChecks.fetch_add(1, Ordering::SeqCst);
        }
        if path.ends_with("/.operit/sync.json") { self.policyChecks.fetch_add(1, Ordering::SeqCst); }
        if path.ends_with("/.gitignore") { self.ignoreChecks.fetch_add(1, Ordering::SeqCst); }
        if self.deniedExists.lock().unwrap().contains(path) {
            return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into());
        }
        self.inner.exists(path)
    }
    fn list(&self, prefix: &str) -> HostResult<Vec<RuntimeStorageEntry>> {
        if self.deniedListings.lock().unwrap().contains(prefix) {
            return Err(std::io::Error::from(std::io::ErrorKind::PermissionDenied).into());
        }
        self.directoryListings.lock().unwrap().push(prefix.to_string());
        self.inner.list(prefix)
    }
}

struct CountedNode {
    host: Arc<CountingHost>,
    _node: Node,
    // Keep the journal open as the runtime does, so scanner read counts do not
    // include the compatibility migration/GC performed when a journal reopens.
    _journal: SyncOperationStore,
}

impl CountedNode {
    /// Reuses the native node fixture while instrumenting only workspace content reads.
    fn new() -> Self {
        let node = Node::new();
        let host = Arc::new(CountingHost { inner: node.host.clone(), workspaceReads: AtomicUsize::new(0), subscriptionReads: AtomicUsize::new(0), subscriptionChecks: AtomicUsize::new(0), policyChecks: AtomicUsize::new(0), ignoreChecks: AtomicUsize::new(0), inventoryWrites: AtomicUsize::new(0), failInventoryAt: AtomicUsize::new(0), failFlush: Default::default(), batchFlushes: AtomicUsize::new(0), directoryListings: Default::default(), removeBeforeMetadata: Default::default(), deniedReads: Default::default(), deniedReadAttempts: AtomicUsize::new(0), deniedExists: Default::default(), deniedListings: Default::default() });
        let journal = SyncOperationStore::new(host.clone(), SYNC);
        Self { host, _node: node, _journal: journal }
    }
    fn workspace(&self) -> WorkspaceFileSyncStore {
        WorkspaceFileSyncStore::new(self.host.clone(), SYNC)
    }
    fn reads(&self) -> usize {
        self.host.workspaceReads.load(Ordering::SeqCst)
    }

}

/// Deferred refresh reads consent once per batch and observes new consent on the next batch.
#[tokio::test]
async fn deferred_materialization_reuses_subscriptions_only_within_each_batch() {
    let source = Node::new();
    source.write("workspaces/project/report.txt", b"report");
    source.workspace().inventory().await.scan().await.unwrap();
    let operation = source.ops().await.pop().unwrap();
    let reference = RuntimeFileSyncStore::requiredBlob(&operation).unwrap().unwrap();
    let target = CountedNode::new();
    RuntimeFileSyncStore::new(target.host.clone(), SYNC).writeBlob(&reference, b"report".to_vec()).await.unwrap();
    let mut deferred = serde_json::Map::new();
    for index in 0..3900 {
        deferred.insert(format!("workspaces/unopened/{index}.txt"), operation.payload.clone());
    }
    for path in ["workspaces/project/report.txt", "workspaces/later/report.txt"] {
        deferred.insert(path.into(), operation.payload.clone());
    }
    for index in 0..8 {
        deferred.insert(format!("workspaces/project/absent/{index}.txt"), serde_json::Value::Null);
    }
    let state = serde_json::json!({"files": {}, "deferred": deferred, "pending": null});
    target.host.writeBytes("runtime/sync/workspace_inventory.json", &serde_json::to_vec(&state).unwrap()).unwrap();
    target.workspace().inventory().await.subscribe(&["workspaces/project".into()]).unwrap();

    for (batch, roots) in [vec!["workspaces/project".into()], vec!["workspaces/later".into()]].into_iter().enumerate() {
        if batch == 1 { target.workspace().inventory().await.subscribe(&roots).unwrap(); }
        let reads = target.host.subscriptionReads.load(Ordering::SeqCst);
        let checks = target.host.subscriptionChecks.load(Ordering::SeqCst);
        target.host.directoryListings.lock().unwrap().clear();
        let checkpoints = target.host.inventoryWrites.load(Ordering::SeqCst);
        target.workspace().inventory().await.materializeDeferred().await.unwrap();
        assert_eq!(target.host.inventoryWrites.load(Ordering::SeqCst) - checkpoints, if batch == 0 { 3 } else { 2 });
        assert_eq!(target.workspace().pendingFileCount(&roots).unwrap(), 0);
        assert_eq!(target.host.subscriptionReads.load(Ordering::SeqCst) - reads, 1);
        assert_eq!(target.host.subscriptionChecks.load(Ordering::SeqCst) - checks, 1);
        assert_eq!(target.host.readBytes(&format!("{}/report.txt", roots[0])).unwrap(), b"report");
        assert_eq!(target.workspace().pendingFileCount(&["workspaces/unopened".into()]).unwrap(), 3900);
        assert!(!target.host.exists("workspaces/unopened").unwrap());
        assert!(!target.host.directoryListings.lock().unwrap().iter().any(|path| path.starts_with("workspaces/unopened")));
        assert_eq!(target.workspace().downloadPending("workspaces/later/report.txt").unwrap(), batch == 0);
    }
}

/// Inaccessible files and trees retain their observations while readable siblings keep syncing.
#[tokio::test]
async fn permission_denials_skip_sources_without_publishing_deletions() {
    for denied_operation in ["read", "list", "exists"] {
        let node = CountedNode::new();
        let path = "workspaces/project/private/file.txt";
        node.host.writeBytes(path, b"original").unwrap();
        node.workspace().inventory().await.scan().await.unwrap();
        let before = node._node.ops().await.len();
        match denied_operation {
            "read" => {
                node.host.writeBytes(path, b"changed and inaccessible").unwrap();
                node.host.deniedReads.lock().unwrap().insert(path.into());
            }
            "list" => { node.host.deniedListings.lock().unwrap().insert("workspaces/project/private".into()); }
            "exists" => {
                node.host.delete(path, false).unwrap();
                node.host.deniedExists.lock().unwrap().insert(path.into());
            }
            _ => unreachable!(),
        }
        node.host.writeBytes("workspaces/project/public.txt", b"readable").unwrap();
        node.workspace().inventory().await.scan().await.unwrap();
        let operations = node._node.ops().await;
        assert_eq!(operations.len(), before + 1);
        assert!(!operations.iter().any(|operation| operation.operation == "delete"));
        let inventory: serde_json::Value = serde_json::from_slice(&node.host.readBytes("runtime/sync/workspace_inventory.json").unwrap()).unwrap();
        assert!(inventory["files"].get(path).is_some());
    }
}

/// Repeated access failures retain local intent and retry without flooding warning logs.
#[tokio::test]
async fn repeated_permission_denial_warnings_are_bounded_without_skipping_retries() {
    use operit_util::AppLogger::AppLogger;
    let node = CountedNode::new();
    let root = format!("workspaces/denied-{}", uuid::Uuid::new_v4());
    let paths: Vec<String> = (0..17).map(|index| format!("{root}/{index}.txt")).collect();
    for path in &paths { node.host.writeBytes(path, b"old").unwrap(); }
    node.workspace().inventory().await.scan().await.unwrap();
    let original = node._node.ops().await;
    let before = original.len();
    node.workspace().inventory().await.trackPaths(&paths, || {
        for path in &paths { node.host.writeBytes(path, b"new content").map_err(|e| e.to_string())?; }
        Ok(())
    }).await.unwrap();
    node.host.deniedReads.lock().unwrap().extend(paths.iter().cloned());
    for _ in 0..3 {
        // New store handles share the same host/root diagnostic history.
        node.workspace().inventory().await.scan().await.unwrap();
    }
    assert_eq!(node.host.deniedReadAttempts.load(Ordering::SeqCst), paths.len() * 3);
    let warnings = || AppLogger::entries().into_iter().filter(|entry| {
        entry.tag == "WorkspaceFileSyncStore" && entry.message.contains(&root)
            && entry.message.starts_with("Skipping inaccessible workspace path ")
    }).count();
    assert_eq!(warnings(), paths.len(), "one warning per unavailable path inside the interval");
    let retained = node._node.ops().await;
    assert_eq!(retained.len(), before, "an access failure is not a deletion");
    let files = RuntimeFileSyncStore::new(node._node.host.clone(), SYNC);
    for path in &paths {
        let operation = retained.iter().find(|operation| &operation.entityId == path).unwrap();
        assert_eq!(operation.operation, "upsert");
        let original_operation = original.iter().find(|operation| &operation.entityId == path).unwrap();
        assert_eq!(operation.sequence, original_operation.sequence);
        assert_eq!(RuntimeFileSyncStore::requiredBlob(operation).unwrap(), RuntimeFileSyncStore::requiredBlob(original_operation).unwrap());
    }
    assert!(node.host.exists("runtime/sync/workspace_dirty.json").unwrap());

    let new_path = format!("{root}/newly-denied.txt");
    node.workspace().inventory().await.trackPaths(&[&new_path], || {
        node.host.writeBytes(&new_path, b"new file").map_err(|e| e.to_string())
    }).await.unwrap();
    node.host.deniedReads.lock().unwrap().insert(new_path.clone());
    node.workspace().inventory().await.scan().await.unwrap();
    assert_eq!(warnings(), paths.len() + 1, "a new inaccessible path is still reported");

    node.host.deniedReads.lock().unwrap().clear();
    node.workspace().inventory().await.scan().await.unwrap();
    assert!(!node.host.exists("runtime/sync/workspace_dirty.json").unwrap());
    let operations = node._node.ops().await;
    assert_eq!(operations.len(), before + 1);
    assert!(!operations.iter().any(|operation| operation.operation == "delete"));
    for path in paths.iter().chain(std::iter::once(&new_path)) {
        let operation = operations.iter().find(|operation| &operation.entityId == path).unwrap();
        let reference = RuntimeFileSyncStore::requiredBlob(operation).unwrap().unwrap();
        let expected: &[u8] = if path == &new_path { b"new file" } else { b"new content" };
        assert_eq!(files.readBlob(&reference).await.unwrap(), expected);
    }
}

/// A tracked write commits local bytes and intent without traversing unrelated trees.
#[tokio::test]
async fn tracked_writes_leave_discovery_to_the_scanner() {
    let node = CountedNode::new();
    node.host.writeBytes("workspaces/unrelated/file.txt", b"old").unwrap();
    node.workspace().inventory().await.scan().await.unwrap();
    node.host.directoryListings.lock().unwrap().clear();
    let inventory_writes = node.host.inventoryWrites.load(Ordering::SeqCst);
    let reads = node.reads();
    RuntimeFileSyncStore::new(node.host.clone(), SYNC)
        .writeBytes("workspaces/project/file.txt", b"new").await.unwrap();
    assert!(node.host.directoryListings.lock().unwrap().is_empty());
    assert_eq!(node.host.inventoryWrites.load(Ordering::SeqCst), inventory_writes);
    assert_eq!(node.reads(), reads);
    assert_eq!(node.host.readBytes("workspaces/project/file.txt").unwrap(), b"new");
    assert!(node.host.exists("runtime/sync/workspace_dirty.json").unwrap());
    assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 1);
    assert!(!node.host.exists("runtime/sync/workspace_dirty.json").unwrap());
}

/// An invalid policy retains local intent until a later scan can safely publish it.
#[tokio::test]
async fn failed_discovery_preserves_intent_across_store_recreation() {
    let node = Node::new();
    let path = "workspaces/project/file.txt";
    let policy = "workspaces/project/.operit/sync.json";
    node.write(policy, b"invalid JSON");
    node.workspace().inventory().await.trackPaths(&[path], || node.host.writeBytes(path, b"local").map_err(|e| e.to_string())).await.unwrap();
    node.workspace().inventory().await.scan().await.unwrap();
    assert!(node.host.exists("runtime/sync/workspace_dirty.json").unwrap());
    node.host.delete(policy, false).unwrap();
    let restarted = Arc::new(NativeRuntimeStorageHost::new(node.root.join("runtime"), node.root.join("workspaces")));
    WorkspaceFileSyncStore::new(restarted.clone(), SYNC).inventory().await.scan().await.unwrap();
    assert!(!restarted.exists("runtime/sync/workspace_dirty.json").unwrap());
    assert!(node.ops().await.iter().any(|operation| operation.entityId == path && operation.operation == "upsert"));
}

#[tokio::test]
async fn size_unchanged_scans_reuse_references_without_reading() {
    let node = CountedNode::new();
    node.host
        .writeBytes("workspaces/project/file.txt", b"content")
        .unwrap();
    assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 1); // initial inventory round
    let baseline = node.reads();
    assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 0);
    assert_eq!(node.reads(), baseline); // steady state: no reads, no hashing
}

#[tokio::test]
async fn size_change_triggers_exactly_one_read() {
    let node = CountedNode::new();
    node.host
        .writeBytes("workspaces/project/file.txt", b"v1")
        .unwrap();
    node.workspace().inventory().await.scan().await.unwrap();
    let time = node.host.modifiedAt("workspaces/project/file.txt").unwrap();
    node.host
        .writeBytes("workspaces/project/file.txt", b"version two")
        .unwrap();
    node.host.setModifiedAt("workspaces/project/file.txt", time).unwrap();
    let baseline = node.reads();
    assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 1);
    assert_eq!(node.reads() - baseline, 1);
}

/// Same-size external edits are detected on the next metadata scan.
#[tokio::test]
async fn same_size_external_edit_is_published_once() {
    let node = CountedNode::new();
    let path = "workspaces/project/file.txt";
    node.host.writeBytes(path, b"hello").unwrap();
    node.workspace().inventory().await.scan().await.unwrap();
    let time = node.host.modifiedAt(path).unwrap();
    node.host.writeBytes(path, b"world").unwrap();
    node.host.setModifiedAt(path, time + 10).unwrap();
    let reads = node.reads();
    assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 1);
    assert_eq!(node.reads() - reads, 1);
    assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 0);
}

/// Retaining both metadata fields declares equality under the file contract.
#[tokio::test]
async fn equal_time_and_size_do_not_read_or_hash_contents() {
    let node = CountedNode::new();
    let path = "workspaces/project/file.txt";
    node.host.writeBytes(path, b"hello").unwrap();
    node.workspace().inventory().await.scan().await.unwrap();
    let time = node.host.modifiedAt(path).unwrap();
    node.host.writeBytes(path, b"world").unwrap();
    node.host.setModifiedAt(path, time).unwrap();
    let reads = node.reads();
    assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 0);
    assert_eq!(node.reads(), reads);
}

#[tokio::test]
async fn structured_same_size_writes_publish_on_discovery() {
    let a = Node::new();
    let b = Node::new();
    a.write("workspaces/project/file.txt", b"hello");
    a.workspace().inventory().await.scan().await.unwrap();
    RuntimeFileSyncStore::new(a.host.clone(), SYNC)
        .writeBytes("workspaces/project/file.txt", b"world")
        .await.unwrap();
    assert!(a.host.exists("runtime/sync/workspace_dirty.json").unwrap());
    a.workspace().inventory().await.scan().await.unwrap();
    assert!(!a.host.exists("runtime/sync/workspace_dirty.json").unwrap());
    a.send(&b).await;
    assert_eq!(
        b.host.readBytes("workspaces/project/file.txt").unwrap(),
        b"world"
    );
}


#[tokio::test]
async fn editable_policy_gitignore_nested_negation_and_build_pruning() {
    let a = Node::new();
    a.write("workspaces/p/.gitignore", b"*.cache\n!keep.cache\n.operit/\n");
    a.write("workspaces/p/build/generated", b"never upload");
    a.write("workspaces/p/remove.cache", b"ignore");
    a.write("workspaces/p/keep.cache", b"keep");
    a.write("workspaces/p/sub/.gitignore", b"*.txt\n!important.txt\n");
    a.write("workspaces/p/sub/no.txt", b"ignore");
    a.write("workspaces/p/sub/important.txt", b"keep");
    operit_store::FileSyncPolicy::FileSyncPolicy::ensure(a.host.as_ref(), "workspaces/p").unwrap();
    a.workspace().inventory().await.scan().await.unwrap();
    let paths: Vec<_> = a.ops().await.into_iter().map(|o| o.entityId).collect();
    assert!(paths.contains(&"workspaces/p/.operit/sync.json".into()));
    assert!(paths.contains(&"workspaces/p/keep.cache".into()));
    assert!(paths.contains(&"workspaces/p/sub/important.txt".into()));
    assert!(!paths.iter().any(|p| p.contains("generated") || p.ends_with("remove.cache") || p.ends_with("no.txt")));
}

/// Exclusions must prune whole trees before traversal and locator generation, even with a tiny byte limit.
#[tokio::test]
async fn excluded_trees_are_not_traversed_or_replaced_by_many_locators() {
    let node = CountedNode::new();
    let mut policy = operit_store::FileSyncPolicy::FileSyncPolicy::default();
    policy.maxFileBytes = 1;
    policy.exclude.push("bulk-input/".into());
    node.host.writeBytes("workspaces/project/.operit/sync.json", &serde_json::to_vec(&policy).unwrap()).unwrap();
    for directory in ["node_modules", "build", "bulk-input"] {
        for index in 0..12 {
            node.host.writeBytes(&format!("workspaces/project/{directory}/nested/{index}.bin"), b"large enough to need a locator if traversed").unwrap();
        }
    }
    node.host.writeBytes("workspaces/project/report.md", b"x").unwrap();
    node.workspace().inventory().await.scan().await.unwrap();
    let listed = node.host.directoryListings.lock().unwrap();
    let operations = node._node.ops().await;
    for directory in ["node_modules", "build", "bulk-input"] {
        let prefix = format!("workspaces/project/{directory}");
        assert!(!listed.iter().any(|path| path.starts_with(&prefix)), "excluded tree was traversed: {prefix}");
        assert!(!operations.iter().any(|operation| operation.entityId.starts_with(&prefix)), "excluded tree created files or locators: {prefix}");
    }
    assert!(operations.iter().any(|operation| operation.entityId == "workspaces/project/report.md"));
}

#[tokio::test]
async fn adding_ignore_rules_does_not_delete_peer_files_and_invalid_policy_is_safe() {
    let a = Node::new(); let b = Node::new();
    a.write("workspaces/p/a.txt", b"keep both copies");
    a.workspace().inventory().await.scan().await.unwrap(); a.send(&b).await;
    a.write("workspaces/p/.operit/sync.json", br#"{"exclude":["*.txt"]}"#);
    a.workspace().inventory().await.scan().await.unwrap(); a.send(&b).await;
    assert_eq!(b.host.readBytes("workspaces/p/a.txt").unwrap(), b"keep both copies");
    assert!(!a.ops().await.iter().any(|o| o.operation == "delete"));
    let count = a.ops().await.len();
    a.write("workspaces/p/.operit/sync.json", b"{ invalid");
    a.write("workspaces/healthy/next.txt", b"keep scanning");
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 1);
    assert_eq!(a.ops().await.len(), count + 1);
    assert!(!a.ops().await.iter().any(|o| o.operation == "delete"));
}

#[tokio::test]
async fn oversize_file_syncs_locator_without_uploading_original_and_can_shrink() {
    let a = Node::new(); let b = Node::new();
    operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(a.host.clone()).initialize().await.unwrap();
    a.write("workspaces/p/.operit/sync.json", br#"{"maxFileBytes":4}"#);
    a.write("workspaces/p/big.bin", b"large source stays here");
    a.workspace().inventory().await.scan().await.unwrap(); a.send(&b).await;
    assert!(!b.host.exists("workspaces/p/big.bin").unwrap());
    let pointer = b.host.readBytes("workspaces/p/big.bin.operit-ref.json").unwrap();
    let reference: operit_store::FileSyncPolicy::FileReference = serde_json::from_slice(&pointer).unwrap();
    assert_eq!(reference.path, "/operitapp/workspaces/p/big.bin");
    assert_eq!(reference.fileSize, 23);
    assert!(!a.ops().await.iter().any(|o| o.entityId == "workspaces/p/big.bin"));
    a.write("workspaces/p/big.bin", b"tiny");
    a.workspace().inventory().await.scan().await.unwrap(); a.send(&b).await;
    assert_eq!(b.host.readBytes("workspaces/p/big.bin").unwrap(), b"tiny");
    assert!(!b.host.exists("workspaces/p/big.bin.operit-ref.json").unwrap());
}

#[tokio::test]
async fn total_budget_and_output_and_attachment_roots_use_same_policy() {
    let a = Node::new(); let b = Node::new();
    operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore::new(a.host.clone()).initialize().await.unwrap();
    a.write("runtime/data/chat_outputs/2026-11-04/.operit/sync.json", br#"{"maxTotalBytes":4}"#);
    a.write("runtime/data/chat_outputs/2026-11-04/a.md", b"one");
    a.write("runtime/data/chat_outputs/2026-11-04/b.md", b"two");
    a.write("runtime/data/chat_attachments/chat/file.txt", b"small attachment");
    a.workspace().inventory().await.scan().await.unwrap(); a.send(&b).await;
    assert_eq!(b.host.readBytes("runtime/data/chat_outputs/2026-11-04/a.md").unwrap(), b"one");
    assert!(!b.host.exists("runtime/data/chat_outputs/2026-11-04/b.md").unwrap());
    assert!(b.host.exists("runtime/data/chat_outputs/2026-11-04/b.md.operit-ref.json").unwrap());
    assert_eq!(b.host.readBytes("runtime/data/chat_attachments/chat/file.txt").unwrap(), b"small attachment");
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 0);
}

#[tokio::test]
async fn ignored_incoming_file_is_restored_when_rule_is_removed() {
    let a = Node::new(); let b = Node::new();
    b.write("workspaces/p/.operit/sync.json", br#"{"exclude":["*.txt"]}"#);
    a.write("workspaces/p/a.txt", b"arrived while ignored");
    a.workspace().inventory().await.scan().await.unwrap(); a.send(&b).await;
    assert!(!b.host.exists("workspaces/p/a.txt").unwrap());
    b.write("workspaces/p/.operit/sync.json", b"{}");
    b.workspace().inventory().await.scan().await.unwrap();
    assert_eq!(b.host.readBytes("workspaces/p/a.txt").unwrap(), b"arrived while ignored");
}

/// Incoming rules affect later files in the same application page.
#[tokio::test]
async fn incoming_ignore_update_applies_to_later_files_in_the_same_batch() {
    let source = Node::new();
    let target = Node::new();
    let path = "workspaces/project/sub/report.txt";
    let ignore = "workspaces/project/sub/.gitignore";
    source.write(path, b"report");
    source.workspace().inventory().await.scan().await.unwrap();
    source.write(ignore, b"*.txt\n");
    source.workspace().inventory().await.scan().await.unwrap();
    let operations = source.ops().await;
    let sourceFiles = RuntimeFileSyncStore::new(source.host.clone(), SYNC);
    let targetFiles = RuntimeFileSyncStore::new(target.host.clone(), SYNC);
    for operation in &operations {
        let reference = RuntimeFileSyncStore::requiredBlob(operation).unwrap().unwrap();
        targetFiles.writeBlob(&reference, sourceFiles.readBlob(&reference).await.unwrap()).await.unwrap();
    }
    let rule = operations.iter().find(|operation| operation.entityId == ignore).unwrap();
    let report = operations.iter().find(|operation| operation.entityId == path).unwrap();
    target.workspace().inventory().await.subscribe(&["workspaces/project".into()]).unwrap();
    target.workspace().inventory().await.materializeOperations(&[rule, report], true).await.unwrap();
    assert_eq!(target.host.readBytes(ignore).unwrap(), b"*.txt\n");
    assert!(target.workspace().downloadPending(path).unwrap());
    assert!(!target.host.exists(path).unwrap());
}

#[tokio::test]
async fn invalid_policy_defers_incoming_file_without_blocking_other_workspaces() {
    let a = Node::new();
    let b = Node::new();
    b.write("workspaces/p/.operit/sync.json", b"{ invalid");
    a.write("workspaces/p/incoming.txt", b"arrived while policy was broken");
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    assert!(!b.host.exists("workspaces/p/incoming.txt").unwrap());

    b.write("workspaces/healthy/note.txt", b"independent local edit");
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 1);
    b.write("workspaces/p/.operit/sync.json", b"{}");
    b.workspace().inventory().await.scan().await.unwrap();
    assert_eq!(b.host.readBytes("workspaces/p/incoming.txt").unwrap(), b"arrived while policy was broken");
}

/// Bindings and their relative files use the same existing Space file protocol.
#[tokio::test]
async fn output_bindings_and_files_replicate_through_runtime_file_sync() {
    use operit_store::ChatOutputStore::ChatOutputStore;
    let a = Node::new();
    let b = Node::new();
    let outputs = ChatOutputStore::new(a.host.clone());
    let base = outputs.bind("parent", 1793740800123, None).await.unwrap();
    outputs.bind("child", 1793827200123, Some(&base)).await.unwrap();
    outputs.prepare("parent").unwrap();
    let root = ChatOutputStore::storagePath(&base).unwrap();
    a.write(&format!("{root}/report.md"), b"![chart](images/chart.png)");
    a.write(&format!("{root}/images/chart.png"), &[0, 255, 17]);
    a.write(
        &format!("{root}/.operit/attachments/input/note.txt"),
        b"shared input",
    );
    a.write(
        "runtime/data/attachment_sources/local/large.bin",
        b"local source",
    );
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;

    let peer_outputs = ChatOutputStore::new(b.host.clone());
    assert_eq!(
        peer_outputs.directory("parent").unwrap(),
        Some(base.clone())
    );
    assert_eq!(peer_outputs.directory("child").unwrap(), Some(base.clone()));
    assert_eq!(
        peer_outputs.bind("parent", 1794604800123, None).await.unwrap(),
        base
    );
    assert_eq!(
        b.host.readBytes(&format!("{root}/report.md")).unwrap(),
        b"![chart](images/chart.png)"
    );
    assert_eq!(
        b.host
            .readBytes(&format!("{root}/images/chart.png"))
            .unwrap(),
        [0, 255, 17]
    );
    assert_eq!(
        b.host
            .readBytes(&format!("{root}/.operit/attachments/input/note.txt"))
            .unwrap(),
        b"shared input"
    );
    assert!(!b
        .host
        .exists("runtime/data/attachment_sources/local/large.bin")
        .unwrap());
    assert_eq!(peer_outputs.prepare("child").unwrap(), Some(base.clone()));
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 0);
    // Opening a new store after restart retains the received binding.
    assert_eq!(
        ChatOutputStore::new(b.host.clone())
            .directory("child")
            .unwrap(),
        Some(base)
    );
}

/// A source removed between listing and stat must not block unrelated files or publish a guessed deletion.
#[tokio::test]
async fn disappearing_file_preserves_inventory_until_the_next_scan() {
    let a = CountedNode::new();
    let b = Node::new();
    let path = "workspaces/project/disappearing.txt";
    a.host.writeBytes(path, b"original").unwrap();
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 1);
    a._node.send(&b).await;
    a.host.writeBytes("workspaces/project/healthy.txt", b"still syncing").unwrap();
    *a.host.removeBeforeMetadata.lock().unwrap() = Some(path.into());
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 1);
    a._node.send(&b).await;
    assert_eq!(b.host.readBytes(path).unwrap(), b"original");
    assert_eq!(b.host.readBytes("workspaces/project/healthy.txt").unwrap(), b"still syncing");
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 1);
    a._node.send(&b).await;
    assert!(!b.host.exists(path).unwrap());
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 0);
}

/// systemd ships literal backslashes on POSIX; they must never alias slash-separated storage paths.
#[cfg(unix)]
#[tokio::test]
async fn systemd_escaped_filenames_do_not_block_workspace_sync_or_alias_directories() {
    use std::os::unix::fs::symlink;
    let a = Node::new();
    let b = Node::new();
    let directory = a.root.join("workspaces/project/usr/lib/systemd/system");
    std::fs::create_dir_all(&directory).unwrap();
    let escaped = directory.join(r"system-systemd\x2dcryptsetup.slice");
    std::fs::write(&escaped, b"[Slice]").unwrap();
    symlink("missing.service", directory.join("broken.service")).unwrap();
    a.write("workspaces/project/notes.txt", b"normal workspace file");
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 1);
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 0);
    a.send(&b).await;
    assert_eq!(b.host.readBytes("workspaces/project/notes.txt").unwrap(), b"normal workspace file");
    assert!(!b.host.exists("workspaces/project/usr/lib/systemd/system/system-systemd/x2dcryptsetup.slice").unwrap());
    assert_eq!(std::fs::read(&escaped).unwrap(), b"[Slice]");
}

// Models originals written by older peers, including blobs that were never downloaded.
async fn legacy_file_operation(node: &Node, path: &str, kind: &str) -> SyncOperation {
    use operit_store::SyncOperationStore::{NewSyncOperation, SyncOperationSemantics};
    node.log().appendLocalOperation("legacy-peer", NewSyncOperation {
        domain: RUNTIME_FILE_SYNC_DOMAIN.into(), entityType: "file".into(),
        entityId: path.into(), operation: kind.into(), semantics: SyncOperationSemantics::EntityState,
        payload: if kind == "upsert" { serde_json::json!({"contentHash": "a".repeat(64), "size": 7}) } else { serde_json::Value::Null },
    }).await.unwrap()
}

/// Scanning retains incompatible source files locally and synchronizes portable names.
#[cfg(unix)]
#[tokio::test]
async fn incompatible_names_stay_local_while_normal_files_sync() {
    let a = Node::new();
    let b = Node::new();
    let excluded = [
        "workspaces/p/query??&MsgID=123.jpg", "workspaces/p/CON.txt",
        "workspaces/p/trailing.", "workspaces/p/trailing ", "workspaces/p/a:b.txt",
        "workspaces/p/nested?/ok.txt", "workspaces/p/a\\b.txt",
        "workspaces/CON/.operit/sync.json",
        "runtime/data/chat_outputs/chat/.operit/attachments/id/image?.jpg",
        "runtime/data/chat_attachments/chat/id/NUL.jpg",
        "runtime/data/chat_outputs/chat/...",
        "workspaces/p/..../nested.txt",
    ];
    for path in excluded { a.write(path, b"keep local"); }
    let allowed = ["workspaces/p/中文 图片.jpg", "runtime/data/chat_outputs/chat/good.txt", "runtime/data/chat_attachments/chat/id/good.jpg"];
    for path in allowed { a.write(path, b"sync"); }
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), allowed.len());
    assert_eq!(a.ops().await.len(), allowed.len());
    a.send(&b).await;
    for path in excluded {
        assert_eq!(a.host.readBytes(path).unwrap(), b"keep local");
        assert!(!b.host.exists(path).unwrap(), "{path}");
    }
    for path in allowed { assert_eq!(b.host.readBytes(path).unwrap(), b"sync"); }
    assert_eq!(a.workspace().inventory().await.scan().await.unwrap(), 0);
    assert_eq!(b.workspace().inventory().await.scan().await.unwrap(), 0);
}

#[tokio::test]
async fn excluded_inventory_and_recovery_state_are_discarded_without_blobs_or_deletions() {
    let node = Node::new();
    let path = "runtime/data/chat_outputs/chat/.operit/attachments/id/image?.jpg";
    let op = legacy_file_operation(&node, path, "upsert").await;
    let mut old = serde_json::json!({"files": {}, "references": {}, "deferred": {}, "pending": [path, op.payload]});
    old["files"][path] = serde_json::json!({"size": 7, "modifiedAt": 1});
    old["references"][path] = serde_json::json!({"size": 7, "modifiedAt": 1});
    old["deferred"][path] = op.payload.clone();
    node.write("runtime/sync/workspace_inventory.json", &serde_json::to_vec(&old).unwrap());
    node.write("workspaces/p/good.txt", b"normal");
    assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 1);
    let ops = node.ops().await;
    assert_eq!(ops.len(), 1);
    assert_eq!(ops[0].entityId, "workspaces/p/good.txt");
    assert_eq!(ops[0].operation, "upsert");
    let state: serde_json::Value = serde_json::from_slice(&node.host.readBytes("runtime/sync/workspace_inventory.json").unwrap()).unwrap();
    assert!(state["files"].get(path).is_none());
    assert!(state["references"].get(path).is_none());
    assert!(state["deferred"].as_object().unwrap().is_empty());
    assert!(state["pending"].is_null());
    assert_eq!(node.workspace().inventory().await.scan().await.unwrap(), 0);
}

/// Incoming excluded names never require blobs, materialization, or further replication.
#[tokio::test]
async fn incoming_incompatible_files_skip_transfer_materialization_and_relay() {
    let old = Node::new();
    let target = Node::new();
    let files = RuntimeFileSyncStore::new(target.host.clone(), SYNC);
    for path in ["workspaces/p/image?.jpg", "workspaces/CON/file.txt", "workspaces/p/nul.jpg", "workspaces/p/trailing.", "workspaces/p/.", "workspaces/p/..", "runtime/data/chat_outputs/chat/...", "workspaces/p/..../nested.txt"] {
        for kind in ["upsert", "delete"] {
            let op = legacy_file_operation(&old, path, kind).await;
            assert!(RuntimeFileSyncStore::requiredBlob(&op).unwrap().is_none());
            assert!(!target.workspace().wantsBlob(&op).unwrap());
            assert!(!target.workspace().inventory().await.applyOperation(&op, false).await.unwrap());
            assert!(target.log().applicationOperations().await.unwrap().is_empty());
            assert!(target.ops().await.is_empty());
            // Large legacy envelopes must also skip before reading their absent blob.
            let mut envelope = op.clone();
            envelope.payload = serde_json::json!({"transactionBlob": {"contentHash": "b".repeat(64), "size": 40000}});
            assert!(RuntimeFileSyncStore::requiredBlob(&envelope).unwrap().is_none());
            assert_eq!(files.hydrateTransaction(envelope.clone()).await.unwrap(), envelope);
        }
    }
    old.write("workspaces/p/good.txt", b"normal");
    old.workspace().inventory().await.scan().await.unwrap();
    old.send(&target).await;
    assert_eq!(target.host.readBytes("workspaces/p/good.txt").unwrap(), b"normal");
}

#[cfg(unix)]
#[tokio::test]
async fn excluded_incoming_updates_and_deletes_leave_existing_local_file_untouched() {
    let source = Node::new();
    let target = Node::new();
    let path = "workspaces/p/image?.jpg";
    target.write(path, b"original");
    for kind in ["upsert", "delete"] {
        let op = legacy_file_operation(&source, path, kind).await;
        target.workspace().inventory().await.applyOperation(&op, false).await.unwrap();
        assert_eq!(target.host.readBytes(path).unwrap(), b"original");
    }
    assert!(target.ops().await.is_empty());
}

/// Excluded legacy records are retired even when their transport blobs are unavailable.
#[tokio::test]
async fn pending_excluded_originals_are_retired_and_cannot_be_requeued() {
    for path in ["workspaces/p/old?.jpg", "workspaces/p/.", "workspaces/p/..", "runtime/data/chat_outputs/chat/...", "workspaces/p/..../nested.txt"] {
        let source = Node::new();
        let target = Node::new();
        let excluded = legacy_file_operation(&source, path, "upsert").await;
        let normal = legacy_file_operation(&source, "workspaces/p/good.txt", "upsert").await;
        let mut envelope = excluded.clone();
        let reference = RuntimeFileSyncStore::new(source.host.clone(), SYNC).storeJsonBlob(excluded.clone()).await.unwrap();
        envelope.payload = serde_json::json!({"transactionBlob": reference});
        // The receiver intentionally never downloads the envelope blob.
        target.log().receiveOperations(&[envelope.clone(), normal.clone()]).await.unwrap();
        assert_eq!(target.log().pendingOperationIds().await.unwrap(), vec![normal.opId.clone()]);
        target.workspace().inventory().await.scan().await.unwrap();
        assert_eq!(target.log().pendingOperationIds().await.unwrap(), vec![normal.opId.clone()]);
        assert_eq!(target.log().applicationOperations().await.unwrap(), vec![normal.clone()]);
        target.log().receiveOperations(&[excluded.clone(), envelope]).await.unwrap();
        assert_eq!(target.log().pendingOperationIds().await.unwrap(), vec![normal.opId]);
        assert!(target.ops().await.iter().all(|op| op.opId != excluded.opId));
    }
}


#[tokio::test]
async fn batch_inventory_uses_two_checkpoints_and_recovers_after_final_publication_failure() {
    let source = Node::new();
    for i in 0..8 { source.write(&format!("workspaces/batch/sub/{i}.txt"), format!("data-{i}").as_bytes()); }
    source.workspace().inventory().await.scan().await.unwrap();
    let operations = source.ops().await;
    let target = CountedNode::new();
    let files = RuntimeFileSyncStore::new(target.host.clone(), SYNC);
    for op in &operations {
        let reference = RuntimeFileSyncStore::requiredBlob(op).unwrap().unwrap();
        files.writeBlob(&reference, RuntimeFileSyncStore::new(source.host.clone(), SYNC).readBlob(&reference).await.unwrap()).await.unwrap();
    }
    target._node.log().receiveOperations(&operations).await.unwrap();
    target.workspace().inventory().await.subscribe(&["workspaces/batch".into()]).unwrap();
    let reads = target.host.subscriptionReads.load(Ordering::SeqCst);
    let policies = target.host.policyChecks.load(Ordering::SeqCst);
    let ignores = target.host.ignoreChecks.load(Ordering::SeqCst);
    target.host.failInventoryAt.store(2, Ordering::SeqCst);
    assert!(target.workspace().inventory().await.materializeOperations(&operations.iter().collect::<Vec<_>>(), false).await.unwrap_err().contains("injected"));
    assert_eq!(target.host.inventoryWrites.load(Ordering::SeqCst), 2);
    // The discovery scan and the incoming batch each read consent once for all eight files.
    assert_eq!(target.host.subscriptionReads.load(Ordering::SeqCst) - reads, 2);
    assert_eq!(target.host.policyChecks.load(Ordering::SeqCst) - policies, 1);
    assert_eq!(target.host.ignoreChecks.load(Ordering::SeqCst) - ignores, 2);
    let saved: serde_json::Value = serde_json::from_slice(&target.host.readBytes("runtime/sync/workspace_inventory.json").unwrap()).unwrap();
    assert_eq!(saved["pendingBatch"].as_array().unwrap().len(), 8);
    // Reopen through a different host and recover before scanning local edits.
    let reopened = WorkspaceFileSyncStore::new(target._node.host.clone(), SYNC);
    assert_eq!(reopened.inventory().await.scan().await.unwrap(), 0);
    for i in 0..8 {
        assert_eq!(target.host.readBytes(&format!("workspaces/batch/sub/{i}.txt")).unwrap(), format!("data-{i}").as_bytes());
    }
    let saved: serde_json::Value = serde_json::from_slice(&target.host.readBytes("runtime/sync/workspace_inventory.json").unwrap()).unwrap();
    assert!(saved.get("pendingBatch").is_none());
    assert_eq!(target._node.log().pendingOperations().await.unwrap().len(), 8);
    let expected = operations.iter().map(|op|op.opId.clone()).collect::<std::collections::BTreeSet<_>>();
    assert!(target._node.ops().await.iter().all(|op|expected.contains(&op.opId)), "recovery must not publish incoming files as local edits");
}

#[tokio::test]
async fn batch_flush_failure_keeps_recovery_intent_and_does_not_publish_versions() {
    let source = Node::new();
    for i in 0..3 { source.write(&format!("workspaces/batch/{i}.txt"), b"durable"); }
    source.workspace().inventory().await.scan().await.unwrap();
    let operations = source.ops().await;
    let target = CountedNode::new();
    let files = RuntimeFileSyncStore::new(target.host.clone(), SYNC);
    for op in &operations {
        let reference = RuntimeFileSyncStore::requiredBlob(op).unwrap().unwrap();
        files.writeBlob(&reference, RuntimeFileSyncStore::new(source.host.clone(), SYNC).readBlob(&reference).await.unwrap()).await.unwrap();
    }
    target._node.log().receiveOperations(&operations).await.unwrap();
    target.workspace().inventory().await.subscribe(&["workspaces/batch".into()]).unwrap();
    target.host.failFlush.store(true, Ordering::SeqCst);
    assert!(target.workspace().inventory().await.materializeOperations(&operations.iter().collect::<Vec<_>>(), false).await.unwrap_err().contains("flush failure"));
    assert_eq!(target.host.batchFlushes.load(Ordering::SeqCst), 1);
    for op in &operations { assert!(target._node.log().shouldApplyOperation(op).await.unwrap()); }
    let saved: serde_json::Value = serde_json::from_slice(&target.host.readBytes("runtime/sync/workspace_inventory.json").unwrap()).unwrap();
    assert_eq!(saved["pendingBatch"].as_array().unwrap().len(), 3);
    let reopened = WorkspaceFileSyncStore::new(target._node.host.clone(), SYNC);
    assert_eq!(reopened.inventory().await.scan().await.unwrap(), 0);
    for op in &operations {
        assert_eq!(target.host.readBytes(&op.entityId).unwrap(), b"durable");
        assert!(!target._node.log().shouldApplyOperation(op).await.unwrap());
    }
    assert_eq!(target._node.ops().await.len(), operations.len());
}

fn wall_clock_millis() -> i64 {
    std::time::SystemTime::now()
        .duration_since(std::time::UNIX_EPOCH)
        .unwrap()
        .as_millis() as i64
}

/// Republishes one received operation under a fresh identity with a shifted
/// createdAt, modelling a peer whose wall clock runs fast (or slow).
fn skewed_copy(operation: &SyncOperation, shift_millis: i64) -> SyncOperation {
    let mut skewed = operation.clone();
    skewed.createdAt += shift_millis;
    skewed.sequence += 1;
    skewed.opId = format!("{}:{}", skewed.originDeviceId, skewed.sequence);
    skewed
}

async fn local_file_operation(node: &Node, path: &str) -> SyncOperation {
    let device = node.log().localDeviceId().await.unwrap();
    node.ops().await
        .into_iter()
        .find(|op| op.originDeviceId == device && op.entityId == path)
        .expect("local file operation was published")
}

/// An externally authored replacement supersedes a missing deferred body across restarts.
#[tokio::test]
async fn external_replacement_clears_the_superseded_body_request() {
    let source = Node::new();
    let target = Node::new();
    let path = "workspaces/project/report.txt";
    let roots = vec!["workspaces/project".to_string()];
    source.write(path, b"remote body not downloaded");
    source.workspace().inventory().await.scan().await.unwrap();
    let operation = source.ops().await.into_iter().find(|operation| operation.entityId == path).unwrap();
    target.workspace().inventory().await.subscribe(&roots).unwrap();
    target.workspace().inventory().await.applyOperation(&operation, false).await.unwrap();
    assert_eq!(target.workspace().deferredBlobs().await.unwrap().len(), 1);

    // A shell write has no application dirty intent and must still author a new complete state.
    target.write(path, b"new locally authored replacement");
    target.workspace().inventory().await.scan().await.unwrap();
    assert!(target.workspace().deferredBlobs().await.unwrap().is_empty());
    assert_eq!(target.workspace().pendingFileCount(&roots).unwrap(), 0);
    let fresh = Arc::new(NativeRuntimeStorageHost::new(target.root.join("runtime"), target.root.join("workspaces")));
    let reopened = WorkspaceFileSyncStore::new(fresh, SYNC);
    assert!(reopened.deferredBlobs().await.unwrap().is_empty());
    target.workspace().inventory().await.scan().await.unwrap();
    assert_eq!(target.host.readBytes(path).unwrap(), b"new locally authored replacement");
}

/// Receiving a body from another member changes the advertised source availability boundary.
#[tokio::test]
async fn materialized_body_reopens_peer_gates_without_authoring_a_file_edit() {
    let (source, relay, target) = (Node::new(), Node::new(), Node::new());
    let roots = ["workspaces/project".into()];
    let path = "workspaces/project/report.txt";
    source.write(path, b"body held by a third member");
    source.workspace().inventory().await.scan().await.unwrap();
    relay.workspace().inventory().await.applyOperation(&source.ops().await.pop().unwrap(), false).await.unwrap();
    target.workspace().inventory().await.applyOperation(&relay.ops().await.pop().unwrap(), false).await.unwrap();
    target.workspace().inventory().await.subscribe(&roots).unwrap();
    assert!(target.workspace().inventory().await.fileReceipt(&roots).await.unwrap().includes(&relay.workspace().inventory().await.fileReceipt(&roots).await.unwrap()));
    assert_eq!(target.workspace().pendingFileCount(&roots).unwrap(), 1);
    let clock = target.log().localClock().await.unwrap();
    let before = target.log().synchronizationSummary(Ok(Default::default())).await.unwrap();
    let reference = target.workspace().deferredBlobs().await.unwrap().pop().unwrap();
    let bytes = RuntimeFileSyncStore::new(source.host.clone(), SYNC).readBlob(&reference).await.unwrap();
    RuntimeFileSyncStore::new(target.host.clone(), SYNC).writeBlob(&reference, bytes).await.unwrap();
    target.workspace().inventory().await.materializeDeferred().await.unwrap();
    assert_eq!(target.workspace().pendingFileCount(&roots).unwrap(), 0);
    assert_eq!(target.host.readBytes(path).unwrap(), b"body held by a third member");
    assert_eq!(target.log().localClock().await.unwrap(), clock);
    assert_ne!(target.log().synchronizationSummary(Ok(Default::default())).await.unwrap(), before);
    assert_eq!(target.workspace().inventory().await.scan().await.unwrap(), 0);
}

/// A peer ten minutes ahead must not outrank every later local edit forever:
/// observing its operation raises the local hybrid-clock floor instead.
#[tokio::test]
async fn fast_peer_clock_does_not_outrank_later_local_edits() {
    let a = Node::new();
    let b = Node::new();
    let path = "workspaces/project/skew.txt";
    a.write(path, b"desktop");
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    let skewed = skewed_copy(&a.ops().await.pop().unwrap(), 600_000);
    a.log().appendOperations(&[skewed.clone()]).await.unwrap();
    a.deliver(&b, &skewed).await;
    assert_eq!(b.host.readBytes(path).unwrap(), b"desktop");

    b.write(path, b"phone edit");
    b.workspace().inventory().await.scan().await.unwrap();
    let local = local_file_operation(&b, path).await;
    assert!(
        local.createdAt >= skewed.createdAt + 1,
        "later local edit must outrank the fast peer clock: local={} peer={}",
        local.createdAt,
        skewed.createdAt
    );
    b.send(&a).await;
    assert_eq!(a.host.readBytes(path).unwrap(), b"phone edit");
    assert_eq!(b.host.readBytes(path).unwrap(), b"phone edit");
}

/// The floor is durable journal state, so a restart cannot lose the skew guard.
#[tokio::test]
async fn hybrid_clock_floor_survives_restart() {
    use operit_store::SyncOperationStore::{NewSyncOperation, SyncOperationSemantics};
    let a = Node::new();
    let b = Node::new();
    let path = "workspaces/project/restart.txt";
    a.write(path, b"desktop");
    a.workspace().inventory().await.scan().await.unwrap();
    a.send(&b).await;
    let skewed = skewed_copy(&a.ops().await.pop().unwrap(), 600_000);
    a.deliver(&b, &skewed).await;

    let restarted = Arc::new(NativeRuntimeStorageHost::new(
        b.root.join("runtime"),
        b.root.join("workspaces"),
    ));
    let operation = SyncOperationStore::new(restarted, SYNC)
        .appendLocalOperation(
            &b.log().localDeviceId().await.unwrap(),
            NewSyncOperation {
                domain: RUNTIME_FILE_SYNC_DOMAIN.into(),
                entityType: "file".into(),
                entityId: "workspaces/project/restart-probe.txt".into(),
                operation: "delete".into(),
                semantics: SyncOperationSemantics::EntityState,
                payload: serde_json::Value::Null,
            },
        ).await
        .unwrap();
    assert!(operation.createdAt >= skewed.createdAt + 1);
}

/// Without a newer peer timestamp, local createdAt keeps tracking the wall
/// clock; an older peer operation neither pulls it down nor pushes it up.
#[tokio::test]
async fn wall_clock_timestamps_are_unchanged_without_ahead_peer() {
    let a = Node::new();
    let b = Node::new();
    let path = "workspaces/project/normal.txt";
    let before = wall_clock_millis();
    a.write(path, b"one");
    a.workspace().inventory().await.scan().await.unwrap();
    let first = a.ops().await.pop().unwrap();
    let after = wall_clock_millis();
    assert!(first.createdAt >= before && first.createdAt <= after + 100);
    a.send(&b).await;

    let stale = skewed_copy(&first, -600_000);
    b.log().appendOperations(&[stale]).await.unwrap();
    let before = wall_clock_millis();
    b.write(path, b"two");
    b.workspace().inventory().await.scan().await.unwrap();
    let local = local_file_operation(&b, path).await;
    let after = wall_clock_millis();
    assert!(
        local.createdAt >= before && local.createdAt <= after + 100,
        "local createdAt must stay near the wall clock: {} not in [{before}, {}]",
        local.createdAt,
        after + 100
    );
}

#[tokio::test]
async fn batch_missing_blob_does_not_block_other_files_or_future_scans() {
    let source = Node::new();
    source.write("workspaces/batch/a.txt", b"missing");
    source.write("workspaces/batch/b.txt", b"valid");
    source.workspace().inventory().await.scan().await.unwrap();
    let operations = source.ops().await;
    let target = Node::new();
    for op in operations.iter().filter(|op|op.entityId.ends_with("b.txt")) {
        let reference = RuntimeFileSyncStore::requiredBlob(op).unwrap().unwrap();
        RuntimeFileSyncStore::new(target.host.clone(), SYNC).writeBlob(&reference,
            RuntimeFileSyncStore::new(source.host.clone(), SYNC).readBlob(&reference).await.unwrap()).await.unwrap();
    }
    target.log().receiveOperations(&operations).await.unwrap();
    target.workspace().inventory().await.subscribe(&["workspaces/batch".into()]).unwrap();
    target.workspace().inventory().await.materializeOperations(&operations.iter().collect::<Vec<_>>(), false).await.unwrap();
    assert_eq!(target.host.readBytes("workspaces/batch/b.txt").unwrap(), b"valid");
    assert_eq!(target.workspace().inventory().await.scan().await.unwrap(), 0);
    assert!(!target.log().shouldApplyOperation(operations.iter().find(|op|op.entityId.ends_with("a.txt")).unwrap()).await.unwrap());
    assert_eq!(target.workspace().deferredBlobs().await.unwrap().len(), 1);
    assert!(!target.log().shouldApplyOperation(operations.iter().find(|op|op.entityId.ends_with("b.txt")).unwrap()).await.unwrap());
}

/// Deleted source directories supersede undownloaded metadata without needing their old bytes.
#[tokio::test]
async fn deleted_managed_directories_clear_deferred_bodies_without_downloading_them() {
    for root in ["workspaces/project", "runtime/data/chat_outputs/2026-11-28_22-14-31-544"] {
        let source = Node::new();
        let target = Node::new();
        let path = format!("{root}/.operit/Target-craft-anything.md");
        source.write(&path, b"created before the directory was deleted");
        source.workspace().inventory().await.scan().await.unwrap();
        let original = source.ops().await.into_iter().find(|op| op.entityId == path).unwrap();
        let reference = RuntimeFileSyncStore::requiredBlob(&original).unwrap().unwrap();
        target.workspace().inventory().await.subscribe(&[root.into()]).unwrap();
        target.log().receiveOperations(std::slice::from_ref(&original)).await.unwrap();
        target.workspace().inventory().await.materializeOperation(&original, false).await.unwrap();
        target.log().completeOperations(std::slice::from_ref(&original)).await.unwrap();
        assert!(target.workspace().downloadPending(&path).unwrap());
        assert_eq!(target.workspace().deferredBlobs().await.unwrap(), vec![reference.clone()]);

        source.workspace().inventory().await.trackPaths(&[root], || source.host.delete(root, true).map_err(|e|e.to_string())).await.unwrap();
        source.workspace().inventory().await.scan().await.unwrap();
        let deletion = source.ops().await.into_iter().find(|op| op.entityId == path).unwrap();
        assert_eq!(deletion.operation, "delete");
        assert!(!RuntimeFileSyncStore::new(source.host.clone(), SYNC).hasBlob(&reference).await.unwrap());
        target.log().receiveOperations(std::slice::from_ref(&deletion)).await.unwrap();
        target.workspace().inventory().await.materializeOperation(&deletion, false).await.unwrap();
        target.log().completeOperations(std::slice::from_ref(&deletion)).await.unwrap();
        assert!(!target.workspace().downloadPending(&path).unwrap());
        assert!(target.workspace().deferredBlobs().await.unwrap().is_empty());
        assert_eq!(target.log().pendingOperationCount().await.unwrap(), 0);
        assert!(!target.host.exists(&path).unwrap());
        assert_eq!(target.workspace().inventory().await.scan().await.unwrap(), 0);
    }
}

/// Explicit journal recovery republishes intentional deletions even after scan inventory was lost.
#[tokio::test]
async fn resetting_transactions_replaces_stranded_output_upserts_with_tombstones() {
    let source = Node::new();
    let path = "runtime/data/chat_outputs/2026-11-28_22-14-31-544/.operit/Target-craft-anything.md";
    source.write(path, b"removed output");
    source.workspace().inventory().await.scan().await.unwrap();
    let original = source.ops().await.into_iter().find(|op| op.entityId == path).unwrap();
    let reference = RuntimeFileSyncStore::requiredBlob(&original).unwrap().unwrap();
    source.host.delete("runtime/data/chat_outputs/2026-11-28_22-14-31-544", true).unwrap();
    // Model a lost inventory checkpoint independently from the durable operation journal.
    source.write("runtime/sync/workspace_inventory.json", br#"{"files":{},"references":{},"deferred":{},"pending":null}"#);
    assert_eq!(source.workspace().inventory().await.scan().await.unwrap(), 0);
    let files = RuntimeFileSyncStore::new(source.host.clone(), SYNC);
    assert!(files.readBlob(&reference).await.is_err());
    assert_eq!(source.ops().await, vec![original.clone()]);

    assert_eq!(source.workspace().inventory().await.resetTransactions().await.unwrap(), 1);
    let repaired = source.ops().await;
    assert_eq!(repaired.len(), 1);
    assert_eq!(repaired[0].entityId, path);
    assert_eq!(repaired[0].operation, "delete");
    assert!(RuntimeFileSyncStore::requiredBlob(&repaired[0]).unwrap().is_none());
    assert!(source.log().receipt().await.unwrap().containsSequence(&original.originDeviceId, original.sequence));
    let target = Node::new();
    source.send(&target).await;
    assert!(!target.host.exists(path).unwrap());
    assert!(target.workspace().deferredBlobs().await.unwrap().is_empty());
}

/// Remote metadata is durable before consent, without a body or an automatic download.
#[tokio::test]
async fn remote_directories_download_only_after_local_consent_and_resume_after_restart() {
    let source = Node::new();
    let target = Node::new();
    let materialized = target.workspace().materializedFilesRevisionFlow();
    source.write("workspaces/project/report.txt", b"report");
    source.write("runtime/data/chat_outputs/other/notes.txt", b"unopened");
    source.workspace().inventory().await.scan().await.unwrap();
    let operations = source.ops().await;
    for op in &operations {
        assert!(!target.workspace().wantsBlob(op).unwrap());
        target.workspace().inventory().await.applyOperation(op, false).await.unwrap();
    }
    let roots = vec!["workspaces/project".to_string()];
    let boundary = source.workspace().inventory().await.fileReceipt(&roots).await.unwrap();
    for operation in &operations {
        assert_eq!(operit_store::SyncOperationStore::SyncOperationKnowledge::containsSequence(
            &boundary, &operation.originDeviceId, operation.sequence),
            operation.entityId.starts_with("workspaces/project/"));
    }
    let summary = target.workspace().downloadSummary(&roots).await.unwrap();
    assert!(summary.requiresActivation);
    assert_eq!(target.workspace().pendingFileCount(&roots).unwrap(), 1);
    assert_eq!(summary.downloadBytes, 6);
    assert_eq!(summary.fileCount, 1);
    assert!(target.workspace().downloadPending("workspaces/project/report.txt").unwrap());
    assert!(!target.workspace().downloadPending("workspaces/project/unknown.txt").unwrap());
    assert!(target.workspace().deferredBlobs().await.unwrap().is_empty());
    assert!(!target.host.exists("workspaces/project/report.txt").unwrap());
    assert_eq!(materialized.value(), 0, "metadata must not announce local file bytes");
    // Preparing the UI's policy must not subscribe or fetch remote content.
    operit_store::FileSyncPolicy::FileSyncPolicy::ensure(target.host.as_ref(), "workspaces/project").unwrap();
    target.workspace().inventory().await.scan().await.unwrap();
    assert!(target.workspace().downloadSummary(&roots).await.unwrap().requiresActivation);
    let before = target.log().synchronizationSummary(Ok(Default::default())).await.unwrap();
    target.workspace().inventory().await.subscribe(&roots).unwrap();
    assert_ne!(before, target.log().synchronizationSummary(Ok(Default::default())).await.unwrap());
    assert!(!target.workspace().downloadSummary(&roots).await.unwrap().requiresActivation);
    let references = target.workspace().deferredBlobs().await.unwrap();
    assert_eq!(references.len(), 1);
    for reference in references {
        let bytes = RuntimeFileSyncStore::new(source.host.clone(), SYNC).readBlob(&reference).await.unwrap();
        RuntimeFileSyncStore::new(target.host.clone(), SYNC).writeBlob(&reference, bytes).await.unwrap();
    }
    // A cached body may still be waiting for publication to the live directory.
    assert_eq!(target.workspace().downloadSummary(&roots).await.unwrap().downloadBytes, 0);
    assert_eq!(target.workspace().pendingFileCount(&roots).unwrap(), 1);
    assert_eq!(materialized.value(), 0, "a cached blob is not a materialized file");
    // Fresh instances reload both the subscription and deferred file state.
    target.workspace().inventory().await.scan().await.unwrap();
    assert_eq!(target.host.readBytes("workspaces/project/report.txt").unwrap(), b"report");
    assert_eq!(materialized.value(), 1);
    assert_eq!(target.workspace().materializedFilesRevisionFlow().value(), 1,
        "fresh facades observe the same runtime-local revision");
    assert_eq!(source.workspace().materializedFilesRevisionFlow().value(), 0,
        "materialization notifications must stay on the receiving device");
    target.workspace().inventory().await.scan().await.unwrap();
    assert_eq!(materialized.value(), 1, "unchanged scans must not reload images");
    assert!(!target.workspace().downloadPending("workspaces/project/report.txt").unwrap());
    assert_eq!(target.workspace().pendingFileCount(&roots).unwrap(), 0);
    assert!(!target.host.exists("runtime/data/chat_outputs/other/notes.txt").unwrap());
    source.write("workspaces/project/report.txt", b"updated report");
    source.workspace().inventory().await.scan().await.unwrap();
    for op in source.ops().await.into_iter().filter(|op| op.entityId.ends_with("report.txt")) {
        target.workspace().inventory().await.applyOperation(&op, false).await.unwrap();
    }
    assert_eq!(target.workspace().deferredBlobs().await.unwrap().len(), 1);
    // Consent is never an exported runtime_file operation.
    assert!(target.ops().await.iter().all(|op| !op.entityId.contains("workspace_subscriptions")));
}

#[tokio::test]
async fn download_plan_reserves_total_budget_before_fetching_many_small_files() {
    let source = Node::new();
    let target = CountedNode::new();
    for (name, bytes) in [("a", b"aaaaaa"), ("b", b"bbbbbb"), ("c", b"cccccc")] {
        source.write(&format!("workspaces/project/sub/{name}.txt"), bytes);
    }
    source.workspace().inventory().await.scan().await.unwrap();
    for op in source.ops().await { target.workspace().inventory().await.applyOperation(&op, false).await.unwrap(); }
    let policy = operit_store::FileSyncPolicy::FileSyncPolicy {
        maxTotalBytes: 10,
        ..Default::default()
    };
    target.host.writeBytes("workspaces/project/.operit/sync.json", &serde_json::to_vec(&policy).unwrap()).unwrap();
    let roots = vec!["workspaces/project".into()];
    let summary = target.workspace().downloadSummary(&roots).await.unwrap();
    assert_eq!((summary.fileCount, summary.downloadBytes), (1, 6));
    target.workspace().inventory().await.subscribe(&roots).unwrap();
    let policyChecks = target.host.policyChecks.load(Ordering::SeqCst);
    let ignoreChecks = target.host.ignoreChecks.load(Ordering::SeqCst);
    let first = target.workspace().deferredBlobs().await.unwrap();
    assert_eq!(first.len(), 1);
    assert_eq!(target.host.policyChecks.load(Ordering::SeqCst) - policyChecks, 1);
    assert_eq!(target.host.ignoreChecks.load(Ordering::SeqCst) - ignoreChecks, 2);
    target.host.writeBytes("workspaces/project/sub/.gitignore", b"a.txt\n").unwrap();
    let second = target.workspace().deferredBlobs().await.unwrap();
    let b = source.ops().await.into_iter().find(|op| op.entityId.ends_with("/b.txt")).unwrap();
    assert_eq!(second, vec![RuntimeFileSyncStore::requiredBlob(&b).unwrap().unwrap()]);
    assert_ne!(first, second);
    // Rebuilding the log must not broadcast deletion of an undownloaded file.
    target.workspace().inventory().await.resetTransactions().await.unwrap();
    target.workspace().inventory().await.scan().await.unwrap();
    assert!(target._node.ops().await.iter().all(|op| op.operation != "delete"));
}

/// The displayed quota and the download decision must agree after visual edits.
#[tokio::test]
async fn workspace_usage_tracks_policy_edits_and_blocked_downloads() {
    use operit_store::FileSyncPolicy::FileSyncPolicy;
    let source = Node::new();
    let target = Node::new();
    let root = "workspaces/project";
    source.write("workspaces/project/photo.png", b"image");
    source.workspace().inventory().await.scan().await.unwrap();
    let mut policy = FileSyncPolicy { maxTotalBytes: 10, ..Default::default() };
    policy.save(target.host.as_ref(), root).unwrap();
    target.write("workspaces/project/text", b"123456");
    target.write("workspaces/project/build/tmp", b"excluded");
    target.workspace().inventory().await.scan().await.unwrap();
    source.send(&target).await;
    let usage = target.workspace().syncUsage(root).unwrap();
    assert_eq!((usage.usedBytes, usage.blockedFiles), (6, 1));
    policy.maxTotalBytes = 16;
    policy.save(target.host.as_ref(), root).unwrap();
    target.workspace().inventory().await.materializeDeferred().await.unwrap();
    let usage = target.workspace().syncUsage(root).unwrap();
    assert_eq!((usage.usedBytes, usage.policy.maxTotalBytes, usage.blockedFiles), (11, 16, 0));
    policy.ignoreFiles.push("../outside".into());
    assert!(policy.save(target.host.as_ref(), root).is_err());
    assert_eq!(FileSyncPolicy::load(target.host.as_ref(), root).unwrap().ignoreFiles, vec![".gitignore"]);
}

#[tokio::test]
async fn download_fetches_source_policy_before_requesting_file_bodies() {
    let source = Node::new();
    let target = Node::new();
    source.write("workspaces/project/report.txt", b"report");
    operit_store::FileSyncPolicy::FileSyncPolicy::ensure(source.host.as_ref(), "workspaces/project").unwrap();
    source.workspace().inventory().await.scan().await.unwrap();
    for op in source.ops().await { target.workspace().inventory().await.applyOperation(&op, false).await.unwrap(); }
    target.workspace().inventory().await.subscribe(&["workspaces/project".into()]).unwrap();
    let plan = target.workspace().deferredBlobs().await.unwrap();
    assert_eq!(plan.len(), 1);
    let policy = source.ops().await.into_iter().find(|op| op.entityId.ends_with(".operit/sync.json")).unwrap();
    let reference = RuntimeFileSyncStore::requiredBlob(&policy).unwrap().unwrap();
    assert_eq!(plan[0], reference);
    RuntimeFileSyncStore::new(target.host.clone(), SYNC).writeBlob(&reference,
        RuntimeFileSyncStore::new(source.host.clone(), SYNC).readBlob(&reference).await.unwrap()).await.unwrap();
    target.workspace().inventory().await.scan().await.unwrap();
    let bodies = target.workspace().deferredBlobs().await.unwrap();
    assert_eq!(bodies.len(), 1);
    assert_eq!(bodies[0].size, 6);
}

/// Upgrades keep local originals automatic; UI-created control files cannot opt in.
#[tokio::test]
async fn existing_local_chat_files_resume_sync_without_redownloading_on_upgrade() {
    let node = Node::new();
    node.write("workspaces/old/report.txt", b"keep original");
    operit_store::FileSyncPolicy::FileSyncPolicy::ensure(node.host.as_ref(), "workspaces/empty-preview").unwrap();
    node.workspace().inventory().await.scan().await.unwrap();
    std::fs::remove_file(node.root.join("runtime/sync/workspace_subscriptions.json")).unwrap();
    node.workspace().inventory().await.scan().await.unwrap();
    assert!(node.workspace().subscribedRoots().unwrap().contains("workspaces/old"));
    assert!(!node.workspace().subscribedRoots().unwrap().contains("workspaces/empty-preview"));
    assert_eq!(node.host.readBytes("workspaces/old/report.txt").unwrap(), b"keep original");
    assert_eq!(node.workspace().downloadSummary(&["workspaces/old".into()]).await.unwrap().downloadBytes, 0);
}

#[tokio::test]
async fn opening_chat_does_not_publish_a_seeded_policy_over_the_remote_policy() {
    let source = Node::new();
    let target = Node::new();
    let roots = vec!["workspaces/project".into()];
    let custom = br#"{"version":1,"ignoreFiles":[],"exclude":["private/"],"maxFileBytes":1024,"maxTotalBytes":4096}"#;
    source.write("workspaces/project/.operit/sync.json", custom);
    source.write("workspaces/project/report.txt", b"report");
    source.workspace().inventory().await.scan().await.unwrap();
    for operation in source.ops().await { target.workspace().inventory().await.applyOperation(&operation, false).await.unwrap(); }
    operit_store::FileSyncPolicy::FileSyncPolicy::ensure(target.host.as_ref(), "workspaces/project").unwrap();
    target.workspace().inventory().await.scan().await.unwrap();
    target.workspace().inventory().await.scan().await.unwrap();
    let target_id = target.log().localDeviceId().await.unwrap();
    assert!(target.ops().await.iter().all(|operation| operation.originDeviceId != target_id));
    target.workspace().inventory().await.subscribe(&roots).unwrap();
    let policy = target.workspace().deferredBlobs().await.unwrap();
    assert_eq!(policy.len(), 1);
    let source_blobs = RuntimeFileSyncStore::new(source.host.clone(), SYNC);
    RuntimeFileSyncStore::new(target.host.clone(), SYNC).writeBlob(&policy[0], source_blobs.readBlob(&policy[0]).await.unwrap()).await.unwrap();
    target.workspace().inventory().await.scan().await.unwrap();
    assert_eq!(target.host.readBytes("workspaces/project/.operit/sync.json").unwrap(), custom);
    assert_eq!(target.workspace().deferredBlobs().await.unwrap()[0].size, 6);
}

/// A suspended walk must neither lock out a writer nor commit its stale snapshot.
#[tokio::test]
async fn batched_scan_preserves_concurrent_writes_and_nested_ignores() {
    let node = Node::new();
    let store = node.workspace();
    for i in 0..32 {
        node.host.writeBytes(&format!("workspaces/project/d{i}/file.txt"), b"old").unwrap();
    }
    let mut pending = None;
    assert_eq!(store.inventory().await.scanBatch(&mut pending).await.unwrap(), None);
    let path = "workspaces/project/d0/file.txt";
    RuntimeFileSyncStore::new(node.host.clone(), SYNC).writeBytes(path, b"new").await.unwrap();
    while store.inventory().await.scanBatch(&mut pending).await.unwrap().is_none() {}
    assert!(node.ops().await.is_empty());
    node.host.writeBytes("workspaces/project/d1/.gitignore", b"file.txt\n").unwrap();
    while store.inventory().await.scanBatch(&mut pending).await.unwrap().is_none() {}
    assert!(node.ops().await.iter().any(|op| op.entityId == path));
    assert!(!node.ops().await.iter().any(|op| op.entityId == "workspaces/project/d1/file.txt"));
    assert_eq!(store.inventory().await.scan().await.unwrap(), 0);
}

/// A chat receipt must not walk, delete or acknowledge pending edits in another workspace.
#[tokio::test]
async fn scoped_discovery_preserves_other_roots_and_pending_writes() {
    let node = CountedNode::new();
    let store = node.workspace();
    let other = "workspaces/other/nested/file.txt";
    node.host.writeBytes(other, b"old").unwrap();
    node.host.writeBytes("workspaces/chat/a.txt", b"old").unwrap();
    store.inventory().await.scan().await.unwrap();
    store.inventory().await.trackPaths(&[other], || node.host.delete(other, false).map_err(|e| e.to_string())).await.unwrap();
    node.host.directoryListings.lock().unwrap().clear();
    store.inventory().await.fileReceipt(&["workspaces/chat".into()]).await.unwrap();
    assert!(!node.host.directoryListings.lock().unwrap().iter().any(|path| path.starts_with("workspaces/other")));
    assert!(node.host.exists("runtime/sync/workspace_dirty.json").unwrap());
    assert!(!node._node.ops().await.iter().any(|op| op.entityId == other && op.operation == "delete"));
    let mut pending = None;
    while store.inventory().await.scanDueBatch(&mut pending).await.unwrap().is_none() {}
    assert!(node._node.ops().await.iter().any(|op| op.entityId == other && op.operation == "delete"));
    assert!(!node.host.exists("runtime/sync/workspace_dirty.json").unwrap());
}

/// Opening a chat prioritizes its roots without authorizing downloads or walking every idle tree.
#[tokio::test]
async fn background_discovery_prioritizes_opened_and_rotates_idle_roots() {
    let node = CountedNode::new();
    let store = node.workspace();
    for root in ["a", "b", "cold", "opened"] {
        node.host.writeBytes(&format!("workspaces/{root}/.operit/sync.json"), b"{}").unwrap();
    }
    store.inventory().await.subscribe(&["workspaces/a".into(), "workspaces/b".into()]).unwrap();
    store.inventory().await.prepareDownload(&["workspaces/opened".into()]).await.unwrap();
    for expected in [["opened", "a", "cold"].as_slice(), &["opened", "b"]] {
        node.host.directoryListings.lock().unwrap().clear();
        let mut pending = None;
        while store.inventory().await.scanDueBatch(&mut pending).await.unwrap().is_none() {}
        let listed = node.host.directoryListings.lock().unwrap();
        let roots = listed.iter().filter_map(|s| s.strip_prefix("workspaces/")).filter(|s| !s.contains('/')).collect::<Vec<_>>();
        assert_eq!(roots, expected);
    }
    assert!(!store.subscribedRoots().unwrap().contains("workspaces/opened"));
}

/// A second handle yields until the first inventory releases its reservation.
#[tokio::test]
async fn inventory_contention_yields_and_resumes_on_the_same_executor() {
    use std::future::{poll_fn, Future};
    let node = Node::new();
    let held = node.workspace().reserveInventory().await;
    let other = node.workspace();
    let mut waiting = std::pin::pin!(other.reserveInventory());
    poll_fn(|cx| {
        assert!(waiting.as_mut().poll(cx).is_pending());
        std::task::Poll::Ready(())
    }).await;
    drop(held);
    assert_eq!(waiting.await.begin().scan().await.unwrap(), 0);
}
