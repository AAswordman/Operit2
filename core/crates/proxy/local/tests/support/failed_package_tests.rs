use super::*;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_store::ExtensionStore::ExtensionStore;
use operit_store::PreferencesDataStore::{stringPreferencesKey, CoreNodeStateStore};

/// Removes failed bundled ownership and invalid external sources through the same deletion path.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn failed_package_deletion_removes_builtin_and_external_installations() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = ui_resource_tests::package_test_application();
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let mut manager = packages.load_full();
    let name = "com.operit.goal_mode_bundle";
    let store = ExtensionStore::new(storage.clone());
    let mut record = store.record("package", name).unwrap();
    assert_eq!(record.scope, "space");
    let record_path = storage
        .list("runtime/extensions/space/records")
        .unwrap()
        .into_iter()
        .find(|entry| {
            serde_json::from_slice::<Value>(&storage.readBytes(&entry.path).unwrap()).unwrap()["id"]
                == name
        })
        .unwrap()
        .path;
    record.scope = "device".into();
    record.sourceName.clear();
    // Non-builtin duplicates must keep failing instead of being auto-merged.
    record.settings["builtin"] = json!(false);
    record
        .settings
        .as_object_mut()
        .unwrap()
        .remove("installationScope");
    storage
        .writeBytes(
            &record_path.replace("/space/", "/device/"),
            &serde_json::to_vec(&record).unwrap(),
        )
        .unwrap();

    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    let issue = manager
        .getToolPkgLoadIssues()
        .into_iter()
        .find(|issue| issue.packageName.as_deref() == Some(name))
        .unwrap();
    assert!(issue.message.contains("ownership conflict"), "{issue:?}");
    assert!(manager.canDeleteToolPkgLoadIssue(&issue).unwrap());
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.deleteToolPkgLoadIssue(issue)).await.unwrap();
    assert!(!storage.exists(&record_path).unwrap());
    assert!(!storage.exists(&record_path.replace("/space/", "/device/")).unwrap());
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    assert!(store.record("package", name).is_err());
    assert!(manager.getToolPkgContainerRuntime(name).is_none());
    assert!(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.getBundledExternalPackageCandidates()).await.iter()
        .any(|candidate| candidate.packageName == name));
    let imported = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.importBundledExternalToolPkgContainer(name)).await;
    assert!(imported.starts_with("Successfully"), "{imported}");
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    assert!(manager.getToolPkgContainerRuntime(name).is_some());

    // A malformed archive has neither a package ID nor an ownership record.
    let paths = operit_store::RuntimeStorePaths::RuntimeStorePaths::default();
    let broken = paths.runtime_storage_path("runtime/extensions/device/packages/broken.toolpkg");
    std::fs::write(&broken, b"invalid archive").unwrap();
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    let issue = manager
        .getToolPkgLoadIssues()
        .into_iter()
        .find(|issue| std::path::Path::new(&issue.sourcePath) == broken)
        .unwrap();
    assert!(issue.packageName.is_none());
    assert!(manager.canDeleteToolPkgLoadIssue(&issue).unwrap());
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.deleteToolPkgLoadIssue(issue)).await.unwrap();
    assert!(!broken.exists());
    assert!(store.record("package", name).is_ok());

    // Deleting a duplicate source must preserve the valid installation of the same ID.
    let extra = "com.operit.context_limiter";
    let imported = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.importBundledExternalToolPkgContainer(extra)).await;
    assert!(imported.starts_with("Successfully"), "{imported}");
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    let valid = store.record("package", extra).unwrap();
    let original = paths
        .runtime_storage_path("runtime/extensions/device/packages")
        .join(&valid.sourceName);
    std::fs::write(&original, b"corrupted installed archive").unwrap();
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    let issue = manager
        .getToolPkgLoadIssues()
        .into_iter()
        .find(|issue| std::path::Path::new(&issue.sourcePath) == original)
        .unwrap();
    assert!(issue.packageName.is_none());
    assert!(manager.canDeleteToolPkgLoadIssue(&issue).unwrap());
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.deleteToolPkgLoadIssue(issue)).await.unwrap();
    assert!(store.record("package", extra).is_err());
    let imported = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.importBundledExternalToolPkgContainer(extra)).await;
    assert!(imported.starts_with("Successfully"), "{imported}");
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    let duplicate =
        paths.runtime_storage_path("runtime/extensions/device/packages/zzz_duplicate.toolpkg");
    std::fs::copy(original, &duplicate).unwrap();
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    let issue = manager
        .getToolPkgLoadIssues()
        .into_iter()
        .find(|issue| std::path::Path::new(&issue.sourcePath) == duplicate)
        .unwrap();
    assert_eq!(issue.code, "duplicate_package");
    assert!(manager.canDeleteToolPkgLoadIssue(&issue).unwrap());
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.deleteToolPkgLoadIssue(issue)).await.unwrap();
    assert!(!duplicate.exists());
    assert_eq!(store.record("package", extra).unwrap().scope, "device");
    assert!(manager.getToolPkgContainerRuntime(extra).is_some());

    // A rejected import is outside installation storage and must keep its original file.
    let rejected = paths.runtime_storage_path("runtime/imports/rejected.toolpkg");
    std::fs::create_dir_all(rejected.parent().unwrap()).unwrap();
    std::fs::write(&rejected, b"invalid import archive").unwrap();
    let rejected_path = rejected.to_str().unwrap();
    let rejected_import = manager.addPackageFileFromExternalStorageResult(rejected_path);
    drop(manager);
    assert!(rejected_import.await.is_err());
    manager = packages.load_full();
    let issue = manager
        .getToolPkgLoadIssues()
        .into_iter()
        .find(|issue| issue.sourcePath == rejected_path)
        .unwrap();
    assert!(!manager.canDeleteToolPkgLoadIssue(&issue).unwrap());
    assert!(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.deleteToolPkgLoadIssue(issue)).await.is_err());
    assert!(rejected.exists());
    drop(manager);
    let diagnostic = app
        .getExtensionCatalogSnapshot()
        .await.unwrap()
        .diagnostics
        .into_iter()
        .find(|diagnostic| diagnostic.source_path == rejected_path)
        .unwrap();
    assert!(!diagnostic.can_delete);
}

