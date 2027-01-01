//! The device owns identity metadata and storage roots. Each frontend owns its selection.
use super::*;
use crate::StorageLease;

/// Resolves the installed CLI profile independently of explicitly isolated CLI sessions.
pub fn cli_config_dir(default_runtime: &Path) -> PathBuf {
    let app = default_runtime
        .parent()
        .expect("Desktop runtime has an application root");
    #[cfg(target_os = "linux")]
    {
        let base = std::env::var_os("XDG_CONFIG_HOME")
            .map(PathBuf::from)
            .unwrap_or_else(|| {
                PathBuf::from(std::env::var_os("HOME").expect("HOME is required for CLI config"))
                    .join(".config")
            });
        base.join(
            app.file_name()
                .expect("Desktop application directory has a name"),
        )
    }
    #[cfg(not(target_os = "linux"))]
    app.join("cli")
}

/// The full profile is also the wire format for isolated command and gateway sessions.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(rename_all = "camelCase")]
pub struct CliProfile {
    pub runtime_root: PathBuf,
    pub workspace_root: PathBuf,
    pub active_identity_id: String,
    pub identities: Vec<Identity>,
}

#[derive(Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    active_identity_id: String,
}

#[derive(Deserialize)]
#[serde(untagged)]
enum CliFile {
    Legacy(CliProfile),
    Selection(Selection),
}

/// Distinguishes a new frontend from a damaged or unreadable selection.
fn read_cli(dir: &Path) -> Result<Option<CliFile>, String> {
    let path = checked_descendant(dir, "storage.json")?;
    match fs::read(&path) {
        Ok(bytes) => serde_json::from_slice(&bytes)
            .map(Some)
            .map_err(|e| format!("Invalid {}: {e}", path.display())),
        Err(e) if e.kind() == std::io::ErrorKind::NotFound => Ok(None),
        Err(e) => Err(text(e)),
    }
}

/// Publishes the CLI selection only after all referenced identities are durable.
fn select(dir: &Path, id: &str) -> Result<(), String> {
    let host = NativeRuntimeStorageHost::new(dir.to_owned(), dir.join("workspaces"));
    publish(
        &host,
        "runtime/storage.json",
        &serde_json::to_vec(&json!({"activeIdentityId": id})).map_err(text)?,
    )
}

/// Advances the version observed by running clients even for consecutive changes in one millisecond.
fn next_version(previous: i64) -> Result<i64, String> {
    Ok(millis(SystemTime::now())?.max(
        previous
            .checked_add(1)
            .ok_or("Invalid registry timestamp")?,
    ))
}

/// Imports an explicit legacy catalog once, retaining the GUI selection and all client settings.
fn import(
    default_runtime: &Path,
    dir: &Path,
    profile: CliProfile,
    saved: Option<Registry>,
) -> Result<Registry, String> {
    let legacy = Registry {
        confirmed: true,
        runtime_root: profile.runtime_root,
        workspace_root: profile.workspace_root,
        active_identity_id: profile.active_identity_id.clone(),
        identities: profile.identities,
        updated_at: millis(SystemTime::now())?,
        settings: BTreeMap::new(),
    };
    legacy.validate()?;
    let mut pending = BTreeSet::new();
    let record = match saved {
        Some(mut gui) => {
            if gui.confirmed {
                if gui.runtime_root != legacy.runtime_root
                    || gui.workspace_root != legacy.workspace_root
                {
                    return Err("CLI and desktop storage roots differ. Align the roots before sharing identities.".into());
                }
                gui.validate_selection(default_runtime)?;
            } else {
                gui.runtime_root = legacy.runtime_root;
                gui.workspace_root = legacy.workspace_root;
                gui.confirmed = true;
                pending.insert(gui.active_identity_id.clone());
            }
            for entry in legacy.identities {
                if !gui.identities.iter().any(|known| known.id == entry.id) {
                    pending.insert(entry.id.clone());
                    gui.identities.push(entry);
                }
            }
            gui.updated_at = next_version(gui.updated_at)?;
            gui
        }
        None => {
            pending.extend(legacy.identities.iter().map(|entry| entry.id.clone()));
            legacy
        }
    };
    // Only legacy entries with no physical storage may start as pending identities.
    let mut fresh = BTreeSet::new();
    for id in &pending {
        let relative = format!("identities/{id}");
        let root = checked_descendant(&record.runtime_root, &relative)?;
        let workspace = checked_descendant(&record.workspace_root, &relative)?;
        if root.try_exists().map_err(text)? || workspace.try_exists().map_err(text)? {
            check_identity(&root, &workspace)?;
        } else {
            fresh.insert(id.as_str());
        }
    }
    record.save_identities(&fresh, |_| true)?;
    record.validate_selection(default_runtime)?;
    record.persist(default_runtime)?;
    select(dir, &profile.active_identity_id)?;
    Ok(record)
}

