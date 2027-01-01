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
#[tokio::test]
async fn workspace_addresses_round_trip_without_renaming() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (paths, _, _) = openTestStore("workspace-vfs-roots").await;
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    for (index, path) in ["/app/workspaces/project", "/operitapp/workspaces/project", "/mnt/local/folders/id", "/virtual/local/folders/id"].into_iter().enumerate() {
        let mut workspace = workspaceFixture(&format!("workspace-root-{index}"), "Project");
        workspace.folders[0].path = path.into();
        assert_eq!(store.upsert(workspace.clone()).await.unwrap(), workspace);
        assert_eq!(store.getById(&workspace.id).await.unwrap(), Some(workspace));
    }
}

/// Shared bindings do not acquire a permanent owner when received from a peer.
#[tokio::test]
async fn legacy_workspace_node_prefixes_are_resolved_once_at_the_store_boundary() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (paths, _, _) = openTestStore("workspace-peer-addresses").await;
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    let mut workspace = workspaceFixture("shared", "Main");
    workspace.folders[0].path = "peer-a://operitapp/workspaces/main".into();
    store.dataStore.edit(|preferences| preferences.set(&WorkspacePreferenceStore::workspaceDataKey("shared"), serde_json::to_value(&workspace).unwrap())).await.unwrap();
    workspace.folders[0].path = "/operitapp/workspaces/main".into();
    assert_eq!(store.getById("shared").await.unwrap(), Some(workspace.clone()));
    workspace.folders[0].path = "peer-a:/virtual/local/project".into();
    assert_eq!(store.upsert(workspace).await.unwrap().folders[0].path, "peer-a://virtual/local/project");
}

/// Keeps independently synchronized records visible despite a stale shared index.
#[tokio::test]
async fn workspace_records_are_visible_when_the_legacy_index_omits_their_ids() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (paths, _, _) = openTestStore("workspace-stale-index").await;
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    let first = workspaceFixture("workspace-test", "Test");
    let second = workspaceFixture("workspace-other", "Other");
    store.upsert(first.clone()).await.unwrap();
    store.upsert(second.clone()).await.unwrap();
    store
        .dataStore
        .edit(|preferences| {
            preferences.set(
                &stringPreferencesKey("workspace_list"),
                "[\"missing-record\",\"workspace-other\"]".to_string(),
            );
        }).await
        .unwrap();

    assert_eq!(store.getById(&first.id).await.unwrap(), Some(first.clone()));
    assert_eq!(store.getAll().await.unwrap(), vec![second.clone(), first.clone()]);
    assert_eq!(
        store.allWorkspacesFlow().first().unwrap(),
        vec![second.clone(), first.clone()]
    );
    assert_eq!(store.getById("missing-record").await.unwrap(), None);

    store
        .dataStore
        .edit(|preferences| {
            preferences.set(&stringPreferencesKey("workspace_list"), "[]".to_string());
        }).await
        .unwrap();
    assert_eq!(store.getAll().await.unwrap(), vec![second, first]);
}

/// Writes and removes only per-workspace records so concurrent catalogs cannot lose membership.
#[tokio::test]
async fn workspace_upserts_and_deletes_do_not_write_a_shared_index() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (paths, _, _) = openTestStore("workspace-independent-records").await;
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    let first = workspaceFixture("workspace-a", "A");
    let second = workspaceFixture("workspace-b", "B");
    store.upsert(first.clone()).await.unwrap();
    store.upsert(second.clone()).await.unwrap();
    assert_eq!(store.getAll().await.unwrap(), vec![first.clone(), second.clone()]);
    assert_eq!(
        store
            .dataStore
            .dataFlow()
            .first()
            .unwrap()
            .get(&stringPreferencesKey("workspace_list")),
        None,
    );

    store.delete(&first.id).await.unwrap();
    assert_eq!(store.getById(&first.id).await.unwrap(), None);
    assert_eq!(store.getAll().await.unwrap(), vec![second]);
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
#[tokio::test]
async fn invalid_workspace_records_are_errors_for_both_catalog_and_id_reads() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (paths, _, _) = openTestStore("workspace-invalid-records").await;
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
            }).await
            .unwrap();
        assert!(store.getById("workspace-invalid").await.is_err());
        assert!(store.getAll().await.is_err());
        assert!(store.allWorkspacesFlow().first().is_err());
    }
}

/// Migrates persisted version-one records without requiring the obsolete membership index.
#[tokio::test]
async fn workspace_schema_one_migration_preserves_unindexed_records() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (paths, _, _) = openTestStore("workspace-schema-one-native-json").await;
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
        }).await
        .unwrap();
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    assert_eq!(store.getAll().await.unwrap(), vec![workspace.clone()]);
    let migrated = store.dataStore.data().await.unwrap();
    assert_eq!(
        migrated.get(&WorkspacePreferenceStore::workspaceDataKey(&workspace.id)),
        Some(&serde_json::to_value(&workspace).unwrap())
    );
    assert!(!migrated.contains(&stringPreferencesKey("workspace_list")));
    assert_eq!(store.dataStore.schemaVersion().await.unwrap(), 2);
    assert_eq!(store.getAll().await.unwrap(), vec![workspace]);
}

/// Rejects a malformed legacy record without publishing a partial schema migration.
#[tokio::test]
async fn workspace_schema_one_failure_preserves_the_entire_previous_snapshot() {
    let _guard = DATABASE_MUTEX.lock().await;
    let (paths, _, _) = openTestStore("workspace-schema-one-invalid-json").await;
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
        }).await
        .unwrap();
    let before = legacy.data().await.unwrap();
    assert!(WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost()).getAll().await.is_err());
    assert_eq!(legacy.data().await.unwrap(), before);
}

/// Rebinds only workspace folders owned by the exporting node onto the local node,
/// leaving peer-owned folders and every other field unchanged.
#[tokio::test]
async fn rebind_folder_owner_rewrites_only_the_matching_node() {
    let _guard = DATABASE_MUTEX.lock().await;
    let _ = openTestStore("workspace-rebind-owner").await;
    let store = WorkspacePreferenceStore::withStorage(crate::RuntimeStorageHost::defaultRuntimeStorageHost());
    // External folders retain the device owner on persistence.
    let mut local = workspaceFixture("workspace-local", "Local");
    local.folders[0].path = "core-old-node://virtual/local/local".into();
    let mut peer = workspaceFixture("workspace-peer", "Peer");
    peer.folders[0].path = "peer-a://virtual/local/peer".into();
    store.upsert(local.clone()).await.unwrap();
    store.upsert(peer.clone()).await.unwrap();

    assert_eq!(store.rebindFolderOwner("core-old-node", "core-new-node").await.unwrap(), 1);

    let rebound = store.getById("workspace-local").await.unwrap().unwrap();
    assert_eq!(rebound.folders[0].path, "core-new-node://virtual/local/local");
    let untouched = store.getById("workspace-peer").await.unwrap().unwrap();
    assert_eq!(untouched.folders[0].path, "peer-a://virtual/local/peer");
    // Re-applying with the same source is a no-op after the owner changed.
    assert_eq!(store.rebindFolderOwner("core-old-node", "core-new-node").await.unwrap(), 0);
    assert_eq!(store.rebindFolderOwner("core-new-node", "core-new-node").await.unwrap(), 0);
}
