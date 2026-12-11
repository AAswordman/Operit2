//! OpenHarmony application-owned secrets encrypted by a HUKS-managed key.
use fs2::FileExt;
use operit_host_api::{HostError, HostResult, HostSecretStore};
use sha2::{Digest, Sha256};
use std::collections::HashMap;
use std::fs::{self, File, OpenOptions};
use std::io::{Read, Write};
#[cfg(any(target_env = "ohos", all(test, unix)))]
use std::os::unix::fs::{OpenOptionsExt, PermissionsExt};
use std::path::{Path, PathBuf};
use std::sync::{Arc, Mutex, OnceLock, Weak};
use zeroize::Zeroizing;

const MAGIC: &[u8] = b"OPHUKS01";
const MAX_SECRET: usize = 1024 * 1024;
static RUNTIME_LEASES: OnceLock<Mutex<HashMap<PathBuf, Weak<File>>>> = OnceLock::new();

/// Flushes a publication directory on the OpenHarmony filesystem.
#[cfg(target_env = "ohos")]
fn sync_directory(path: &Path) -> HostResult<()> {
    File::open(path)?.sync_all()?;
    Ok(())
}

/// Host-only test fixture; OpenHarmony tests use the real directory flush.
#[cfg(all(test, not(target_env = "ohos")))]
fn sync_directory(_path: &Path) -> HostResult<()> {
    Ok(())
}

/// Stores authenticated ciphertext separately from selectable runtime directories.
#[derive(Clone, Debug)]
pub struct OhosSecretStore {
    directory: PathBuf,
    _runtime_lease: Option<Arc<File>>,
}

impl OhosSecretStore {
    /// Binds both normal runtime and rescue to the application's fixed files directory.
    pub fn new(files_dir: PathBuf) -> HostResult<Self> {
        if !files_dir.is_absolute() {
            return Err(HostError::new(
                "OpenHarmony files directory must be absolute",
            ));
        }
        Ok(Self {
            directory: files_dir.join("host-secrets"),
            _runtime_lease: None,
        })
    }

    /// Prevents separate Core processes from racing over this application's secret domain.
    pub fn for_runtime(files_dir: PathBuf) -> HostResult<Self> {
        let mut store = Self::new(files_dir)?;
        let setup = store.lock()?;
        let directory = fs::canonicalize(&store.directory)?;
        let mut leases = RUNTIME_LEASES
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .map_err(|_| HostError::new("OpenHarmony runtime lease lock is poisoned"))?;
        let lease = match leases.get(&directory).and_then(Weak::upgrade) {
            Some(lease) => lease,
            None => {
                let mut options = OpenOptions::new();
                options.create(true).read(true).write(true);
                #[cfg(any(target_env = "ohos", all(test, unix)))]
                options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
                let file = options.open(directory.join(".runtime.lock"))?;
                if !file.metadata()?.is_file() {
                    return Err(HostError::new(
                        "OpenHarmony runtime lease is not a regular file",
                    ));
                }
                #[cfg(any(target_env = "ohos", all(test, unix)))]
                file.set_permissions(fs::Permissions::from_mode(0o600))?;
                file.try_lock_exclusive().map_err(|error| {
                    HostError::new(format!(
                        "Another OpenHarmony runtime holds the application secret lease: {error}"
                    ))
                })?;
                let lease = Arc::new(file);
                leases.insert(directory, Arc::downgrade(&lease));
                lease
            }
        };
        store._runtime_lease = Some(lease);
        drop(setup);
        Ok(store)
    }

    /// Resolves the same app-owned store from the independent rescue bootstrap root.
    pub fn from_default_runtime(default_runtime: &Path) -> HostResult<Self> {
        let files_dir = default_runtime
            .parent()
            .ok_or_else(|| HostError::new("OpenHarmony default runtime has no files directory"))?;
        Self::new(files_dir.to_path_buf())
    }

