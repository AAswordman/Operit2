//! Flutter's native identity registry and offline identity discovery share one storage contract.
use super::{
    checked_descendant, is_storage_link, text, NativeRuntimeStorageHost, RescueRoots, RuntimeStorageHost,
};
use operit_host_api::RuntimeStorageLayout::{CLIENT_RUNTIME_BOOTSTRAP_PATH, SQLITE_DATABASE_PATH};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::collections::{BTreeMap, BTreeSet};
use std::fs;
use std::io::Read;
use std::path::{Path, PathBuf};
use std::time::{SystemTime, UNIX_EPOCH};

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
pub mod desktop;

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct Identity {
    pub id: String,
    pub name: String,
    pub created_at: i64,
}

#[derive(PartialEq, Serialize, Deserialize)]
struct Descriptor {
    #[serde(flatten)]
    identity: Identity,
    #[serde(default)]
    pending: bool,
    #[serde(default)]
    has_workspace: bool,
}

#[derive(Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
struct Registry {
    confirmed: bool,
    runtime_root: PathBuf,
    workspace_root: PathBuf,
    identities: Vec<Identity>,
    active_identity_id: String,
    updated_at: i64,
    #[serde(flatten)]
    settings: BTreeMap<String, Value>,
}

/// Matches the single safe path segment accepted by RuntimeIdentity in Flutter.
pub(super) fn valid_id(id: &str) -> bool {
    id.strip_prefix("identity-").is_some_and(|s| {
        !s.is_empty()
            && s.bytes()
                .all(|b| b.is_ascii_lowercase() || b.is_ascii_digit() || b == b'-')
    })
}

/// Converts only iOS application-container paths, including records restored from archives.
pub(super) fn map_roots(default_runtime: &Path, value: &mut Value, persist: bool) -> Result<(), String> {
    #[cfg(target_os = "ios")]
    for key in ["runtimeRoot", "workspaceRoot"] {
        let path = value[key].as_str().ok_or("Missing storage root")?;
        value[key] = Value::String(super::ios_roots::root(default_runtime, path, persist)?);
    }
    #[cfg(not(target_os = "ios"))]
    let _ = (default_runtime, value, persist);
    Ok(())
}

/// Opens the registry's fixed client namespace without creating a runtime or database.
fn client(default_runtime: &Path) -> Result<NativeRuntimeStorageHost, String> {
    let base = default_runtime
        .parent()
        .ok_or("Missing application directory")?
        .join("client");
    checked_descendant(&base, "link/local_runtime_storage.json")?;
    Ok(NativeRuntimeStorageHost::new(
        base.clone(),
        base.join("workspaces"),
    ))
}

/// Distinguishes a missing registry from unreadable or damaged records.
fn raw(default_runtime: &Path) -> Result<Option<Vec<u8>>, String> {
    let storage = client(default_runtime)?;
    if !storage.exists(CLIENT_RUNTIME_BOOTSTRAP_PATH).map_err(text)? {
        return Ok(None);
    }
    storage
        .readBytes(CLIENT_RUNTIME_BOOTSTRAP_PATH)
        .map(Some)
        .map_err(text)
}

/// Publishes one complete record after the staged file and directory have been flushed.
fn publish(host: &NativeRuntimeStorageHost, path: &str, bytes: &[u8]) -> Result<(), String> {
    let mut staged = host
        .openWriteSession(path)
        .map_err(text)?
        .ok_or("Atomic storage writes unavailable")?;
    staged.writeChunk(bytes).map_err(text)?;
    staged.commit().map_err(text)
}

/// Finds historical ownership even when the registry was lost before onboarding completed.
fn has_history(runtime: &Path, workspaces: &Path) -> Result<bool, String> {
    for root in [runtime, workspaces] {
        let directory = checked_descendant(root, "identities")?;
        if directory.try_exists().map_err(text)? {
            for entry in fs::read_dir(directory).map_err(text)? {
                if entry.map_err(text)?.file_name() != super::ARCHIVE_STAGING_DIRECTORY_NAME {
                    return Ok(true);
                }
            }
        }
    }
    checked_descendant(runtime, "data")?.try_exists().map_err(text)
}

