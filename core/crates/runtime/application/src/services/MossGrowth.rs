//! Local version history for confirmed shared Moss skills and the Moss persona.
//! Space replicates memory preferences. The Git object database is node-local.
use super::*;
use std::collections::BTreeMap;
use std::sync::Mutex;

#[path = "MossGrowthGit.rs"]
mod git;
use git::Repo;

#[cfg(test)]
#[path = "MossGrowthTests.rs"]
mod tests;

static SERIAL: Mutex<()> = Mutex::new(());
const PAGE: usize = 24;
const STALE: &str = "Moss changed since the preview. Refresh the record and compare again.";

#[derive(Clone, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Change {
    path: String,
    at: i64,
    action: String,
    source: String,
    // The creator and the version belong to the replicated note. 'source'
    // describes how this device recorded it. Older commits have neither field.
    #[serde(skip_serializing_if = "Option::is_none")]
    origin: Option<Origin>,
    #[serde(skip_serializing_if = "Option::is_none")]
    memory_version: Option<u64>,
    #[serde(skip_serializing_if = "Option::is_none")]
    authored_at: Option<i64>,
    before: Option<String>,
    after: Option<String>,
    restored_from: Option<String>,
}

impl Change {
    fn validate(&self) -> Result<(), String> {
        check_path(&self.path)?;
        if self.before == self.after || self.at < 0
            || !matches!(self.action.as_str(), "add" | "update" | "remove" | "restore")
            || !matches!(self.source.as_str(), "user" | "moss" | "learned" | "replica")
        {
            return Err("Invalid Moss growth record.".into());
        }
        for id in [&self.before, &self.after, &self.restored_from].into_iter().flatten() {
            git::check_id(id)?;
        }
        Ok(())
    }

    fn summary(&self, id: &str) -> Value {
        json!({"id": id, "path": self.path, "at": self.at, "action": self.action,
            "source": self.source, "origin": self.origin, "memoryVersion": self.memory_version,
            "authoredAt":self.authored_at, "restoredFrom": self.restored_from})
    }
}

fn check_path(path: &str) -> Result<(), String> {
    if path != "persona" && !path.starts_with("skills/") {
        return Err("Only the Moss persona and shared skills have local Git history.".into());
    }
    validate(path, "version")
}

pub(super) fn tracked(item: &Entry) -> bool {
    item.confirmed && (item.path == "persona" || (item.path.starts_with("skills/") && item.shared))
        && prompt_safe(&item.path, &item.text)
        && !private_details(&item.path) && !private_details(&item.text)
}

fn removal_key(path: &str) -> operit_store::PreferencesDataStore::PreferencesKey {
    stringPreferencesKey(&format!("removed/{}", fingerprint(path)))
}

/// A second deletion must invalidate an earlier preview of an absent entry.
/// This token follows the path through Space, independent of each local Git tip.
pub(super) fn record_removal(data: &mut Preferences, path: &str) {
    if path == "persona" || path.starts_with("skills/") {
        data.set(&removal_key(path), new_version());
    }
}

fn preview_version(data: &Preferences, path: &str, current: Option<&Entry>) -> Result<u64, String> {
    if let Some(entry) = current { return Ok(entry.version); }
    Ok(data.getTyped::<u64>(&removal_key(path)).map_err(|e| e.to_string())?.unwrap_or_default())
}

// Git receives the current text and non-identifying revision metadata only.
// Never serialize Entry, inline revisions, evidence, node IDs or tool output.
#[derive(PartialEq, Eq)]
struct Tracked {
    text: String,
    origin: Origin,
    version: u64,
    authored_at: i64,
}

// A present path with no value freezes its Git tip during conflict resolution.
// Only a genuinely absent or untracked item removes a previously tracked file.
fn snapshot(data: &Preferences) -> Result<BTreeMap<String, Option<Tracked>>, String> {
    let mut files = BTreeMap::new();
    let conflicts = edits::conflicts(data);
    for (path, value) in visible_records(data) {
        if path != "persona" && !path.starts_with("skills/") { continue; }
        if conflicts.contains(path) {
            files.insert(path.to_owned(), None);
            continue;
        }
        let entry = Entry::deserialize(value).map_err(|e| e.to_string())?;
        if entry.path != path { return Err("Moss memory path mismatch.".into()); }
        if tracked(&entry) {
            files.insert(entry.path, Some(Tracked {
                text: entry.text, origin: entry.source, version: entry.version, authored_at: entry.updated_at,
            }));
        }
    }
    Ok(files)
}

struct Batch<'a> {
    repo: Repo<'a>,
    original: Option<String>,
    tip: Option<String>,
    tree: Option<String>,
    files: git::Files,
}

impl<'a> Batch<'a> {
    fn open(storage: &'a dyn RuntimeStorageHost) -> Result<Self, String> {
        let repo = Repo(storage);
        let tip = repo.head()?;
        let (tree, files) = match &tip {
            Some(id) => {
                let commit = repo.commit(id)?;
                let files = repo.files(&commit)?;
                (Some(commit.tree), files)
            }
            None => (None, git::Files::new()),
        };
        Ok(Self { repo, original: tip.clone(), tip, tree, files })
    }

