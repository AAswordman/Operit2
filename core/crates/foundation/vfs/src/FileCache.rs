//! Device-local, size-bounded temporary files. Only committed files participate in eviction.

use crate::PathMapper::PathMapper;
use operit_host_contract::RuntimeStorageLayout::{
    FILE_CACHE_LIMIT, RUNTIME_CLEAN_ON_EXIT_DIR_PATH as ROOT,
};
use operit_host_contract::{RuntimeStorageEntry, RuntimeStorageHost};
use std::sync::{Arc, Mutex};

const MIB: i64 = 1024 * 1024;
const DEFAULT_MIB: i64 = 512;

// Serialize filesystem accounting across VFS handles. No lock is held across a transfer or await.
static WRITERS: Mutex<Vec<String>> = Mutex::new(Vec::new());

/// A staged transfer becomes evictable only once it is published or abandoned.
pub struct PendingFile(String);

impl PendingFile {
    /// Registers a path for the lifetime of its active writer.
    pub(crate) fn new(path: String) -> Self {
        WRITERS
            .lock()
            .expect("cache writer lock")
            .push(path.clone());
        Self(path)
    }
}

impl Drop for PendingFile {
    /// Releases the staging path even on cancellation or a failed transport.
    fn drop(&mut self) {
        WRITERS
            .lock()
            .expect("cache writer lock")
            .retain(|p| p != &self.0);
    }
}

/// Binds the VFS boundary and the file picker's storage session to one pool.
#[derive(Clone)]
pub struct FileCache {
    storage: Arc<dyn RuntimeStorageHost>,
    root: String,
}

/// Visits each owned file once, including when the workspace lives under the runtime.
pub fn walkStorage(
    storage: &dyn RuntimeStorageHost,
    mut visit: impl FnMut(RuntimeStorageEntry),
) -> Result<(), String> {
    use operit_host_contract::RuntimeStorageLayout as layout;
    let (runtime, workspace) = PathMapper::storageRoots(storage)?;
    for (root, base, other) in [
        (layout::RUNTIME_ROOT_DIR_PATH, &runtime, &workspace),
        (layout::WORKSPACE_DIR_PATH, &workspace, &runtime),
    ] {
        if base == other && root == layout::WORKSPACE_DIR_PATH {
            continue;
        }
        let nested = other
            .strip_prefix(base)
            .ok()
            .map(|p| format!("{root}/{}", p.to_string_lossy().replace('\\', "/")));
        walkFiles(storage, root, nested.as_deref(), &mut visit)?;
    }
    Ok(())
}

/// Walks direct children iteratively without opening file bodies or following untrusted paths.
fn walkFiles(
    storage: &dyn RuntimeStorageHost,
    root: &str,
    skip: Option<&str>,
    mut visit: impl FnMut(RuntimeStorageEntry),
) -> Result<(), String> {
    let mut dirs = vec![root.to_owned()];
    while let Some(dir) = dirs.pop() {
        for entry in storage.list(&dir).map_err(|e| e.to_string())? {
            if Some(entry.path.as_str()) == skip {
                continue;
            }
            let Some((parent, name)) = entry.path.rsplit_once('/') else {
                return Err("Invalid storage entry".into());
            };
            if parent != dir || matches!(name, "" | "." | "..") || name.contains(['\\', '\0']) {
                return Err("Storage entry escaped its parent".into());
            }
            if entry.isDirectory {
                dirs.push(entry.path);
            } else {
                visit(entry);
            }
        }
    }
    Ok(())
}

impl FileCache {
    /// Uses the identity-specific runtime root, including the browser's logical storage namespace.
    pub fn new(storage: Arc<dyn RuntimeStorageHost>) -> Result<Self, String> {
        let (base, _) = PathMapper::storageRoots(storage.as_ref())?;
        let root = base
            .join(ROOT.strip_prefix("runtime/").expect("runtime cache"))
            .to_string_lossy()
            .replace('\\', "/");
        Ok(Self { storage, root })
    }

    /// Retrieves the node's budget in whole MiB.
    pub fn limitMiB(&self) -> Result<i64, String> {
        if !self
            .storage
            .exists(FILE_CACHE_LIMIT.path)
            .map_err(|e| e.to_string())?
        {
            return Ok(DEFAULT_MIB);
        }
        let data = self
            .storage
            .readBytes(FILE_CACHE_LIMIT.path)
            .map_err(|e| e.to_string())?;
        let limit = serde_json::from_slice::<i64>(&data).map_err(|e| e.to_string())?;
        Self::validate(limit)?;
        Ok(limit)
    }

    /// Rejects values that cannot be represented by storage byte counters.
    fn validate(limit: i64) -> Result<(), String> {
        if limit <= 0 || limit > i64::MAX / MIB {
            return Err("Invalid file cache limit".into());
        }
        Ok(())
    }

    /// Saves the new budget without invalidating files from the current session.
    pub fn setLimitMiB(&self, limit: i64) -> Result<(), String> {
        Self::validate(limit)?;
        self.storage
            .writeBytesAtomically(FILE_CACHE_LIMIT.path, limit.to_string().as_bytes())
            .map_err(|e| e.to_string())
    }

    /// Removes only committed temporary files, keeping the configured budget.
    pub fn clear(&self) -> Result<(), String> {
        self.trim(0)
    }

