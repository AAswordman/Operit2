use super::*;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_host_api::{
    FileEntry, FileExistence, FileInfo, FileSystemHost, FindFilesRequest, GrepCodeRequest,
    GrepCodeResult, HostEnvironmentDescriptor, HostError,
};
use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgSourceType;
use operit_plugin_sdk::toolpkg::ToolPkgProtection;
use operit_store::ExtensionStore::ExtensionStore;
use sha2::{Digest, Sha256};
use std::io::Write;

#[derive(Default)]
struct UpdateFailure {
    path: String,
    fail_move: bool,
    fail_read_after_move: bool,
    moved: bool,
}

#[derive(Default)]
struct FaultFileSystem {
    inner: PosixFileSystemHost,
    failure: Mutex<UpdateFailure>,
}

macro_rules! delegate_filesystem {
    ($($name:ident($($arg:ident: $ty:ty),*) -> $result:ty;)*) => {
        $(#[allow(non_snake_case)]
        fn $name(&self, $($arg: $ty),*) -> $result {
            self.inner.$name($($arg),*)
        })*
    };
}

#[operit_host_api::async_trait]
impl FileSystemHost for FaultFileSystem {
    /// Delegates file sharing to the underlying host.
    async fn shareFile(&self, path: &str, title: &str) -> HostResult<()> {
        self.inner.shareFile(path, title).await
    }
    /// Delegates file opening to the underlying host.
    async fn openFile(&self, path: &str) -> HostResult<()> {
        self.inner.openFile(path).await
    }
    fn readFileBytes(&self, path: &str) -> HostResult<Vec<u8>> {
        let mut failure = self.failure.lock().unwrap();
        if path == failure.path && failure.moved && failure.fail_read_after_move {
            failure.fail_read_after_move = false;
            return Err(HostError::new(
                "injected read failure after market archive replacement",
            ));
        }
        self.inner.readFileBytes(path)
    }
    fn moveFile(&self, source: &str, destination: &str) -> HostResult<()> {
        let mut failure = self.failure.lock().unwrap();
        if destination == failure.path && failure.fail_move {
            failure.fail_move = false;
            return Err(HostError::new("injected market archive move failure"));
        }
        self.inner.moveFile(source, destination)?;
        if destination == failure.path {
            failure.moved = true;
        }
        Ok(())
    }
    delegate_filesystem! {
        envLabel() -> &str;
        environmentDescriptor() -> HostEnvironmentDescriptor;
        validatePath(path: &str, paramName: &str) -> HostResult<()>;
        listFiles(path: &str) -> HostResult<Vec<FileEntry>>;
        readFile(path: &str) -> HostResult<String>;
        readFileWithLimit(path: &str, maxBytes: usize) -> HostResult<String>;
        writeFile(path: &str, content: &str, append: bool) -> HostResult<()>;
        writeFileBytes(path: &str, content: &[u8]) -> HostResult<()>;
        deleteFile(path: &str, recursive: bool) -> HostResult<()>;
        fileExists(path: &str) -> HostResult<FileExistence>;
        copyFile(source: &str, destination: &str, recursive: bool) -> HostResult<()>;
        makeDirectory(path: &str, createParents: bool) -> HostResult<()>;
        findFiles(request: FindFilesRequest) -> HostResult<Vec<String>>;
        fileInfo(path: &str) -> HostResult<FileInfo>;
        grepCode(request: GrepCodeRequest) -> HostResult<GrepCodeResult>;
        zipFiles(source: &str, destination: &str) -> HostResult<()>;
        unzipFiles(source: &str, destination: &str) -> HostResult<()>;
    }
}

/// Builds an authenticated archive from the fixture's marketplace.
fn archive(version: &str, publisher: &str) -> Vec<u8> {
    archive_from_market(version, publisher, "https://market.example")
}