/// Preserves the existing character owner and data across scope repair, uninstallation and reinstallation.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn builtin_character_package_can_be_deleted_and_reinstalled() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = ui_resource_tests::package_test_application();
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let mut manager = packages.load_full();
    let name = "com.operit.character_cards";
    let store = ExtensionStore::new(storage.clone());
    let original = store.record("package", name).unwrap();
    assert_eq!(original.settings["builtin"], true);
    assert_eq!(original.scope, "device");
    assert!(manager.getToolPkgContainerRuntime(name).is_some());
    let root = ExtensionStore::spaceDataPath(name).unwrap();
    let data_path = format!("{root}/preserved-user-data.bin");
    storage.writeBytes(&data_path, b"existing character data").unwrap();
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setPackageScope(name, "space")).await.unwrap();
    let mut shared = store.record("package", name).unwrap();
    shared.settings["installationScope"] = json!("space");
    shared.settings["order"] = json!(17);
    store.setSettings("package", name, shared.settings).unwrap();
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    let repaired = store.record("package", name).unwrap();
    assert_eq!(repaired.scope, "space");
    assert_eq!(repaired.settings["order"], 17);
    assert_eq!(repaired.settings["installationId"], original.settings["installationId"]);
    assert!(!repaired.settings.as_object().unwrap().contains_key("installationScope"));
    assert!(manager.getToolPkgContainerRuntime(name).is_some());
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setPackageScope(name, "device")).await.unwrap();
    assert_eq!(store.record("package", name).unwrap().settings["order"], 17);
    assert_eq!(storage.readBytes(&data_path).unwrap(), b"existing character data");
    assert!(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.deletePackage(name)).await);
    for _ in 0..2 {
        drop(manager);
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        manager = packages.load_full();
        assert!(store.record("package", name).is_err());
        assert!(manager.getToolPkgContainerRuntime(name).is_none());
        assert!(!manager.getEnabledPackageNames().iter().any(|enabled| enabled == name));
    }
    assert!(operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.getBundledExternalPackageCandidates()).await.iter()
        .any(|candidate| candidate.packageName == name));
    let imported = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.importBundledExternalToolPkgContainer(name)).await;
    assert!(imported.starts_with("Successfully"), "{imported}");
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    assert!(manager.getToolPkgContainerRuntime(name).is_some());
    assert_eq!(storage.readBytes(&data_path).unwrap(), b"existing character data");
}

