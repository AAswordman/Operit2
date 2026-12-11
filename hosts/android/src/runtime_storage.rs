use std::path::PathBuf;

use operit_host_api::{HostResult, HostSecretStore};

#[derive(Clone, Debug)]
pub struct AndroidRuntimeStorageHost {
    inner: operit_host_native_common::NativeRuntimeStorageHost,
}

operit_host_api::delegate_runtime_storage!(AndroidRuntimeStorageHost, inner, writer);

/// Anchors app identities in the existing private Runtime tree, independently of sdcard roots.
fn privateLocalWorkspaceRoot(runtimeRoot: &std::path::Path) -> HostResult<PathBuf> {
    let internal = crate::runtime_common::requiredAndroidRuntimePath("OPERIT_ANDROID_INTERNAL_ROOT")?;
    privateLocalWorkspaceRootAt(&internal, runtimeRoot)
}

/// Uses the client identity segment even when the selected Runtime lives on shared storage.
fn privateLocalWorkspaceRootAt(internal: &std::path::Path, runtimeRoot: &std::path::Path) -> HostResult<PathBuf> {
    let identity = runtimeRoot.file_name().ok_or_else(|| operit_host_api::HostError::new("Runtime identity is missing"))?;
    if runtimeRoot.parent().and_then(std::path::Path::file_name) != Some(std::ffi::OsStr::new("identities")) {
        return Err(operit_host_api::HostError::new("Local projects require an identity-scoped Runtime root"));
    }
    Ok(internal.join("runtime/identities").join(identity).join("data/local_workspaces"))
}

#[cfg(test)]
mod tests {
    use super::*;

    /// Keeps the same identity private across selected roots and separates other identities.
    #[test]
    fn project_storage_tracks_client_identity_instead_of_core_node_or_sdcard() {
        let internal = std::path::Path::new("/private/files");
        for runtime in ["/sdcard/operit/runtime/identities/identity-a", "/private/files/runtime/identities/identity-a"] {
            assert_eq!(privateLocalWorkspaceRootAt(internal, std::path::Path::new(runtime)).unwrap(),
                internal.join("runtime/identities/identity-a/data/local_workspaces"));
        }
        assert_ne!(privateLocalWorkspaceRootAt(internal, std::path::Path::new("/sdcard/runtime/identities/identity-a")).unwrap(),
            privateLocalWorkspaceRootAt(internal, std::path::Path::new("/sdcard/runtime/identities/identity-b")).unwrap());
        assert!(privateLocalWorkspaceRootAt(internal, std::path::Path::new("/sdcard/runtime")).is_err());
    }
}

impl AndroidRuntimeStorageHost {
    /// Creates an Android runtime storage host with explicit runtime and workspace roots.
    #[allow(non_snake_case)]
    pub fn new(runtimeRoot: PathBuf, workspaceRoot: PathBuf) -> Self {
        Self {
            inner: operit_host_native_common::NativeRuntimeStorageHost::new(
                runtimeRoot,
                workspaceRoot,
            ).withLocalWorkspaceRoot(privateLocalWorkspaceRoot),
        }
    }
}

impl HostSecretStore for AndroidRuntimeStorageHost {
    /// Reads secret bytes from the Android system-backed host secret store.
    fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>> {
        #[cfg(target_os = "android")]
        {
            crate::secret_store::androidHostSecretStoreBridge()?.readSecret(key)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = key;
            Err(operit_host_api::HostError::new(
                "Android host secret store is available on Android targets",
            ))
        }
    }

    /// Writes secret bytes into the Android system-backed host secret store.
    fn writeSecret(&self, key: &str, content: &[u8]) -> HostResult<()> {
        #[cfg(target_os = "android")]
        {
            crate::secret_store::androidHostSecretStoreBridge()?.writeSecret(key, content)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = (key, content);
            Err(operit_host_api::HostError::new(
                "Android host secret store is available on Android targets",
            ))
        }
    }

    /// Deletes secret bytes from the Android system-backed host secret store.
    fn deleteSecret(&self, key: &str) -> HostResult<()> {
        #[cfg(target_os = "android")]
        {
            crate::secret_store::androidHostSecretStoreBridge()?.deleteSecret(key)
        }
        #[cfg(not(target_os = "android"))]
        {
            let _ = key;
            Err(operit_host_api::HostError::new(
                "Android host secret store is available on Android targets",
            ))
        }
    }
}
