//! Startup maintenance for abandoned storage outside the bounded file cache.
use operit_host_contract::RuntimeStorageLayout::{
    stagingCutoffMicros, OPERIT1_STAGING, SQLITE_DATABASE_PATH as LIVE,
};
use operit_host_contract::{HostResult, RuntimeStorageHost};
use uuid::Uuid;

/// Run independent cleanup passes against one cutoff, even if another pass fails.
pub fn cleanupStaging(storage: &dyn RuntimeStorageHost) -> HostResult<()> {
    let before = stagingCutoffMicros();
    pruneImports(storage, before)
        .and(prunePrevious(storage, before))
        .and(storage.pruneAbandonedWrites(before))
}

/// Room imports own a UUID directory containing the database and its sidecars.
fn pruneImports(storage: &dyn RuntimeStorageHost, before: i64) -> HostResult<()> {
    for dir in storage.list(OPERIT1_STAGING.path)? {
        let Some((parent, id)) = dir.path.rsplit_once('/') else {
            continue;
        };
        if !dir.isDirectory || parent != OPERIT1_STAGING.path || Uuid::parse_str(id).is_err() {
            continue;
        }
        let source = format!("{}/source.sqlite", dir.path);
        if storage.exists(&source)? && storage.modifiedAt(&source)? < before {
            storage.delete(&dir.path, true)?;
        }
    }
    Ok(())
}

/// Legacy copies lack a commit record. Only exact duplicates are disposable.
fn prunePrevious(storage: &dyn RuntimeStorageHost, before: i64) -> HostResult<()> {
    let entries = storage.list(LIVE.rsplit_once('/').expect("database directory").0)?;
    let Some(live) = entries.iter().find(|file| file.path == LIVE && !file.isDirectory) else {
        return Ok(());
    };
    let prefix = format!("{LIVE}.previous-");
    for file in &entries {
        let Some(id) = file.path.strip_prefix(&prefix) else {
            continue;
        };
        if !file.isDirectory
            && file.size == live.size
            && id.len() == 32
            && Uuid::parse_str(id).is_ok()
            && storage.modifiedAt(&file.path)? < before
            && matchesLive(storage, &file.path, file.size)?
        {
            storage.delete(&file.path, false)?;
        }
    }
    Ok(())
}

/// Compare in bounded chunks without loading a whole chat database into memory.
fn matchesLive(storage: &dyn RuntimeStorageHost, path: &str, size: i64) -> HostResult<bool> {
    const CHUNK: usize = 256 * 1024;
    for offset in (0..size as u64).step_by(CHUNK) {
        let count = (size as u64 - offset).min(CHUNK as u64) as usize;
        let bytes = storage.readBytesRange(LIVE, offset, count)?;
        if bytes.len() != count || bytes != storage.readBytesRange(path, offset, count)? {
            return Ok(false);
        }
    }
    Ok(true)
}

#[cfg(all(test, not(target_arch = "wasm32")))]
mod tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;

    #[derive(Clone)]
    struct TestHost { inner: NativeRuntimeStorageHost }
    operit_host_contract::delegate_runtime_storage!(TestHost, inner, writer);

    /// A startup sweep removes old staging while protecting live writers and unrelated files.
    #[test]
    fn abandoned_staging_expires_together() {
        let root = std::env::temp_dir().join(format!("operit-staging-{}", Uuid::new_v4()));
        let inner = NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces"));
        let host = TestHost { inner };
        let old = format!("{}/{}/source.sqlite", OPERIT1_STAGING.path, Uuid::new_v4());
        let recent = format!("{}/{}/source.sqlite", OPERIT1_STAGING.path, Uuid::new_v4());
        let other = format!("{}/other/source.sqlite", OPERIT1_STAGING.path);
        let partial = format!("runtime/data/nested/.file.{}.partial", Uuid::new_v4());
        let duplicate = format!("{LIVE}.previous-{}", Uuid::new_v4().simple());
        let original = format!("{LIVE}.previous-{}", Uuid::new_v4().simple());
        host.writeBytes(LIVE, b"old").unwrap();
        host.writeBytes(&original, b"own").unwrap();
        host.setModifiedAt(&original, 1_000_000).unwrap();
        let ordinary = "workspaces/project/file.partial";
        for path in [&old[..], &other, &partial, &duplicate, ordinary] {
            host.writeBytes(path, b"old").unwrap();
            host.setModifiedAt(path, 1_000_000).unwrap();
        }
        host.writeBytes(&recent, b"new").unwrap();
        let mut writer = host.openWriteSession("workspaces/active").unwrap().unwrap();
        writer.writeChunk(b"active").unwrap();
        cleanupStaging(&host).unwrap();
        for path in [&duplicate, &old, &partial] { assert!(!host.exists(path).unwrap(), "{path}"); }
        for path in [&original[..], &recent, &other, ordinary] { assert!(host.exists(path).unwrap(), "{path}"); }
        host.pruneAbandonedWrites(i64::MAX).unwrap();
        writer.commit().unwrap();
        assert_eq!(host.readBytes("workspaces/active").unwrap(), b"active");
        std::fs::remove_dir_all(root).unwrap();
    }
}
