use std::env;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};

use operit_host_api::{HostError, HostResult, HostSecretStore};
use uuid::Uuid;

use operit_host_native_common::NativeRuntimeStorageHost;

#[derive(Clone, Debug)]
pub struct LinuxRuntimeStorageHost {
    storage: NativeRuntimeStorageHost,
    secretRoot: PathBuf,
}

operit_host_api::delegate_runtime_storage!(LinuxRuntimeStorageHost, storage, writer);

impl LinuxRuntimeStorageHost {
    /// Returns the default Linux runtime data root.
    #[allow(non_snake_case)]
    pub fn defaultRuntimeRoot() -> PathBuf {
        if let Some(xdg_data_home) = env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(xdg_data_home).join(app_storage_name()).join("runtime");
        }
        let home = env::var_os("HOME").expect("HOME is required for Operit2 runtime storage");
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join(app_storage_name())
            .join("runtime")
    }

    /// Returns the default Linux workspace collection root.
    #[allow(non_snake_case)]
    pub fn defaultWorkspaceRoot() -> PathBuf {
        if let Some(xdg_data_home) = env::var_os("XDG_DATA_HOME") {
            return PathBuf::from(xdg_data_home)
                .join(app_storage_name())
                .join("workspaces");
        }
        let home = env::var_os("HOME").expect("HOME is required for Operit2 runtime storage");
        PathBuf::from(home)
            .join(".local")
            .join("share")
            .join(app_storage_name())
            .join("workspaces")
    }

    /// Creates a Linux runtime storage host with explicit roots.
    #[allow(non_snake_case)]
    pub fn new(runtimeRoot: PathBuf, workspaceRoot: PathBuf) -> Self {
        Self {
            storage: NativeRuntimeStorageHost::new(runtimeRoot, workspaceRoot),
            secretRoot: defaultHostSecretRoot(),
        }
    }

    /// Reads one Linux host secret from the private secret directory.
    fn readSecretFile(&self, key: &str) -> HostResult<Option<Vec<u8>>> {
        let path = self.secretPath(key)?;
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        self.validateSecretFile(&path, &metadata)?;
        let mut file = OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&path)?;
        let mut content = Vec::new();
        file.read_to_end(&mut content)?;
        Ok(Some(content))
    }

    /// Writes one Linux host secret through an atomic private file replacement.
    fn writeSecretFile(&self, key: &str, content: &[u8]) -> HostResult<()> {
        self.ensureSecretRoot()?;
        let path = self.secretPath(key)?;
        let temporaryPath = self.secretRoot.join(format!(
            ".{}.{}.tmp",
            validateSecretKey(key)?,
            Uuid::new_v4()
        ));
        let mut file = OpenOptions::new()
            .write(true)
            .create_new(true)
            .mode(0o600)
            .custom_flags(libc::O_NOFOLLOW)
            .open(&temporaryPath)?;
        file.write_all(content)?;
        file.sync_all()?;
        fs::rename(temporaryPath, path)?;
        self.syncSecretRoot()
    }

    /// Deletes one Linux host secret from the private secret directory.
    fn deleteSecretFile(&self, key: &str) -> HostResult<()> {
        let path = self.secretPath(key)?;
        let metadata = match fs::symlink_metadata(&path) {
            Ok(metadata) => metadata,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(()),
            Err(error) => return Err(error.into()),
        };
        self.validateSecretFile(&path, &metadata)?;
        fs::remove_file(path)?;
        self.syncSecretRoot()
    }

    /// Ensures the Linux host secret directory exists with private permissions.
    fn ensureSecretRoot(&self) -> HostResult<()> {
        fs::create_dir_all(&self.secretRoot)?;
        let metadata = fs::symlink_metadata(&self.secretRoot)?;
        if !metadata.is_dir() || metadata.file_type().is_symlink() {
            return Err(HostError::new(format!(
                "Linux host secret root must be a directory: {}",
                self.secretRoot.display()
            )));
        }
        fs::set_permissions(&self.secretRoot, fs::Permissions::from_mode(0o700))?;
        Ok(())
    }

    /// Resolves one validated secret key beneath the Linux host secret directory.
    fn secretPath(&self, key: &str) -> HostResult<PathBuf> {
        Ok(self.secretRoot.join(validateSecretKey(key)?))
    }

    /// Validates that one persisted Linux host secret is a private regular file.
    fn validateSecretFile(&self, path: &Path, metadata: &fs::Metadata) -> HostResult<()> {
        if !metadata.is_file() || metadata.file_type().is_symlink() {
            return Err(HostError::new(format!(
                "Linux host secret must be a regular file: {}",
                path.display()
            )));
        }
        if metadata.permissions().mode() & 0o077 != 0 {
            return Err(HostError::new(format!(
                "Linux host secret has insecure permissions: {}",
                path.display()
            )));
        }
        Ok(())
    }

    /// Synchronizes Linux host secret directory metadata after a mutation.
    fn syncSecretRoot(&self) -> HostResult<()> {
        File::open(&self.secretRoot)?.sync_all()?;
        Ok(())
    }
}

/// Returns the per-user Linux directory used for private host secrets.
fn defaultHostSecretRoot() -> PathBuf {
    if let Some(xdg_state_home) = env::var_os("XDG_STATE_HOME") {
        return PathBuf::from(xdg_state_home)
            .join(app_storage_name())
            .join("secrets");
    }
    let home = env::var_os("HOME").expect("HOME is required for Operit2 host secrets");
    PathBuf::from(home)
        .join(".local")
        .join("state")
        .join(app_storage_name())
        .join("secrets")
}

/// Returns the directory name for this Linux application's data namespace.
pub(super) fn app_storage_name() -> &'static str {
    if env::var_os("OPERIT_DEBUG_VARIANT").as_deref() == Some(std::ffi::OsStr::new("1")) {
        "operit2-debug"
    } else {
        "operit2"
    }
}

impl HostSecretStore for LinuxRuntimeStorageHost {
    /// Reads a private Linux host secret.
    fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>> {
        self.readSecretFile(key)
    }

    /// Writes a private Linux host secret.
    fn writeSecret(&self, key: &str, content: &[u8]) -> HostResult<()> {
        self.writeSecretFile(key, content)
    }

    /// Deletes a private Linux host secret.
    fn deleteSecret(&self, key: &str) -> HostResult<()> {
        self.deleteSecretFile(key)
    }
}

/// Validates a private host secret key.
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
