use super::*;
use crate::sync::SqlChatSyncStore::tests::{openTestStore, DATABASE_MUTEX};

/// Creates a valid workspace with an exact record identity and VFS root.
fn workspaceFixture(id: &str, name: &str) -> Workspace {
    Workspace {
        id: id.to_string(),
        name: name.to_string(),
        folders: vec![WorkspaceFolder {
            name: name.to_string(),
            path: format!("/operitapp/workspaces/{name}"),
        }],
        createdAt: 1,
        updatedAt: 1,
    }
}

/// Persists VFS addresses without changing the root selected by the caller.
#[test]
fn workspace_addresses_round_trip_without_renaming() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (paths, _, _) = openTestStore("workspace-vfs-roots");
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    for (index, path) in ["/app/workspaces/project", "/operitapp/workspaces/project", "/mnt/local/folders/id", "/virtual/local/folders/id"].into_iter().enumerate() {
        let mut workspace = workspaceFixture(&format!("workspace-root-{index}"), "Project");
        workspace.folders[0].path = path.into();
        assert_eq!(store.upsert(workspace.clone()).unwrap(), workspace);
        assert_eq!(store.getById(&workspace.id).unwrap(), Some(workspace));
    }
}

/// Shared bindings do not acquire a permanent owner when received from a peer.
#[test]
fn legacy_workspace_node_prefixes_are_resolved_once_at_the_store_boundary() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (paths, _, _) = openTestStore("workspace-peer-addresses");
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    let mut workspace = workspaceFixture("shared", "Main");
    workspace.folders[0].path = "peer-a://operitapp/workspaces/main".into();
    store.dataStore.edit(|preferences| preferences.set(&WorkspacePreferenceStore::workspaceDataKey("shared"), serde_json::to_value(&workspace).unwrap())).unwrap();
    workspace.folders[0].path = "/operitapp/workspaces/main".into();
    assert_eq!(store.getById("shared").unwrap(), Some(workspace.clone()));
    workspace.folders[0].path = "peer-a:/virtual/local/project".into();
    assert_eq!(store.upsert(workspace).unwrap().folders[0].path, "peer-a://virtual/local/project");
}

/// Keeps independently synchronized records visible despite a stale shared index.
#[test]
fn workspace_records_are_visible_when_the_legacy_index_omits_their_ids() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (paths, _, _) = openTestStore("workspace-stale-index");
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    let first = workspaceFixture("workspace-test", "Test");
    let second = workspaceFixture("workspace-other", "Other");
    store.upsert(first.clone()).unwrap();
    store.upsert(second.clone()).unwrap();
    store
        .dataStore
        .edit(|preferences| {
            preferences.set(
                &stringPreferencesKey("workspace_list"),
                "[\"missing-record\",\"workspace-other\"]".to_string(),
            );
        })
        .unwrap();

    assert_eq!(store.getById(&first.id).unwrap(), Some(first.clone()));
    assert_eq!(store.getAll().unwrap(), vec![second.clone(), first.clone()]);
    assert_eq!(
        store.allWorkspacesFlow().first().unwrap(),
        vec![second.clone(), first.clone()]
    );
    assert_eq!(store.getById("missing-record").unwrap(), None);

    store
        .dataStore
        .edit(|preferences| {
            preferences.set(&stringPreferencesKey("workspace_list"), "[]".to_string());
        })
        .unwrap();
    assert_eq!(store.getAll().unwrap(), vec![second, first]);
}

/// Writes and removes only per-workspace records so concurrent catalogs cannot lose membership.
#[test]
fn workspace_upserts_and_deletes_do_not_write_a_shared_index() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (paths, _, _) = openTestStore("workspace-independent-records");
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    let first = workspaceFixture("workspace-a", "A");
    let second = workspaceFixture("workspace-b", "B");
    store.upsert(first.clone()).unwrap();
    store.upsert(second.clone()).unwrap();
    assert_eq!(store.getAll().unwrap(), vec![first.clone(), second.clone()]);
    assert_eq!(
        store
            .dataStore
            .dataFlow()
            .first()
            .unwrap()
            .get(&stringPreferencesKey("workspace_list")),
        None,
    );

    store.delete(&first.id).unwrap();
    assert_eq!(store.getById(&first.id).unwrap(), None);
    assert_eq!(store.getAll().unwrap(), vec![second]);
    assert_eq!(
        store
            .dataStore
            .dataFlow()
            .first()
            .unwrap()
            .get(&stringPreferencesKey("workspace_list")),
        None,
    );
}

