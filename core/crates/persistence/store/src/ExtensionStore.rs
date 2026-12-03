use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use base64::{engine::general_purpose::STANDARD, Engine};
use operit_host_api::RuntimeStorageHost;
use operit_util::RuntimeStorageLayout::RUNTIME_SYNC_DIR_PATH;
use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};

use crate::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore, PreferencesDataStore};
use crate::RuntimeFileSyncStore::RuntimeFileSyncStore;

static CATALOG_REVISION: OnceLock<crate::PreferencesDataStore::MutableStateFlow<i64>> =
    OnceLock::new();
static PACKAGE_INSTALLATION_LOCKS: OnceLock<Mutex<BTreeMap<String, Weak<Mutex<()>>>>> =
    OnceLock::new();
const PROFILE_OWNER_ID: &str = "profileOwnerId";

/// Shares a lock by package id across stores, regardless of installation scope.
fn installationMutationLock(kind: &str, id: &str) -> Result<Option<Arc<Mutex<()>>>, String> {
    if kind != "package" {
        return Ok(None);
    }
    let locks = PACKAGE_INSTALLATION_LOCKS.get_or_init(|| Mutex::new(BTreeMap::new()));
    let mut locks = locks
        .lock()
        .map_err(|error| format!("Package installation lock registry poisoned: {error}"))?;
    locks.retain(|_, lock| lock.strong_count() > 0);
    if let Some(lock) = locks.get(id).and_then(Weak::upgrade) {
        return Ok(Some(lock));
    }
    let lock = Arc::new(Mutex::new(()));
    locks.insert(id.to_string(), Arc::downgrade(&lock));
    Ok(Some(lock))
}

fn lockInstallationMutation(lock: Option<&Mutex<()>>) -> Result<Option<MutexGuard<'_, ()>>, String> {
    lock.map(Mutex::lock)
        .transpose()
        .map_err(|error| format!("Package installation mutation lock poisoned: {error}"))
}

fn storedProfileOwnerId(settings: &Value) -> Result<Option<&str>, String> {
    let Some(value) = settings.get(PROFILE_OWNER_ID) else {
        return Ok(None);
    };
    let owner = value
        .as_str()
        .filter(|id| {
            id.len() == 32
                && id.bytes().all(|byte| byte.is_ascii_digit() || (b'a'..=b'f').contains(&byte))
        })
        .ok_or("Invalid package profile owner identity")?;
    Ok(Some(owner))
}

fn installationJournalPath(kind: &str, id: &str, directory: &str) -> String {
    format!(
        "runtime/extensions/device/{directory}/{kind}-{:x}.json",
        Sha256::digest(id.as_bytes()),
    )
}

/// Observes completed local and remote extension catalog mutations.
pub fn catalogRevisionFlow() -> crate::PreferencesDataStore::StateFlow<i64> {
    CATALOG_REVISION
        .get_or_init(|| crate::PreferencesDataStore::MutableStateFlow::new(0))
        .asStateFlow()
}

/// Publishes one completed extension mutation to subscribed package-manager pages.
pub fn notifyCatalogChanged() {
    let flow =
        CATALOG_REVISION.get_or_init(|| crate::PreferencesDataStore::MutableStateFlow::new(0));
    flow.set_value(flow.value() + 1);
}

pub const SPACE_EXTENSION_RECORDS: &str = "runtime/extensions/space/records";

/// Reserved staging names used by skill archive imports, including older releases.
pub const SKILL_IMPORT_TEMP_PREFIX: &str = ".import_tmp_";

/// Defines the installation precedence shared by every extension loader.
pub const EXTENSION_LOAD_SCOPES: [&str; 2] = ["space", "device"];

/// Separates effective installations from preserved local duplicates.
#[derive(Default)]
pub struct ExtensionSelection {
    pub records: Vec<ExtensionRecord>,
    pub shadowed: Vec<ExtensionRecord>,
}

impl ExtensionSelection {
    /// Admits published shared sources and excludes shadowed local sources before parsing.
    pub fn sourceFilter(&self, scope: &str) -> impl Fn(&str) -> bool + '_ {
        let shared = scope == "space";
        let records = if shared { &self.records } else { &self.shadowed };
        let sources = records.iter().filter(|record| record.scope == scope)
            .map(|record| record.sourceName.as_str()).collect::<std::collections::BTreeSet<_>>();
        move |source| sources.contains(source) == shared
    }
}

/// Atomic installation ownership and configuration. Embedded bytes only support legacy migration.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct ExtensionRecord {
    #[serde(default)]
    pub schemaVersion: u32,
    pub kind: String,
    pub id: String,
    pub scope: String,
    pub sourceName: String,
    pub settings: Value,
    #[serde(default, skip_serializing_if = "BTreeMap::is_empty")]
    pub files: BTreeMap<String, String>,
}

/// Returns the canonical installation owner and its persisted environment variables.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
pub struct PackageEnvironment {
    pub ownerId: String,
    pub variables: BTreeMap<String, String>,
}

/// Stores independent extension entities through the cross-platform runtime storage host.
#[derive(Clone)]
pub struct ExtensionStore {
    storage: Arc<dyn RuntimeStorageHost>,
}

impl ExtensionStore {

    /// Opens an explicit host for isolated runtimes and tests.
    pub fn new(storage: Arc<dyn RuntimeStorageHost>) -> Self {
        Self { storage }
    }

    /// Returns the stable profile owner key. Legacy records use a hash of the package id
    /// so replicas agree even when they seeded a built-in with different market seals.
    pub fn packageProfileOwnerId(record: &ExtensionRecord) -> Result<String, String> {
        if record.kind != "package" {
            return Err(format!("Extension is not a package installation: {}", record.id));
        }
        if let Some(owner) = storedProfileOwnerId(&record.settings)? {
            return Ok(owner.to_owned());
        }
        let legacy = format!("toolpkg-profile-owner-v1:{}", record.id);
        Ok(format!("{:x}", Sha256::digest(legacy.as_bytes())))
    }

    /// Copies pre-scope installations into the local scope once, preserving the original data
    /// and never overwriting installations already created with explicit scope selection.
    pub fn migrateLegacyLayout(&self) -> Result<(), String> {
        let marker = "runtime/extensions/device/legacy-layout-v1.complete";
        if self.storage.exists(marker).map_err(|e| e.to_string())? {
            return Ok(());
        }
        for directory in [
            "packages",
            "skills",
            "plugins/configs",
            "plugins/data",
            "mcp",
        ] {
            let old = format!("runtime/extensions/{directory}");
            let new = format!("runtime/extensions/device/{directory}");
            self.copyMissingTree(&old, &new)?;
        }
        self.copyMissingTree(
            operit_util::RuntimeStorageLayout::PACKAGE_MANAGER_PREFERENCES_PATH,
            "runtime/extensions/device/manager.preferences.json",
        )?;
        let mcp = "runtime/extensions/mcp/mcp_config.json";
        if self.storage.exists(mcp).map_err(|e| e.to_string())? {
            let config: Value =
                serde_json::from_slice(&self.storage.readBytes(mcp).map_err(|e| e.to_string())?)
                    .map_err(|e| e.to_string())?;
            if let Some(servers) = config["mcpServers"].as_object() {
                for (id, server) in servers {
                    let metadata = config["pluginMetadata"].get(id).cloned().unwrap_or_else(||
                        serde_json::json!({"name": id, "description": "", "author": "Unknown", "version": "1.0.0"}));
                    self.registerDevice(
                        "mcp",
                        id,
                        "",
                        serde_json::json!({"server": server, "metadata": metadata}),
                    )?;
                }
            }
        }
        self.storage
            .writeBytes(marker, b"1")
            .map_err(|e| e.to_string())
    }