/// Builds authenticated provenance with an explicit market identity.
fn archive_from_market(version: &str, publisher: &str, market: &str) -> Vec<u8> {
    let manifest = json!({
        "schema_version": 1, "toolpkg_id": "dev.test.market-update", "api_version": "2.0.0",
        "version": version, "author": [publisher], "display_name": {"en":"Market update test"},
        "market_origin": {"market":market, "toolpkgId":"dev.test.market-update", "version":version, "author":[publisher]},
        "subpackages": []
    });
    let mut zip = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
    zip.start_file("manifest.json", zip::write::SimpleFileOptions::default())
        .unwrap();
    zip.write_all(manifest.to_string().as_bytes()).unwrap();
    ToolPkgProtection::wrapMarketArchive(&zip.finish().unwrap().into_inner()).unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn authenticated_market_updates_preserve_owner_scope_configuration_and_enabled_state() {
    let _guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    verify_market_update(false).await;
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn legacy_market_archives_update_in_place_without_losing_their_scope() {
    let _guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    verify_market_update(true).await;
}

fn application(
    filesystem: Arc<dyn FileSystemHost>,
) -> (Arc<TestRuntimeStorageHost>, OperitApplication) {
    let storage = register_test_runtime_roots();
    let mut hosts = HostManager::withFileSystemHost(filesystem);
    hosts.runtimeStorageHost = Some(storage.clone());
    hosts.runtimeSqliteHost = Some(storage.clone());
    hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
    hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    ui_resource_tests::configure_package_hosts(&mut hosts);
    (storage, OperitApplication::newWithContext(hosts))
}

/// Rejects market replacement without authenticated ownership and allows clearing its diagnostic.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn external_manifest_origin_alone_cannot_authorize_market_replacement() {
    let _guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    let (storage, app) = application(Arc::new(FaultFileSystem::default()));
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let original = ToolPkgProtection::unwrapMarketArchive(&archive("1.0.0", "publisher")).unwrap();
    let path = packages.load_full()
        .prepareMarketArtifactDownload("ordinary.toolpkg")
        .unwrap();
    assert!(path.starts_with("/operitapp/data/cache/toolpkg/"));
    let vfs = (&app.hostManager).vfs().unwrap();
    vfs.writeFileBytes(&path, &original).unwrap();
    let import = packages.load_full().addPackageFileFromExternalStorage(&path);
    let result = import.await;
    assert!(result.starts_with("Successfully"), "{result}");
    let runtime = packages.load_full()
        .getToolPkgContainerRuntime("dev.test.market-update")
        .unwrap();
    assert_eq!(runtime.sourceType, ToolPkgSourceType::EXTERNAL);
    let store = ExtensionStore::new(storage);
    let before = store.record("package", &runtime.packageName).unwrap();
    let incoming = archive("2.0.0", "publisher");
    let result = import_artifact(&packages,
        incoming.clone(),
        "plugin.toolpkg".into(),
        format!("{:x}", Sha256::digest(&incoming)),
    ).await;
    assert!(result.contains("PACKAGE_ALREADY_EXISTS: dev.test.market-update"), "{result}");

    let catalog = app.getExtensionCatalogSnapshot().await.unwrap();
    let diagnostic = catalog
        .diagnostics
        .into_iter()
        .find(|issue| issue.code == "market_import_failed")
        .unwrap();
    assert!(!vfs.fileExists(&diagnostic.source_path).unwrap().exists);
    assert!(diagnostic.can_delete);
    let failed_source = diagnostic.source_path.clone();
    assert!(app.deleteExtensionCatalogDiagnostic(diagnostic).await.unwrap());
    let refreshed = app.getExtensionCatalogSnapshot().await.unwrap();
    assert!(refreshed.diagnostics.iter().all(|issue| issue.source_path != failed_source));

    assert_eq!(store.record("package", &runtime.packageName).unwrap(), before);
    assert_eq!(vfs.readFileBytes(&runtime.sourcePath).unwrap(), original);
    assert_eq!(
        packages.load_full()
            .getToolPkgContainerRuntime("dev.test.market-update")
            .unwrap()
            .version,
        "1.0.0"
    );
}

/// Imports fixture bytes after releasing the manager's synchronous registry lock.
async fn import_artifact(
    packages: &Arc<arc_swap::ArcSwap<RuntimePackageManager>>,
    bytes: Vec<u8>,
    file_name: String,
    expected_sha256: String,
) -> String {
    let import = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.addMarketArtifactBytes(bytes, file_name, expected_sha256)).await;
    import.await
}

