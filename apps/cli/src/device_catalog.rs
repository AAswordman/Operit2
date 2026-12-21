use std::fs;
use std::path::{Path, PathBuf};

use fs2::FileExt;
#[cfg(target_os = "linux")]
use operit_host_linux_native::LinuxRuntimeStorageHost as NativeRuntimeStorageHost;
#[cfg(target_os = "macos")]
use operit_host_macos_native::MacosRuntimeStorageHost as NativeRuntimeStorageHost;
#[cfg(windows)]
use operit_host_windows_native::WindowsRuntimeStorageHost as NativeRuntimeStorageHost;
use operit_store::db::AppDatabase::DATABASE_VERSION;

/// Resolves the shared device registry path: the Flutter client bootstrap
/// file. Both frontends keep their per-frontend active-identity pointers
/// locally; this file alone lists the identities and base roots of the device.
pub(crate) fn registry_path() -> PathBuf {
    NativeRuntimeStorageHost::defaultRuntimeRoot()
        .parent()
        .map(|root| root.join("client").join("link").join("local_runtime_storage.json"))
        .unwrap_or_else(|| PathBuf::from("local_runtime_storage.json"))
}

/// Returns the legacy CLI storage configuration path (pointer or full format).
pub(crate) fn legacy_cli_storage_path() -> PathBuf {
    crate::bootstrap::cli_storage_config_path()
}

/// Loads the shared device registry, merging the CLI legacy registry into it
/// and rediscovering on-disk identities.
///
/// Merge rules:
/// - identity records merge by id across the CLI registry and this file; the
///   identity entities themselves are never merged here;
/// - base roots fill in only while they are missing: a data-bearing CLI root
///   seeds an empty registry so existing data keeps loading, while a registry
///   with roots (Flutter onboarding confirmed them) stays untouched;
/// - every other Flutter field (`confirmed`, theme, backup directory, active
///   pointer) is preserved verbatim because CLI merges operate on the JSON
///   value instead of a narrowed struct.
pub(crate) fn load_device_registry() -> Result<serde_json::Value, String> {
    load_device_registry_at(
        &registry_path(),
        &legacy_cli_storage_path(),
        &NativeRuntimeStorageHost::defaultRuntimeRoot(),
        &NativeRuntimeStorageHost::defaultWorkspaceRoot(),
    )
}

/// Reads the merged desktop device registry for the Flutter bridge's
/// bootstrap read. The returned JSON is the shared registry document with the
/// CLI legacy registry already merged in, so the GUI sees CLI-registered
/// identities without any frontend-side discovery code.
///
/// Desktop only: the bridge builds this module behind its `desktop-cli`
/// feature; Android keeps the plain client bootstrap behavior.
pub fn read_desktop_device_registry(default_runtime_root: PathBuf) -> Result<String, String> {
    let registry = load_device_registry_at(
        &desktop_registry_path(&default_runtime_root),
        &legacy_cli_storage_path(),
        &default_runtime_root,
        &NativeRuntimeStorageHost::defaultWorkspaceRoot(),
    )?;
    serde_json::to_string(&registry).map_err(|error| error.to_string())
}

/// Resolves the shared registry path beside one explicit default runtime root.
fn desktop_registry_path(defaultRuntimeRoot: &Path) -> PathBuf {
    defaultRuntimeRoot
        .parent()
        .map(|root| root.join("client").join("link").join("local_runtime_storage.json"))
        .unwrap_or_else(|| PathBuf::from("local_runtime_storage.json"))
}