    fn copyMissingTree(&self, source: &str, target: &str) -> Result<(), String> {
        if !self.storage.exists(source).map_err(|e| e.to_string())? {
            return Ok(());
        }
        let parent = source.rsplit_once('/').ok_or("Invalid legacy path")?.0;
        let entry = self
            .storage
            .list(parent)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|entry| entry.path == source)
            .ok_or("Missing legacy entry")?;
        if entry.isDirectory {
            for child in self.storage.list(source).map_err(|e| e.to_string())? {
                let name = child
                    .path
                    .strip_prefix(&format!("{source}/"))
                    .ok_or("Legacy entry escaped directory")?;
                validateSegment(name)?;
                self.copyMissingTree(&child.path, &format!("{target}/{name}"))?;
            }
        } else if !self.storage.exists(target).map_err(|e| e.to_string())? {
            let bytes = self.storage.readBytes(source).map_err(|e| e.to_string())?;
            self.storage
                .writeBytes(target, &bytes)
                .map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Imports legacy visibility and package state through their declared storage schemas.
    fn initialSettings(&self, kind: &str, id: &str, mut settings: Value) -> Result<Value, String> {
        use operit_util::RuntimeStorageLayout::{
            PACKAGE_MANAGER_PREFERENCES_PATH, SKILL_VISIBILITY_PREFERENCES_PATH,
        };
        let path = match kind {
            "package" => PACKAGE_MANAGER_PREFERENCES_PATH,
            "skill" => SKILL_VISIBILITY_PREFERENCES_PATH,
            _ => return Ok(settings),
        };
        if !self.storage.exists(path).map_err(|e| e.to_string())? {
            return Ok(settings);
        }
        let store = PreferencesDataStore::newWithStorage(self.storage.clone(), path);
        let store = if kind == "package" {
            store.withSchema(2, |version, preferences| match version {
                0 => Ok(()),
                1 => {
                    for name in ["imported_packages", "disabled_packages", "toolpkg_order"] {
                        let key = stringPreferencesKey(name);
                        if let Some(encoded) = preferences.getTyped::<String>(&key)? {
                            let names: Vec<String> = serde_json::from_str(&encoded)?;
                            preferences.set(&key, serde_json::to_value(names)?);
                        }
                    }
                    let key = stringPreferencesKey("toolpkg_subpackage_states");
                    if let Some(encoded) = preferences.getTyped::<String>(&key)? {
                        let states: BTreeMap<String, bool> = serde_json::from_str(&encoded)?;
                        preferences.set(&key, serde_json::to_value(states)?);
                    }
                    Ok(())
                }
                from => Err(crate::PreferencesDataStore::PreferencesDataStoreError::MissingMigration {
                    from,
                    to: from + 1,
                }),
            })
        } else {
            store
        };
        let prefs = store.data().map_err(|e| e.to_string())?;
        if kind == "skill" {
            let hash = format!("{:x}", Sha256::digest(id.trim().as_bytes()));
            let legacy: String = id
                .trim()
                .chars()
                .map(|c| {
                    if c.is_ascii_alphanumeric() || matches!(c, '_' | '-') {
                        c
                    } else {
                        '_'
                    }
                })
                .collect();
            if let Some(value) = prefs
                .get(&stringPreferencesKey(&format!(
                    "skill_visible_{}",
                    &hash[..16]
                )))
                .or_else(|| prefs.get(&stringPreferencesKey(&format!("skill_visible_{legacy}"))))
            {
                settings["visible"] = serde_json::json!(value == "true");
            }
        } else {
            let members: Vec<String> =
                serde_json::from_value(settings["members"].clone()).map_err(|e| e.to_string())?;
            for (old, new) in [
                ("imported_packages", "enabledNames"),
                ("disabled_packages", "disabledNames"),
            ] {
                if let Some(value) = prefs.get(&stringPreferencesKey(old)) {
                    let values: Vec<String> =
                        serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
                    settings[new] = serde_json::json!(values
                        .into_iter()
                        .filter(|name| members.contains(name))
                        .collect::<Vec<_>>());
                }
            }
            if let Some(value) = prefs.get(&stringPreferencesKey("toolpkg_order")) {
                let order: Vec<String> = serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
                if let Some(index) = order.iter().position(|name| name == id) {
                    settings["order"] = serde_json::json!(index);
                }
            }
            if let Some(value) = prefs.get(&stringPreferencesKey("toolpkg_subpackage_states")) {
                let states: BTreeMap<String, bool> =
                    serde_json::from_value(value.clone()).map_err(|e| e.to_string())?;
                settings["subpackageStates"] = serde_json::json!(states
                    .into_iter()
                    .filter(|(name, _)| members.contains(name))
                    .collect::<BTreeMap<_, _>>());
            }
        }
        Ok(settings)
    }

    /// Resolves the single declared content directory for a validated scope and extension kind.
    pub fn root(kind: &str, scope: &str) -> Result<String, String> {
        let directory = match kind {
            "package" => "packages",
            "skill" => "skills",
            "mcp" => "mcp",
            "a2a" => "a2a",
            _ => return Err(format!("Unknown extension kind: {kind}")),
        };
        validateScope(scope)?;
        Ok(format!("runtime/extensions/{scope}/{directory}"))
    }

    /// Lists every independently stored record, keeping conflicting identities visible to callers.
    pub fn records(&self, kind: &str) -> Result<Vec<ExtensionRecord>, String> {
        Self::root(kind, "device")?;
        let mut records = Vec::new();
        for scope in EXTENSION_LOAD_SCOPES {
            for entry in self
                .storage
                .list(&format!("runtime/extensions/{scope}/records"))
                .map_err(|e| e.to_string())?
            {
                let name = entry
                    .path
                    .rsplit('/')
                    .next()
                    .ok_or("Invalid extension record path")?;
                if !name.starts_with(&format!("{kind}-")) {
                    continue;
                }
                if entry.isDirectory {
                    return Err("An extension record cannot be a directory".to_string());
                }
                let record = self.readRecord(&entry.path, false)?;
                if record.kind == kind {
                    records.push(record);
                }
            }
        }
        Ok(records)
    }

    /// Selects one installation per identity without deleting or merging local data.
    pub fn selection(&self, kind: &str) -> Result<ExtensionSelection, String> {
        let mut selected = std::collections::BTreeSet::new();
        let mut records = Vec::new();
        let mut shadowed = Vec::new();
        for record in self.records(kind)? {
            if selected.insert(record.id.clone()) {
                records.push(record);
            } else {
                shadowed.push(record);
            }
        }
        Ok(ExtensionSelection { records, shadowed })
    }

    /// Returns the same effective owners used by direct identity lookups.
    pub fn activeRecords(&self, kind: &str) -> Result<Vec<ExtensionRecord>, String> {
        Ok(self.selection(kind)?.records)
    }

    /// Repairs legacy imports registered against a temporary directory that no longer exists.
    /// Keeps copied skill content and its settings; removes only orphaned local metadata.
    pub fn recoverFailedSkillImports(&self) -> Result<(), String> {
        let root = Self::root("skill", "device")?;
        for mut record in self.records("skill")? {
            if record.scope != "device"
                || !record
                    .sourceName
                    .strip_prefix(SKILL_IMPORT_TEMP_PREFIX)
                    .is_some_and(|suffix| {
                        !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
                    })
                || self
                    .storage
                    .exists(&format!("{root}/{}", record.sourceName))
                    .map_err(|e| e.to_string())?
            {
                continue;
            }
            if validateSegment(&record.id).is_ok()
                && !record.id.starts_with(SKILL_IMPORT_TEMP_PREFIX)
                && self
                    .storage
                    .exists(&format!("{root}/{}", record.id))
                    .map_err(|e| e.to_string())?
            {
                record.sourceName = record.id.clone();
                self.write(&record)?;
            } else {
                self.removeRecordMetadata(&record)?;
            }
            notifyCatalogChanged();
        }
        Ok(())
    }

    /// Reads and upgrades one descriptor through the same validation used by full scans.
    fn readRecord(&self, path: &str, installationLocked: bool) -> Result<ExtensionRecord, String> {
        let record = self.readRecordDescriptor(path)?;
        if record.schemaVersion != 0 && record.files.is_empty() {
            return Ok(record);
        }
        if record.kind == "package" && !installationLocked {
            let lock = installationMutationLock(&record.kind, &record.id)?;
            let _guard = lockInstallationMutation(lock.as_deref())?;
            // Upgrade the latest descriptor after waiting for any move or deletion.
            return self.upgradeLegacyRecord(self.readRecordDescriptor(path)?);
        }
        self.upgradeLegacyRecord(record)
    }

    fn readRecordDescriptor(&self, path: &str) -> Result<ExtensionRecord, String> {
        let record: ExtensionRecord = serde_json::from_slice(
            &self.storage.readBytes(path).map_err(|e| e.to_string())?,
        ).map_err(|e| e.to_string())?;
        self.validate(&record)?;
        let expected = recordPath(&record.kind, &record.id, &record.scope)?;
        if expected != path {
            return Err(format!(
                "Extension identity does not match its record path: expected {expected} (kind={}, id={}, scope={}), actual {path}",
                record.kind, record.id, record.scope,
            ));
        }
        Ok(record)
    }

    fn upgradeLegacyRecord(&self, mut record: ExtensionRecord) -> Result<ExtensionRecord, String> {
        let legacy = record.schemaVersion == 0;
        if legacy {
            if let Some(settings) = self.legacySettingsStore(&record)?.data().map_err(|e| e.to_string())?
                .get(&stringPreferencesKey("settings")) {
                if record.kind == "package" {
                    // Source ownership belongs to the descriptor, never to the old settings copy.
                    for key in ["enabledNames", "disabledNames", "subpackageStates", "order"] {
                        if let Some(value) = settings.get(key) {
                            record.settings[key] = value.clone();
                        }
                    }
                } else {
                    record.settings = settings.clone();
                }
            }
            record.schemaVersion = 1;
        }
        if !record.files.is_empty() {
            self.upgradeLegacyBundle(&mut record)?;
        } else if legacy {
            self.write(&record)?;
        }
        self.validate(&record)?;
        Ok(record)
    }

    /// Checks only the two canonical paths for an identity, independent of catalog size.
    fn recordsForId(
        &self,
        kind: &str,
        id: &str,
        installationLocked: bool,
    ) -> Result<Vec<ExtensionRecord>, String> {
        let mut records = Vec::new();
        for scope in EXTENSION_LOAD_SCOPES {
            let path = recordPath(kind, id, scope)?;
            if self.storage.exists(&path).map_err(|e| e.to_string())? {
                records.push(self.readRecord(&path, installationLocked)?);
            }
        }
        Ok(records)
    }

    /// Resolves a package or subpackage owner from persisted membership without runtime locks.
    pub fn packageOwner(&self, packageName: &str) -> Result<ExtensionRecord, String> {
        let name = packageName.trim();
        let mut owner = None;
        for record in self.activeRecords("package")? {
            let members: Vec<String> = serde_json::from_value(record.settings["members"].clone())
                .map_err(|error| format!("Invalid package members: {error}"))?;
            if record.id == name || members.iter().any(|member| member == name) {
                if owner.is_some() {
                    return Err(format!("Extension ownership conflict: package:{name}"));
                }
                owner = Some(record);
            }
        }
        owner.ok_or_else(|| format!("Extension is not registered: package:{name}"))
    }

    /// Reads the effective owner, with space taking precedence over a local duplicate.
    pub fn record(&self, kind: &str, id: &str) -> Result<ExtensionRecord, String> {
        self.effectiveRecord(kind, id, false)
    }

    fn effectiveRecord(
        &self,
        kind: &str,
        id: &str,
        installationLocked: bool,
    ) -> Result<ExtensionRecord, String> {
        self.recordsForId(kind, id, installationLocked)?
            .into_iter()
            .next()
            .ok_or_else(|| format!("Extension is not registered: {kind}:{id}"))
    }

    /// Resolves the current package and runs `operation` under its local installation lock.
    /// Keep the callback limited to storage work for the supplied record. The lock is non-reentrant.
    pub fn withPackageInstallation<T>(
        &self,
        id: &str,
        operation: impl FnOnce(&ExtensionRecord) -> Result<T, String>,
    ) -> Result<T, String> {
        let lock = installationMutationLock("package", id)?;
        let _guard = lockInstallationMutation(lock.as_deref())?;
        self.requireSettledPackageInstallation(id)?;
        let record = self.effectiveRecord("package", id, true)?;
        operation(&record)
    }

    /// Move retries materialize a frozen snapshot. Wait for recovery before writing owned files.
    fn requireSettledPackageInstallation(&self, id: &str) -> Result<(), String> {
        for directory in ["moves", "deletions"] {
            let path = installationJournalPath("package", id, directory);
            if self.storage.exists(&path).map_err(|error| error.to_string())? {
                return Err(format!("Package {id} has an unfinished scope move or deletion"));
            }
        }
        Ok(())
    }

    /// Registers newly imported device content or a built-in resource with an explicit initial state.
    pub fn registerDevice(
        &self,
        kind: &str,
        id: &str,
        sourceName: &str,
        settings: Value,
    ) -> Result<(), String> {
        self.registerInScope(kind, id, sourceName, settings, "device")
    }

    /// Registers an installation in its explicitly selected ownership scope.
    pub fn registerInScope(
        &self, kind: &str, id: &str, sourceName: &str, settings: Value, scope: &str,
    ) -> Result<(), String> {
        validateScope(scope)?;
        let lock = installationMutationLock(kind, id)?;
        let _guard = lockInstallationMutation(lock.as_deref())?;
        let matching = self.recordsForId(kind, id, true)?;
        if matching.len() > 1 {
            return Err(format!("Extension ownership conflict: {kind}:{id}"));
        }
        if let Some(record) = matching.first() {
            if record.scope != scope { return Err(format!("Extension scope conflicts with installation: {kind}:{id}")); }
            return Ok(());
        }
        let mut settings = settings;
        if kind == "package" {
            self.requireSettledPackageInstallation(id)?;
            let fields = settings.as_object_mut().ok_or("Package settings must be an object")?;
            fields.insert(
                PROFILE_OWNER_ID.into(),
                Value::String(uuid::Uuid::new_v4().simple().to_string()),
            );
        }
        let record = ExtensionRecord {
            schemaVersion: 1,
            kind: kind.to_string(),
            id: id.to_string(),
            scope: scope.to_string(),
            sourceName: sourceName.to_string(),
            settings: self.initialSettings(kind, id, settings)?,
            files: BTreeMap::new(),
        };
        self.validate(&record)?;
        if kind == "package" && scope == "space" && record.settings["builtin"] == true {
            let path = recordPath(kind, id, scope)?;
            let bytes = serde_json::to_vec(&record).map_err(|e| e.to_string())?;
            RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH).initializeBytes(&path, &bytes)
        } else {
            self.write(&record)
        }
    }

