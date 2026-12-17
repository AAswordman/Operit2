//! One explicit sync coordinator on the node with the local copy binding.
use super::*;
use operit_store::repository::WorkspacePreferenceStore::WorkspacePreferenceStore;
use operit_store::workspace_exchange::{digest, plan, Action, Manifest};
use operit_store::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore};
use operit_tools::tools::defaultTool::standard::StandardFileSystemTools::StandardFileSystemTools;

pub(super) async fn run(
    application: &OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let (id,name,scope,apply)=match args {
        [id,name,scope]=>(id,name,scope,None),
        [id,name,scope,flag,token] if flag=="--apply"=>(id,name,scope,Some(token)),
        _=>return Err("usage: operit2 workspace sync <id> <folder> <relative-path|.> [--apply <review-sha256>]".into())
    };
    let host = &application.hostManager;
    let storage = host
        .runtimeStorageHost
        .clone()
        .ok_or("Missing workspace storage")?;
    let store = WorkspacePreferenceStore::withStorage(storage.clone());
    let shared = store
        .getById(id)
        .map_err(|e| e.to_string())?
        .ok_or("Unknown workspace")?;
    let local = get_workspace(application, id)?;
    let source = &shared.folderByName(name).ok_or("Unknown folder")?.path;
    let target = &local.folderByName(name).ok_or("Unknown local folder")?.path;
    let (peer, remote_root) =
        VfsPath::splitNodePath(source).ok_or("Expected a remote external mount")?;
    let (here, local_root) =
        VfsPath::splitNodePath(target).ok_or("Expected a local external mount")?;
    let node = CoreNodeIdentityStore::new(storage.clone())
        .identity()?
        .nodeId;
    if here != node || peer == here || shared.createdAt != local.createdAt {
        return Err("Pair distinct devices and select the local copy on this device first".into());
    }
    let unchanged = || -> Result<(), String> {
        if get_workspace(application, id)? != local
            || store.getById(id).map_err(|e| e.to_string())?.as_ref() != Some(&shared)
        {
            return Err("Workspace changed. Preview again".into());
        }
        Ok(())
    };
    let tools = StandardFileSystemTools::new(
        host.vfs()?,
        host.httpHost.clone().ok_or("Host unavailable")?,
        host.systemOperationHost.clone(),
        storage.clone(),
        application.toolHandler.runtimeSupport(),
    );
    let state = CoreNodeStateStore::newWithStorage(
        storage,
        "runtime/link_access/workspace_exchange.preferences.json",
    );
    let identity = digest(
        json!(["exchange-v1", id, shared.createdAt, name, source, target])
            .to_string()
            .as_bytes(),
    );
    let key = stringPreferencesKey(&identity);
    let current = state.data().map_err(|e| e.to_string())?;
    let base: Manifest = current
        .getTyped(&key)
        .map_err(|e| e.to_string())?
        .unwrap_or_default();
    let snapshot = || async {
        tokio::try_join!(
            tools.workspace_manifest(None, local_root, scope),
            tools.workspace_manifest(Some(peer), remote_root, scope)
        )
    };
    let (left, right) = snapshot().await?;
    let actions = plan(scope, &left, &right, &base)?;
    unchanged()?;
    let review = digest(
        json!([identity, scope, left, right, base])
            .to_string()
            .as_bytes(),
    );
    if apply.is_some_and(|token| token != &review) {
        return Err("Preview expired. Run workspace sync without --apply again".into());
    }
    let mut report = Vec::new();
    let mut copies = 0;
    let mut skipped = 0;
    for (file, action) in &actions {
        if *action == Action::Equal {
            continue;
        }
        let mut backup = None;
        if matches!(action, Action::Conflict | Action::Deletion) {
            skipped += 1;
        } else if apply.is_some() {
            unchanged()?;
            let a = (None, local_root);
            let b = (Some(peer), remote_root);
            let (from, to, hash, old) = if *action == Action::Push {
                (a, b, left.get(file), right.get(file))
            } else {
                (b, a, right.get(file), left.get(file))
            };
            backup = tools
                .workspace_copy(
                    from,
                    to,
                    file,
                    hash.ok_or("Missing planned source")?,
                    old.map(String::as_str),
                )
                .await
                .map_err(|e| {
                    format!("Stopped at {file} after {copies} confirmed writes. Preview again: {e}")
                })?;
            copies += 1;
        }
        output.push_stdout_line(format!(
            "{action:?} {file}{}",
            backup
                .as_ref()
                .map(|p| format!(" (previous version: {p})"))
                .unwrap_or_default()
        ));
        report.push(json!({"path":file,"action":action,"backup":backup,"local":left.get(file),"source":right.get(file)}));
    }
    if apply.is_some() {
        let (after_local, after_peer) = snapshot().await.map_err(|e| {
            format!("{copies} writes confirmed. Cannot verify both sides, preview again: {e}")
        })?;
        unchanged()?;
        let mut next = base.clone();
        for (file, action) in &actions {
            if matches!(action, Action::Conflict | Action::Deletion) {
                continue;
            }
            let expected = if *action == Action::Pull {
                right.get(file)
            } else {
                left.get(file)
            }
            .ok_or("Missing verified hash")?;
            if after_local.get(file) != Some(expected) || after_peer.get(file) != Some(expected) {
                return Err(format!("{file} changed during sync. Preview again"));
            }
            next.insert(file.clone(), expected.clone());
        }
        let value = serde_json::to_value(next).map_err(|e| e.to_string())?;
        let saved = state
            .edit_result(|prefs| {
                if prefs.get(&key) != current.get(&key) {
                    return false;
                }
                prefs.set(&key, value);
                true
            })
            .map_err(|e| e.to_string())?;
        if !saved {
            return Err("Concurrent sync changed the baseline. Preview again".into());
        }
        output.push_stdout_line(format!(
            "{copies} transferred, {skipped} unresolved. No deletions applied."
        ));
    } else {
        output.push_stdout_line(format!("Preview only. {} files, {skipped} unresolved. Review changes before adding --apply {review}",actions.len()));
    }
    output.setJsonStdout(json!({"review":review,"applied":apply.is_some(),"copied":copies,"unresolved":skipped,"files":actions.len(),"changes":report}));
    Ok(())
}