/// Path-parametrized core of [`load_device_registry`] so tests can run without
/// touching the user's real home directories.
pub(crate) fn load_device_registry_at(
    registryPath: &Path,
    cliLegacyPath: &Path,
    defaultRuntimeRoot: &Path,
    defaultWorkspaceRoot: &Path,
) -> Result<serde_json::Value, String> {
    let mut registry = match fs::read_to_string(registryPath) {
        Ok(content) => serde_json::from_str::<serde_json::Value>(&content).map_err(|error| {
            format!("device registry is not valid JSON at {}: {error}", registryPath.display())
        })?,
        Err(_) => {
            // No registry yet: seed one from platform defaults plus whatever
            // the CLI registry recorded, so a CLI-first device hands its
            // identities to the GUI instead of splitting into a new device.
            let mut seeded = seed_registry(defaultRuntimeRoot, defaultWorkspaceRoot);
            merge_cli_legacy_identities(&mut seeded, cliLegacyPath);
            let runtimeRoot = registry_runtime_root(&seeded, defaultRuntimeRoot);
            let discovered = discovered_identity_ids(&runtimeRoot);
            append_discovered(&mut seeded, &runtimeRoot, &discovered);
            save_device_registry_at(registryPath, &seeded)?;
            return Ok(seeded);
        }
    };

    // Roots must be absorbed before the merge slims the legacy CLI file.
    let changedByRoots = fill_blank_roots_from_cli(&mut registry, cliLegacyPath);
    let changedByCli = merge_cli_legacy_identities(&mut registry, cliLegacyPath);
    let runtimeRoot = registry_runtime_root(&registry, defaultRuntimeRoot);
    let discovered = discovered_identity_ids(&runtimeRoot);
    let changedByDiscovery = append_discovered(&mut registry, &runtimeRoot, &discovered);
    if changedByCli || changedByRoots || changedByDiscovery {
        save_device_registry_at(registryPath, &registry)?;
    }
    Ok(registry)
}

/// Builds an empty-but-valid registry document around the platform defaults.
/// `confirmed` starts true so the Dart bootstrap parser accepts a CLI-seeded
/// registry and the GUI attaches the recorded identities instead of treating
/// the device as a fresh install.
fn seed_registry(defaultRuntimeRoot: &Path, defaultWorkspaceRoot: &Path) -> serde_json::Value {
    serde_json::json!({
        "confirmed": true,
        "runtimeRoot": defaultRuntimeRoot.to_string_lossy(),
        "workspaceRoot": defaultWorkspaceRoot.to_string_lossy(),
        "identities": [],
        "updatedAt": operit_host_api::TimeUtils::currentTimeMillis(),
    })
}

/// Reads the registry's base roots, falling back to the platform defaults
/// while they are missing or blank.
fn registry_runtime_root(registry: &serde_json::Value, defaultRuntimeRoot: &Path) -> PathBuf {
    registry
        .get("runtimeRoot")
        .and_then(serde_json::Value::as_str)
        .filter(|root| !root.trim().is_empty())
        .map(PathBuf::from)
        .unwrap_or_else(|| defaultRuntimeRoot.to_path_buf())
}

/// Fills blank registry roots with the CLI registry's data-bearing roots so
/// a registry written before its onboarding confirmation still resolves the
/// directories that actually hold identity data. Returns whether anything
/// changed.
fn fill_blank_roots_from_cli(registry: &mut serde_json::Value, cliLegacyPath: &Path) -> bool {
    let blankRuntime = registry
        .get("runtimeRoot")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .is_empty();
    let blankWorkspace = registry
        .get("workspaceRoot")
        .and_then(serde_json::Value::as_str)
        .map(str::trim)
        .unwrap_or_default()
        .is_empty();
    if !blankRuntime && !blankWorkspace {
        return false;
    }
    let Ok(content) = fs::read_to_string(cliLegacyPath) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) else {
        return false;
    };
    let cliRuntime = data_bearing_root(value.get("runtimeRoot"));
    let cliWorkspace = data_bearing_root(value.get("workspaceRoot"));
    if cliRuntime.is_none() && cliWorkspace.is_none() {
        return false;
    }
    let Some(object) = registry.as_object_mut() else {
        return false;
    };
    let mut changed = false;
    if blankRuntime {
        if let Some(root) = cliRuntime {
            object.insert(
                "runtimeRoot".into(),
                serde_json::Value::String(root.to_string_lossy().into_owned()),
            );
            changed = true;
        }
    }
    if blankWorkspace {
        if let Some(root) = cliWorkspace {
            object.insert(
                "workspaceRoot".into(),
                serde_json::Value::String(root.to_string_lossy().into_owned()),
            );
            changed = true;
        }
    }
    changed
}

/// Reads one legacy roots field only when the directory really exists.
fn data_bearing_root(value: Option<&serde_json::Value>) -> Option<PathBuf> {
    let raw = value?.as_str()?.trim();
    if raw.is_empty() {
        return None;
    }
    let path = PathBuf::from(raw);
    if path.join("identities").is_dir() {
        Some(path)
    } else {
        None
    }
}

