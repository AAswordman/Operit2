use crate::PreferencesDataStore::{
    stringPreferencesKey, Flow, PreferencesDataStore, PreferencesDataStoreError,
    PreferencesKey,
};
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
        self.dataStore.dataFlow().mapResult(|preferences| Self::decodeWorkspaces(&preferences))
    }

    /// Loads every stored workspace after completing any pending preference migration.
    pub async fn getAll(&self) -> Result<Vec<Workspace>, PreferencesDataStoreError> {
        Self::decodeWorkspaces(&self.dataStore.data().await?)
    }

    /// Decodes and orders workspace records from one consistent preference snapshot.
    fn decodeWorkspaces(preferences: &crate::PreferencesDataStore::Preferences) -> Result<Vec<Workspace>, PreferencesDataStoreError> {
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
    }

    /// Loads and validates the exact record addressed by the workspace id.
    pub async fn getById(
        &self,
        workspaceId: &str,
    ) -> Result<Option<Workspace>, PreferencesDataStoreError> {
        if workspaceId.trim().is_empty() {
            return Ok(None);
        }
        let preferences = self.dataStore.data().await?;
        preferences
            .get(&Self::workspaceDataKey(workspaceId))
            .map(|json| Self::decodeWorkspace(workspaceId, json))
            .transpose()
    }

    /// Creates a named workspace with the supplied folders.
    pub async fn create(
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
        self.upsert(workspace).await
    }

    /// Writes one workspace record without a shared list that concurrent edits can overwrite.
    pub async fn upsert(&self, mut workspace: Workspace) -> Result<Workspace, PreferencesDataStoreError> {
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
        }).await?;
        Ok(workspace)
    }

    /// Rewrite only device-qualified mounts. Managed workspace roots already use local addresses.
    pub async fn rebindFolderOwner(&self, previousNodeId: &str, localNodeId: &str) -> Result<usize, PreferencesDataStoreError> {
        if previousNodeId == localNodeId { return Ok(0); }
        let mut changed = Vec::new();
        for mut workspace in self.getAll().await? {
            let mut touched = false;
            for folder in &mut workspace.folders {
                let Some((owner, path)) = operit_vfs::VfsPath::splitNodePath(&folder.path) else { continue };
                if owner == previousNodeId {
                    folder.path = operit_vfs::VfsPath::nodePath(localNodeId, path);
                    touched = true;
                }
            }
            if touched {
                changed.push((Self::workspaceDataKey(&workspace.id), serde_json::to_value(workspace)?));
            }
        }
        let count = changed.len();
        if count > 0 {
            self.dataStore.edit(|preferences| {
                for (key, value) in changed { preferences.set(&key, value); }
            }).await?;
        }
        Ok(count)
    }

    /// Deletes the independently synchronized record for one workspace.
    pub async fn delete(&self, workspaceId: &str) -> Result<(), PreferencesDataStoreError> {
        if workspaceId.trim().is_empty() {
            return Ok(());
        }
        self.dataStore.edit(|preferences| {
            preferences.remove(&Self::workspaceDataKey(workspaceId));
        }).await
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
