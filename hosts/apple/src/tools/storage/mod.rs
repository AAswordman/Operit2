use std::env;
use std::path::PathBuf;

#[cfg(any(target_os = "ios", target_os = "macos"))]
use operit_host_api::HostSecretStore;
use operit_host_api::{HostError, HostResult};
#[cfg(any(target_os = "ios", target_os = "macos"))]
use security_framework::passwords::{
    delete_generic_password, get_generic_password, set_generic_password,
};

use operit_host_native_common::NativeRuntimeStorageHost;

#[derive(Clone, Debug)]
pub struct AppleRuntimeStorageHost {
    storage: NativeRuntimeStorageHost,
}

operit_host_api::delegate_runtime_storage!(AppleRuntimeStorageHost, storage, writer);

impl AppleRuntimeStorageHost {
    /// Returns the default Apple runtime data root.
    #[allow(non_snake_case)]
    pub fn defaultRuntimeRoot() -> PathBuf {
        let base = appleApplicationSupportDirectory();
        base.join(app_storage_name()).join("runtime")
    }

    /// Returns the default Apple workspace collection root.
    #[allow(non_snake_case)]
    pub fn defaultWorkspaceRoot() -> PathBuf {
        let base = appleApplicationSupportDirectory();
        base.join(app_storage_name()).join("workspaces")
    }

    /// Creates an Apple runtime storage host with explicit runtime and workspace roots.
    #[allow(non_snake_case)]
    pub fn new(runtimeRoot: PathBuf, workspaceRoot: PathBuf) -> Self {
        Self {
            storage: NativeRuntimeStorageHost::new(runtimeRoot, workspaceRoot),
        }
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
impl HostSecretStore for AppleRuntimeStorageHost {
    /// Reads secret bytes from Apple Keychain.
    fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>> {
        let account = validateSecretKey(key)?;
        match get_generic_password(&apple_secret_service(), &account) {
            Ok(content) => Ok(Some(content)),
            Err(error) if error.code() == -25300 => Ok(None),
            Err(error) => Err(HostError::new(format!(
                "read Apple Keychain item failed: {error}"
            ))),
        }
    }

    /// Writes secret bytes into Apple Keychain.
    fn writeSecret(&self, key: &str, content: &[u8]) -> HostResult<()> {
        let account = validateSecretKey(key)?;
        set_generic_password(&apple_secret_service(), &account, content)
            .map_err(|error| HostError::new(format!("write Apple Keychain item failed: {error}")))
    }

    /// Deletes secret bytes from Apple Keychain.
    fn deleteSecret(&self, key: &str) -> HostResult<()> {
        let account = validateSecretKey(key)?;
        match delete_generic_password(&apple_secret_service(), &account) {
            Ok(()) => Ok(()),
            Err(error) if error.code() == -25300 => Ok(()),
            Err(error) => Err(HostError::new(format!(
                "delete Apple Keychain item failed: {error}"
            ))),
        }
    }
}

#[cfg(any(target_os = "ios", target_os = "macos"))]
/// Returns the Keychain service for the current Apple application variant.
fn apple_secret_service() -> String {
    format!("{}.HostSecretStore", app_storage_name())
}

/// Returns the directory and Keychain namespace for the current Apple application.
pub(super) fn app_storage_name() -> &'static str {
    if env::var_os("OPERIT_DEBUG_VARIANT").as_deref() == Some(std::ffi::OsStr::new("1")) {
        "Operit2 Debug"
    } else {
        "Operit2"
    }
}

/// Validates and returns a platform-safe host secret key.
#[cfg(any(target_os = "ios", target_os = "macos"))]
fn validateSecretKey(key: &str) -> HostResult<String> {
    if key.is_empty()
        || key.chars().any(|character| {
            !(character.is_ascii_alphanumeric()
                || character == '.'
                || character == '_'
                || character == '-')
        })
    {
        return Err(HostError::new(format!("invalid host secret key: {key}")));
    }
    Ok(key.to_string())
}

/// Returns the Apple application support directory.
#[allow(non_snake_case)]
fn appleApplicationSupportDirectory() -> PathBuf {
    let home = env::var_os("HOME").expect("HOME is required for Apple runtime storage");
    PathBuf::from(home)
        .join("Library")
        .join("Application Support")
}