/// Unions the CLI legacy registry's identities into the shared registry.
/// Returns whether anything changed.
fn merge_cli_legacy_identities(registry: &mut serde_json::Value, cliLegacyPath: &Path) -> bool {
    let Some(existing) = registry.get_mut("identities").and_then(serde_json::Value::as_array_mut) else {
        return false;
    };
    let Ok(content) = fs::read_to_string(cliLegacyPath) else {
        return false;
    };
    let Ok(value) = serde_json::from_str::<serde_json::Value>(&content) else {
        return false;
    };
    let Some(incoming) = value.get("identities").and_then(serde_json::Value::as_array) else {
        return false;
    };
    let mut changed = false;
    for entry in incoming {
        let Some(id) = entry.get("id").and_then(serde_json::Value::as_str) else {
            continue;
        };
        if existing
            .iter()
            .any(|known| known.get("id").and_then(serde_json::Value::as_str) == Some(id))
        {
            continue;
        }
        existing.push(entry.clone());
        changed = true;
    }
    if changed {
        // Slim the CLI file down to its pointer once the records were
        // absorbed: a stale full-format copy would resurrect identities the
        // user deleted through another frontend.
        if let Some(pointerId) = value.get("activeIdentityId").and_then(serde_json::Value::as_str) {
            if let Err(error) = write_cli_pointer_at(cliLegacyPath, pointerId) {
                eprintln!("slimming the legacy cli registry failed: {error}");
            }
        }
    }
    changed
}

/// Appends on-disk identities that no registry ever recorded. Discovery only
/// adds entries; it never drops or merges existing ones.
fn append_discovered(
    registry: &mut serde_json::Value,
    runtimeRoot: &Path,
    discovered: &[String],
) -> bool {
    if discovered.is_empty() {
        return false;
    }
    let Some(existing) = registry.get_mut("identities").and_then(serde_json::Value::as_array_mut) else {
        return false;
    };
    let mut changed = false;
    for id in discovered {
        if existing
            .iter()
            .any(|known| known.get("id").and_then(serde_json::Value::as_str) == Some(id))
        {
            continue;
        }
        existing.push(serde_json::json!({
            "id": id,
            "name": "",
            "createdAt": identity_dir_created_atMillis(&runtimeRoot.join("identities").join(id)),
        }));
        changed = true;
    }
    changed
}

/// Reads one identity directory's creation time as epoch millis, falling
/// back to the current time so Dart-side validation (createdAt > 0) passes.
fn identity_dir_created_atMillis(dir: &Path) -> i64 {
    let millis = fs::metadata(dir)
        .and_then(|metadata| metadata.modified())
        .ok()
        .and_then(|modified| modified.duration_since(std::time::UNIX_EPOCH).ok())
        .map(|duration| duration.as_millis() as i64)
        .unwrap_or(0);
    if millis > 0 {
        millis
    } else {
        operit_host_api::TimeUtils::currentTimeMillis()
    }
}

/// Lists canonical identity ids with a storage directory under one runtime root.
pub(crate) fn discovered_identity_ids(runtimeRoot: &Path) -> Vec<String> {
    let identitiesDir = runtimeRoot.join("identities");
    let Ok(entries) = fs::read_dir(&identitiesDir) else {
        return Vec::new();
    };
    let mut ids: Vec<String> = entries
        .filter_map(|entry| entry.ok())
        .filter(|entry| entry.path().is_dir())
        .filter_map(|entry| entry.file_name().into_string().ok())
        .filter(|id| is_canonical_identity_id(id) && identity_dir_has_data(&identitiesDir.join(id)))
        .collect();
    ids.sort();
    ids
}

/// Requires one canonical `identity-<uuid>` id so registry ids stay safe paths.
pub(crate) fn is_canonical_identity_id(id: &str) -> bool {
    id.starts_with("identity-")
        && id.len() > "identity-".len()
        && id
            .chars()
            .all(|ch| ch.is_ascii_alphanumeric() || ch == '-' || ch == '_')
}