    /// Acquires an interprocess lock covering key creation and every secret mutation.
    fn lock(&self) -> HostResult<File> {
        fs::create_dir_all(&self.directory)?;
        if fs::symlink_metadata(&self.directory)?
            .file_type()
            .is_symlink()
        {
            return Err(HostError::new("OpenHarmony secret directory is a symlink"));
        }
        #[cfg(any(target_env = "ohos", all(test, unix)))]
        OpenOptions::new()
            .read(true)
            .custom_flags(libc::O_NOFOLLOW | libc::O_DIRECTORY)
            .open(&self.directory)?
            .set_permissions(fs::Permissions::from_mode(0o700))?;
        let mut options = OpenOptions::new();
        options.create(true).read(true).write(true);
        #[cfg(any(target_env = "ohos", all(test, unix)))]
        options.mode(0o600).custom_flags(libc::O_NOFOLLOW);
        let lock = options.open(self.directory.join(".lock"))?;
        if !lock.metadata()?.is_file() {
            return Err(HostError::new(
                "OpenHarmony secret lock is not a regular file",
            ));
        }
        #[cfg(any(target_env = "ohos", all(test, unix)))]
        lock.set_permissions(fs::Permissions::from_mode(0o600))?;
        lock.lock_exclusive()?;
        Ok(lock)
    }

    /// Maps a valid secret identifier to a private deterministic filename.
    fn path(&self, key: &str) -> HostResult<PathBuf> {
        if key.is_empty()
            || key.len() > 160
            || !key
                .bytes()
                .all(|byte| byte.is_ascii_alphanumeric() || b"._-".contains(&byte))
        {
            return Err(HostError::new("Invalid OpenHarmony secret identifier"));
        }
        let digest = Sha256::digest(key.as_bytes());
        let name = digest
            .iter()
            .map(|byte| format!("{byte:02x}"))
            .collect::<String>();
        Ok(self.directory.join(format!("secret-{name}")))
    }

    /// Checks for any published ciphertext before allowing a missing key to be created.
    fn has_ciphertext(&self) -> HostResult<bool> {
        for entry in fs::read_dir(&self.directory)? {
            if entry?.file_name().to_string_lossy().starts_with("secret-") {
                return Ok(true);
            }
        }
        Ok(false)
    }

    /// Reads a bounded regular ciphertext without following a symbolic link.
    fn read_file(path: &Path) -> HostResult<Option<Vec<u8>>> {
        let mut options = OpenOptions::new();
        options.read(true);
        #[cfg(any(target_env = "ohos", all(test, unix)))]
        options.custom_flags(libc::O_NOFOLLOW | libc::O_NONBLOCK);
        let file = match options.open(path) {
            Ok(file) => file,
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => return Ok(None),
            Err(error) => return Err(error.into()),
        };
        let metadata = file.metadata()?;
        if !metadata.is_file() || metadata.len() > (MAX_SECRET + 64) as u64 {
            return Err(HostError::new("Invalid OpenHarmony secret file"));
        }
        let mut bytes = Vec::new();
        file.take((MAX_SECRET + 65) as u64)
            .read_to_end(&mut bytes)?;
        if bytes.len() > MAX_SECRET + 64 {
            return Err(HostError::new("OpenHarmony secret file is too large"));
        }
        Ok(Some(bytes))
    }

    /// Publishes ciphertext through a flushed same-directory temporary file.
    fn publish(&self, target: &Path, bytes: &[u8]) -> HostResult<()> {
        let mut staging = tempfile::NamedTempFile::new_in(&self.directory)?;
        staging.write_all(bytes)?;
        staging.as_file().sync_all()?;
        staging.persist(target).map_err(|error| {
            HostError::new(format!("Cannot publish OpenHarmony secret: {error}"))
        })?;
        sync_directory(&self.directory)?;
        Ok(())
    }
}

impl HostSecretStore for OhosSecretStore {
    /// Reads and authenticates a stored secret without creating a replacement key.
    fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>> {
        let path = self.path(key)?;
        let _lock = self.lock()?;
        let Some(bytes) = Self::read_file(&path)? else {
            return Ok(None);
        };
        if bytes.len() < MAGIC.len() + 12 + 16 + 1 || !bytes.starts_with(MAGIC) {
            return Err(HostError::new("Invalid OpenHarmony secret envelope"));
        }
        if !huks::exists()? {
            return Err(HostError::new("OpenHarmony secret wrapping key is missing"));
        }
        let nonce = &bytes[MAGIC.len()..MAGIC.len() + 12];
        let mut plain = huks::crypt(false, nonce, key.as_bytes(), &bytes[MAGIC.len() + 12..])?;
        if plain.first() != Some(&1) {
            return Err(HostError::new("Invalid OpenHarmony secret plaintext"));
        }
        plain.remove(0);
        Ok(Some(plain))
    }