/// Loading shared bundled ownership never merges device-only activation or ordering into it.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_builtin_owner_keeps_its_own_settings() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = ui_resource_tests::package_test_application();
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let mut manager = packages.load_full();
    let name = "com.operit.goal_mode_bundle";
    let store = ExtensionStore::new(storage.clone());
    let canonical = store.record("package", name).unwrap();
    assert_eq!(canonical.scope, "space");
    let space_record_path = storage
        .list("runtime/extensions/space/records")
        .unwrap()
        .into_iter()
        .find(|entry| {
            serde_json::from_slice::<Value>(&storage.readBytes(&entry.path).unwrap()).unwrap()["id"]
                == name
        })
        .unwrap()
        .path;
    let mut legacy = canonical.clone();
    legacy.scope = "device".into();
    legacy
        .settings
        .as_object_mut()
        .unwrap()
        .remove("installationScope");
    legacy.settings["enabledNames"] = json!(["legacy_toggle"]);
    legacy.settings["order"] = json!(9);
    let device_record_path = space_record_path.replace("/space/", "/device/");
    storage
        .writeBytes(&device_record_path, &serde_json::to_vec(&legacy).unwrap())
        .unwrap();
    assert!(store.record("package", name).is_err());

    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();

    assert!(manager
        .getToolPkgLoadIssues()
        .iter()
        .all(|issue| issue.packageName.as_deref() != Some(name)));
    let merged = store.record("package", name).unwrap();
    assert_eq!(merged.scope, "space");
    assert_eq!(merged.settings, canonical.settings);
    assert!(!storage.exists(&device_record_path).unwrap());
    assert!(manager.getToolPkgContainerRuntime(name).is_some());
}

/// Shared installation ownership overrides obsolete device-local retirement preferences.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn shared_builtin_modes_ignore_device_local_retirement() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = ui_resource_tests::package_test_application();
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let mut manager = packages.load_full();
    let store = ExtensionStore::new(storage.clone());
    let modes = [
        ("com.operit.goal_mode_bundle", "goal_mode.toolpkg"),
        ("com.operit.plan_mode_bundle", "plan_mode.toolpkg"),
    ];
    for (name, _) in modes {
        let mut record = store.record("package", name).unwrap();
        assert_eq!(record.settings["builtin"], true);
        assert!(record.sourceName.is_empty());
        record.settings["order"] = json!(9);
        store.setSettings("package", name, record.settings).unwrap();
    }
    let preferences = CoreNodeStateStore::newWithStorage(
        storage.clone(),
        "runtime/extensions/device/manager.preferences.json",
    );
    preferences.edit(|prefs| {
        prefs.set(
            &stringPreferencesKey("removed_builtin_package_assets"),
            json!(["goal_mode.toolpkg", "plan_mode.toolpkg"]),
        );
    }).unwrap();
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    for (name, _) in modes {
        assert!(manager.getToolPkgContainerRuntime(name).is_some(),
            "Shared package {name} was hidden by local retirement preferences");
        assert!(!operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.getBundledExternalPackageCandidates()).await.iter()
            .any(|candidate| candidate.packageName == name));
        let record = store.record("package", name).unwrap();
        assert_eq!(record.scope, "space");
        assert_eq!(record.sourceName, "");
        assert_eq!(record.settings["builtin"], true);
        assert_eq!(record.settings["order"], 9);
    }
    drop(manager);
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    manager = packages.load_full();
    for (name, _) in modes {
        assert!(manager.getToolPkgContainerRuntime(name).is_some());
        assert!(manager.getToolPkgLoadIssues().iter()
            .all(|issue| issue.packageName.as_deref() != Some(name)));
    }
}

/// Keeps ownership independent of execution order and ignores obsolete user ranks.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn builtin_scope_uses_dependencies_instead_of_user_ranks() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = ui_resource_tests::package_test_application();
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let scopes = app.getExtensionScopes("package".into()).unwrap();
    assert!(scopes.values().all(|scope| scope == "device" || scope == "space"));
    let name = "com.operit.character_cards";
    assert_eq!(scopes[name], "device");
    let mut manager = packages.load_full();
    assert!(!operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.getBundledExternalPackageCandidates()).await.iter()
        .any(|candidate| candidate.packageName == name));
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setPackageScope(name, "space")).await.unwrap();
    assert!(!operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.getBundledExternalPackageCandidates()).await.iter()
        .any(|candidate| candidate.packageName == name));
    let store = ExtensionStore::new(storage.clone());
    assert_eq!(store.record("package", name).unwrap().scope, "space");
    let active = manager.getEnabledToolPkgContainerRuntimes();
    let expected = active.iter().map(|runtime| runtime.packageName.clone()).collect::<Vec<_>>();
    for (index, runtime) in active.iter().enumerate() {
        for requirement in &runtime.requires {
            assert!(expected.iter().position(|id| id == requirement.id.trim()).unwrap() < index);
        }
        let mut record = store.record("package", &runtime.packageName).unwrap();
        record.settings["order"] = json!(active.len() - index);
        store.setSettings("package", &runtime.packageName, record.settings).unwrap();
    }
    assert_eq!(manager.getEnabledToolPkgContainerRuntimes().iter()
        .map(|runtime| runtime.packageName.clone()).collect::<Vec<_>>(), expected);
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setPackageScope(name, "device")).await.unwrap();
    assert!(!operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.getBundledExternalPackageCandidates()).await.iter()
        .any(|candidate| candidate.packageName == name));
    drop(manager);
    let scopes = app.getExtensionScopes("package".into()).unwrap();
    assert_eq!(scopes[name], "device");
    assert_eq!(scopes["character_memory"], "device");
}