    fn capture(&mut self, target: &BTreeMap<String, Option<Tracked>>, source: &str, restore: Option<&str>) -> Result<(), String> {
        let paths = self.files.keys().chain(target.keys()).cloned().collect::<BTreeSet<_>>();
        for path in paths {
            let entry = match target.get(&path) {
                Some(None) => continue,
                Some(Some(item)) => Some(item),
                None => None,
            };
            let content = entry.map(|item| item.text.as_str());
            let before = self.files.get(&path).cloned();
            let after = content.map(git::blob_id);
            if before == after { continue; }
            let action = if restore.is_some() { "restore" } else if after.is_none() { "remove" }
                else if before.is_none() { "add" } else { "update" };
            let change = Change { path: path.clone(), at: currentTimeMillis(), before, after: after.clone(),
                origin: entry.map(|e| e.origin), memory_version: entry.map(|e| e.version),
                authored_at: entry.map(|e| e.authored_at),
                source: source.into(), action: action.into(), restored_from: restore.map(str::to_owned) };
            let (tip, tree) = self.repo.append(self.tip.as_deref(), self.tree.as_deref(), &change, content)?;
            self.tip = Some(tip);
            self.tree = Some(tree);
            match after {
                Some(oid) => { self.files.insert(path, oid); }
                None => { self.files.remove(&path); }
            }
        }
        Ok(())
    }

    fn publish(self) -> Result<(), String> {
        if self.original != self.tip {
            let tip = self.tip.as_deref().ok_or("Moss history is missing its new tip.")?;
            self.repo.publish(self.original.as_deref(), tip)?;
        }
        Ok(())
    }
}

// Stage immutable Git objects from the exact preference transaction, then
// publish the branch only after the active entry has been committed to Space.
pub(super) fn edit<T>(
    storage: Storage, source: &str, restore: Option<&str>,
    apply: impl FnOnce(&mut Preferences, &mut State) -> Result<T, String>,
) -> Result<T, String> {
    let _guard = SERIAL.lock().map_err(|e| e.to_string())?;
    let host = storage.as_ref();
    let mut staged = None;
    let result = write_with_snapshot(storage.clone(), apply, |previous, current| {
        let before = snapshot(previous)?;
        let after = snapshot(current)?;
        if before != after {
            let mut batch = Batch::open(host)?;
            batch.capture(&before, "replica", None)?;
            batch.capture(&after, source, restore)?;
            staged = Some(batch);
        }
        Ok(())
    })?;
    if let Some(batch) = staged {
        batch.publish().map_err(|e| format!("Saved locally. Git history publication failed. Refresh Growth to reconcile. {e}"))?;
    }
    Ok(result)
}

fn reconcile(storage: &Storage) -> Result<(Preferences, Option<String>), String> {
    let _guard = SERIAL.lock().map_err(|e| e.to_string())?;
    let data = store(storage.clone()).data().map_err(|e| e.to_string())?;
    let mut batch = Batch::open(storage.as_ref())?;
    batch.capture(&snapshot(&data)?, "replica", None)?;
    let head = batch.tip.clone();
    batch.publish()?;
    Ok((data, head))
}

pub(crate) fn observe(storage: &Storage, seen: &mut Option<u64>) -> Result<(), String> {
    use std::hash::{Hash, Hasher};
    if !storage.exists(MOSS_MEMORY_PREFERENCES_PATH).map_err(|e| e.to_string())? { return Ok(()); }
    let data = store(storage.clone()).data().map_err(|e| e.to_string())?;
    // Space merges the settings revision and note heads independently. Watch
    // the materialized paths, not an unrelated worker's last settings write.
    let conflicts = edits::conflicts(&data);
    let mut versions = visible_records(&data).filter(|(path, value)| {
        value["confirmed"] == true && !conflicts.contains(*path)
            && (*path == "persona" || (path.starts_with("skills/") && value["shared"] == true))
    }).map(|(path, value)| (path, value["version"].as_u64())).collect::<Vec<_>>();
    versions.sort_unstable();
    let mut hasher = std::collections::hash_map::DefaultHasher::new();
    versions.hash(&mut hasher);
    conflicts.hash(&mut hasher);
    let revision = hasher.finish();
    if *seen == Some(revision) { return Ok(()); }
    reconcile(storage)?;
    *seen = Some(revision);
    Ok(())
}

