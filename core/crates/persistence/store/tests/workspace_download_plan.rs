//! Exercise workspace download planning on the real native storage scheduler.
use operit_host_api::{HostResult, HostRuntimePooledTask, HostRuntimeTurnFuture, RuntimeSqliteConnection,
    RuntimeStorageEntry, RuntimeStorageHost, RuntimeStorageWriteSession};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_store::RuntimeFileSyncStore::{RuntimeFileSyncStore, RUNTIME_FILE_SYNC_DOMAIN};
use operit_store::SyncOperationStore::{SyncClock, SyncOperationStore, SyncOperation};
use operit_store::WorkspaceFileSyncStore::WorkspaceFileSyncStore;
use std::path::PathBuf;
use std::sync::{Arc, atomic::{AtomicUsize, Ordering}};

const SYNC: &str = "runtime/sync";

struct CountingHost {
    inner: NativeRuntimeStorageHost,
    journal_writes: AtomicUsize,
}

impl RuntimeStorageHost for CountingHost {
    fn submitStorageTask(&self, name: &'static str, task: HostRuntimePooledTask) -> HostRuntimeTurnFuture {
        if name == "sync.journal.write" {
            self.journal_writes.fetch_add(1, Ordering::SeqCst);
        }
        self.inner.submitStorageTask(name, task)
    }

    operit_host_api::delegate_runtime_storage!(@forward inner;
        openTransactionDatabase(path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>>;
        openTransactionReader(path: &str) -> HostResult<Box<dyn RuntimeSqliteConnection>>;
        openWriteSession(path: &str) -> HostResult<Option<Box<dyn RuntimeStorageWriteSession>>>;
        runtimeRootDir() -> Option<PathBuf>;
        workspaceRootDir() -> Option<PathBuf>;
        readBytes(path: &str) -> HostResult<Vec<u8>>;
        readBytesRange(path: &str, offset: u64, length: usize) -> HostResult<Vec<u8>>;
        writeBytes(path: &str, content: &[u8]) -> HostResult<()>;
        modifiedAt(path: &str) -> HostResult<i64>;
        setModifiedAt(path: &str, modified: i64) -> HostResult<()>;
        writeBytesAtomically(path: &str, content: &[u8]) -> HostResult<()>;
        publishFile(source: &str, target: &str) -> HostResult<()>;
        appendBytes(path: &str, content: &[u8]) -> HostResult<()>;
        flushFile(path: &str) -> HostResult<()>;
        flushFiles(paths: &[&str]) -> HostResult<()>;
        flushDirectories(paths: &[&str]) -> HostResult<()>;
        delete(path: &str, recursive: bool) -> HostResult<()>;
        exists(path: &str) -> HostResult<bool>;
        list(prefix: &str) -> HostResult<Vec<RuntimeStorageEntry>>;
    );
}

struct Node {
    root: PathBuf,
    host: Arc<CountingHost>,
    journal: SyncOperationStore,
}

impl Node {
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("operit-download-plan-{}", uuid::Uuid::new_v4()));
        std::fs::create_dir_all(root.join("workspaces")).unwrap();
        let host = Arc::new(CountingHost {
            inner: NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")),
            journal_writes: AtomicUsize::new(0),
        });
        let journal = SyncOperationStore::new(host.clone(), SYNC);
        Self {root, host, journal}
    }
    fn workspace(&self) -> WorkspaceFileSyncStore {
        WorkspaceFileSyncStore::new(self.host.clone(), SYNC)
    }
    fn write(&self, path: &str, bytes: &[u8]) {
        self.host.writeBytes(path, bytes).unwrap();
    }
    async fn ops(&self) -> Vec<SyncOperation> {
        self.journal.operationsSince(&SyncClock::empty(), &[RUNTIME_FILE_SYNC_DOMAIN.into()], 1000).await.unwrap()
    }
}
impl Drop for Node {
    fn drop(&mut self) {
        let _ = std::fs::remove_dir_all(&self.root);
    }
}

