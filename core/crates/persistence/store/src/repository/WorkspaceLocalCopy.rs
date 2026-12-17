use super::*;
use crate::CoreNodeIdentityStore::CoreNodeIdentityStore;
use crate::PreferencesDataStore::{CoreNodeStateStore, Preferences};
use operit_vfs::VfsPath;

type Error = PreferencesDataStoreError;

#[derive(serde::Serialize, serde::Deserialize)]
struct CopyBinding {
    source: String,
    target: String,
    created: i64,
}

fn external(path: &str) -> Result<&str, Error> {
    let (owner, local) = VfsPath::splitNodePath(path)
        .ok_or_else(|| Error::Message("Expected a node-owned external folder".into()))?;
    if !(local.starts_with("/virtual/") || local.starts_with("/data/"))
        || VfsPath::workspaceBindingAddress(path).map_err(Error::Message)? != path
    {
        return Err(Error::Message("Expected a canonical external mount".into()));
    }
    Ok(owner)
}

impl WorkspacePreferenceStore {
    fn copies(&self) -> CoreNodeStateStore {
        CoreNodeStateStore::newWithStorage(
            self.dataStore.storageHost.clone(),
            // Keep local mount choices with the node's snapshot-private routing policy.
            "runtime/link_access/workspace_local_copies.preferences.json",
        )
    }

    fn copyKey(id: &str, folder: &str) -> PreferencesKey {
        stringPreferencesKey(&format!("copy_{}_{id}_{folder}", id.len()))
    }

    fn localNode(&self) -> Result<String, Error> {
        CoreNodeIdentityStore::new(self.dataStore.storageHost.clone())
            .identity()
            .map(|identity| identity.nodeId)
            .map_err(Error::Message)
    }

    // Never persist this view. Exports, edits and sync must use the shared record.
    fn projectCopies(
        &self,
        workspace: &mut Workspace,
        preferences: &Preferences,
    ) -> Result<(), Error> {
        for folder in &mut workspace.folders {
            let key = Self::copyKey(&workspace.id, &folder.name);
            let Some(raw) = preferences.get(&key) else {
                continue;
            };
            let binding: CopyBinding = serde_json::from_value(raw.clone())?;
            if binding.source == folder.path
                && binding.created == workspace.createdAt
                && external(&binding.target)? == self.localNode()?
            {
                external(&binding.source)?;
                folder.path = binding.target;
            }
        }
        workspace.validate().map_err(Error::Message)
    }

    /// Resolves only explicitly linked folders for execution on this device.
    pub fn getLocalById(&self, id: &str) -> Result<Option<Workspace>, Error> {
        let mut workspace = self.getById(id)?;
        if let Some(value) = &mut workspace {
            self.projectCopies(value, &self.copies().data()?)?;
        }
        Ok(workspace)
    }

    /// Projects the same device-specific view into the chat list and workspace browser.
    pub fn localWorkspacesFlow(&self) -> Flow<Vec<Workspace>> {
        let store = self.clone();
        self.allWorkspacesFlow().mapResult(move |mut workspaces| {
            if !workspaces.is_empty() {
                let copies = store.copies().data()?;
                for workspace in &mut workspaces {
                    store.projectCopies(workspace, &copies)?;
                }
            }
            Ok(workspaces)
        })
    }

    /// Links an existing external mount to a validated local directory. None clears only this link.
    pub fn setLocalCopy(
        &self,
        id: &str,
        name: &str,
        target: Option<&str>,
    ) -> Result<Workspace, Error> {
        let workspace = self
            .getById(id)?
            .ok_or_else(|| Error::Message("Unknown workspace".into()))?;
        let folder = workspace
            .folderByName(name)
            .ok_or_else(|| Error::Message("Unknown workspace folder".into()))?;
        let key = Self::copyKey(id, name);
        let value = if let Some(target) = target {
            external(&folder.path)?;
            if external(target)? != self.localNode()? {
                return Err(Error::Message("The copy must belong to this device".into()));
            }
            Some(serde_json::to_value(CopyBinding {
                source: folder.path.clone(),
                target: target.into(),
                created: workspace.createdAt,
            })?)
        } else {
            None
        };
        let result = self.copies().try_edit_result(|prefs| {
            match value {
                Some(value) => prefs.set(&key, value),
                None => prefs.remove(&key),
            }
            let mut projected = workspace.clone();
            self.projectCopies(&mut projected, prefs)?;
            Ok::<_, Error>(projected)
        })?;
        self.dataStore.notifyChanged();
        Ok(result)
    }
}