pub(super) fn list(
    storage: &Storage, path: Option<&str>, category: Option<&str>, offset: usize,
) -> Result<Value, String> {
    if let Some(path) = path { check_path(path)?; }
    if !matches!(category, None | Some("persona" | "skills")) { return Err("Unknown growth category.".into()); }
    let (data, mut next) = reconcile(storage)?;
    let conflicts = edits::conflicts(&data);
    let repo = Repo(storage.as_ref());
    let mut records = Vec::new();
    let mut skipped = 0;
    while let Some(id) = next {
        let commit = repo.commit(&id)?;
        next = commit.parent;
        let change = commit.change;
        if path.is_some_and(|p| p != change.path) || category.is_some_and(|c| c != root(&change.path)) {
            continue;
        }
        if skipped < offset { skipped += 1; continue; }
        if records.len() == PAGE { return Ok(json!({"records": records, "more": true})); }
        let mut record = change.summary(&id);
        record["conflict"] = json!(conflicts.contains(change.path.as_str()) && !is_forgotten(&data, &change.path));
        records.push(record);
    }
    Ok(json!({"records": records, "more": false}))
}

// Resolve the requested version from main, never from a caller-supplied
// object path or arbitrary dangling blob. Verify both sides against Git trees.
fn resolve(repo: &Repo<'_>, mut next: Option<String>, id: &str, path: &str) -> Result<Change, String> {
    check_path(path)?;
    git::check_id(id)?;
    while let Some(current) = next {
        let commit = repo.commit(&current)?;
        if current != id { next = commit.parent; continue; }
        if commit.change.path != path { return Err("The selected revision belongs to another entry.".into()); }
        let before = match &commit.parent {
            Some(parent) => repo.lookup(&repo.commit(parent)?, path)?,
            None => None,
        };
        if before != commit.change.before || repo.lookup(&commit, path)? != commit.change.after {
            return Err("Moss Git revision differs from its recorded content.".into());
        }
        return Ok(commit.change);
    }
    Err("This version is unavailable in local Moss history.".into())
}

fn body(repo: &Repo<'_>, path: &str, oid: Option<&str>) -> Result<Option<String>, String> {
    oid.map(|id| {
        let text = repo.text(id)?;
        validate(path, &text)?;
        Ok(text)
    }).transpose()
}

pub(super) fn preview(storage: &Storage, id: &str, path: &str) -> Result<Value, String> {
    let (data, head) = reconcile(storage)?;
    let repo = Repo(storage.as_ref());
    let change = resolve(&repo, head, id, path)?;
    let mut result = change.summary(id);
    let current = get(&data, path)?;
    let conflict = current.is_some() && edits::conflicts(&data).contains(path);
    let pending = path == "persona" && edits::draft(&data).is_some();
    let locked = conflict || pending || current.as_ref().is_some_and(|item| !tracked(item));
    result["conflict"] = json!(conflict);
    result["pendingConfirmation"] = json!(pending);
    result["before"] = json!(body(&repo, path, change.before.as_deref())?);
    result["after"] = json!(body(&repo, path, change.after.as_deref())?);
    result["locked"] = json!(locked);
    if !locked {
        result["version"] = json!(preview_version(&data, path, current.as_ref())?);
        result["current"] = json!(current.as_ref().map(|item| &item.text));
    }
    Ok(result)
}

pub(super) fn restore(
    storage: Storage, id: &str, path: &str, before: bool, version: u64, boundary: i64, editor: bool,
) -> Result<Value, String> {
    if !editor && path == "persona" {
        return Err("Confirm a persona restore in Growth history.".into());
    }
    let repo = Repo(storage.as_ref());
    let change = resolve(&repo, repo.head()?, id, path)?;
    let target = if before { change.before } else { change.after };
    let text = body(&repo, path, target.as_deref())?;
    edit(storage, if editor { "user" } else { "moss" }, Some(id), |data, meta| {
        edits::check(data, path, editor, None)?;
        if path == "persona" { edits::review_draft(data, None, true)?; }
        if !editor && is_forgotten(data, path) {
            return Err("Only the user can restore a forgotten item in Growth history.".into());
        }
        let prior = get(data, path)?;
        if preview_version(data, path, prior.as_ref())? != version
            || prior.as_ref().is_some_and(|item| !tracked(item)) {
            return Err(STALE.into());
        }
        if prior.as_ref().map(|item| &item.text) == text.as_ref() {
            return Err("This version is already current.".into());
        }
        let Some(text) = text else {
            let active = prior.as_ref().ok_or(STALE)?;
            forget(data, meta, active);
            return Ok(json!({"removed": path}));
        };
        if !editor && (private_details(&text) || !prompt_safe(path, &text)) {
            return Err("Review this historical content in the local editor.".into());
        }
        meta.forgotten.remove(&fingerprint(path));
        meta.forgotten.remove(&fingerprint(&text));
        let entry = Entry {
            path: path.into(), text, shared: path != "persona", confirmed: true,
            source: if editor { Origin::User } else { Origin::Moss },
            version: 0, updated_at: currentTimeMillis(),
            expires_at: prior.as_ref().and_then(|item| item.expires_at),
            evidence: if editor { vec![] } else { vec![boundary] },
            supporting: Vec::new(), history: Vec::new(), observations: vec![], feedback: None,
        };
        let version = save(data, entry, prior.as_ref())?;
        Ok(json!({"restored": path, "version": version}))
    })
}
