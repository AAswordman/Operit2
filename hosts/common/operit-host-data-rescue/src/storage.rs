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
    cleanup_at(default_runtime, None, std::time::SystemTime::now())
}

/// Uses explicit maintenance roots only when the selected external volumes are known.
pub(super) fn cleanup_at(
    default_runtime: &Path,
    host: Option<&NativeRescueHost>,
    now: std::time::SystemTime,
) -> Result<(), String> {
    let application = application_root(default_runtime)?;
    let catalog = application.join("data-rescue");
    reject_symlink(&catalog)?;
    reject_symlink(&catalog.join("commit.json"))?;
    if !catalog.try_exists().map_err(text)?
        || catalog.join("commit.json").try_exists().map_err(text)?
    {
        return Ok(());
    }
    for entry in fs::read_dir(catalog).map_err(text)? {
        let entry = entry.map_err(text)?;
        let id = entry.file_name().to_string_lossy().into_owned();
        if uuid::Uuid::parse_str(&id).is_err() {
            continue;
        }
        let dir = entry.path();
        reject_symlink(&dir)?;
        if !dir.is_dir() {
            continue;
        }
        if !dir.join("completed.json").try_exists().map_err(text)?
            && !dir.join("aborted.json").try_exists().map_err(text)?
        {
            reject_symlink(&dir.join("completed.json"))?;
            reject_symlink(&dir.join("aborted.json"))?;
            let modified = dir.metadata().and_then(|m| m.modified()).map_err(text)?;
            if now.duration_since(modified).unwrap_or_default()
                >= operit_host_native_storage::ARCHIVE_RETENTION
            {
                cleanup_staging(&dir, &id, host)?;
            }
            continue;
        }
        for (name, phase) in [
            ("completed.json", "published"),
            ("aborted.json", "reverted"),
        ] {
            let record = dir.join(name);
            reject_symlink(&record)?;
            if !record.is_file() {
                continue;
            }
            let modified = record.metadata().and_then(|m| m.modified()).map_err(text)?;
            if now.duration_since(modified).unwrap_or_default()
                < operit_host_native_storage::ARCHIVE_RETENTION
            {
                continue;
            }
            let journal: Journal = serde_json::from_reader(std::io::BufReader::new(
                File::open(&record).map_err(text)?,
            ))
            .map_err(text)?;
            let Some(identity) = journal.identity_id.as_deref() else {
                continue;
            };
            let [plan] = journal.publications.as_slice() else {
                continue;
            };
            if journal.id != id || !journal.managed_roots_only || plan.phase != phase || plan.remove
            {
                continue;
            }
            let Ok(selection) = bootstrap::rescue_selection(default_runtime, identity) else {
                continue;
            };
            if selection.runtime != journal.runtime_root
                || selection.workspace != journal.workspace_root
                || selection.runtime != plan.target
                || !selection.runtime.is_dir()
            {
                continue;
            }
            if plan.checked_role(&application, &id)? != "runtime" {
                continue;
            }
            let path = if phase == "published" {
                &plan.retained
            } else {
                &plan.staged
            };
            if path.try_exists().map_err(text)? {
                fs::remove_dir_all(path).map_err(text)?;
            }
            fs::remove_file(record).map_err(text)?;
            plan.prune_empty();
            let _ = fs::remove_dir(&dir);
        }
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
    let roles = ["runtime", "workspaces", "client", "secure", "cli-config"];
    let mut paths = Vec::new();
    for role in roles {
        let path = staged.join(role);
        reject_symlink(&path)?;
        if path.is_dir() {
            paths.push(path);
        }
    }
    let application_import = paths.is_empty() || paths.contains(&staged.join("client"));
    let mut external_found = false;
    if let Some(host) = host {
        for (role, root) in &host.publication_roots {
            if root.starts_with(&host.application) {
                continue;
            }
            let plan = host.publication(id, role, root.clone())?;
            plan.checked_role(&host.application, id)?;
            if plan.retained.try_exists().map_err(text)? {
                return Ok(());
            }
            if plan.staged.is_dir() {
                fs::remove_dir_all(&plan.staged).map_err(text)?;
                plan.prune_empty();
                external_found = true;
            }
        }
    }
    for path in paths {
        fs::remove_dir_all(path).map_err(text)?;
    }
    if secrets.is_file() {
        fs::remove_file(secrets).map_err(text)?;
    }
    let _ = fs::remove_dir(staged);
    let _ = fs::remove_dir(retained);
    if !application_import || external_found {
        let _ = fs::remove_dir(dir);
    }
    Ok(())
}

impl NativeRescueHost {
    /// Measures app-owned roots once and estimates a staged ZIP from the actual export selection.
    pub(super) fn storage_usage(
        &self,
        roots: &RescueRoots,
        pending: bool,
    ) -> Result<Value, String> {
        let directories = BTreeSet::from([
            &self.application,
            &roots.runtime_root,
            &roots.workspace_root,
        ]);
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
            let overhead: u64 = files
                .iter()
                .map(|file| 512 + 3 * file.path.len() as u64)
                .sum();
            Some(payload_bytes(&files)? + overhead + 1024)
        };
        Ok(json!({"usedBytes":used, "backupBytes":estimate,
            "availableBytes":fs2::available_space(&self.application).map_err(text)?}))
    }
}