/// Exercises authenticated and legacy updates through the asynchronous registration boundary.
async fn verify_market_update(legacy: bool) {
    let filesystem = Arc::new(FaultFileSystem::default());
    let (storage, app) = application(filesystem.clone());
    let vfs = (&app.hostManager).vfs().unwrap();
    let packages = app.packageManager();
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let name = "dev.test.market-update";
    let first = archive("1.0.0", "publisher");
    let result = if legacy {
        let path = packages.load_full()
            .prepareMarketArtifactDownload("plugin.toolpkg")
            .unwrap();
        let vfs = (&app.hostManager).vfs().unwrap();
        vfs.writeFileBytes(&path, &first).unwrap();
        // Reproduce the old release's generic import route exactly.
        let import = packages.load_full().addPackageFileFromExternalStorage(&path);
        import.await
    } else {
        import_artifact(&packages,
            first.clone(),
            "plugin.toolpkg".into(),
            format!("{:x}", Sha256::digest(&first)),
        ).await
    };
    assert!(result.starts_with("Successfully"), "{result}");
    assert_eq!(
        packages.load_full().getToolPkgContainerRuntime(name).unwrap().sourceType,
        if legacy {
            ToolPkgSourceType::EXTERNAL
        } else {
            ToolPkgSourceType::MARKET
        }
    );
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setPackageScope(name, "space")).await.unwrap();
    let enable = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setEnabledPackageNames(&[name.into()])).await;
    enable.await.unwrap();
    let store = ExtensionStore::new(storage.clone());
    let config = format!("{}/keep.json", store.configPath(name).unwrap());
    storage.writeBytes(&config, br#"{"value":"keep"}"#).unwrap();
    let before = store.record("package", name).unwrap();
    let old_runtime = packages.load_full().getToolPkgContainerRuntime(name).unwrap();
    let next = archive("2.0.0", "contributor");
    let result = import_artifact(&packages,
        next.clone(),
        "plugin.toolpkg".into(),
        format!("{:x}", Sha256::digest(&next)),
    ).await;
    assert!(result.starts_with("Successfully"), "{result}");
    let runtime = packages.load_full().getToolPkgContainerRuntime(name).unwrap();
    assert_eq!(runtime.version, "2.0.0");
    assert_eq!(runtime.marketOrigin.as_ref().unwrap().author, ["contributor"]);
    assert_eq!(runtime.sourceType, ToolPkgSourceType::MARKET);
    assert_eq!(runtime.sourcePath, old_runtime.sourcePath);
    let after = store.record("package", name).unwrap();
    assert_eq!(after.scope, "space");
    assert_eq!(after.sourceName, before.sourceName);
    assert_eq!(after.settings, before.settings);
    assert_eq!(storage.readBytes(&config).unwrap(), br#"{"value":"keep"}"#);
    assert!(packages.load_full().getEnabledPackageNames().contains(&name.into()));
    // A failed move (after deleting the old destination), or a failed reload
    // after the swap, must restore both the old archive and installation state.
    let before_archive = vfs.readFileBytes(&runtime.sourcePath).unwrap();
    for fail_move in [true, false] {
        *filesystem.failure.lock().unwrap() = UpdateFailure {
            path: operit_host_api::FileSource::nativePath(&vfs.file(&runtime.sourcePath).unwrap()).unwrap(),
            fail_move,
            fail_read_after_move: !fail_move,
            moved: false,
        };
        let failed = archive("3.0.0", "publisher");
        let result = import_artifact(&packages,
            failed.clone(),
            "plugin.toolpkg".into(),
            format!("{:x}", Sha256::digest(&failed)),
        ).await;
        assert!(result.contains("injected"), "{result}");
        assert!(!result.starts_with("Successfully"), "{result}");
        assert_eq!(vfs.readFileBytes(&runtime.sourcePath).unwrap(), before_archive);
        assert_eq!(
            packages.load_full().getToolPkgContainerRuntime(name).unwrap().version,
            "2.0.0"
        );
        assert_eq!(
            store.record("package", name).unwrap().settings,
            after.settings
        );
        assert_eq!(store.record("package", name).unwrap().scope, "space");
        assert_eq!(storage.readBytes(&config).unwrap(), br#"{"value":"keep"}"#);
        assert!(packages.load_full().getEnabledPackageNames().contains(&name.into()));
    }
    // A different market with the same package ID cannot replace this installation.
    let before_archive = packages.load_full().readToolPkgArchiveBytes(name).unwrap();
    let rejected = archive_from_market("3.0.0", "contributor", "https://other-market.example");
    let result = import_artifact(&packages,
        rejected.clone(),
        "plugin.toolpkg".into(),
        format!("{:x}", Sha256::digest(&rejected)),
    ).await;
    assert!(!result.starts_with("Successfully"), "{result}");
    assert_eq!(
        packages.load_full().readToolPkgArchiveBytes(name).unwrap(),
        before_archive
    );
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    assert_eq!(
        packages.load_full().getToolPkgContainerRuntime(name).unwrap().version,
        "2.0.0"
    );
    // Disabled catalog metadata must retain authenticated publisher identity for updates.
    operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.disablePackage(name)).await;
    RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
    let disabledSettings = store.record("package", name).unwrap().settings;
    let update = archive("4.0.0", "publisher");
    let result = import_artifact(&packages,
        update.clone(), "plugin.toolpkg".into(), format!("{:x}", Sha256::digest(&update)),
    ).await;
    assert!(result.starts_with("Successfully"), "{result}");
    assert_eq!(packages.load_full().getToolPkgContainerRuntime(name).unwrap().version, "4.0.0");
    assert!(!packages.load_full().isPackageEnabled(name), "updating a disabled installation must preserve disablement");
    assert_eq!(store.record("package", name).unwrap().settings, disabledSettings);
    assert_eq!(storage.readBytes(&config).unwrap(), br#"{"value":"keep"}"#);
}

/// Builds a standalone script from the fixture's marketplace.
fn script(version: &str, publisher: &str) -> Vec<u8> {
    script_from_market(version, publisher, "Operit")
}

/// Builds a standalone script with explicit marketplace provenance.
fn script_from_market(version: &str, publisher: &str, market: &str) -> Vec<u8> {
    let metadata = json!({"name":"dev.test.market-script", "description":version,
        "tools":[{"name":"probe", "description":"probe"}]});
    let source =
        format!("/* METADATA {metadata} */\nexports.probe = function() {{ return '{version}'; }};");
    let origin = operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgMarketOrigin {
        market: market.into(),
        toolpkgId: "dev.test.market-script".into(),
        version: version.into(),
        author: vec![publisher.into()],
    };
    ToolPkgProtection::processArtifactNamedBytesWithMarketOrigin(
        source.as_bytes(),
        "script.js",
        false,
        &origin,
        false,
    )
    .unwrap()
}

#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn standalone_market_scripts_update_without_uninstalling_or_resetting_configuration() {
    let _guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    for extension in ["js", "ts"] {
        let filesystem = Arc::new(FaultFileSystem::default());
        let (storage, app) = application(filesystem.clone());
        let vfs = (&app.hostManager).vfs().unwrap();
        let packages = app.packageManager();
        RuntimePackageManager::reloadRegistry(Arc::clone(&packages)).await.unwrap();
        let name = "dev.test.market-script";
        let first = script("1.0.0", "publisher");
        let result = import_artifact(&packages,
            first.clone(),
            format!("old.{extension}"),
            format!("{:x}", Sha256::digest(&first)),
        ).await;
        assert!(result.starts_with("Successfully"), "{result}");
        operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setPackageScope(name, "space")).await.unwrap();
        let enable = operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(&packages, |owner| owner.setEnabledPackageNames(&[name.into()])).await;
        enable.await.unwrap();
        let store = ExtensionStore::new(storage.clone());
        let config = format!("{}/keep.json", store.configPath(name).unwrap());
        storage
            .writeBytes(&config, b"keep-script-settings")
            .unwrap();
        let record = store.record("package", name).unwrap();
        let path = operit_store::RuntimeStorePaths::RuntimeStorePaths::default()
            .runtime_storage_path(&format!(
                "{}/{}",
                ExtensionStore::root("package", &record.scope).unwrap(),
                record.sourceName
            ));
        let next = script("2.0.0", "contributor");
        let result = import_artifact(&packages,
            next.clone(),
            format!("new.{extension}"),
            format!("{:x}", Sha256::digest(&next)),
        ).await;
        assert!(result.starts_with("Successfully"), "{result}");
        assert_eq!(vfs.readFileBytes(&path.to_string_lossy()).unwrap(), next);
        assert!(packages.load_full().getExecutableAvailablePackages()[name].tools[0]
            .script
            .contains("2.0.0"));
        assert_eq!(
            store.record("package", name).unwrap().settings,
            record.settings
        );
        assert_eq!(
            store.record("package", name).unwrap().sourceName,
            record.sourceName
        );
        for fail_move in [true, false] {
            *filesystem.failure.lock().unwrap() = UpdateFailure {
                path: operit_host_api::FileSource::nativePath(&vfs.file(&path.to_string_lossy()).unwrap()).unwrap(),
                fail_move,
                fail_read_after_move: !fail_move,
                moved: false,
            };
            let incoming = script("3.0.0", "publisher");
            let result = import_artifact(&packages,
                incoming.clone(),
                format!("new.{extension}"),
                format!("{:x}", Sha256::digest(&incoming)),
            ).await;
            assert!(result.contains("injected"), "{result}");
            assert_eq!(vfs.readFileBytes(&path.to_string_lossy()).unwrap(), next);
            assert!(packages.load_full().getExecutableAvailablePackages()[name].tools[0]
                .script
                .contains("2.0.0"));
            assert_eq!(
                store.record("package", name).unwrap().settings,
                record.settings
            );
            assert_eq!(store.record("package", name).unwrap().scope, "space");
            assert_eq!(storage.readBytes(&config).unwrap(), b"keep-script-settings");
            assert!(packages.load_full().getEnabledPackageNames().contains(&name.into()));
        }
        let incoming = script_from_market("3.0.0", "contributor", "Other market");
        let result = import_artifact(&packages,
            incoming.clone(),
            format!("new.{extension}"),
            format!("{:x}", Sha256::digest(&incoming)),
        ).await;
        assert!(!result.starts_with("Successfully"), "{result}");
        assert_eq!(vfs.readFileBytes(&path.to_string_lossy()).unwrap(), next);
    }
}