/// Validates the entire registry before using any field as a storage path or migrating it.
fn decode(default_runtime: &Path, bytes: &[u8]) -> Result<Registry, String> {
    let mut value: Value = serde_json::from_slice(bytes).map_err(text)?;
    map_roots(default_runtime, &mut value, false)?;
    let record: Registry = serde_json::from_value(value).map_err(text)?;
    record.validate()?;
    Ok(record)
}

impl Registry {
    /// Enforces the same identity and root contract for device imports and client writes.
    fn validate(&self) -> Result<(), String> {
        let mut ids = BTreeSet::new();
        for identity in &self.identities {
            if !valid_id(&identity.id)
                || !ids.insert(&identity.id)
                || identity.created_at <= 0
                || identity.name.trim().encode_utf16().count() > 80
            {
                return Err("Invalid runtime identity registry".into());
            }
        }
        if !ids.contains(&self.active_identity_id)
            || (self.confirmed && (!self.runtime_root.is_absolute() || !self.workspace_root.is_absolute()))
        {
            return Err("Invalid runtime identity or storage roots".into());
        }
        if self
            .settings
            .get("startupThemeMode")
            .is_some_and(|v| !v.is_null() && !matches!(v.as_str(), Some("dark" | "light" | "system")))
            || self
                .settings
                .get("chatBackupDirectory")
                .is_some_and(|v| !v.is_null() && !v.is_string())
        {
            return Err("Invalid runtime bootstrap settings".into());
        }
        Ok(())
    }
}

/// Resolves an identity database through the same path constant as the native runtime.
fn database(root: &Path) -> Result<PathBuf, String> {
    checked_descendant(
        root,
        SQLITE_DATABASE_PATH
            .strip_prefix("runtime/")
            .expect("Runtime database namespace"),
    )
}

/// Reads an existing descriptor without treating malformed metadata as a new user.
fn descriptor(root: &Path, id: &str) -> Result<Option<Descriptor>, String> {
    let path = checked_descendant(root, "identity.json")?;
    if !path.try_exists().map_err(text)? {
        return Ok(None);
    }
    let record: Descriptor = serde_json::from_slice(&fs::read(path).map_err(text)?).map_err(text)?;
    if record.identity.id != id
        || record.identity.created_at <= 0
        || record.identity.name.trim().encode_utf16().count() > 80
    {
        return Err(format!("Invalid identity descriptor for {id}"));
    }
    Ok(Some(record))
}

/// Allows a missing database only for an explicitly created identity with no runtime data yet.
pub fn check_identity(root: &Path, workspace: &Path) -> Result<(), String> {
    let id = root
        .file_name()
        .and_then(|name| name.to_str())
        .filter(|id| valid_id(id))
        .ok_or("Invalid identity directory")?;
    let record = descriptor(root, id)?;
    if record.as_ref().is_some_and(|d| d.has_workspace) && !workspace.try_exists().map_err(text)? {
        return Err(format!("Missing identity workspace: {}", workspace.display()));
    }
    let db = database(root)?;
    if db.try_exists().map_err(text)? {
        let info = fs::metadata(&db).map_err(text)?;
        // Reject empty and unrelated files before SQLite can initialize them as a new store.
        if info.is_file() && info.len() >= 100 {
            let mut header = [0u8; 16];
            fs::File::open(&db)
                .and_then(|mut file| file.read_exact(&mut header))
                .map_err(text)?;
            if &header == b"SQLite format 3\0" {
                return Ok(());
            }
        }
    } else if record.is_some_and(|record| record.pending) && !root.join("data").try_exists().map_err(text)? {
        return Ok(());
    }
    Err(format!(
        "Missing or incomplete identity database: {}",
        db.display()
    ))
}