/// Reports malformed records instead of hiding them as absent workspace metadata.
#[test]
fn invalid_workspace_records_are_errors_for_both_catalog_and_id_reads() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (paths, _, _) = openTestStore("workspace-invalid-records");
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    let workspace = workspaceFixture("workspace-valid", "Valid");
    for json in [
        "{".to_string(),
        serde_json::to_string(&workspace).unwrap(),
        serde_json::to_string(&Workspace {
            folders: Vec::new(),
            ..workspace.clone()
        })
        .unwrap(),
    ] {
        store
            .dataStore
            .edit(|preferences| {
                preferences.set(
                    &WorkspacePreferenceStore::workspaceDataKey("workspace-invalid"),
                    json.clone(),
                );
            })
            .unwrap();
        assert!(store.getById("workspace-invalid").is_err());
        assert!(store.getAll().is_err());
        assert!(store.allWorkspacesFlow().first().is_err());
    }
}

/// Migrates persisted version-one records without requiring the obsolete membership index.
#[test]
fn workspace_schema_one_migration_preserves_unindexed_records() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (paths, _, _) = openTestStore("workspace-schema-one-native-json");
    let legacy = PreferencesDataStore::newWithStoragePath(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths.workspaces_preferences_path());
    let workspace = workspaceFixture("workspace-unindexed", "Preserved");
    legacy
        .edit(|preferences| {
            preferences.set(
                &stringPreferencesKey(
                    crate::PreferencesDataStore::PREFERENCES_SCHEMA_VERSION_KEY_NAME,
                ),
                "1",
            );
            preferences.set(&stringPreferencesKey("workspace_list"), "[]");
            preferences.set(
                &WorkspacePreferenceStore::workspaceDataKey(&workspace.id),
                serde_json::to_string(&workspace).unwrap(),
            );
        })
        .unwrap();
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    assert_eq!(store.getAll().unwrap(), vec![workspace.clone()]);
    let migrated = store.dataStore.data().unwrap();
    assert_eq!(
        migrated.get(&WorkspacePreferenceStore::workspaceDataKey(&workspace.id)),
        Some(&serde_json::to_value(&workspace).unwrap())
    );
    assert!(!migrated.contains(&stringPreferencesKey("workspace_list")));
    assert_eq!(store.dataStore.schemaVersion().unwrap(), 2);
    assert_eq!(store.getAll().unwrap(), vec![workspace]);
}

/// Rejects a malformed legacy record without publishing a partial schema migration.
#[test]
fn workspace_schema_one_failure_preserves_the_entire_previous_snapshot() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let (paths, _, _) = openTestStore("workspace-schema-one-invalid-json");
    let legacy = PreferencesDataStore::newWithStoragePath(crate::RuntimeStorageHost::defaultRuntimeStorageHost(), paths.workspaces_preferences_path());
    let workspace = workspaceFixture("workspace-valid", "Valid");
    legacy
        .edit(|preferences| {
            preferences.set(
                &stringPreferencesKey(
                    crate::PreferencesDataStore::PREFERENCES_SCHEMA_VERSION_KEY_NAME,
                ),
                "1",
            );
            preferences.set(
                &stringPreferencesKey("workspace_list"),
                "[\"workspace-valid\"]",
            );
            preferences.set(
                &WorkspacePreferenceStore::workspaceDataKey(&workspace.id),
                serde_json::to_string(&workspace).unwrap(),
            );
            preferences.set(
                &WorkspacePreferenceStore::workspaceDataKey("workspace-broken"),
                "{",
            );
        })
        .unwrap();
    let before = legacy.data().unwrap();
    assert!(WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost()).getAll().is_err());
    assert_eq!(legacy.data().unwrap(), before);
}

/// Rebinds only workspace folders owned by the exporting node onto the local node,
/// leaving peer-owned folders and every other field unchanged.
#[test]
fn rebind_folder_owner_rewrites_only_the_matching_node() {
    let _guard = DATABASE_MUTEX.lock().unwrap();
    let _ = openTestStore("workspace-rebind-owner");
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    // Private workspaces live under VFS_LOCAL_WORKSPACES_ROOT, which keeps the node
    // owner prefix on persistence (unlike the shared /operitapp/workspaces root).
    let mut local = workspaceFixture("workspace-local", "Local");
    local.folders[0].path = "core-old-node://operitapp/data/data/local_workspaces/local".into();
    let mut peer = workspaceFixture("workspace-peer", "Peer");
    peer.folders[0].path = "peer-a://operitapp/data/data/local_workspaces/peer".into();
    store.upsert(local.clone()).unwrap();
    store.upsert(peer.clone()).unwrap();

    assert_eq!(store.rebindFolderOwner("core-old-node", "core-new-node").unwrap(), 1);

    let rebound = store.getById("workspace-local").unwrap().unwrap();
    assert_eq!(rebound.folders[0].path, "core-new-node://operitapp/data/data/local_workspaces/local");
    let untouched = store.getById("workspace-peer").unwrap().unwrap();
    assert_eq!(untouched.folders[0].path, "peer-a://operitapp/data/data/local_workspaces/peer");
    // Re-applying with the same source is a no-op after the owner changed.
    assert_eq!(store.rebindFolderOwner("core-old-node", "core-new-node").unwrap(), 0);
    assert_eq!(store.rebindFolderOwner("core-new-node", "core-new-node").unwrap(), 0);
}
