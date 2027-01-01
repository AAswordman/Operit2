//! Local storage accounting. Only bounded metadata is returned to the settings screen.
#![allow(non_snake_case)]

use operit_host_api::TimeUtils::currentTimeMillis;
use operit_host_api::{HostManager::HostManager, RuntimeStorageHost};
use operit_store::PreferencesDataStore::StateFlow;
use operit_util::RuntimeStorageLayout as layout;
use operit_vfs::FileCache::{walkStorage, FileCache};
use serde::{Deserialize, Serialize};
use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::Arc;

/// Run both independent staging sweeps on the existing storage worker.
pub(super) fn cleanupStaging(storage: &dyn RuntimeStorageHost) -> operit_host_api::HostResult<()> {
    operit_vfs::StorageCleanup::cleanupStaging(storage)
        .and(operit_store::Transaction::sql_snapshot::cleanup_staging(storage))
}

/// Live scan metadata never includes file names or a guessed percentage.
#[derive(Clone, Default, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct StorageScanProgress {
    pub count: i64,
    pub bytes: i64,
    pub kind: String,
}

#[derive(Clone)]
pub(super) struct ScanMonitor {
    pub(super) progress: StateFlow<StorageScanProgress>,
    generation: Arc<AtomicU64>,
}

impl ScanMonitor {
    /// Shares progress only within the same application instance.
    pub(super) fn new() -> Self {
        Self {
            progress: StateFlow::new(StorageScanProgress::default()),
            generation: Arc::new(AtomicU64::new(0)),
        }
    }
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StorageUsage {
    pub limitMiB: i64,
    pub categories: Vec<StorageCategory>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StorageCategory {
    pub kind: String,
    pub bytes: i64,
    pub count: i64,
    pub largest: Vec<StorageItem>,
}

#[derive(Debug, Serialize, Deserialize)]
pub struct StorageItem {
    pub path: String,
    pub bytes: i64,
}

pub(super) enum StorageAction {
    Inspect,
    Resize(i64),
    ClearCache,
    ClearStaging,
}

impl StorageAction {
    /// Runs filesystem traversal off the UI task without retaining the application service lock.
    pub(super) fn run(
        self,
        host: &HostManager,
        monitor: ScanMonitor,
    ) -> impl std::future::Future<Output = Result<StorageUsage, String>> + 'static {
        let storage = host.runtimeStorageHost.clone();
        let scheduler = host.hostRuntimeTaskSchedulerHost.clone();
        async move {
            let storage = storage.ok_or("Missing runtime storage host")?;
            let generation = monitor.generation.fetch_add(1, Ordering::Relaxed) + 1;
            monitor.progress.set_value(StorageScanProgress::default());
            let (send, receive) = tokio::sync::oneshot::channel();
            let scan: operit_host_api::HostRuntimeAsyncTask = Box::new(move || Box::pin(async move {
                let result = self.collect(storage, |progress| {
                    if monitor.generation.load(Ordering::Relaxed) == generation {
                        monitor.progress.set_value(progress);
                    }
                });
                let _ = send.send(result);
            }));
            scheduler.ok_or("Missing storage task scheduler")?
                .scheduleHostRuntimeBlockingAsyncTask("storage-usage", scan).map_err(|e| e.message)?;
            receive.await.map_err(|e| e.to_string())?
        }
    }

    /// Aggregates by exact storage tree, retaining only five large files per category.
    fn collect(
        self,
        storage: Arc<dyn RuntimeStorageHost>,
        mut publish: impl FnMut(StorageScanProgress),
    ) -> Result<StorageUsage, String> {
        let pool = FileCache::new(storage.clone())?;
        match self {
            Self::Inspect => {}
            Self::Resize(limit) => pool.setLimitMiB(limit)?,
            Self::ClearCache => pool.clear()?,
            Self::ClearStaging => cleanupStaging(storage.as_ref()).map_err(|e| e.message)?,
        }
        let mut groups = BTreeMap::new();
        let (mut count, mut bytes) = (0i64, 0i64);
        let mut last = currentTimeMillis();
        walkStorage(storage.as_ref(), |entry| {
            let kind = category(&entry.path);
            count += 1;
            bytes += entry.size;
            // Keep notifications independent of file count and avoid a clock read per file.
            if count == 1 || count % 32 == 0 {
                let now = currentTimeMillis();
                if count == 1 || now - last >= 100 {
                    publish(StorageScanProgress {
                        count,
                        bytes,
                        kind: kind.to_owned(),
                    });
                    last = now;
                }
            }
            let group = groups.entry(kind).or_insert_with(|| StorageCategory {
                kind: kind.to_owned(),
                bytes: 0,
                count: 0,
                largest: Vec::new(),
            });
            group.bytes += entry.size;
            group.count += 1;
            if entry.size > 0 && (group.largest.len() < 5 || entry.size > group.largest[4].bytes) {
                group.largest.push(StorageItem {
                    path: entry.path,
                    bytes: entry.size,
                });
                group.largest.sort_by(|a, b| b.bytes.cmp(&a.bytes).then(a.path.cmp(&b.path)));
                group.largest.truncate(5);
            }
        })?;
        let mut categories: Vec<_> = groups.into_values().collect();
        categories.sort_by_key(|group| std::cmp::Reverse(group.bytes));
        Ok(StorageUsage {
            limitMiB: pool.limitMiB()?,
            categories,
        })
    }
}

/// Uses stable storage identities, independent of extensions or localized filenames.
fn category(path: &str) -> &'static str {
    for (root, kind) in [
        (layout::RUNTIME_CLEAN_ON_EXIT_DIR_PATH, "cache"),
        (layout::WORKSPACE_DIR_PATH, "workspaces"),
        ("runtime/data/local_workspaces", "workspaces"),
        ("runtime/local_workspaces", "workspaces"),
        (layout::RUNTIME_DATABASE_DIR_PATH, "chats"),
        (layout::LEGACY_CHAT_ATTACHMENTS_DIR_PATH, "attachments"),
        (layout::RUNTIME_ATTACHMENT_SOURCES.path, "attachments"),
        (layout::RUNTIME_CHAT_OUTPUTS_DIR_PATH, "attachments"),
        ("runtime/models", "models"),
        ("runtime/extensions", "plugins"),
        ("runtime/plugin_data", "plugins"),
        ("runtime/terminal", "terminal"),
        ("runtime/logs", "logs"),
        (
            layout::RUNTIME_WEBSESSION_BROWSER_DOWNLOAD_FILES_DIR_PATH,
            "downloads",
        ),
    ] {
        if path.strip_prefix(root).is_some_and(|p| p.starts_with('/')) {
            return kind;
        }
    }
    "other"
}