impl Registry {
    /// Verifies an existing selection before publishing any changed paths or identity metadata.
    fn validate_selection(&self, default_runtime: &Path) -> Result<(), String> {
        if !self.confirmed {
            return require_first_run(default_runtime);
        }
        let relative = format!("identities/{}", self.active_identity_id);
        let workspace = checked_descendant(&self.workspace_root, &relative)?;
        let root = checked_descendant(&self.runtime_root, &relative)?;
        check_identity(&root, &workspace)
    }

    /// Writes descriptors for existing databases and explicitly created identities only.
    fn save_identities(&self, created: &BTreeSet<&str>, include: impl Fn(&Identity) -> bool) -> Result<(), String> {
        if !self.confirmed {
            return Ok(());
        }
        let host = NativeRuntimeStorageHost::new(self.runtime_root.clone(), self.workspace_root.clone());
        for identity in &self.identities {
            if !include(identity) { continue; }
            let relative = format!("identities/{}", identity.id);
            let root = checked_descendant(&self.runtime_root, &relative)?;
            let previous = descriptor(&root, &identity.id)?;
            let pending = !database(&root)?.try_exists().map_err(text)?;
            if pending
                && !created.contains(identity.id.as_str())
                && !previous.as_ref().is_some_and(|record| record.pending)
            {
                continue;
            }
            let workspace = checked_descendant(&self.workspace_root, &relative)?;
            let has_workspace =
                previous.as_ref().is_some_and(|d| d.has_workspace) || workspace.try_exists().map_err(text)?;
            let next = Descriptor {
                identity: identity.clone(),
                pending,
                has_workspace,
            };
            if previous.as_ref() != Some(&next) {
                publish(
                    &host,
                    &format!("runtime/{relative}/identity.json"),
                    &serde_json::to_vec(&next).map_err(text)?,
                )?;
            }
        }
        Ok(())
    }

    /// Encodes the Host-owned on-disk representation without exposing relative roots to Flutter.
    fn persist(&self, default_runtime: &Path) -> Result<(), String> {
        let mut value = serde_json::to_value(self).map_err(text)?;
        map_roots(default_runtime, &mut value, true)?;
        publish(
            &client(default_runtime)?,
            CLIENT_RUNTIME_BOOTSTRAP_PATH,
            &serde_json::to_vec(&value).map_err(text)?,
        )
    }
}

/// Stops unconfirmed onboarding when an earlier installation still owns files.
fn require_first_run(default_runtime: &Path) -> Result<(), String> {
    if has_history(default_runtime, &default_runtime.with_file_name("workspaces"))? {
        return Err("Existing identity data requires recovery before setup".into());
    }
    Ok(())
}

/// Checks startup while the Host can still release its lease and enter offline maintenance.
pub fn check_startup(default_runtime: &Path) -> Result<(), String> {
    match raw(default_runtime)? {
        None => require_first_run(default_runtime),
        Some(bytes) => decode(default_runtime, &bytes)?.validate_selection(default_runtime),
    }
}

/// Serializes registry changes and descriptor repairs across processes, including atomic replaces.
fn registry_lock(default_runtime: &Path) -> Result<fs::File, String> {
    let root = super::application_root(default_runtime)?;
    fs::create_dir_all(&root).map_err(text)?;
    let path = checked_descendant(&root, ".operit-identities.lock")?;
    let file = super::private_file(&path, false)?;
    fs2::FileExt::try_lock_exclusive(&file)
        .map_err(|error| format!("Cannot lock the identity registry: {error}"))?;
    Ok(file)
}

/// Loads a safe selection and migrates legacy on-disk records only after validating ownership.
pub fn read(default_runtime: &Path) -> Result<Option<String>, String> {
    let _lock = registry_lock(default_runtime)?;
    let Some(bytes) = raw(default_runtime)? else {
        require_first_run(default_runtime)?;
        return Ok(None);
    };
    let record = decode(default_runtime, &bytes)?;
    record.validate_selection(default_runtime)?;
    record.save_identities(&BTreeSet::new(), |item| item.id == record.active_identity_id)?;
    #[cfg(target_os = "ios")]
    {
        let original: Value = serde_json::from_slice(&bytes).map_err(text)?;
        let mut normalized = original.clone();
        map_roots(default_runtime, &mut normalized, true)?;
        if normalized != original {
            record.persist(default_runtime)?;
        }
    }
    serde_json::to_string(&record).map(Some).map_err(text)
}