    /// Encrypts and durably publishes one secret under the application's HUKS key.
    fn writeSecret(&self, key: &str, content: &[u8]) -> HostResult<()> {
        let path = self.path(key)?;
        if content.len() > MAX_SECRET {
            return Err(HostError::new("OpenHarmony secret is too large"));
        }
        let _lock = self.lock()?;
        if !huks::exists()? {
            if self.has_ciphertext()? {
                return Err(HostError::new("OpenHarmony secret wrapping key is missing"));
            }
            huks::generate()?;
        }
        let mut nonce = [0; 12];
        getrandom::getrandom(&mut nonce)
            .map_err(|error| HostError::new(format!("Cannot generate secret nonce: {error}")))?;
        let mut plain = Zeroizing::new(Vec::with_capacity(content.len() + 1));
        plain.push(1);
        plain.extend_from_slice(content);
        let cipher = huks::crypt(true, &nonce, key.as_bytes(), &plain)?;
        let mut envelope = Vec::with_capacity(MAGIC.len() + nonce.len() + cipher.len());
        envelope.extend_from_slice(MAGIC);
        envelope.extend_from_slice(&nonce);
        envelope.extend_from_slice(&cipher);
        self.publish(&path, &envelope)
    }

    /// Deletes one ciphertext while retaining the shared wrapping key.
    fn deleteSecret(&self, key: &str) -> HostResult<()> {
        let path = self.path(key)?;
        let _lock = self.lock()?;
        match fs::remove_file(path) {
            Ok(()) => sync_directory(&self.directory),
            Err(error) if error.kind() == std::io::ErrorKind::NotFound => Ok(()),
            Err(error) => Err(error.into()),
        }
    }
}

#[cfg(target_env = "ohos")]
mod huks {
    use operit_host_api::{HostError, HostResult};
    use std::{
        ffi::{c_char, c_void},
        ptr,
    };

    const ALIAS: &[u8] = b"operit.host-secrets.aes-gcm.v1";
    const UINT: u32 = 2 << 28;
    const BYTES: u32 = 5 << 28;
    const MISSING: i32 = 12000011;