/// Reads the device metadata without triggering Flutter's first-run initialization.
fn device_record(default_runtime: &Path) -> Result<Option<Registry>, String> {
    raw(default_runtime)?
        .as_deref()
        .map(|data| decode(default_runtime, data))
        .transpose()
}

/// Admits a CLI-only installation before checking the existing data tree for orphaned files.
pub fn prepare_startup(default_runtime: &Path) -> Result<(), String> {
    let dir = cli_config_dir(default_runtime);
    let _lock = registry_lock(default_runtime)?;
    match read_cli(&dir)? {
        Some(CliFile::Legacy(profile)) => {
            let saved = device_record(default_runtime)?;
            // A separate installation cannot replace the roots of a configured GUI.
            if saved.as_ref().is_some_and(|gui| {
                gui.confirmed
                    && (gui.runtime_root != profile.runtime_root
                        || gui.workspace_root != profile.workspace_root)
            }) {
                return Ok(());
            }
            import(default_runtime, &dir, profile, saved)?;
        }
        Some(CliFile::Selection(_)) if raw(default_runtime)?.is_none() => {
            return Err("Missing device identity registry".into());
        }
        _ => {}
    }
    Ok(())
}

/// Applies one CLI operation to the current catalog under the same file lock as Flutter.
pub fn update_cli(
    default_runtime: &Path,
    dir: &Path,
    initial: impl FnOnce() -> CliProfile,
    edit: impl FnOnce(&mut CliProfile) -> Result<(), String>,
) -> Result<CliProfile, String> {
    let _lease = StorageLease::acquire(default_runtime, false)?;
    let _lock = registry_lock(default_runtime)?;
    let saved = device_record(default_runtime)?;
    let (mut registry, selected) = match read_cli(dir)? {
        Some(CliFile::Legacy(profile)) => {
            let id = profile.active_identity_id.clone();
            (import(default_runtime, dir, profile, saved)?, Some(id))
        }
        Some(CliFile::Selection(pointer)) => (
            saved.ok_or("Missing device identity registry")?,
            Some(pointer.active_identity_id),
        ),
        None => {
            let registry = match saved {
                Some(record) => record,
                None => {
                    let seed = initial();
                    let record = Registry {
                        confirmed: true,
                        runtime_root: seed.runtime_root,
                        workspace_root: seed.workspace_root,
                        identities: seed.identities,
                        active_identity_id: seed.active_identity_id,
                        updated_at: millis(SystemTime::now())?,
                        settings: BTreeMap::new(),
                    };
                    record.validate()?;
                    commit(default_runtime, None, &record)?;
                    record
                }
            };
            (registry, None)
        }
    };
    if !registry.confirmed {
        return Err("Confirm storage in the desktop app before using the CLI".into());
    }
    let mut profile = CliProfile {
        runtime_root: registry.runtime_root.clone(),
        workspace_root: registry.workspace_root.clone(),
        identities: registry.identities.clone(),
        active_identity_id: selected
            .clone()
            .unwrap_or_else(|| registry.active_identity_id.clone()),
    };
    edit(&mut profile)?;
    let changed_selection = selected.as_ref() != Some(&profile.active_identity_id);
    if changed_selection
        && !profile
            .identities
            .iter()
            .any(|entry| entry.id == profile.active_identity_id)
    {
        return Err("CLI selection must refer to a registered identity".into());
    }
    if registry.identities.len() > 1
        && (registry.runtime_root != profile.runtime_root
            || registry.workspace_root != profile.workspace_root)
    {
        return Err(
            "A single-identity storage move cannot relocate a shared device registry".into(),
        );
    }
    if profile.identities != registry.identities
        || profile.runtime_root != registry.runtime_root
        || profile.workspace_root != registry.workspace_root
    {
        let next = Registry {
            confirmed: true,
            runtime_root: profile.runtime_root.clone(),
            workspace_root: profile.workspace_root.clone(),
            identities: profile.identities.clone(),
            active_identity_id: registry.active_identity_id.clone(),
            updated_at: next_version(registry.updated_at)?,
            settings: std::mem::take(&mut registry.settings),
        };
        next.validate()?;
        commit(default_runtime, Some(&registry), &next)?;
    }
    if changed_selection {
        select(dir, &profile.active_identity_id)?;
    }
    Ok(profile)
}

/// Resolves rescue roots without initializing an identity, repairing files or migrating a profile.
pub fn rescue_roots(default_runtime: &Path, dir: &Path) -> Result<RescueRoots, String> {
    let (runtime_root, workspace_root) = match read_cli(dir)? {
        Some(CliFile::Legacy(profile)) => (profile.runtime_root, profile.workspace_root),
        _ => {
            let record = confirmed_registry(default_runtime)?;
            (record.runtime_root, record.workspace_root)
        }
    };
    Ok(RescueRoots {
        runtime_root,
        workspace_root,
        cli_config_root: Some(dir.to_owned()),
    })
}