/// Detects same-version bundle changes and updates both ownership scopes without losing settings or data.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn bundled_source_updates_preserve_device_and_space_installations() {
    let _test_guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = ui_resource_tests::package_test_application();
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let store = ExtensionStore::new(storage.clone());
    let paths = operit_store::RuntimeStorePaths::RuntimeStorePaths::default();
    for name in ["com.operit.character_cards", "com.operit.context_limiter"] {
        let mut manager = packages.load_full();
        let imported = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.importBundledExternalToolPkgContainer(name)).await;
        assert!(imported.starts_with("Successfully"), "{imported}");
        drop(manager);
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        let data_path = format!(
            "{}/bundle-update-data.bin",
            ExtensionStore::spaceDataPath(name).unwrap()
        );
        storage
            .writeBytes(&data_path, b"preserved user data")
            .unwrap();
        for scope in ["device", "space"] {
            let mut manager = packages.load_full();
            operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setPackageScope(name, scope)).await.unwrap();
            if scope == "device" {
                operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.disableToolPkgContainer(name)).await;
                drop(manager);
            } else {
                let enabled = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.enableToolPkgContainer(name)).await;
                drop(manager);
                enabled.await;
            }
            let mut record = store.record("package", name).unwrap();
            record.settings["updateTestConfig"] = json!({"value": "retained", "count": 7});
            store.setSettings("package", name, record.settings).unwrap();
            RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
            let mut manager = packages.load_full();
            assert!(!operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.getBundledExternalPackageCandidates()).await
                .iter()
                .any(|item| item.packageName == name));
            let before = store.record("package", name).unwrap();
            let version = manager.getToolPkgContainerRuntime(name).unwrap().version;
            let enabled = manager.getEnabledPackageNames();
            let source = paths
                .runtime_storage_path(&ExtensionStore::root("package", scope).unwrap())
                .join(&before.sourceName);
            let current = std::fs::read(&source).unwrap();
            // A resource change must offer an update even at the same manifest version.
            let mut archive =
                zip::ZipWriter::new_append(std::io::Cursor::new(current.clone())).unwrap();
            archive
                .start_file("bundle-update-regression.txt", zip::write::SimpleFileOptions::default())
                .unwrap();
            std::io::Write::write_all(&mut archive, b"previous application bundle").unwrap();
            std::fs::write(&source, archive.finish().unwrap().into_inner()).unwrap();
            drop(manager);
            RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
            let mut manager = packages.load_full();
            let updates = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.getBundledExternalPackageCandidates()).await;
            let update = updates
                .iter()
                .find(|item| item.packageName == name)
                .unwrap();
            assert_eq!(update.version, version);
            let imported = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.importBundledExternalToolPkgContainer(name)).await;
            assert!(imported.starts_with("Successfully"), "{imported}");
            drop(manager);
            RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
            manager = packages.load_full();
            let after = store.record("package", name).unwrap();
            assert_eq!(after.scope, scope);
            assert_eq!(after.sourceName, before.sourceName);
            assert_eq!(after.settings, before.settings);
            assert_eq!(manager.getEnabledPackageNames(), enabled);
            assert_eq!(
                storage.readBytes(&data_path).unwrap(),
                b"preserved user data"
            );
            assert_eq!(std::fs::read(&source).unwrap(), current);
            assert!(!operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.getBundledExternalPackageCandidates()).await
                .iter()
                .any(|item| item.packageName == name));
        }
    }
}
