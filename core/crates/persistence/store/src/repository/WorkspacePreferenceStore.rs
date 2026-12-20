use crate::PreferencesDataStore::{
    stringPreferencesKey, Flow, PreferencesDataStore, PreferencesDataStoreError,
    PreferencesKey,
};
use crate::RuntimeStorePaths::RuntimeStorePaths;
use operit_model::Workspace::{Workspace, WorkspaceFolder};
use uuid::Uuid;

/// Preference-backed store for named workspaces and their mounted folders.
#[derive(Clone)]
pub struct WorkspacePreferenceStore {
    dataStore: PreferencesDataStore,
}

impl WorkspacePreferenceStore {
    const PREFERENCES_VERSION: u32 = 2;

    /// Opens the same versioned workspace owner for background synchronization.
    pub fn openStore(storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>, path: &str) -> PreferencesDataStore {
        PreferencesDataStore::newWithStorage(storage, path)
            .withMigration(Self::PREFERENCES_VERSION, Self::migration)
    }

    /// Creates a workspace preference store over the explicitly supplied runtime storage host.
    pub fn withStorage(
        storage: std::sync::Arc<dyn operit_host_api::RuntimeStorageHost>,
    ) -> Self {
        Self {
            dataStore: PreferencesDataStore::newWithStorage(
                storage,
                operit_util::RuntimeStorageLayout::WORKSPACES_PREFERENCES_PATH,
            )
            .withMigration(Self::PREFERENCES_VERSION, Self::migration),
        }
    }

    /// Returns the independently synchronized record key for one workspace.
    fn workspaceDataKey(workspaceId: &str) -> PreferencesKey {
        stringPreferencesKey(&format!("workspace_{workspaceId}_data"))
    }

    /// Observes workspace records directly so a separately merged index cannot hide them.
    pub fn allWorkspacesFlow(&self) -> Flow<Vec<Workspace>> {
        self.dataStore.dataFlow().mapResult(|preferences| {
            let mut workspaces = preferences
                .iterEntries()
                .filter_map(|(key, json)| {
                    let id = key.strip_prefix("workspace_")?.strip_suffix("_data")?;
                    Some(Self::decodeWorkspace(id, json))
                })
                .collect::<Result<Vec<_>, _>>()?;
            workspaces.sort_by(|left, right| {
                left.name
                    .to_lowercase()
                    .cmp(&right.name.to_lowercase())
                    .then_with(|| left.id.cmp(&right.id))
            });
            Ok(workspaces)
        })
    }

    /// Loads every stored workspace.
    pub fn getAll(&self) -> Result<Vec<Workspace>, PreferencesDataStoreError> {
        self.allWorkspacesFlow().first()
    }

    /// Loads and validates the exact record addressed by the workspace id.
    pub fn getById(
        &self,
        workspaceId: &str,
    ) -> Result<Option<Workspace>, PreferencesDataStoreError> {
        if workspaceId.trim().is_empty() {
            return Ok(None);
        }
        let preferences = self.dataStore.dataFlow().first()?;
        preferences
            .get(&Self::workspaceDataKey(workspaceId))
            .map(|json| Self::decodeWorkspace(workspaceId, json))
            .transpose()
    }

    /// Creates a named workspace with the supplied folders.
    pub fn create(
        &self,
        name: String,
        folders: Vec<WorkspaceFolder>,
    ) -> Result<Workspace, PreferencesDataStoreError> {
        let timestamp = currentTimeMillis();
        let workspace = Workspace {
            id: Uuid::new_v4().to_string(),
            name,
            folders,
            createdAt: timestamp,
            updatedAt: timestamp,
        };
        self.upsert(workspace)
    }

    /// Writes one workspace record without a shared list that concurrent edits can overwrite.
    pub fn upsert(&self, mut workspace: Workspace) -> Result<Workspace, PreferencesDataStoreError> {
        for folder in &mut workspace.folders {
            folder.path = operit_vfs::VfsPath::workspaceBindingAddress(&folder.path)
                .map_err(PreferencesDataStoreError::Message)?;
        }
        workspace
            .validate()
            .map_err(PreferencesDataStoreError::Message)?;
        self.dataStore.try_edit_result(|preferences| {
            preferences.set(
                &Self::workspaceDataKey(&workspace.id),
                serde_json::to_value(&workspace)
                    .map_err(|error| PreferencesDataStoreError::Message(error.to_string()))?,
            );
            Ok::<(), PreferencesDataStoreError>(())
        })?;
        Ok(workspace)
    }

