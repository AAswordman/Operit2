//! Shared identity snapshot layout and validation for the application and offline maintenance.
use super::{secrets::SYSTEM_SECRETS, RescueFile, RescueManifest};
use operit_host_api::{RuntimeStorageHost, RuntimeStorageLayout};

pub const LAYOUT: &str = "operit.runtime.v1";
const LIVE_ONLY_PATHS: [&str; 6] = [
    RuntimeStorageLayout::OPERIT1_STAGING.path,
    RuntimeStorageLayout::FILE_CACHE_LIMIT.path,
    "runtime/logs",
    "runtime/sync.rollback",
    "runtime/sync/transactions.sqlite-shm",
    RuntimeStorageLayout::RUNTIME_CLEAN_ON_EXIT_DIR_PATH,
];

/// Excludes transient runtime paths from the exported identity.
pub fn excluded(path: &str) -> bool {
    LIVE_ONLY_PATHS.contains(&path)
}

/// Keeps the destination identity descriptor and Host-owned resources across restores.
pub fn preserved(storage: &dyn RuntimeStorageHost, path: &str) -> bool {
    path.split('/').nth(1).is_some_and(|name| name.eq_ignore_ascii_case("identity.json"))
        && path.starts_with("runtime/") || storage.isSnapshotExcludedPath(path)
}

/// Checks the identity boundary and leaves Host-owned files untouched.
pub fn validate(
    manifest: &mut RescueManifest,
    storage: &dyn RuntimeStorageHost,
) -> Result<(), String> {
    if !manifest
        .files
        .iter()
        .any(|file| file.path == SYSTEM_SECRETS)
    {
        return Err("Snapshot is missing its Host secret payload".into());
    }
    for file in &manifest.files {
        if file.path != SYSTEM_SECRETS && !file.path.starts_with("runtime/") {
            return Err(format!("invalid snapshot runtime path: {}", file.path));
        }
    }
    manifest
        .files
        .retain(|file| !preserved(storage, &file.path));

    Ok(())
}

/// Lists runtime payloads for the shared archive writer to sort and hash.
#[allow(non_snake_case)]
pub fn collect(
    storage: &dyn RuntimeStorageHost,
    prefix: &str,
    skipped: &mut Vec<serde_json::Value>,
) -> Result<Vec<RescueFile>, String> {
    let mut files = Vec::new();
    let Some(entries) = operit_host_api::FileScan::read(storage.list(prefix), |error| {
        skipped.push(serde_json::json!({"path": prefix, "reason": error.to_string()}));
    })
    .map_err(|error| error.to_string())?
    else {
        return Ok(files);
    };
    for entry in entries {
        if preserved(storage, &entry.path) || excluded(&entry.path) {
            continue;
        }
        if entry.isDirectory {
            files.extend(collect(storage, &entry.path, skipped)?);
        } else {
            files.push(RescueFile {
                path: entry.path,
                byte_length: 0,
                sha256: String::new(),
            });
        }
    }
    Ok(files)
}