/// Permits new storage only on first confirmation or explicit addition to a valid registry.
pub fn write(default_runtime: &Path, content: &str) -> Result<(), String> {
    let _lock = registry_lock(default_runtime)?;
    let mut next = decode(default_runtime, content.as_bytes())?;
    let saved = raw(default_runtime)?
        .map(|bytes| decode(default_runtime, &bytes))
        .transpose()?;
    if let Some(expected) = next.settings.remove("expectedUpdatedAt") {
        if expected != json!(saved.as_ref().map(|record| record.updated_at)) {
            return Err("The identity registry changed. Reload before saving.".into());
        }
    }
    commit(default_runtime, saved.as_ref(), &next)
}

/// Checks ownership and publishes a validated change while the caller holds the registry lock.
fn commit(default_runtime: &Path, saved: Option<&Registry>, next: &Registry) -> Result<(), String> {
    let mut created = BTreeSet::new();
    if let Some(previous) = saved.filter(|r| r.confirmed) {
        if !next.confirmed {
            return Err("Cannot reset a confirmed registry during startup".into());
        }
        for identity in &next.identities {
            if !previous.identities.iter().any(|old| old.id == identity.id) {
                if previous.active_identity_id != next.active_identity_id
                    || checked_descendant(&next.runtime_root, &format!("identities/{}", identity.id))?
                        .try_exists()
                        .map_err(text)?
                {
                    return Err("Existing identities must be registered through data rescue".into());
                }
                created.insert(identity.id.as_str());
            }
        }
    } else {
        require_first_run(default_runtime)?;
        if next.confirmed {
            if has_history(&next.runtime_root, &next.workspace_root)? {
                return Err("The selected directories already contain identity data".into());
            }
            created.insert(next.active_identity_id.as_str());
        }
    }
    if next.confirmed && !created.contains(next.active_identity_id.as_str()) {
        next.validate_selection(default_runtime)?;
    }
    // An unchanged inactive identity must not prevent a healthy identity from saving settings.
    next.save_identities(&created, |item| {
        item.id == next.active_identity_id || saved.is_none_or(|previous| {
            previous.runtime_root != next.runtime_root || previous.workspace_root != next.workspace_root
                || !previous.identities.contains(item)
        })
    })?;
    next.persist(default_runtime)
}

/// Reads one recoverable database without running Core, database creation or migrations.
fn inspect(runtime: &Path, id: &str) -> Result<(Identity, i64, u64), String> {
    if !valid_id(id) {
        return Err("Invalid recovery identity".into());
    }
    let root = checked_descendant(runtime, &format!("identities/{id}"))?;
    let path = database(&root)?;
    let info = fs::metadata(&path).map_err(text)?;
    if !info.is_file() {
        return Err("Invalid identity database".into());
    }
    let count = operit_host_native_storage::read_only_chat_count(&path).map_err(text)?;
    let identity = match descriptor(&root, id)? {
        Some(record) => record.identity,
        // Pre-descriptor releases recorded the identifier only in the directory name.
        None => Identity {
            id: id.to_owned(),
            name: String::new(),
            created_at: millis(info.modified().map_err(text)?)?,
        },
    };
    Ok((identity, count, info.len()))
}

/// Converts file and recovery timestamps into Flutter registry milliseconds.
fn millis(time: SystemTime) -> Result<i64, String> {
    i64::try_from(time.duration_since(UNIX_EPOCH).map_err(text)?.as_millis()).map_err(text)
}