    /// Rebinds workspace folder paths owned by a replaced node to the local node.
    ///
    /// Private workspace folders are persisted as `node://path` addresses whose owner
    /// is the CoreNode that created them. A snapshot restored onto a device whose
    /// identity changed still carries the exporting node's owner, so every tool call
    /// that inherits the workspace path fails to resolve that node in the current
    /// device space. Rewrites only folders owned by `previousNodeId`; other owners and
    /// all other workspace fields stay untouched.
    pub fn rebindFolderOwner(
        &self,
        previousNodeId: &str,
        localNodeId: &str,
    ) -> Result<usize, PreferencesDataStoreError> {
        if previousNodeId.trim().is_empty() || previousNodeId == localNodeId {
            return Ok(0);
        }
        let mut changed = 0usize;
        let records = self.dataStore.dataFlow().first()?;
        let rewrites = records
            .iterEntries()
            .filter_map(|(key, json)| {
                let id = key.strip_prefix("workspace_")?.strip_suffix("_data")?;
                let mut workspace: Workspace = serde_json::from_value(json.clone()).ok()?;
                let mut touched = false;
                for folder in &mut workspace.folders {
                    if let Some((owner, path)) = operit_vfs::VfsPath::splitNodePath(&folder.path) {
                        if owner == previousNodeId {
                            folder.path = operit_vfs::VfsPath::nodePath(localNodeId, path);
                            touched = true;
                        }
                    }
                }
                touched.then_some((Self::workspaceDataKey(id), workspace))
            })
            .collect::<Vec<_>>();
        if rewrites.is_empty() {
            return Ok(0);
        }
        self.dataStore.try_edit_result(|preferences| {
            for (key, workspace) in rewrites {
                preferences.set(
                    &key,
                    serde_json::to_value(&workspace)
                        .map_err(|error| PreferencesDataStoreError::Message(error.to_string()))?,
                );
                changed += 1;
            }
            Ok::<(), PreferencesDataStoreError>(())
        })?;
        Ok(changed)
    }

    /// Deletes the independently synchronized record for one workspace.
    pub fn delete(&self, workspaceId: &str) -> Result<(), PreferencesDataStoreError> {
        if workspaceId.trim().is_empty() {
            return Ok(());
        }
        self.dataStore.edit(|preferences| {
            preferences.remove(&Self::workspaceDataKey(workspaceId));
        })
    }

    /// Rejects invalid records and mismatches between their keys and embedded identities.
    fn decodeWorkspace(
        workspaceId: &str,
        json: &serde_json::Value,
    ) -> Result<Workspace, PreferencesDataStoreError> {
        let mut workspace: Workspace = serde_json::from_value(json.clone())?;
        for folder in &mut workspace.folders {
            folder.path = operit_vfs::VfsPath::workspaceBindingAddress(&folder.path)
                .map_err(PreferencesDataStoreError::Message)?;
        }
        workspace
            .validate()
            .map_err(PreferencesDataStoreError::Message)?;
        if workspace.id != workspaceId {
            return Err(PreferencesDataStoreError::Message(format!(
                "Workspace record key {workspaceId} does not match its id {}",
                workspace.id
            )));
        }
        Ok(workspace)
    }

    /// Keeps existing record keys readable without creating a separately synchronized index.
    fn migration(
        from: u32,
        context: &mut crate::Transaction::migration::Context,
    ) -> Result<(), PreferencesDataStoreError> {
        if from == 1 {
            crate::Transaction::Rule::DropKey {
                key: "workspace_list".into(),
            }
            .apply(context)
            .map_err(PreferencesDataStoreError::Message)?;
        }
        context.map_preferences(from, &|version, preferences| match version {
            0 => Ok(()),
            1 => {
                let records = preferences
                    .iterEntries()
                    .filter_map(|(key, value)| {
                        let id = key.strip_prefix("workspace_")?.strip_suffix("_data")?;
                        Some((key.to_owned(), id.to_owned(), value.clone()))
                    })
                    .collect::<Vec<_>>();
                for (key, id, value) in records {
                    let encoded = serde_json::from_value::<String>(value)?;
                    let value: serde_json::Value = serde_json::from_str(&encoded)?;
                    Self::decodeWorkspace(&id, &value)?;
                    preferences.set(&stringPreferencesKey(&key), value);
                }
                Ok(())
            }
            from => Err(PreferencesDataStoreError::MissingMigration { from, to: from + 1 }),
        })
    }
}

/// Returns the host clock timestamp for persisted workspace metadata.
fn currentTimeMillis() -> i64 {
    operit_host_api::TimeUtils::currentTimeMillis()
}

#[cfg(test)]
#[path = "WorkspacePreferenceStoreTests.rs"]
mod tests;