    #[repr(C)]
    struct ResultCode {
        code: i32,
        message: *const c_char,
        data: *mut u8,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Blob {
        size: u32,
        data: *mut u8,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    union Value {
        number: u32,
        wide: u64,
        blob: Blob,
    }
    #[repr(C)]
    #[derive(Clone, Copy)]
    struct Param {
        tag: u32,
        value: Value,
    }
    #[cfg(target_pointer_width = "64")]
    const _: () = {
        assert!(std::mem::size_of::<ResultCode>() == 24);
        assert!(std::mem::size_of::<Blob>() == 16);
        assert!(std::mem::size_of::<Param>() == 24);
        assert!(std::mem::align_of::<Param>() == 8);
        assert!(std::mem::offset_of!(ResultCode, message) == 8);
        assert!(std::mem::offset_of!(ResultCode, data) == 16);
        assert!(std::mem::offset_of!(Blob, data) == 8);
        assert!(std::mem::offset_of!(Param, value) == 8);
    };

    #[link(name = "huks_ndk.z")]
    extern "C" {
        fn OH_Huks_InitParamSet(set: *mut *mut c_void) -> ResultCode;
        fn OH_Huks_AddParams(set: *mut c_void, params: *const Param, count: u32) -> ResultCode;
        fn OH_Huks_BuildParamSet(set: *mut *mut c_void) -> ResultCode;
        fn OH_Huks_FreeParamSet(set: *mut *mut c_void);
        fn OH_Huks_IsKeyItemExist(alias: *const Blob, params: *const c_void) -> ResultCode;
        fn OH_Huks_GenerateKeyItem(
            alias: *const Blob,
            params: *const c_void,
            out: *mut c_void,
        ) -> ResultCode;
        fn OH_Huks_InitSession(
            alias: *const Blob,
            params: *const c_void,
            handle: *mut Blob,
            token: *mut Blob,
        ) -> ResultCode;
        fn OH_Huks_FinishSession(
            handle: *const Blob,
            params: *const c_void,
            input: *const Blob,
            output: *mut Blob,
        ) -> ResultCode;
        fn OH_Huks_AbortSession(handle: *const Blob, params: *const c_void) -> ResultCode;
    }

    /// Checks an HUKS status without exposing secrets or platform-owned messages.
    fn check(result: ResultCode, action: &str) -> HostResult<()> {
        if result.code == 0 {
            Ok(())
        } else {
            Err(HostError::new(format!(
                "OpenHarmony HUKS {action} failed: {}",
                result.code
            )))
        }
    }

    /// Borrows bytes for the duration of a synchronous HUKS call.
    fn blob(bytes: &[u8]) -> Blob {
        Blob {
            size: bytes.len() as u32,
            data: bytes.as_ptr() as *mut u8,
        }
    }

    /// Constructs one numeric HUKS parameter.
    fn number(tag: u32, number: u32) -> Param {
        Param {
            tag: UINT | tag,
            value: Value { number },
        }
    }

    /// Constructs one HUKS byte-string parameter.
    fn bytes(tag: u32, value: &[u8]) -> Param {
        Param {
            tag: BYTES | tag,
            value: Value { blob: blob(value) },
        }
    }

    struct ParamSet(*mut c_void);
    impl ParamSet {
        /// Builds an owned HUKS parameter set and releases partial allocations on error.
        fn new(params: &[Param]) -> HostResult<Self> {
            let mut set = Self(ptr::null_mut());
            unsafe {
                check(OH_Huks_InitParamSet(&mut set.0), "parameter initialization")?;
                check(
                    OH_Huks_AddParams(set.0, params.as_ptr(), params.len() as u32),
                    "parameters",
                )?;
                check(OH_Huks_BuildParamSet(&mut set.0), "parameter construction")?;
            }
            Ok(set)
        }
    }
    impl Drop for ParamSet {
        /// Releases the native parameter allocation.
        fn drop(&mut self) {
            unsafe { OH_Huks_FreeParamSet(&mut self.0) }
        }
    }

    /// Distinguishes a missing key from HUKS service and permission failures.
    pub fn exists() -> HostResult<bool> {
        let result = unsafe { OH_Huks_IsKeyItemExist(&blob(ALIAS), ptr::null()) };
        match result.code {
            0 => Ok(true),
            MISSING => Ok(false),
            _ => {
                check(result, "key lookup")?;
                unreachable!()
            }
        }
    }

    /// Generates the application-owned AES key while the caller holds the file lock.
    pub fn generate() -> HostResult<()> {
        let params = ParamSet::new(&[
            number(1, 20),
            number(2, 3),
            number(3, 256),
            number(5, 0),
            number(6, 32),
        ])?;
        unsafe {
            check(
                OH_Huks_GenerateKeyItem(&blob(ALIAS), params.0, ptr::null_mut()),
                "key generation",
            )
        }
    }

    /// Performs authenticated AES-GCM using an opaque HUKS-managed wrapping key.
    pub fn crypt(encrypt: bool, nonce: &[u8], aad: &[u8], input: &[u8]) -> HostResult<Vec<u8>> {
        if nonce.len() != 12 || (!encrypt && input.len() < 16) {
            return Err(HostError::new(
                "Invalid OpenHarmony secret encryption parameters",
            ));
        }
        let mut params = vec![
            number(1, 20),
            number(2, if encrypt { 1 } else { 2 }),
            number(3, 256),
            number(5, 0),
            number(6, 32),
            bytes(9, nonce),
            bytes(8, aad),
        ];
        let data = if encrypt {
            input
        } else {
            params.push(bytes(10009, &input[input.len() - 16..]));
            &input[..input.len() - 16]
        };
        let params = ParamSet::new(&params)?;
        let mut handle_bytes = [0u8; 8];
        let mut handle = Blob {
            size: handle_bytes.len() as u32,
            data: handle_bytes.as_mut_ptr(),
        };
        unsafe {
            check(
                OH_Huks_InitSession(&blob(ALIAS), params.0, &mut handle, ptr::null_mut()),
                "session initialization",
            )?;
        }
        let mut output = vec![0u8; data.len() + if encrypt { 16 } else { 0 }];
        let mut out = Blob {
            size: output.len() as u32,
            data: output.as_mut_ptr(),
        };
        let result = unsafe { OH_Huks_FinishSession(&handle, params.0, &blob(data), &mut out) };
        if result.code != 0 {
            unsafe {
                OH_Huks_AbortSession(&handle, params.0);
            }
            check(result, "authenticated encryption")?;
        }
        if out.size as usize != output.len() {
            return Err(HostError::new("Invalid HUKS output size"));
        }
        Ok(output)
    }
}

#[cfg(all(test, not(target_env = "ohos")))]
mod huks {
    use operit_host_api::{HostError, HostResult};
    use sha2::{Digest, Sha256};
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    pub static EXISTS: AtomicBool = AtomicBool::new(false);
    pub static GENERATIONS: AtomicUsize = AtomicUsize::new(0);
    /// Models the presence of a platform key for filesystem lifecycle tests.
    pub fn exists() -> HostResult<bool> {
        Ok(EXISTS.load(Ordering::SeqCst))
    }
    /// Records key generation without implementing platform encryption.
    pub fn generate() -> HostResult<()> {
        GENERATIONS.fetch_add(1, Ordering::SeqCst);
        EXISTS.store(true, Ordering::SeqCst);
        Ok(())
    }
    /// Provides deterministic test-only authentication for corruption and AAD checks.
    pub fn crypt(encrypt: bool, nonce: &[u8], aad: &[u8], input: &[u8]) -> HostResult<Vec<u8>> {
        let plain = if encrypt {
            input
        } else {
            input
                .get(
                    ..input
                        .len()
                        .checked_sub(16)
                        .ok_or_else(|| HostError::new("short"))?,
                )
                .ok_or_else(|| HostError::new("short"))?
        };
        let mut hash = Sha256::new();
        hash.update(nonce);
        hash.update(aad);
        hash.update(plain);
        let tag = hash.finalize();
        if !encrypt && input[plain.len()..] != tag[..16] {
            return Err(HostError::new("authentication failed"));
        }
        let mut out = plain.to_vec();
        if encrypt {
            out.extend_from_slice(&tag[..16]);
        }
        Ok(out)
    }
}

#[cfg(all(test, not(target_env = "ohos")))]
mod tests {
    use super::*;
    use std::sync::atomic::Ordering;
    /// Checks replacement, concurrent writers, authentication failures and missing HUKS keys.
    #[test]
    fn fixed_store_is_durable_and_preserves_corrupt_secrets() {
        let directory = tempfile::tempdir().unwrap();
        let store = OhosSecretStore::new(directory.path().to_path_buf()).unwrap();
        huks::EXISTS.store(false, Ordering::SeqCst);
        huks::GENERATIONS.store(0, Ordering::SeqCst);
        assert!(store.readSecret("a").unwrap().is_none());
        std::thread::scope(|scope| {
            for i in 0..8 {
                let store = store.clone();
                scope.spawn(move || store.writeSecret(&format!("key-{i}"), &[i]).unwrap());
            }
        });
        assert_eq!(huks::GENERATIONS.load(Ordering::SeqCst), 1);
        for i in 0..8 {
            assert_eq!(
                store.readSecret(&format!("key-{i}")).unwrap(),
                Some(vec![i])
            );
        }
        store.writeSecret("a", b"first").unwrap();
        store.writeSecret("a", b"replacement").unwrap();
        let rescue =
            OhosSecretStore::from_default_runtime(&directory.path().join("runtime")).unwrap();
        assert_eq!(rescue.directory, store.directory);
        assert_eq!(
            rescue.readSecret("a").unwrap(),
            Some(b"replacement".to_vec())
        );
        assert!(store.writeSecret("../escape", b"bad").is_err());
        assert!(store.writeSecret("a", &vec![0; MAX_SECRET + 1]).is_err());
        assert_eq!(
            rescue.readSecret("a").unwrap(),
            Some(b"replacement".to_vec())
        );
        let path = store.path("a").unwrap();
        let mut data = fs::read(&path).unwrap();
        fs::copy(&path, store.path("other").unwrap()).unwrap();
        assert!(store.readSecret("other").is_err());
        let last = data.len() - 1;
        data[last] ^= 1;
        fs::write(&path, &data).unwrap();
        assert!(store.readSecret("a").is_err());
        assert_eq!(fs::read(&path).unwrap(), data);
        huks::EXISTS.store(false, Ordering::SeqCst);
        assert!(store.writeSecret("new", b"must-not-regenerate").is_err());
        assert!(store.readSecret("a").is_err());
        assert_eq!(fs::read(&path).unwrap(), data);
    }