    /// Selects bundled code from its effective owner while preserving shadowed installations.
    pub fn acceptsBuiltinPackage(&self, id: &str) -> Result<bool, String> {
        let owner = match self.recordsForId("package", id, false)?.into_iter().next() {
            Some(record) => record,
            None => {
                let local = recordPath("package", id, "device")?.replace("/records/", "/uninstalled/");
                if self.storage.exists(&local).map_err(|e| e.to_string())? {
                    return Ok(false);
                }
                let path = recordPath("package", id, "space")?;
                return Ok(!RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH).hasSnapshot(&path)?);
            }
        };
        Ok(owner.sourceName.is_empty() && owner.settings["builtin"] == true)
    }

    /// Publishes an explicitly reinstalled bundled source while retaining its scope and settings.
    pub fn installBundledPackageSource(
        &self,
        id: &str,
        sourceName: &str,
        members: Vec<String>,
        scope: &str,
    ) -> Result<(), String> {
        validateSegment(sourceName)?;
        let lock = installationMutationLock("package", id)?;
        let guard = lockInstallationMutation(lock.as_deref())?;
        let mut record = self.effectiveRecord("package", id, true)?;
        if record.scope != scope {
            return Err(format!("Extension scope conflicts with installation: package:{id}"));
        }
        if record.settings["builtin"] == true {
            if !record.sourceName.is_empty() {
                return Err(format!("Built-in package has an unexpected source: {id}"));
            }
        } else if record.sourceName != sourceName {
            return Err(format!("Package source conflicts with installation: {id}"));
        }
        let previousSource = record.sourceName.clone();
        record.sourceName = sourceName.to_string();
        record.settings["builtin"] = Value::Bool(false);
        record.settings["members"] =
            serde_json::to_value(members).map_err(|error| error.to_string())?;
        self.publishPackageSource(&record, &previousSource)?;
        drop(guard);
        notifyCatalogChanged();
        Ok(())
    }

    /// Installs a custom implementation under the built-in identity while retaining its settings.
    pub fn customizePackage(
        &self,
        id: &str,
        sourceName: &str,
        members: Vec<String>,
    ) -> Result<(), String> {
        let lock = installationMutationLock("package", id)?;
        let guard = lockInstallationMutation(lock.as_deref())?;
        let mut record = self.effectiveRecord("package", id, true)?;
        let previousSource = record.sourceName.clone();
        if record.settings["builtin"] == true {
            record.settings["builtinMembers"] = record.settings["members"].clone();
        } else if record.settings["customized"] != true {
            return Err(format!("Package is not a built-in customization: {id}"));
        }
        record.sourceName = sourceName.to_string();
        record.settings["builtin"] = Value::Bool(false);
        record.settings["customized"] = Value::Bool(true);
        record.settings["members"] =
            serde_json::to_value(members).map_err(|error| error.to_string())?;
        self.publishPackageSource(&record, &previousSource)?;
        drop(guard);
        notifyCatalogChanged();
        Ok(())
    }

    /// Removes only custom code and restores the built-in installation with its existing data.
    pub fn removePackageCustomization(&self, id: &str) -> Result<(), String> {
        let lock = installationMutationLock("package", id)?;
        let guard = lockInstallationMutation(lock.as_deref())?;
        let mut record = self.effectiveRecord("package", id, true)?;
        if record.settings["customized"] != true {
            return Err(format!("Package is not customized: {id}"));
        }
        let members: Vec<String> =
            serde_json::from_value(record.settings["builtinMembers"].clone())
                .map_err(|error| error.to_string())?;
        let previousSource = record.sourceName.clone();
        record.sourceName.clear();
        record.settings["builtin"] = Value::Bool(true);
        record.settings["customized"] = Value::Bool(false);
        record.settings["members"] =
            serde_json::to_value(members).map_err(|error| error.to_string())?;
        self.publishPackageSource(&record, &previousSource)?;
        drop(guard);
        notifyCatalogChanged();
        Ok(())
    }

    /// Publishes a source change and retires its previous archive without touching configuration roots.
    fn publishPackageSource(
        &self,
        record: &ExtensionRecord,
        previousSource: &str,
    ) -> Result<(), String> {
        self.validate(record)?;
        let root = Self::root("package", &record.scope)?;
        if record.scope == "space" && !record.sourceName.is_empty() {
            let path = format!("{root}/{}", record.sourceName);
            let bytes = self
                .storage
                .readBytes(&path)
                .map_err(|error| error.to_string())?;
            RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH)
                .recordSnapshot(&path, &bytes, false)?;
        }
        self.write(record)?;
        if !previousSource.is_empty() && previousSource != record.sourceName {
            let path = format!("{root}/{previousSource}");
            match record.scope.as_str() {
                "device" => self
                    .storage
                    .delete(&path, false)
                    .map_err(|error| error.to_string())?,
                "space" => RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH)
                    .delete(&path)?,
                _ => return Err("Unknown extension scope".to_string()),
            }
        }
        Ok(())
    }

    /// Writes configuration in its owner scope and keeps portable file bytes unchanged.
    pub fn setSettings(&self, kind: &str, id: &str, mut settings: Value) -> Result<(), String> {
        let lock = installationMutationLock(kind, id)?;
        let guard = lockInstallationMutation(lock.as_deref())?;
        let mut record = self.effectiveRecord(kind, id, true)?;
        if kind == "package" {
            // Ownership metadata belongs to the installation, independent of editable settings.
            let fields = settings.as_object_mut().ok_or("Package settings must be an object")?;
            if let Some(owner) = record.settings.get(PROFILE_OWNER_ID) {
                fields.insert(PROFILE_OWNER_ID.into(), owner.clone());
            } else {
                fields.remove(PROFILE_OWNER_ID);
            }
        }
        if record.settings == settings {
            return Ok(());
        }
        record.settings = settings;
        self.validate(&record)?;
        self.write(&record)?;
        drop(guard);
        notifyCatalogChanged();
        Ok(())
    }

    /// Moves a complete extension and its configuration after validating target conflicts and deployment rules.
    pub fn moveScope(&self, kind: &str, id: &str, scope: &str, sqlite: Arc<dyn operit_host_api::RuntimeSqliteHost>) -> Result<(), String> {
        validateScope(scope)?;
        let lock = installationMutationLock(kind, id)?;
        let guard = lockInstallationMutation(lock.as_deref())?;
        let journal = installationJournalPath(kind, id, "moves");
        // Persist the source snapshot before touching the target. A failed move can resume even
        // after both records exist or only part of the source has been removed.
        let source = if self.storage.exists(&journal).map_err(|e| e.to_string())? {
            let source: ExtensionRecord = serde_json::from_slice(
                &self
                    .storage
                    .readBytes(&journal)
                    .map_err(|e| e.to_string())?,
            )
            .map_err(|e| e.to_string())?;
            if source.kind != kind || source.id != id || source.scope == scope {
                return Err(
                    "An unfinished scope move must be retried in its original direction".into(),
                );
            }
            self.validate(&source)?;
            self.requireFileOnlyScopeMove(&source)?;
            source
        } else {
            let mut source = self.effectiveRecord(kind, id, true)?;
            if source.scope == scope { return Ok(()); }
            let mut target = source.clone();
            target.scope = scope.to_string();
            self.validate(&target)?;
            for path in self
                .ownedPaths(&target)?
                .into_iter()
                .chain(std::iter::once(recordPath(kind, id, scope)?))
            {
                if self.storage.exists(&path).map_err(|e| e.to_string())? {
                    return Err(format!(
                        "Target location already contains extension content: {path}"
                    ));
                }
            }
            self.requireFileOnlyScopeMove(&source)?;
            source.files = self.snapshot(&source)?;
            self.storage
                .writeBytes(
                    &journal,
                    &serde_json::to_vec(&source).map_err(|e| e.to_string())?,
                )
                .map_err(|e| e.to_string())?;
            source
        };
        let mut target = source.clone();
        target.scope = scope.to_string();
        self.validate(&target)?;
        self.materialize(&target)?;
        target.files.clear();
        self.write(&target)?;
        self.remove(&source, sqlite)?;
        self.storage
            .delete(&journal, false)
            .map_err(|e| e.to_string())?;
        drop(guard);
        notifyCatalogChanged();
        Ok(())
    }

    /// Deletes one exact installation and publishes a shared tombstone for a space-owned record.
    pub fn delete(&self, kind: &str, id: &str, sqlite: Arc<dyn operit_host_api::RuntimeSqliteHost>) -> Result<(), String> {
        let lock = installationMutationLock(kind, id)?;
        let guard = lockInstallationMutation(lock.as_deref())?;
        let journal = installationJournalPath(kind, id, "deletions");
        let resuming = self.storage.exists(&journal).map_err(|e| e.to_string())?;
        let mut record: ExtensionRecord = if resuming {
            serde_json::from_slice(&self.storage.readBytes(&journal).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?
        } else {
            self.effectiveRecord(kind, id, true)?
        };
        if record.kind != kind || record.id != id {
            return Err("Deletion journal identity mismatch".into());
        }
        if !resuming {
            record.files = self.snapshot(&record)?;
            self.storage.writeBytes(&journal, &serde_json::to_vec(&record).map_err(|e| e.to_string())?)
                .map_err(|e| e.to_string())?;
        }
        self.retireBuiltinPackage(&record)?;
        self.remove(&record, sqlite)?;
        self.storage.delete(&journal, false).map_err(|e| e.to_string())?;
        drop(guard);
        notifyCatalogChanged();
        Ok(())
    }

    /// Removes every persisted installation of a failed package, including conflicting owners.
    /// Each record keeps its own scope so shared removals still publish file tombstones.
    pub fn deleteFailedPackageInstallations(&self, id: &str, sqlite: Arc<dyn operit_host_api::RuntimeSqliteHost>) -> Result<bool, String> {
        let lock = installationMutationLock("package", id)?;
        let guard = lockInstallationMutation(lock.as_deref())?;
        let records = self.recordsForId("package", id, true)?;
        for record in &records {
            self.retireBuiltinPackage(record)?;
            self.remove(record, sqlite.clone())?;
        }
        drop(guard);
        if !records.is_empty() {
            notifyCatalogChanged();
        }
        Ok(!records.is_empty())
    }

    /// Records explicit device-local uninstallation so bundled scans cannot recreate the package.
    fn retireBuiltinPackage(&self, record: &ExtensionRecord) -> Result<(), String> {
        if record.kind == "package" && record.scope == "device" && record.settings["builtin"] == true {
            let path = recordPath("package", &record.id, "device")?.replace("/records/", "/uninstalled/");
            self.storage.writeBytes(&path, b"true").map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Resolves the Core-owned profile tree attached to a package installation.
    pub fn providerProfilesRoot(id: &str, scope: &str) -> Result<String, String> {
        validateScope(scope)?;
        if id.trim().is_empty() {
            return Err("Package id cannot be empty".into());
        }
        Ok(format!(
            "runtime/extensions/{scope}/provider_profiles/{:x}",
            Sha256::digest(id.as_bytes()),
        ))
    }

    /// Resolves a known package scope before registration without requiring an installation record.
    pub fn configPathForScope(id: &str, scope: &str) -> Result<String, String> {
        Self::root("package", scope)?;
        let name = operit_util::OperitPaths::pluginConfigDirName(id)?;
        Ok(format!("runtime/extensions/{scope}/plugins/configs/{name}"))
    }

    /// Reads environment variables from the installation owning a package or subpackage.
    pub fn packageEnvironment(&self, packageName: &str) -> Result<PackageEnvironment, String> {
        let owner = self.packageOwner(packageName)?;
        Ok(PackageEnvironment {
            variables: self.packageEnvironmentForScope(&owner.id, &owner.scope)?,
            ownerId: owner.id,
        })
    }

    /// Reads a package environment in the explicit installation scope, including registration.
    pub fn packageEnvironmentForScope(
        &self,
        id: &str,
        scope: &str,
    ) -> Result<BTreeMap<String, String>, String> {
        let path = format!("{}/environment.json", Self::configPathForScope(id, scope)?);
        if !self
            .storage
            .exists(&path)
            .map_err(|error| error.to_string())?
        {
            return Ok(BTreeMap::new());
        }
        serde_json::from_slice(
            &self
                .storage
                .readBytes(&path)
                .map_err(|error| error.to_string())?,
        )
        .map_err(|error| format!("Invalid package environment for {id}: {error}"))
    }

    /// Applies only the edited keys to the environment owned by a package installation.
    pub fn editPackageEnvironment(
        &self,
        packageName: &str,
        changes: BTreeMap<String, Option<String>>,
    ) -> Result<(), String> {
        let owner = self.packageOwner(packageName)?;
        self.editPackageEnvironmentForScope(&owner.id, &owner.scope, changes)
    }

    /// Persists an environment edit through the installation's existing file synchronization policy.
    pub fn editPackageEnvironmentForScope(
        &self,
        id: &str,
        scope: &str,
        changes: BTreeMap<String, Option<String>>,
    ) -> Result<(), String> {
        let mut variables = self.packageEnvironmentForScope(id, scope)?;
        let original = variables.clone();
        for (key, value) in changes {
            if key.is_empty() || key.trim() != key {
                return Err("Environment variable names must be nonempty and trimmed".into());
            }
            match value {
                Some(value) => {
                    variables.insert(key, value);
                }
                None => {
                    variables.remove(&key);
                }
            }
        }
        if variables == original {
            return Ok(());
        }
        let path = format!("{}/environment.json", Self::configPathForScope(id, scope)?);
        let bytes = serde_json::to_vec(&variables).map_err(|error| error.to_string())?;
        match scope {
            "space" => RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH)
                .writeBytes(&path, &bytes),
            "device" => self
                .storage
                .writeBytesAtomically(&path, &bytes)
                .map_err(|error| error.to_string()),
            _ => Err("Unknown extension scope".into()),
        }
    }

    /// Imports declared legacy values once as an initial configuration below explicit Space edits.
    pub fn initializePackageEnvironment(
        &self,
        packageName: &str,
        declaredNames: &[String],
    ) -> Result<(), String> {
        let owner = self.packageOwner(packageName)?;
        self.initializePackageEnvironmentForScope(&owner.id, &owner.scope, declaredNames)
    }

    /// Prepares declared legacy values before registration evaluates the package's main module.
    pub fn initializePackageEnvironmentForScope(
        &self,
        id: &str,
        scope: &str,
        declaredNames: &[String],
    ) -> Result<(), String> {
        let path = format!("{}/environment.json", Self::configPathForScope(id, scope)?);
        if self
            .storage
            .exists(&path)
            .map_err(|error| error.to_string())?
        {
            return Ok(());
        }
        let mut variables = BTreeMap::new();
        if !declaredNames.is_empty() {
            let legacy = CoreNodeStateStore::newWithStorage(
                self.storage.clone(),
                operit_util::RuntimeStorageLayout::LEGACY_ENV_PREFERENCES_PATH,
            )
            .data()
            .map_err(|error| error.to_string())?;
            for name in declaredNames {
                if let Some(value) = legacy
                    .getTyped::<String>(&stringPreferencesKey(name))
                    .map_err(|error| error.to_string())?
                {
                    if !value.is_empty() {
                        variables.insert(name.clone(), value);
                    }
                }
            }
        }
        let bytes = serde_json::to_vec(&variables).map_err(|error| error.to_string())?;
        match scope {
            "space" => RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH)
                .initializeBytes(&path, &bytes),
            "device" => self
                .storage
                .writeBytesAtomically(&path, &bytes)
                .map_err(|error| error.to_string()),
            _ => Err("Unknown extension scope".into()),
        }
    }

    /// Resolves persistent plugin data from its explicit data scope rather than installation metadata.
    pub fn dataPathForScope(id: &str, scope: &str) -> Result<String, String> {
        validateScope(scope)?;
        let name = operit_util::OperitPaths::pluginConfigDirName(id)?;
        Ok(format!("runtime/plugin_data/{scope}/{name}"))
    }

    /// Resolves stable device-local plugin data independently of its installation scope.
    pub fn localDataPath(id: &str) -> Result<String, String> {
        Self::dataPathForScope(id, "device")
    }

    /// Resolves stable shared plugin data independently of its installation scope.
    pub fn spaceDataPath(id: &str) -> Result<String, String> {
        Self::dataPathForScope(id, "space")
    }

    /// Resolves the current scope-owned plugin config path using the existing stable directory naming rule.
    pub fn configPath(&self, id: &str) -> Result<String, String> {
        self.configRoot(&self.record("package", id)?)
    }

    /// Reads the retired settings layout only while migrating a version-zero descriptor.
    fn legacySettingsStore(&self, record: &ExtensionRecord) -> Result<PreferencesDataStore, String> {
        let path = legacySettingsPath(&record.kind, &record.id, &record.scope)?;
        let store = if record.scope == "space" {
            PreferencesDataStore::newWithStorage(self.storage.clone(), path)
        } else {
            (*CoreNodeStateStore::newWithStorage(self.storage.clone(), path)).clone()
        };
        Ok(store.withSchema(2, |version, preferences| match version {
            0 => Ok(()),
            1 => {
                let key = stringPreferencesKey("settings");
                if let Some(encoded) = preferences.getTyped::<String>(&key)? {
                    let settings: Value = serde_json::from_str(&encoded)?;
                    preferences.set(&key, settings);
                }
                Ok(())
            }
            from => Err(crate::PreferencesDataStore::PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
        }))
    }

    /// Compatibility with already installed bundles. Existing config is never overwritten;
    /// new peers receive ordinary file operations, not another embedded bundle.
    fn upgradeLegacyBundle(&self, record: &mut ExtensionRecord) -> Result<(), String> {
        for (relative, encoded) in &record.files {
            let path = self.filePath(record, relative)?;
            let bytes = if self.storage.exists(&path).map_err(|e| e.to_string())? {
                self.storage.readBytes(&path).map_err(|e| e.to_string())?
            } else {
                STANDARD.decode(encoded).map_err(|e| e.to_string())?
            };
            self.writeOwnedBytes(record, &path, &bytes)?;
        }
        // Commit the upgraded descriptor last. Failure leaves the bundle available for retry.
        record.files.clear();
        self.write(record)
    }

    /// Validates content paths and rejects space-local executable MCP definitions before any mutation.
    fn validate(&self, record: &ExtensionRecord) -> Result<(), String> {
        if record.schemaVersion > 1 {
            return Err(format!("Unsupported extension record schema: {}", record.schemaVersion));
        }
        Self::root(&record.kind, &record.scope)?;
        if record.id.trim().is_empty() || !record.settings.is_object() {
            return Err("Extension requires a nonempty identity and object settings".to_string());
        }
        if !record.sourceName.is_empty() {
            validateSegment(&record.sourceName)?;
        }
        match record.kind.as_str() {
            "package" => {
                if let Some(required) = record.settings.get("installationScope") {
                    let required = required.as_str().ok_or("Invalid package installation scope")?;
                    validateScope(required)?;
                    if record.scope != required {
                        return Err(format!("Package {} only supports {} installation scope", record.id, required));
                    }
                }
                for field in ["members", "enabledNames", "disabledNames"] {
                    let _: Vec<String> = serde_json::from_value(record.settings[field].clone())
                        .map_err(|e| format!("Invalid package {field}: {e}"))?;
                }
                let _: BTreeMap<String, bool> =
                    serde_json::from_value(record.settings["subpackageStates"].clone())
                        .map_err(|e| e.to_string())?;
                if record.settings["order"].as_u64().is_none()
                    || record.settings["builtin"].as_bool().is_none()
                {
                    return Err("Invalid package ownership schema".to_string());
                }
                let identity = record.settings["installationId"]
                    .as_str()
                    .ok_or("Package installation identity is missing")?;
                if identity.len() != 32 || !identity.bytes().all(|b| b.is_ascii_hexdigit()) {
                    return Err("Invalid package installation identity".to_string());
                }
                storedProfileOwnerId(&record.settings)?;
            }
            "skill" => {
                if record.settings["visible"].as_bool().is_none() {
                    return Err("Skill visibility must be a boolean".to_string());
                }
            }
            "a2a" => {
                let agent = &record.settings["agent"];
                if !record.sourceName.is_empty() || !agent.is_object()
                    || agent["url"].as_str().is_none_or(|url| url.trim().is_empty())
                    || agent["disabled"].as_bool().is_none()
                    || !agent["headers"].is_object()
                {
                    return Err("Invalid A2A connection manifest".into());
                }
            }
            "mcp" => {
                if !record.settings["server"].is_object()
                    || !record.settings["metadata"].is_object()
                {
                    return Err("MCP definition and metadata must be objects".to_string());
                }
            }
            _ => return Err("Unknown extension kind".to_string()),
        }
        if record.kind == "mcp" && record.scope == "space" {
            let config = record
                .settings
                .get("server")
                .ok_or("MCP server definition is missing")?;
            let url = config
                .get("url")
                .and_then(Value::as_str)
                .ok_or("Local MCP can only belong to this device")?;
            if url.trim().is_empty()
                || config
                    .get("command")
                    .and_then(Value::as_str)
                    .is_some_and(|command| !command.trim().is_empty())
            {
                return Err("Local MCP can only belong to this device".to_string());
            }
            if !record.sourceName.is_empty() {
                return Err(
                    "Shared remote MCP cannot contain a local deployment directory".to_string(),
                );
            }
        }
        for (relative, content) in &record.files {
            self.filePath(record, relative)?;
            STANDARD.decode(content).map_err(|e| e.to_string())?;
        }
        Ok(())
    }

    /// Writes a validated complete record through the ownership-specific persistence API.
    fn write(&self, record: &ExtensionRecord) -> Result<(), String> {
        self.validate(record)?;
        let path = recordPath(&record.kind, &record.id, &record.scope)?;
        if !record.files.is_empty() {
            return Err("Installation records must not embed file content".into());
        }
        let content = serde_json::to_vec(record).map_err(|e| e.to_string())?;
        match record.scope.as_str() {
            "device" => self
                .storage
                .writeBytes(&path, &content)
                .map_err(|e| e.to_string()),
            "space" => RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH)
                .writeBytes(&path, &content),
            _ => Err("Unknown extension scope".to_string()),
        }
    }

    /// Removes owned content and records only after the target move has been published.
    fn remove(&self, record: &ExtensionRecord, sqlite: Arc<dyn operit_host_api::RuntimeSqliteHost>) -> Result<(), String> {
        self.deleteContent(record, sqlite)?;
        self.removeRecordMetadata(record)
    }

    /// Removes one record and its settings while leaving plugin content for the canonical owner.
    fn removeRecordMetadata(&self, record: &ExtensionRecord) -> Result<(), String> {
        let path = recordPath(&record.kind, &record.id, &record.scope)?;
        match record.scope.as_str() {
            "device" => self.storage.delete(&path, false).map_err(|e| e.to_string()),
            "space" => {
                RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH).delete(&path)
            }
            _ => Err("Unknown extension scope".to_string()),
        }
    }

    /// Deletes only the installation's validated content and configuration roots.
    fn deleteContent(&self, record: &ExtensionRecord, sqlite: Arc<dyn operit_host_api::RuntimeSqliteHost>) -> Result<(), String> {
        self.validate(record)?;
        // Include the move journal's original files, even if a previous attempt deleted them.
        let mut paths = std::collections::BTreeSet::new();
        for relative in record.files.keys() {
            paths.insert(self.filePath(record, relative)?);
        }
        for root in self.ownedPaths(record)? {
            self.collectFiles(&root, &mut paths)?;
        }
        let mut databaseFiles = std::collections::BTreeSet::new();
        for path in &paths {
            if crate::PluginStorage::ownsFile(self.storage.clone(), path).map_err(|e|e.to_string())? {
                databaseFiles.insert(path.clone());
            }
        }
        for path in &databaseFiles {
            if let Some(database) = path.strip_suffix(".operit-storage.json") {
                crate::PluginStorage::unregisterDatabase(sqlite.clone(), database).map_err(|e|e.to_string())?;
            }
        }
        for path in paths {
            if databaseFiles.contains(&path) {
                if self.storage.exists(&path).map_err(|e| e.to_string())? { self.storage.delete(&path, false).map_err(|e|e.to_string())?; }
            } else if record.scope == "space" {
                RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH)
                    .delete(&path)?;
            } else if self.storage.exists(&path).map_err(|e| e.to_string())? {
                self.storage
                    .delete(&path, false)
                    .map_err(|e| e.to_string())?;
            }
        }
        for path in self.ownedPaths(record)? {
            if self.storage.exists(&path).map_err(|e| e.to_string())? {
                self.storage
                    .delete(&path, true)
                    .map_err(|e| e.to_string())?;
            }
        }
        Ok(())
    }

    fn collectFiles(
        &self,
        path: &str,
        files: &mut std::collections::BTreeSet<String>,
    ) -> Result<(), String> {
        if !self.storage.exists(path).map_err(|e| e.to_string())? {
            return Ok(());
        }
        let parent = path.rsplit_once('/').ok_or("Invalid content path")?.0;
        let entry = self
            .storage
            .list(parent)
            .map_err(|e| e.to_string())?
            .into_iter()
            .find(|entry| entry.path == path)
            .ok_or("Missing content entry")?;
        if entry.isDirectory {
            for child in self.storage.list(path).map_err(|e| e.to_string())? {
                self.collectFiles(&child.path, files)?;
            }
        } else {
            files.insert(path.to_string());
        }
        Ok(())
    }

    /// Returns the exact directories or archive files owned by one extension.
    fn ownedPaths(&self, record: &ExtensionRecord) -> Result<Vec<String>, String> {
        let mut paths = Vec::new();
        if !record.sourceName.is_empty() {
            paths.push(format!(
                "{}/{}",
                Self::root(&record.kind, &record.scope)?,
                record.sourceName
            ));
        }
        if record.kind == "package" {
            paths.push(self.configRoot(record)?);
            paths.push(self.configRoot(record)?.replacen("/plugins/configs/", "/plugins/data/", 1));
            paths.push(Self::providerProfilesRoot(&record.id, &record.scope)?);
        }
        Ok(paths)
    }

    /// Resolves one package configuration root without changing its stable plugin directory name.
    fn configRoot(&self, record: &ExtensionRecord) -> Result<String, String> {
        Self::configPathForScope(&record.id, &record.scope)
    }

    /// Rejects scope relocation before mutation when a plugin owns transactional databases.
    fn requireFileOnlyScopeMove(&self, record: &ExtensionRecord) -> Result<(), String> {
        let mut paths = std::collections::BTreeSet::new();
        for root in self.ownedPaths(record)? { self.collectFiles(&root, &mut paths)?; }
        for path in paths {
            if crate::PluginStorage::ownsFile(self.storage.clone(), &path).map_err(|e|e.to_string())? { return Err("Plugin scope moves require an explicit database relocation transaction".into()); }
        }
        Ok(())
    }

    /// Captures the full portable content tree and existing configuration during a scope move.
    fn snapshot(&self, record: &ExtensionRecord) -> Result<BTreeMap<String, String>, String> {
        let mut files = BTreeMap::new();
        if !record.sourceName.is_empty() {
            let path = format!(
                "{}/{}",
                Self::root(&record.kind, &record.scope)?,
                record.sourceName
            );
            if !self.storage.exists(&path).map_err(|e| e.to_string())? {
                return Err(format!("Extension source is missing: {path}"));
            }
            if record.kind == "package" {
                files.insert(
                    format!("content/{}", record.sourceName),
                    STANDARD.encode(self.storage.readBytes(&path).map_err(|e| e.to_string())?),
                );
            } else {
                self.snapshotTree(&path, &format!("content/{}", record.sourceName), &mut files)?;
            }
        }
        if record.kind == "package" {
            self.snapshotTree(&self.configRoot(record)?, "config", &mut files)?;
            self.snapshotTree(&self.configRoot(record)?.replacen("/plugins/configs/", "/plugins/data/", 1), "data", &mut files)?;
            self.snapshotTree(&Self::providerProfilesRoot(&record.id, &record.scope)?, "provider_profiles", &mut files)?;
        }
        Ok(files)
    }

    /// Recursively records host directory entries and rejects any listing outside its requested root.
    fn snapshotTree(
        &self,
        root: &str,
        prefix: &str,
        files: &mut BTreeMap<String, String>,
    ) -> Result<(), String> {
        if !self.storage.exists(root).map_err(|e| e.to_string())? {
            return Ok(());
        }
        for entry in self.storage.list(root).map_err(|e| e.to_string())? {
            let name = entry
                .path
                .strip_prefix(&format!("{root}/"))
                .ok_or("Storage entry escaped its requested root")?;
            validateSegment(name)?;
            if crate::PluginStorage::ownsFile(self.storage.clone(), &entry.path).map_err(|e|e.to_string())? { continue; }
            let relative = format!("{prefix}/{name}");
            if entry.isDirectory {
                self.snapshotTree(&entry.path, &relative, files)?;
            } else {
                files.insert(
                    relative,
                    STANDARD.encode(
                        self.storage
                            .readBytes(&entry.path)
                            .map_err(|e| e.to_string())?,
                    ),
                );
            }
        }
        Ok(())
    }

    /// Maps a validated bundle entry to its strictly owned materialization path.
    fn filePath(&self, record: &ExtensionRecord, relative: &str) -> Result<String, String> {
        for segment in relative.split('/') {
            validateSegment(segment)?;
        }
        let (section, tail) = relative
            .split_once('/')
            .ok_or("Extension bundle section is missing")?;
        match section {
            "content" => {
                let allowed = match record.kind.as_str() {
                    "package" => tail == record.sourceName,
                    "skill" => tail
                        .strip_prefix(&format!("{}/", record.sourceName))
                        .is_some(),
                    _ => false,
                };
                if !allowed || record.sourceName.is_empty() {
                    return Err("Extension bundle escaped its owned source".to_string());
                }
                Ok(format!(
                    "{}/{tail}",
                    Self::root(&record.kind, &record.scope)?
                ))
            }
            "data" if record.kind == "package" => {
                Ok(format!("{}/{tail}", self.configRoot(record)?.replacen("/plugins/configs/", "/plugins/data/", 1)))
            }
            "config" if record.kind == "package" => {
                Ok(format!("{}/{tail}", self.configRoot(record)?))
            }
            "provider_profiles" if record.kind == "package" => {
                Ok(format!("{}/{tail}", Self::providerProfilesRoot(&record.id, &record.scope)?))
            }
            _ => Err("Unknown extension bundle section".to_string()),
        }
    }

    /// Scope moves publish each file through the same path as any other synchronized file.
    fn writeOwnedBytes(
        &self,
        record: &ExtensionRecord,
        path: &str,
        bytes: &[u8],
    ) -> Result<(), String> {
        if record.scope == "space" {
            RuntimeFileSyncStore::new(self.storage.clone(), RUNTIME_SYNC_DIR_PATH)
                .writeBytes(path, bytes)
        } else {
            self.storage
                .writeBytes(path, bytes)
                .map_err(|e| e.to_string())
        }
    }

    fn materialize(&self, record: &ExtensionRecord) -> Result<(), String> {
        for (relative, encoded) in &record.files {
            self.writeOwnedBytes(
                record,
                &self.filePath(record, relative)?,
                &STANDARD.decode(encoded).map_err(|e| e.to_string())?,
            )?;
        }
        Ok(())
    }
}