/// Lists selectable local identities, never following directory aliases or auto-selecting one.
pub(super) fn candidates(runtime: &Path) -> Result<Vec<Value>, String> {
    let directory = checked_descendant(runtime, "identities")?;
    let mut entries = Vec::new();
    if !directory.try_exists().map_err(text)? {
        return Ok(entries);
    }
    for entry in fs::read_dir(&directory).map_err(text)? {
        let entry = entry.map_err(text)?;
        let Some(id) = entry.file_name().to_str().map(str::to_owned) else {
            continue;
        };
        let metadata = fs::symlink_metadata(entry.path()).map_err(text)?;
        if !valid_id(&id) || !metadata.is_dir() || is_storage_link(&metadata) {
            continue;
        }
        match inspect(runtime, &id) {
            Ok((identity, count, size)) => {
                entries.push(json!({"id":id, "name":identity.name, "chatCount":count, "databaseBytes":size}))
            }
            Err(error) => entries.push(json!({"id":id, "error":error})),
        }
    }
    entries.sort_by(|a, b| a["id"].as_str().cmp(&b["id"].as_str()));
    Ok(entries)
}

/// Re-registers only the confirmed selection and preserves the previous registry for inspection.
pub(super) fn recover(default_runtime: &Path, roots: RescueRoots, id: &str, scoped: bool) -> Result<Value, String> {
    let (identity, _, _) = inspect(&roots.runtime_root, id)?;
    let bytes = raw(default_runtime)?;
    let now = millis(SystemTime::now())?;
    let mut record = match bytes.as_deref().map(|data| decode(default_runtime, data)) {
        Some(Ok(record)) if record.confirmed => record,
        _ => Registry {
            confirmed: true,
            runtime_root: roots.runtime_root,
            workspace_root: roots.workspace_root,
            identities: Vec::new(),
            active_identity_id: id.to_owned(),
            updated_at: now,
            settings: BTreeMap::new(),
        },
    };
    if !record.identities.iter().any(|item| item.id == id) {
        record.identities.push(identity);
    }
    record.active_identity_id = id.to_owned();
    record.updated_at = now;
    record.validate_selection(default_runtime)?;
    if let Some(previous) = bytes {
        let copy = format!("runtime/link/local_runtime_storage.{}.json", uuid::Uuid::new_v4());
        publish(&client(default_runtime)?, &copy, &previous)?;
    }
    record.save_identities(&BTreeSet::new(), |item| !scoped || item.id == id)?;
    record.persist(default_runtime)?;
    Ok(json!({"activeIdentityId": id}))
}

/// Reads only the selected identity's descriptors under the exclusive maintenance lease.
pub(super) fn plugins(default_runtime: &Path, request: &Value) -> Result<Value, String> {
    let registry = confirmed_registry(default_runtime)?;
    let relative = format!("identities/{}", registry.active_identity_id);
    let root = checked_descendant(&registry.runtime_root, &relative)?;
    plugins_at(root, registry.workspace_root.join(relative), request)
}

/// Uses only a confirmed, structurally valid registry as the identity authority.
fn confirmed_registry(default_runtime: &Path) -> Result<Registry, String> {
    let bytes = raw(default_runtime)?.ok_or("Missing identity registry")?;
    let registry = decode(default_runtime, &bytes)?;
    if !registry.confirmed {
        return Err("No confirmed runtime identity".into());
    }
    Ok(registry)
}