    /// Lets a separate test process attempt to acquire the same application lease.
    #[test]
    fn runtime_lease_child_probe() {
        let Some(directory) = std::env::var_os("OPERIT_OHOS_LEASE_TEST_DIR") else {
            return;
        };
        if std::env::var_os("OPERIT_OHOS_LEASE_ABRUPT_EXIT").is_some() {
            let _lease = OhosSecretStore::for_runtime(PathBuf::from(directory)).unwrap();
            std::process::exit(37);
        }
        let expected = std::env::var("OPERIT_OHOS_LEASE_TEST_ALLOWED").unwrap() == "yes";
        assert_eq!(
            OhosSecretStore::for_runtime(PathBuf::from(directory)).is_ok(),
            expected
        );
    }

    /// Verifies same-process owners share one lease and different processes cannot race.
    #[test]
    fn runtime_secret_domain_is_exclusive_between_processes() {
        let directory = tempfile::tempdir().unwrap();
        let first = OhosSecretStore::for_runtime(directory.path().to_path_buf()).unwrap();
        let second = OhosSecretStore::for_runtime(directory.path().to_path_buf()).unwrap();
        let probe = |allowed: bool| {
            let result = std::process::Command::new(std::env::current_exe().unwrap())
                .args([
                    "--exact",
                    "secrets::tests::runtime_lease_child_probe",
                    "--nocapture",
                ])
                .env("OPERIT_OHOS_LEASE_TEST_DIR", directory.path())
                .env(
                    "OPERIT_OHOS_LEASE_TEST_ALLOWED",
                    if allowed { "yes" } else { "no" },
                )
                .output()
                .unwrap();
            assert!(
                result.status.success(),
                "child failed: {}",
                String::from_utf8_lossy(&result.stderr)
            );
            assert!(String::from_utf8_lossy(&result.stdout).contains("1 passed"));
        };
        probe(false);
        drop(first);
        probe(false);
        drop(second);
        probe(true);
    }

