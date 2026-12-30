//! Identity-scoped selection and raw runtime snapshot policy.
use super::*;
use operit_data_rescue::snapshot;
use operit_host_api::RuntimeStorageLayout::LOCAL_WORKSPACES_DIR_PATH;

const IDENTITY_DESCRIPTOR: &str = "runtime/identity.json";

/// Holds only paths derived from an authorized registry entry.
pub(super) struct Selection {
    pub(super) id: String,
    pub(super) runtime: PathBuf,
    pub(super) workspace: PathBuf,
    pub(super) runtime_base: PathBuf,
    pub(super) workspace_base: PathBuf,
    pub(super) multiple_identities: bool,
}

impl Selection {
    /// Opens the same storage namespace used by an in-app snapshot.
    pub(super) fn storage(&self) -> NativeRuntimeStorageHost {
        NativeRuntimeStorageHost::new(self.runtime.clone(), self.workspace.clone())
    }

    /// Accounts for unregistered siblings whose preferences can still depend on the Host keys.
    pub(super) fn shares_host_secrets(&self, default_runtime: &Path) -> Result<bool, String> {
        if self.multiple_identities {
            return Ok(true);
        }
        for base in [&self.runtime_base, default_runtime] {
            let directory = checked_descendant(base, "identities")?;
            if !directory.try_exists().map_err(text)? {
                continue;
            }
            for entry in fs::read_dir(directory).map_err(text)? {
                let entry = entry.map_err(text)?;
                if entry.path() != self.runtime
                    && entry.file_name().to_str().is_some_and(bootstrap::valid_id)
                {
                    return Ok(true);
                }
            }
        }
        Ok(false)
    }
}

/// Protects target-owned runtime paths even in archives created by older app versions.
pub(super) fn excluded(path: &str, storage: &dyn RuntimeStorageHost) -> bool {
    #[cfg(windows)]
    let normalized = path.to_ascii_lowercase();
    #[cfg(windows)]
    let path = normalized.as_str();
    Path::new(path).starts_with(IDENTITY_DESCRIPTOR) || storage.isSnapshotExcludedPath(path)
}

/// Checks the shared snapshot contract and rejects filesystem aliases before staging.
pub(super) fn validate(
    manifest: &mut RescueManifest,
    host: &NativeRescueHost,
) -> Result<(), String> {
    let selection = host.identity.as_ref().expect("identity snapshot host");
    let storage = selection.storage();
    snapshot::validate(manifest, &storage)?;
    if manifest.metadata["createdAt"].as_i64().is_none() {
        return Err("Snapshot is missing createdAt".into());
    }
    manifest
        .files
        .retain(|file| !excluded(&file.path, &storage));
    let secret = manifest
        .files
        .iter()
        .find(|file| file.path == SYSTEM_SECRETS)
        .ok_or("Snapshot is missing its Host secret payload")?;
    if secret.byte_length > 16 * 1024 * 1024 {
        return Err("Host secret payload exceeds 16 MiB".into());
    }
    host.manifest_nodes(manifest)?;
    Ok(())
}

/// Derives native staging directories from the file-only raw snapshot layout.
pub(super) fn nodes(files: &[RescueFile]) -> Vec<StorageNode> {
    let mut directories = BTreeSet::from(["runtime"]);
    let mut nodes = Vec::new();
    for file in files.iter().filter(|file| file.path != SYSTEM_SECRETS) {
        directories.extend(
            file.path
                .match_indices('/')
                .map(|(index, _)| &file.path[..index]),
        );
        nodes.push(StorageNode {
            path: file.path.clone(),
            directory: false,
            unix_mode: None,
        });
    }
    nodes.extend(directories.into_iter().map(|path| StorageNode {
        path: path.into(),
        directory: true,
        unix_mode: None,
    }));
    nodes
}

/// Names local entries kept with the destination in addition to the native Host environment.
pub(super) fn preserved_runtime_entries() -> [&'static str; 2] {
    [IDENTITY_DESCRIPTOR, LOCAL_WORKSPACES_DIR_PATH]
        .map(|path| path.strip_prefix("runtime/").expect("runtime entry"))
}