/// A directory counts as an identity when it holds any identity-scoped state.
fn identity_dir_has_data(path: &Path) -> bool {
    match fs::read_dir(path) {
        Ok(mut entries) => entries.next().is_some(),
        Err(_) => false,
    }
}

/// Persists the registry atomically under a device-level lock so the gateway,
/// short-lived CLI commands and the bridge never interleave writes.
pub(crate) fn save_device_registry_at(
    registryPath: &Path,
    registry: &serde_json::Value,
) -> Result<(), String> {
    if let Some(parent) = registryPath.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let lockPath = registryPath.with_extension("lock");
    let lock = fs::OpenOptions::new()
        .create(true)
        .truncate(false)
        .write(true)
        .open(&lockPath)
        .map_err(|error| error.to_string())?;
    lock.lock_exclusive().map_err(|error| error.to_string())?;
    let content = serde_json::to_string_pretty(registry).map_err(|error| error.to_string())?;
    let staging = registryPath.with_extension("staging");
    fs::write(&staging, content).map_err(|error| error.to_string())?;
    fs::rename(&staging, registryPath).map_err(|error| error.to_string())?;
    let _ = fs::remove_file(&lockPath);
    Ok(())
}

/// Reads the CLI active-identity pointer from the slim pointer file, falling
/// back to the active identity recorded in a legacy full-format config.
pub(crate) fn read_cli_pointer(cliLegacyPath: &Path) -> Option<String> {
    let content = fs::read_to_string(cliLegacyPath).ok()?;
    let value: serde_json::Value = serde_json::from_str(&content).ok()?;
    value
        .get("activeIdentityId")
        .and_then(serde_json::Value::as_str)
        .map(str::to_string)
}

/// Writes the CLI pointer file in the slim pointer-only format.
pub(crate) fn write_cli_pointer_at(cliLegacyPath: &Path, identityId: &str) -> Result<(), String> {
    if let Some(parent) = cliLegacyPath.parent() {
        fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    }
    let pointer = serde_json::json!({
        "pointerVersion": 1,
        "activeIdentityId": identityId,
    });
    fs::write(
        cliLegacyPath,
        serde_json::to_string_pretty(&pointer).map_err(|error| error.to_string())?,
    )
    .map_err(|error| error.to_string())
}

/// Prechecks one identity's chat database against this build's schema version.
///
/// Assembling a core for identity data written by a newer build previously
/// panicked deep inside chat history bootstrap; this converts that failure
/// into an explicit error before any host tree is created. The SQLite header
/// stores `user_version` at offset 60 as one big-endian u32, so a plain header
/// read avoids pulling a database engine into every CLI command.
pub(crate) fn check_identity_database_version(
    baseRuntimeRoot: &Path,
    identityId: &str,
) -> Result<(), String> {
    let database = identity_root(baseRuntimeRoot, identityId)
        .join("data")
        .join("database")
        .join("operit2.sqlite");
    if !database.is_file() {
        return Ok(());
    }
    use std::io::Read;
    let mut file = fs::File::open(&database).map_err(|error| error.to_string())?;
    let mut header = [0u8; 64];
    let mut read = 0usize;
    while read < header.len() {
        let chunk = file.read(&mut header[read..]).map_err(|error| error.to_string())?;
        if chunk == 0 {
            break;
        }
        read += chunk;
    }
    drop(file);
    if read < header.len() {
        return Ok(());
    }
    let actual = u32::from_be_bytes([header[60], header[61], header[62], header[63]]) as i32;
    if actual > DATABASE_VERSION {
        return Err(format!(
            "identity {identityId} data was written by a newer build: chat database version {actual} > supported {DATABASE_VERSION}; upgrade this binary or restore older data"
        ));
    }
    Ok(())
}