    /// Lets the operating system release a runtime lease after an abrupt process exit.
    #[test]
    fn runtime_secret_domain_recovers_after_process_exit() {
        let directory = tempfile::tempdir().unwrap();
        let result = std::process::Command::new(std::env::current_exe().unwrap())
            .args([
                "--exact",
                "secrets::tests::runtime_lease_child_probe",
                "--nocapture",
            ])
            .env("OPERIT_OHOS_LEASE_TEST_DIR", directory.path())
            .env("OPERIT_OHOS_LEASE_ABRUPT_EXIT", "1")
            .output()
            .unwrap();
        assert_eq!(result.status.code(), Some(37));
        assert!(OhosSecretStore::for_runtime(directory.path().to_path_buf()).is_ok());
    }

    /// Rejects linked lock and ciphertext paths without accessing their targets.
    #[cfg(unix)]
    #[test]
    fn symlinks_cannot_redirect_lock_or_secret_access() {
        use std::os::unix::fs::symlink;
        let directory = tempfile::tempdir().unwrap();
        let store = OhosSecretStore::new(directory.path().to_path_buf()).unwrap();
        fs::create_dir_all(&store.directory).unwrap();
        let outside = directory.path().join("outside");
        fs::write(&outside, b"untouched").unwrap();
        let lock = store.directory.join(".lock");
        symlink(&outside, &lock).unwrap();
        assert!(store.writeSecret("a", b"x").is_err());
        fs::remove_file(lock).unwrap();
        symlink(&outside, store.path("a").unwrap()).unwrap();
        assert!(store.readSecret("a").is_err());
        fs::remove_file(store.path("a").unwrap()).unwrap();
        symlink(&outside, store.directory.join(".runtime.lock")).unwrap();
        assert!(OhosSecretStore::for_runtime(directory.path().to_path_buf()).is_err());
        assert_eq!(fs::read(outside).unwrap(), b"untouched");
    }
}