/// Creates a collision-resistant entity path without deriving filesystem paths from display names.
pub fn recordPath(kind: &str, id: &str, scope: &str) -> Result<String, String> {
    ExtensionStore::root(kind, scope)?;
    if id.trim().is_empty() {
        return Err("Extension id cannot be empty".to_string());
    }
    Ok(format!(
        "runtime/extensions/{scope}/records/{kind}-{:x}.json",
        Sha256::digest(id.as_bytes())
    ))
}

/// Resolves the retired settings namespace through the extension owner's storage scope.
pub fn legacySettingsDirectory(scope: &str) -> Result<String, String> {
    use operit_util::RuntimeStorageLayout::{EXTENSIONS_DEVICE, EXTENSIONS_SPACE};
    let root = match scope {
        "space" => EXTENSIONS_SPACE.path,
        "device" => EXTENSIONS_DEVICE.path,
        _ => return Err(format!("Unknown extension scope: {scope}")),
    };
    Ok(format!("{root}/settings"))
}

/// Resolves legacy settings with the exact same identity encoding as its owning record.
pub fn legacySettingsPath(kind: &str, id: &str, scope: &str) -> Result<String, String> {
    Ok(recordPath(kind, id, scope)?
        .replace("/records/", "/settings/")
        .replace(".json", ".preferences.json"))
}

/// Accepts only the two explicit installation scopes.
fn validateScope(scope: &str) -> Result<(), String> {
    match scope {
        "device" | "space" => Ok(()),
        _ => Err(format!("Unknown extension scope: {scope}")),
    }
}

/// Rejects absolute, traversing and multi-segment names at all filesystem boundaries.
fn validateSegment(segment: &str) -> Result<(), String> {
    if segment.is_empty()
        || segment == "."
        || segment == ".."
        || segment
            .chars()
            .any(|c| matches!(c, '/' | '\\' | ':' | '\0'))
    {
        return Err(format!("Invalid extension path segment: {segment}"));
    }
    Ok(())
}

#[cfg(test)]
#[path = "tests/ExtensionStoreTests.rs"]
mod tests;