/// Appends the canonical identity directory segments to one base root.
#[allow(non_snake_case)]
fn identity_root(baseRoot: &Path, identityId: &str) -> PathBuf {
    baseRoot.join("identities").join(identityId)
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::env;

    /// Builds one isolated scratch tree with the layout the registry expects.
    struct Scratch {
        root: PathBuf,
    }

    impl Scratch {
        fn new(name: &str) -> Self {
            let root = env::temp_dir().join(format!(
                "operit-device-registry-{}-{name}",
                std::process::id()
            ));
            let _ = fs::remove_dir_all(&root);
            fs::create_dir_all(&root).expect("scratch root must be creatable");
            Self { root }
        }

        fn registry_path(&self) -> PathBuf {
            let path = self.root.join("client-link").join("local_runtime_storage.json");
            fs::create_dir_all(path.parent().expect("parent must exist"))
                .expect("client-link dir must be creatable");
            path
        }

        fn cli_legacy_path(&self) -> PathBuf {
            let path = self.root.join("config").join("storage.json");
            fs::create_dir_all(path.parent().expect("parent must exist"))
                .expect("config dir must be creatable");
            path
        }

        fn default_runtime_root(&self) -> PathBuf {
            self.root.join("default-runtime")
        }

        fn default_workspace_root(&self) -> PathBuf {
            self.root.join("default-workspaces")
        }

        fn identity_dir(&self, id: &str) -> PathBuf {
            let dir = self.default_runtime_root().join("identities").join(id);
            fs::create_dir_all(dir.join("data")).expect("identity dir must be creatable");
            dir
        }

        fn write_chat_db(&self, id: &str, userVersion: i32) {
            let database = self.identity_dir(id).join("data").join("database");
            fs::create_dir_all(&database).expect("database dir must be creatable");
            let mut bytes = vec![0u8; 100];
            bytes[60..64].copy_from_slice(&userVersion.to_be_bytes());
            fs::write(database.join("operit2.sqlite"), bytes).expect("db must be writable");
        }
    }

    impl Drop for Scratch {
        fn drop(&mut self) {
            let _ = fs::remove_dir_all(&self.root);
        }
    }

    #[test]
    fn cli_legacy_identities_merge_into_the_shared_registry_without_touching_flutter_fields() {
        let scratch = Scratch::new("merge");
        scratch.identity_dir("identity-cli-one");
        fs::write(
            scratch.registry_path(),
            r#"{"confirmed":true,"runtimeRoot":"<RT>","workspaceRoot":"<WS>","identities":[{"id":"identity-gui","name":"gui","createdAt":2}],"activeIdentityId":"identity-gui","startupThemeMode":"dark","chatBackupDirectory":"/backup"}"#,
        )
        .expect("registry must be writable");
        fs::write(
            scratch.cli_legacy_path(),
            format!(
                r#"{{"runtimeRoot":"{}","workspaceRoot":"{}","activeIdentityId":"identity-cli-one","identities":[{{"id":"identity-cli-one","name":"cli","createdAt":1}}]}}"#,
                scratch.default_runtime_root().display(),
                scratch.default_workspace_root().display(),
            ),
        )
        .expect("cli legacy must be writable");

        let registry = load_device_registry_at(
            &scratch.registry_path(),
            &scratch.cli_legacy_path(),
            &scratch.default_runtime_root(),
            &scratch.default_workspace_root(),
        )
        .expect("load must succeed");

        let ids: Vec<&str> = registry["identities"]
            .as_array()
            .expect("identities array")
            .iter()
            .map(|identity| identity["id"].as_str().expect("id"))
            .collect();
        assert_eq!(ids, vec!["identity-gui", "identity-cli-one"], "union keeps both");
        assert_eq!(registry["confirmed"], true, "flutter fields stay untouched");
        assert_eq!(registry["startupThemeMode"], "dark");
        assert_eq!(registry["runtimeRoot"], "<RT>", "existing registry roots win");
        assert_eq!(registry["activeIdentityId"], "identity-gui", "flutter pointer is flutter-owned");

        let slimmed: serde_json::Value = serde_json::from_str(
            &fs::read_to_string(scratch.cli_legacy_path()).expect("slimmed pointer must be readable"),
        )
        .expect("slimmed cli file must be valid json");
        assert_eq!(
            slimmed.get("activeIdentityId").and_then(serde_json::Value::as_str),
            Some("identity-cli-one"),
            "the pointer survives the slim-down"
        );
        assert!(
            slimmed.get("identities").is_none(),
            "absorbed records must not stay in the cli file or they resurrect deletions"
        );
    }

    #[test]
    fn missing_registry_seeds_from_defaults_and_discovers_disk_identities() {
        let scratch = Scratch::new("seed");
        scratch.identity_dir("identity-ondisk");
        let registry = load_device_registry_at(
            &scratch.registry_path(),
            &scratch.cli_legacy_path(),
            &scratch.default_runtime_root(),
            &scratch.default_workspace_root(),
        )
        .expect("seed must succeed");
        assert_eq!(registry["confirmed"], true, "cli-seeded registries are parseable by dart");
        assert_eq!(
            registry["runtimeRoot"],
            scratch.default_runtime_root().to_string_lossy().as_ref(),
            "roots default to the platform data root"
        );
        let ids: Vec<&str> = registry["identities"]
            .as_array()
            .expect("identities array")
            .iter()
            .map(|identity| identity["id"].as_str().expect("id"))
            .collect();
        assert_eq!(ids, vec!["identity-ondisk"]);
        assert!(scratch.registry_path().is_file(), "seeded registry must persist");
    }

    #[test]
    fn empty_registry_roots_absorb_data_bearing_cli_roots() {
        let scratch = Scratch::new("roots");
        scratch.identity_dir("identity-data");
        fs::write(
            scratch.registry_path(),
            r#"{"confirmed":false,"runtimeRoot":"","workspaceRoot":"","identities":[{"id":"identity-fresh","name":"","createdAt":5}],"activeIdentityId":"identity-fresh"}"#,
        )
        .expect("registry must be writable");
        fs::write(
            scratch.cli_legacy_path(),
            format!(
                r#"{{"runtimeRoot":"{}","workspaceRoot":"{}","activeIdentityId":"identity-data","identities":[{{"id":"identity-data","name":"cli","createdAt":1}}]}}"#,
                scratch.default_runtime_root().display(),
                scratch.default_workspace_root().display(),
            ),
        )
        .expect("cli legacy must be writable");

        let registry = load_device_registry_at(
            &scratch.registry_path(),
            &scratch.cli_legacy_path(),
            &scratch.default_runtime_root(),
            &scratch.default_workspace_root(),
        )
        .expect("load must succeed");
        assert_eq!(
            registry["runtimeRoot"],
            scratch.default_runtime_root().to_string_lossy().as_ref(),
            "empty registry roots absorb the data-bearing cli roots"
        );
        let ids: Vec<&str> = registry["identities"]
            .as_array()
            .expect("identities array")
            .iter()
            .map(|identity| identity["id"].as_str().expect("id"))
            .collect();
        assert_eq!(ids, vec!["identity-fresh", "identity-data"]);
    }

    #[test]
    fn pointer_roundtrip_survives_and_legacy_full_format_is_readable() {
        let scratch = Scratch::new("pointer");
        write_cli_pointer_at(&scratch.cli_legacy_path(), "identity-pointer").expect("write must succeed");
        assert_eq!(
            read_cli_pointer(&scratch.cli_legacy_path()).as_deref(),
            Some("identity-pointer")
        );
        fs::write(
            scratch.cli_legacy_path(),
            r#"{"runtimeRoot":"/data","workspaceRoot":"/ws","activeIdentityId":"identity-legacy","identities":[]}"#,
        )
        .expect("legacy must be writable");
        assert_eq!(read_cli_pointer(&scratch.cli_legacy_path()).as_deref(), Some("identity-legacy"));
    }

    #[test]
    fn database_version_precheck_rejects_only_newer_data() {
        let scratch = Scratch::new("precheck");
        scratch.write_chat_db("identity-old", DATABASE_VERSION - 1);
        scratch.write_chat_db("identity-new", DATABASE_VERSION + 1);
        let baseRoot = scratch.default_runtime_root();
        assert!(
            check_identity_database_version(&baseRoot, "identity-old").is_ok(),
            "older or equal data must assemble"
        );
        assert!(
            check_identity_database_version(&baseRoot, "identity-missing").is_ok(),
            "fresh identities without a database must assemble"
        );
        let error = check_identity_database_version(&baseRoot, "identity-new")
            .expect_err("newer data must be rejected");
        assert!(error.contains("newer build"), "{error}");
    }

    #[test]
    fn canonical_identity_ids_are_safe_path_components() {
        assert!(is_canonical_identity_id("identity-abc123"));
        assert!(!is_canonical_identity_id("identity-"));
        assert!(!is_canonical_identity_id("../../etc"));
        assert!(!is_canonical_identity_id("identity-abc/slash"));
    }
}