/// A mixed large download plan should preserve every path and hash order without
/// reserving the journal writer separately for each transfer lease.
#[tokio::test]
async fn download_plan_batches_transfer_leases_without_changing_presence() {
    let source = Node::new();
    let target = Node::new();
    let roots = vec!["workspaces/project".into()];
    for i in 0..130 {
        let content = format!("data-{:03}", if i == 129 { 128 } else { i });
        source.write(&format!("workspaces/project/{i:03}.txt"), content.as_bytes());
    }
    source.workspace().inventory().await.scan().await.unwrap();
    let mut operations = source.ops().await;
    operations.sort_by(|a, b| a.entityId.cmp(&b.entityId));
    assert_eq!(operations.len(), 130);
    for op in &operations { target.workspace().inventory().await.applyOperation(op, false).await.unwrap(); }
    target.workspace().inventory().await.subscribe(&roots).unwrap();
    let source_files = RuntimeFileSyncStore::new(source.host.clone(), SYNC);
    let target_files = RuntimeFileSyncStore::new(target.host.clone(), SYNC);
    let refs: Vec<_> = operations.iter().map(|op| RuntimeFileSyncStore::requiredBlob(op).unwrap().unwrap()).collect();
    for reference in &refs[..64] {
        target_files.writeBlob(reference, source_files.readBlob(reference).await.unwrap()).await.unwrap();
    }

    let inventory_before = target.host.readBytes("runtime/sync/workspace_inventory.json").unwrap();
    let mut leases = target.host.openTransactionDatabase("runtime/sync/transactions.sqlite").unwrap();
    leases.executeBatch("UPDATE sync_blob_leases SET expires_ms=0").unwrap();
    let mut counts = Vec::new();
    let before = target.host.journal_writes.load(Ordering::SeqCst);
    assert_eq!(target.workspace().deferredBlobs().await.unwrap(), refs[64..]);
    counts.push(target.host.journal_writes.load(Ordering::SeqCst) - before);
    let now = operit_host_api::TimeUtils::tryCurrentTimeMillis().unwrap();
    let renewed: std::collections::BTreeMap<_, _> = leases.query("SELECT hash,expires_ms FROM sync_blob_leases", vec![]).unwrap()
        .into_iter().map(|row| (row.valueAt(0).unwrap().asString().unwrap(), row.valueAt(1).unwrap().asI64().unwrap())).collect();
    assert!(refs.iter().all(|reference| renewed.get(&reference.contentHash).is_some_and(|expiry| *expiry > now)));
    let before = target.host.journal_writes.load(Ordering::SeqCst);
    let summary = target.workspace().downloadSummary(&roots).await.unwrap();
    counts.push(target.host.journal_writes.load(Ordering::SeqCst) - before);
    assert_eq!((summary.fileCount, summary.downloadBytes, summary.requiresActivation), (66, 65 * 8, false));
    // A later invocation must observe newly arrived bytes, not cache missing data.
    target_files.writeBlob(&refs[64], source_files.readBlob(&refs[64]).await.unwrap()).await.unwrap();
    let before = target.host.journal_writes.load(Ordering::SeqCst);
    assert_eq!(target.workspace().deferredBlobs().await.unwrap(), refs[65..]);
    counts.push(target.host.journal_writes.load(Ordering::SeqCst) - before);
    assert_eq!(target.workspace().pendingFileCount(&roots).unwrap(), 130);
    assert_eq!(target.host.readBytes("runtime/sync/workspace_inventory.json").unwrap(), inventory_before);
    assert!(!target.host.exists("workspaces/project/064.txt").unwrap());
    // An invalid reference still fails rather than disappearing from the plan.
    let mut corrupt: serde_json::Value = serde_json::from_slice(&inventory_before).unwrap();
    corrupt["deferred"]["workspaces/project/065.txt"]["contentHash"] = serde_json::json!("invalid");
    target.host.writeBytes("runtime/sync/workspace_inventory.json", &serde_json::to_vec(&corrupt).unwrap()).unwrap();
    assert!(target.workspace().deferredBlobs().await.unwrap_err().contains("lowercase SHA-256"));
    assert_eq!(counts, [69, 69, 68]);
}