    /// Enforces the soft limit once when the application starts.
    pub fn onStartup(&self) -> Result<(), String> {
        self.trim(self.limitMiB()? * MIB)
    }

    /// Reads timestamps only when over budget, then deletes oldest writes first.
    fn trim(&self, budget: i64) -> Result<(), String> {
        let writers = WRITERS.lock().expect("cache writer lock");
        let mut files = Vec::new();
        let mut total = 0i64;
        walkFiles(self.storage.as_ref(), ROOT, None, |entry| {
            if !writers.is_empty()
                && writers.contains(&format!("{}{}", self.root, &entry.path[ROOT.len()..]))
            {
                return;
            }
            total = total.saturating_add(entry.size);
            files.push(entry);
        })?;
        if budget > 0 && total <= budget {
            return Ok(());
        }
        let mut victims = Vec::with_capacity(files.len());
        for file in files {
            let modified = if budget == 0 {
                0
            } else {
                self.storage
                    .modifiedAt(&file.path)
                    .map_err(|e| e.to_string())?
            };
            victims.push((modified, file.path, file.size));
        }
        victims.sort_unstable();
        for (_, path, size) in victims {
            if budget > 0 && total <= budget {
                break;
            }
            self.remove(&path)?;
            total -= size;
        }
        Ok(())
    }

    /// Prunes empty per-download directories without recursively deleting a live sibling.
    fn remove(&self, path: &str) -> Result<(), String> {
        self.storage
            .delete(path, false)
            .map_err(|e| e.to_string())?;
        let mut current = path;
        while let Some((parent, _)) = current.rsplit_once('/') {
            if parent == ROOT
                || !self
                    .storage
                    .list(parent)
                    .map_err(|e| e.to_string())?
                    .is_empty()
            {
                break;
            }
            self.storage
                .delete(parent, false)
                .map_err(|e| e.to_string())?;
            current = parent;
        }
        Ok(())
    }
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use crate::VisualFileSystem::VisualFileSystem;
    use operit_host_native_filesystem::PosixFileSystemHost;
    use operit_host_native_storage::NativeRuntimeStorageHost;

    /// Covers nested eviction, staging, retained limits and originals outside the cache.
    #[test]
    fn committed_files_use_one_persistent_budget() {
        let root = std::env::temp_dir().join(format!(
            "operit-cache-test-{}-{}",
            std::process::id(),
            std::time::SystemTime::now()
                .duration_since(std::time::UNIX_EPOCH)
                .unwrap()
                .as_nanos()
        ));
        let store = Arc::new(NativeRuntimeStorageHost::new(
            root.clone(),
            root.join("workspaces"),
        ));
        let vfs =
            VisualFileSystem::fromStorage(Arc::new(PosixFileSystemHost::new()), store.clone())
                .unwrap();
        let pool = FileCache::new(store.clone()).unwrap();
        assert_eq!(pool.limitMiB().unwrap(), 512);
        pool.setLimitMiB(1).unwrap();
        let base = "/operitapp/data/temp/clean_on_exit";
        for index in 1..=3 {
            let path = format!("{base}/{index}/file");
            vfs.makeDirectory(&format!("{base}/{index}"), true).unwrap();
            vfs.writeFileBytes(&path, &vec![1; 300 * 1024]).unwrap();
            store
                .setModifiedAt(&format!("{ROOT}/{index}/file"), (4 - index) * 1000000)
                .unwrap();
        }
        let reopened = FileCache::new(store.clone()).unwrap();
        assert_eq!(reopened.limitMiB().unwrap(), 1);
        assert!(root.join("temp/clean_on_exit/1/file").exists());
        vfs.writeFileBytes(&format!("{base}/new"), &vec![2; 700 * 1024])
            .unwrap();
        // Neither downloads nor budget changes evict files during the session.
        reopened.setLimitMiB(2).unwrap();
        reopened.setLimitMiB(1).unwrap();
        assert!(root.join("temp/clean_on_exit/1/file").exists());
        assert!(root.join("temp/clean_on_exit/2/file").exists());
        reopened.onStartup().unwrap();
        // Timestamp order deliberately opposes both filename and insertion order.
        assert!(!root.join("temp/clean_on_exit/3").exists());
        assert!(!root.join("temp/clean_on_exit/2").exists());
        assert!(root.join("temp/clean_on_exit/1/file").exists());
        reopened.onStartup().unwrap();
        assert!(root.join("temp/clean_on_exit/1/file").exists());
        let stage = format!("{base}/active.partial");
        let pin = vfs.stageCacheFile(&stage).unwrap();
        vfs.writeFileBytes(&stage, &vec![3; 800 * 1024]).unwrap();
        assert!(root.join("temp/clean_on_exit/new").exists());
        store
            .writeBytes("runtime/temp/original", b"outside")
            .unwrap();
        vfs.writeFileBytes(&format!("{base}/oversized"), &vec![0; MIB as usize + 1])
            .unwrap();
        assert!(root.join("temp/clean_on_exit/oversized").exists());
        reopened.clear().unwrap();
        assert!(root.join("temp/original").exists());
        assert!(!root.join("temp/clean_on_exit/new").exists());
        assert!(root.join("temp/clean_on_exit/active.partial").exists());
        drop(pin);
        pool.clear().unwrap();
        assert!(!root.join("temp/clean_on_exit/active.partial").exists());
        std::fs::remove_dir_all(root).unwrap();
    }
}
