//! Storage accounting and explicit cleanup under the exclusive rescue lease.
use super::*;

/// Measures regular files without following links or descending through reparse points.
fn file_bytes(root: &Path) -> Result<u64, String> {
    let mut bytes = 0u64;
    let mut pending = vec![root.to_owned()];
    while let Some(path) = pending.pop() {
        let metadata = fs::symlink_metadata(&path).map_err(text)?;
        if is_storage_link(&metadata) {
            continue;
        }
        if metadata.is_dir() {
            for entry in fs::read_dir(path).map_err(text)? {
                pending.push(entry.map_err(text)?.path());
            }
        } else if metadata.is_file() {
            bytes += metadata.len();
        }
    }
    Ok(bytes)
}

/// Reclaims expired staging and finalized identity copies under the storage lease.
pub fn cleanup_expired_copies(default_runtime: &Path) -> Result<(), String> {
    cleanup_at(default_runtime, None, stagingCutoffMicros())
}

/// Uses explicit maintenance roots only when the selected external volumes are known.
pub(super) fn cleanup_at(
    default_runtime: &Path,
    host: Option<&NativeRescueHost>,
    before: i64,
) -> Result<(), String> {
    let application = application_root(default_runtime)?;
    let catalog = application.join("data-rescue");
    reject_symlink(&catalog)?;
    reject_symlink(&catalog.join("commit.json"))?;
    if !catalog.try_exists().map_err(text)? || catalog.join("commit.json").try_exists().map_err(text)? {
        return Ok(());
    }
    let expired = |path: &Path| -> Result<bool, String> {
        Ok(operit_host_native_storage::modificationMicros(path, path.metadata()).map_err(text)? < before)
    };
    for entry in fs::read_dir(catalog).map_err(text)? {
        let entry = entry.map_err(text)?;
        let id = entry.file_name().to_string_lossy().into_owned();
        if uuid::Uuid::parse_str(&id).is_err() || !entry.file_type().map_err(text)?.is_dir() { continue; }
        let dir = entry.path();
        reject_symlink(&dir)?;
        let completed = dir.join("completed.json");
        let aborted = dir.join("aborted.json");
        reject_symlink(&completed)?;
        reject_symlink(&aborted)?;
        let (record, phase) = match (
            completed.try_exists().map_err(text)?,
            aborted.try_exists().map_err(text)?,
        ) {
            (true, false) => (completed, "published"),
            (false, true) => (aborted, "reverted"),
            (false, false) => {
                if expired(&dir)? {
                    cleanup_staging(&dir, &id, host)?;
                }
                continue;
            }
            (true, true) => continue,
        };
        if !record.is_file() || !expired(&record)? {
            continue;
        }
        let file = File::open(&record).map_err(text)?;
        let journal: Journal = serde_json::from_reader(std::io::BufReader::new(file)).map_err(text)?;
        let (Some(identity), [plan]) = (journal.identity_id.as_deref(), journal.publications.as_slice()) else { continue };
        if journal.id != id || !journal.managed_roots_only || plan.phase != phase || plan.remove { continue; }
        let Ok(selection) = bootstrap::rescue_selection(default_runtime, identity) else { continue };
        if selection.runtime != journal.runtime_root
            || selection.workspace != journal.workspace_root
            || selection.runtime != plan.target
            || !selection.runtime.is_dir()
        {
            continue;
        }
        if plan.checked_role(&application, &id)? != "runtime" { continue; }
        let path = if phase == "published" { &plan.retained } else { &plan.staged };
        if path.try_exists().map_err(text)? { fs::remove_dir_all(path).map_err(text)?; }
        fs::remove_file(record).map_err(text)?;
        plan.prune_empty();
        let _ = fs::remove_dir(&dir);
    }
    Ok(())
}

/// Removes only pre-publication data. An empty application catalog ties external
/// staging to its import until maintenance opens the matching roots again.
fn cleanup_staging(dir: &Path, id: &str, host: Option<&NativeRescueHost>) -> Result<(), String> {
    let staged = dir.join("staged");
    let retained = dir.join("retained");
    let secrets = dir.join("host-secrets.json");
    for path in [&staged, &retained, &secrets] {
        reject_symlink(path)?;
    }
    if retained.try_exists().map_err(text)? && fs::read_dir(&retained).map_err(text)?.next().is_some() {
        return Ok(());
    }
    let mut external = Vec::new();
    if let Some(host) = host {
        for (role, root) in &host.publication_roots {
            if root.starts_with(&host.application) { continue; }
            let plan = host.publication(id, role, root.clone())?;
            plan.checked_role(&host.application, id)?;
            if plan.retained.try_exists().map_err(text)? { return Ok(()); }
            if plan.staged.is_dir() { external.push(plan); }
        }
    }
    let mut local = Vec::new();
    for role in ["runtime", "workspaces", "client", "secure", "cli-config"] {
        let path = staged.join(role);
        reject_symlink(&path)?;
        if path.is_dir() { local.push(path); }
    }
    let keep_catalog = external.is_empty() && (local.is_empty() || local.contains(&staged.join("client")));
    for plan in external {
        fs::remove_dir_all(&plan.staged).map_err(text)?;
        plan.prune_empty();
    }
    for path in local { fs::remove_dir_all(path).map_err(text)?; }
    if secrets.is_file() { fs::remove_file(secrets).map_err(text)?; }
    let _ = fs::remove_dir(staged);
    let _ = fs::remove_dir(retained);
    if !keep_catalog {
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}

impl NativeRescueHost {
    /// Measures app-owned roots once and estimates a staged ZIP from the actual export selection.
    pub(super) fn storage_usage(&self, roots: &RescueRoots, pending: bool) -> Result<Value, String> {
        let directories = BTreeSet::from([&self.application, &roots.runtime_root, &roots.workspace_root]);
        let mut used = 0;
        for root in &directories {
            if directories
                .iter()
                .any(|other| root != other && root.starts_with(other))
            {
                continue;
            }
            if root.try_exists().map_err(text)? {
                used += file_bytes(root)?;
            }
        }
        let estimate = if pending {
            None
        } else {
            let files = self.list_files()?;
            // Budget uncompressed contents, ZIP64 headers, repeated paths and manifest entries.
            let overhead: u64 = files.iter().map(|file| 512 + 3 * file.path.len() as u64).sum();
            Some(payload_bytes(&files)? + overhead + 1024)
        };
        Ok(json!({"usedBytes":used, "backupBytes":estimate,
            "availableBytes":fs2::available_space(&self.application).map_err(text)?}))
    }
}