/// Changes the next startup identity without loading Core or reading unrelated descriptors.
pub(super) fn manage_identity(default_runtime: &Path, request: &Value) -> Result<Value, String> {
    let _lock = registry_lock(default_runtime)?;
    let mut registry = confirmed_registry(default_runtime)?;
    let now = millis(SystemTime::now())?;
    let mut created = BTreeSet::new();
    match request["operation"].as_str() {
        Some("createIdentity") => {
            let identity: Identity = serde_json::from_value(request["identity"].clone()).map_err(text)?;
            if !valid_id(&identity.id) { return Err("Invalid new identity identifier".into()); }
            for base in [&registry.runtime_root, &registry.workspace_root] {
                let path = checked_descendant(base, &format!("identities/{}", identity.id))?;
                if path.try_exists().map_err(text)? { return Err("Identity storage already exists".into()); }
            }
            registry.active_identity_id = identity.id.clone();
            registry.identities.push(identity);
            created.insert(registry.active_identity_id.as_str());
        }
        Some("switchIdentity" | "deleteIdentity") => {
            let id = request["identityId"].as_str().ok_or("Missing identity selection")?;
            if !registry.identities.iter().any(|item| item.id == id) { return Err("Unknown identity".into()); }
            if request["operation"] == "deleteIdentity" {
                if id == registry.active_identity_id { return Err("Switch identities before removing the startup identity".into()); }
                registry.identities.retain(|item| item.id != id);
                for key in ["chatBackupDirectories", "chatBackupRetentionCounts"] {
                    if let Some(Value::Object(entries)) = registry.settings.get_mut(key) { entries.remove(id); }
                }
            } else {
                registry.active_identity_id = id.to_owned();
                registry.validate_selection(default_runtime)?;
            }
        }
        _ => return Err("Unknown identity operation".into()),
    }
    registry.updated_at = now.max(registry.updated_at.saturating_add(1));
    registry.validate()?;
    if request["operation"] != "deleteIdentity" {
        registry.save_identities(&created, |item| item.id == registry.active_identity_id)?;
    }
    registry.persist(default_runtime)?;
    Ok(json!({"identities":registry.identities, "activeIdentityId":registry.active_identity_id}))
}

/// Describes registry selections without opening a database or repairing descriptors.
pub(super) fn rescue_identities(default_runtime: &Path) -> Result<(RescueRoots, Value), String> {
    let registry = confirmed_registry(default_runtime)?;
    let roots = RescueRoots { runtime_root: registry.runtime_root, workspace_root: registry.workspace_root, cli_config_root: None };
    let identities = registry.identities.iter().map(|identity| json!({"id": identity.id, "name": identity.name})).collect::<Vec<_>>();
    Ok((roots, json!({"identities": identities, "activeIdentityId": registry.active_identity_id})))
}

/// Resolves a requested identity through the current registry, including a missing runtime under recovery.
pub(super) fn rescue_selection(default_runtime: &Path, id: &str) -> Result<super::identity::Selection, String> {
    let registry = confirmed_registry(default_runtime)?;
    if !valid_id(id) || !registry.identities.iter().any(|identity| identity.id == id) {
        return Err("Unknown rescue identity".into());
    }
    let runtime_base = super::absolute_root(&registry.runtime_root)?;
    let workspace_base = super::absolute_root(&registry.workspace_root)?;
    let relative = format!("identities/{id}");
    let runtime = checked_descendant(&runtime_base, &relative)?;
    let workspace = checked_descendant(&workspace_base, &relative)?;
    let application = super::application_root(default_runtime)?;
    for reserved in [application.join("client"), application.join("data-rescue"), workspace_base.join("identities")] {
        if runtime.starts_with(&reserved) || reserved.starts_with(&runtime) {
            return Err("The identity runtime overlaps another storage namespace".into());
        }
    }
    Ok(super::identity::Selection { id: id.into(), runtime, workspace, runtime_base, workspace_base,
        multiple_identities: registry.identities.len() > 1 })
}

/// Reads or updates a plugin record in exactly the resolved runtime.
pub(super) fn plugins_at(root: PathBuf, workspace: PathBuf, request: &Value) -> Result<Value, String> {
    use operit_data_rescue::plugins::{is_record, process};
    let mut records = BTreeMap::new();
    for scope in ["space", "device"] {
        let directory = format!("extensions/{scope}/records");
        let base = checked_descendant(&root, &directory)?;
        if !base.try_exists().map_err(text)? { continue; }
        for entry in fs::read_dir(base).map_err(text)? {
            let name = entry.map_err(text)?.file_name();
            let Some(name) = name.to_str().filter(|name| is_record(name)) else { continue };
            let path = format!("{directory}/{name}");
            let file = checked_descendant(&root, &path)?;
            records.insert(format!("runtime/{path}"), fs::read(file).map_err(text)?);
        }
    }
    let (response, update) = process(records, request)?;
    if let Some((path, content)) = update {
        let host = NativeRuntimeStorageHost::new(root, workspace);
        publish(&host, &path, &content)?;
    }
    Ok(response)
}
