use super::*;
use operit_host_api::HostResult;
use std::sync::{atomic::{AtomicBool, Ordering}, Mutex};

/// Owns a unique test directory and removes only that exact directory after handles close.
struct Fixture(PathBuf);
impl Fixture {
    /// Creates a private, unique application data tree for one test.
    fn new() -> Self {
        let root = std::env::temp_dir().join(format!("operit-rescue-test-{}", uuid::Uuid::new_v4()));
        fs::create_dir_all(&root).unwrap();
        Self(fs::canonicalize(root).unwrap())
    }

    /// Creates one raw payload without using any database or normal bootstrap service.
    fn write(&self, path: &str, bytes: &[u8]) {
        let target = self.0.join(path);
        fs::create_dir_all(target.parent().unwrap()).unwrap();
        fs::write(target, bytes).unwrap();
    }

    /// Returns explicit complete storage roots for this application.
    fn roots(&self) -> RescueRoots {
        RescueRoots { runtime_root: self.0.join("runtime"), workspace_root: self.0.join("workspaces"), cli_config_root: None }
    }

    /// Opens and configures the independent maintenance service.
    fn session(&self, secrets: Option<Arc<dyn HostSecretStore>>) -> NativeRescueSession {
        self.session_for(self.roots(), secrets)
    }

    /// Configures the production session with one explicit physical storage layout.
    fn session_for(&self, roots: RescueRoots, secrets: Option<Arc<dyn HostSecretStore>>) -> NativeRescueSession {
        let mut session = NativeRescueSession::open(self.0.join("runtime"), secrets).unwrap();
        session.execute(json!({"operation": "configure", "roots": roots})).unwrap();
        session
    }

    /// Selects shared or nested runtime and workspace roots for regression coverage.
    fn layout(&self, runtime: &str, workspaces: &str) -> RescueRoots {
        RescueRoots { runtime_root: self.0.join(runtime), workspace_root: self.0.join(workspaces), cli_config_root: None }
    }
}
impl Drop for Fixture {
    /// Deletes only the UUID-owned fixture after its borrowed sessions have been dropped.
    fn drop(&mut self) {
        assert_eq!(self.0.parent(), Some(fs::canonicalize(std::env::temp_dir()).unwrap().as_path()));
        fs::remove_dir_all(&self.0).unwrap();
    }
}

#[derive(Default)]
struct Secrets { values: Mutex<BTreeMap<String, Vec<u8>>>, fail_writes: AtomicBool }
impl HostSecretStore for Secrets {
    /// Reads a deterministic portable secret for archive verification.
    fn readSecret(&self, key: &str) -> HostResult<Option<Vec<u8>>> { Ok(self.values.lock().unwrap().get(key).cloned()) }
    /// Supports deliberate interruption after filesystem publication for recovery tests.
    fn writeSecret(&self, key: &str, value: &[u8]) -> HostResult<()> {
        if self.fail_writes.load(Ordering::SeqCst) && key == SECRET_KEYS[0] { return Err(operit_host_api::HostError::new("injected secret write interruption")); }
        self.values.lock().unwrap().insert(key.into(), value.into());
        Ok(())
    }
    /// Deletes only the exact registered secret requested by the engine.
    fn deleteSecret(&self, key: &str) -> HostResult<()> { self.values.lock().unwrap().remove(key); Ok(()) }
}

/// Streams a portable source archive into another session through the production protocol.
fn transfer(source: &Value, destination: &mut NativeRescueSession) -> String {
    let bytes = fs::read(source["fileReference"].as_str().unwrap()).unwrap();
    let upload = destination.execute(json!({"operation": "beginUpload", "byteLength": bytes.len()})).unwrap();
    let id = upload["archiveId"].as_str().unwrap().to_string();
    for chunk in bytes.chunks(operit_data_rescue::CHUNK_BYTES) {
        destination.execute(json!({"operation": "uploadChunk", "archiveId": id, "bytes": STANDARD.encode(chunk)})).unwrap();
    }
    destination.execute(json!({"operation": "sealUpload", "archiveId": id})).unwrap();
    id
}

/// Accepts a picker transfer exactly once and enforces its original byte count before sealing.
#[test]
fn selected_archive_requires_an_empty_leased_import_and_matching_length() {
    let fixture = Fixture::new();
    let mut session = fixture.session(None);
    let upload = session.execute(json!({"operation": "beginUpload", "byteLength": 4})).unwrap();
    let id = &upload["archiveId"];
    let query = json!({"operation": "claimImportPath", "archiveId": id});
    let path: PathBuf = serde_json::from_value(session.execute(query.clone()).unwrap()).unwrap();
    assert!(session.execute(json!({"operation": "claimImportPath", "archiveId": "unknown"})).is_err());
    assert!(!path.exists());
    assert!(session.execute(query.clone()).is_err());
    fixture.write("picker.cache", b"abc");
    fs::rename(fixture.0.join("picker.cache"), &path).unwrap();
    assert!(session.execute(query.clone()).is_err());
    let seal = json!({"operation": "sealUpload", "archiveId": id});
    assert!(session.execute(seal.clone()).is_err());
    fs::write(&path, b"abcd").unwrap();
    assert_eq!(session.execute(seal).unwrap()["byteLength"], 4);
    assert!(session.execute(query).is_err());
    session.execute(json!({"operation": "discardArchive", "archiveId": id})).unwrap();
    assert!(!path.with_extension("sealed").exists());
}

/// Verifies complete portable storage and preserves the displaced live data.
#[test]
fn plaintext_roundtrip_preserves_identities_workspaces_secrets_and_originals() {
    let source = Fixture::new();
    source.write("runtime/identities/a/corrupt.sqlite", b"not a sqlite database\0");
    source.write("runtime/identities/b/attachment.bin", &vec![23; 140_000]);
    source.write("workspaces/identities/b/project/empty", b"");
    source.write("client/link/local_runtime_storage.json", br#"{"confirmed":true,"runtimeRoot":"old","workspaceRoot":"old","identities":[]}"#);
    source.write("profileInstalled", b"local marker");
    source.write("workspaces/profileInstalled/profileInstalled", b"user content");
    source.write("settings/extra.json", b"raw extra app data");
    fs::create_dir_all(source.0.join("runtime/identities/a/empty-directory/nested")).unwrap();
    fs::create_dir_all(source.0.join("empty-application-directory/nested")).unwrap();
    let secrets = Arc::new(Secrets::default());
    secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"portable key bytes".to_vec());
    let mut exporting = source.session(Some(secrets));
    let archive = exporting.execute(json!({"operation":"export"})).unwrap();
    let host = NativeRescueHost::new(&source.0.join("runtime"), source.roots(), None).unwrap();
    let (files, nodes) = host.inventory().unwrap();
    assert!(files.iter().all(|file| !file.path.starts_with("application/")));
    assert!(nodes.iter().all(|node| !node.path.starts_with("application/")));

    let target = Fixture::new();
    target.write("runtime/original", b"old runtime");
    target.write("obsolete-settings", b"local only");
    let imported_secrets = Arc::new(Secrets::default());
    let mut importing = target.session(Some(imported_secrets.clone()));
    let id = transfer(&archive, &mut importing);
    assert_eq!(fs::read(target.0.join("runtime/original")).unwrap(), b"old runtime");
    let inspected = importing.execute(json!({"operation":"inspect","archiveId":id})).unwrap();
    assert_eq!(inspected["layout"], "operit.files.v1");
    let restored = importing.execute(json!({"operation":"restore","archiveId":id})).unwrap();
    assert_eq!(restored["restored"], true);
    assert_eq!(fs::read(target.0.join("runtime/identities/a/corrupt.sqlite")).unwrap(), b"not a sqlite database\0");
    assert_eq!(fs::metadata(target.0.join("workspaces/identities/b/project/empty")).unwrap().len(), 0);
    assert!(target.0.join("runtime/identities/a/empty-directory/nested").is_dir());
    assert!(!target.0.join("empty-application-directory").exists());
    assert!(!target.0.join("settings/extra.json").exists());
    assert!(!target.0.join("profileInstalled").exists());
    assert_eq!(fs::read(target.0.join("workspaces/profileInstalled/profileInstalled")).unwrap(), b"user content");
    assert_eq!(fs::read(target.0.join("obsolete-settings")).unwrap(), b"local only");
    assert_eq!(imported_secrets.readSecret(SECRET_KEYS[0]).unwrap().unwrap(), b"portable key bytes");
    let bootstrap: Value = serde_json::from_slice(&fs::read(target.0.join("client/link/local_runtime_storage.json")).unwrap()).unwrap();
    assert_eq!(bootstrap["runtimeRoot"], json!(target.0.join("runtime")));
    let retained = restored["retainedData"].as_array().unwrap();
    assert!(retained.iter().any(|path| Path::new(path.as_str().unwrap()).join("original").is_file()));
    assert!(!target.0.join("data-rescue/commit.json").exists());
    let completed = fs::read(restored["retainedCatalog"].as_str().unwrap()).unwrap();
    assert!(!completed.windows(b"portable key bytes".len()).any(|part| part == b"portable key bytes"));
    assert!(!completed.windows(STANDARD.encode(b"portable key bytes").len()).any(|part| part == STANDARD.encode(b"portable key bytes").as_bytes()));
}

/// Excludes real identity staging from payloads and metadata while preserving user directories.
#[test]
fn export_excludes_host_archive_namespaces_from_the_complete_runtime_tree() {
    use operit_host_api::ArchiveStagingHost;
    let fixture = Fixture::new();
    fixture.write("runtime/identities/identity-test/data/record", b"user data");
    fixture.write("runtime/identities/identity-test/data/archive_staging/record", b"user-owned directory");
    fixture.write("workspaces/project/archive_staging/record", b"workspace data");
    let active = NativeArchiveStagingHost::new(fixture.0.join("runtime/identities/identity-test"));
    active.createExportArchive("previous").unwrap();
    active.writeExportArchive("previous", 0, &vec![37; 2 * 1024]).unwrap();
    active.sealArchive("previous").unwrap();
    fixture.write("runtime/identities/archive_staging/removed-identity/interrupted.sealed", b"abandoned archive");
    fixture.write("runtime/archive_staging/legacy/old.upload", b"legacy partial archive");
    let mut session = fixture.session(None);
    assert!(!fixture.0.join("runtime/identities/archive_staging/removed-identity/interrupted.sealed").exists());
    assert!(!fixture.0.join("runtime/archive_staging/legacy/old.upload").exists());
    assert!(Path::new(&active.archiveFileReference("previous").unwrap()).exists());
    let archive = session.execute(json!({"operation":"export"})).unwrap();
    let manifest = session.execute(json!({"operation":"inspect", "archiveId":archive["archiveId"]})).unwrap();
    let paths: BTreeSet<_> = manifest["files"].as_array().unwrap().iter()
        .map(|file| file["path"].as_str().unwrap()).collect();
    assert!(paths.contains("runtime/identities/identity-test/data/record"));
    assert!(paths.contains("runtime/identities/identity-test/data/archive_staging/record"));
    assert!(paths.contains("workspaces/project/archive_staging/record"));
    for path in paths.iter().copied().chain(manifest["metadata"]["storageNodes"].as_array().unwrap().iter()
        .map(|node| node["path"].as_str().unwrap())) {
        assert!(!path.starts_with("runtime/identities/archive_staging"), "{path}");
        assert!(!path.starts_with("runtime/archive_staging"), "{path}");
    }
    let exported = PathBuf::from(archive["fileReference"].as_str().unwrap());
    drop(session);
    assert!(!exported.exists());
    drop(active);
}

/// Excludes every Host runtime owner and keeps target-device environments through publication.
#[test]
fn rescue_excludes_host_storage_and_preserves_destination_environments() {
    let source = Fixture::new();
    let android_system = "android-runtime/distributions/image/bin/bash";
    source.write(android_system, b"source Android system");
    let private = [
        "runtime/terminal/rootfs/image/bin/sh",
        "runtime/identities/a/terminal/rootfs/image/sdcard/record",
        "runtime/ohos-vroot/rootfs/bin/sh",
        "runtime/identities/a/config/preferences/terminal_profiles.json",
        "runtime/sync/local_device_id",
        "runtime/identities/a/sync/local_device_id",
    ];
    for path in private { source.write(path, b"source Host bytes"); }
    #[cfg(unix)]
    {
        let rootfs = source.0.join("runtime/terminal/rootfs/image");
        fs::write(rootfs.join("systemd\\x2dcryptsetup.slice"), b"nonportable name").unwrap();
        std::os::unix::fs::symlink("/missing-guest-mount", rootfs.join("sdcard")).unwrap();
    }
    source.write("runtime/data/record", b"portable data");
    source.write("runtime/terminal/rootfs-notes/record", b"portable sibling");
    source.write("workspaces/project/terminal/rootfs/record", b"workspace data");
    let mut exporting = source.session(None);
    let archive = exporting.execute(json!({"operation":"export"})).unwrap();
    let manifest = exporting.execute(json!({"operation":"inspect", "archiveId":archive["archiveId"]})).unwrap();
    for path in manifest["files"].as_array().unwrap().iter().map(|file| file["path"].as_str().unwrap())
        .chain(manifest["metadata"]["storageNodes"].as_array().unwrap().iter().map(|node| node["path"].as_str().unwrap())) {
        assert!(!Path::new(path).strip_prefix("runtime").is_ok_and(is_host_private_runtime_path), "{path}");
        assert!(!Path::new(path).starts_with("application/android-runtime"), "{path}");
    }
    for (runtime, workspaces) in [("runtime", "workspaces"), ("storage/runtime", "storage")] {
        let target = Fixture::new();
        target.write(android_system, b"target Android system");
        let target_private: Vec<_> = private.iter().map(|path| path.replacen("runtime", runtime, 1)).collect();
        for path in &target_private { target.write(path, b"target Host bytes"); }
        let mut importing = target.session_for(target.layout(runtime, workspaces), None);
        let id = transfer(&archive, &mut importing);
        importing.execute(json!({"operation":"restore", "archiveId":id})).unwrap();
        assert_eq!(fs::read(target.0.join(android_system)).unwrap(), b"target Android system");
        for path in &target_private { assert_eq!(fs::read(target.0.join(path)).unwrap(), b"target Host bytes"); }
        assert_eq!(fs::read(target.0.join(runtime).join("data/record")).unwrap(), b"portable data");
        assert_eq!(fs::read(target.0.join(workspaces).join("project/terminal/rootfs/record")).unwrap(), b"workspace data");
    }
}

/// Imports an old archive with guest files while preserving target-device execution storage.
#[test]
fn rescue_import_ignores_archived_host_storage_and_nodes() {
    let source = Fixture::new();
    source.write("runtime/data/record", b"portable data");
    source.write("runtime/identities/a/terminal/rootfs/source/bin/sh", b"source environment");
    source.write("runtime/config/preferences/terminal_profiles.json", b"source profiles");
    source.write("runtime/sync/local_device_id", b"source identity");
    // A separate owning root lets the fixture collect the historical, unfiltered archive layout.
    let legacy = NativeRescueHost::new(&source.0.join("runtime"), source.layout("unused", "workspaces"), None).unwrap();
    let (mut files, mut nodes) = (Vec::new(), Vec::new());
    collect_files(&source.0.join("runtime"), "runtime", &mut files, &mut nodes, &legacy).unwrap();
    files.push(RescueFile { path: SYSTEM_SECRETS.into(), byte_length: 2, sha256: String::new() });
    source.write("profileInstalled", b"foreign cache");
    source.write("plugin/state", b"foreign plugin");
    for name in ["profileInstalled", "plugin"] {
        collect_files(&source.0.join(name), &format!("application/{name}"), &mut files, &mut nodes, &legacy).unwrap();
    }
    let archive_path = source.0.join("legacy.zip");
    operit_data_rescue::archive::write_archive(File::create(&archive_path).unwrap(), "operit.files.v1",
        json!({"storageNodes": nodes}), files,
        |path, offset, length| {
            let bytes = if path == SYSTEM_SECRETS { b"{}".to_vec() } else { fs::read(source.0.join(path.strip_prefix("application/").unwrap_or(path))).map_err(text)? };
            let start = (offset as usize).min(bytes.len());
            Ok(bytes[start..start.saturating_add(length).min(bytes.len())].to_vec())
        }, |_| Ok(None), |_| {}).unwrap();
    let target = Fixture::new();
    target.write("profileInstalled", b"local cache");
    target.write("plugin/state", b"local plugin");
    let private = "runtime/identities/a/terminal/rootfs/target/bin/sh";
    target.write(private, b"target environment");
    target.write("runtime/sync/local_device_id", b"target identity");
    let mut importing = target.session(None);
    let id = transfer(&json!({"fileReference": archive_path}), &mut importing);
    let manifest = importing.execute(json!({"operation":"inspect", "archiveId":id})).unwrap();
    importing.execute(json!({"operation":"restore", "archiveId":id})).unwrap();
    assert_eq!(fs::read(target.0.join("runtime/sync/local_device_id")).unwrap(), b"target identity");
    assert_eq!(fs::read(target.0.join("profileInstalled")).unwrap(), b"local cache");
    assert_eq!(fs::read(target.0.join("plugin/state")).unwrap(), b"local plugin");
    assert_eq!(manifest["files"].as_array().unwrap().len(), 2);
    assert!(manifest["metadata"]["storageNodes"].as_array().unwrap().iter().all(|node| {
        !Path::new(node["path"].as_str().unwrap()).strip_prefix("runtime").is_ok_and(is_host_private_runtime_path)
    }));
    assert_eq!(fs::read(target.0.join("runtime/data/record")).unwrap(), b"portable data");
    assert_eq!(fs::read(target.0.join(private)).unwrap(), b"target environment");
    assert!(!target.0.join("runtime/identities/a/terminal/rootfs/source").exists());
    assert!(!target.0.join("runtime/config/preferences/terminal_profiles.json").exists());
}

/// Finds legacy staging beside a selected runtime outside the default application layout.
#[test]
fn maintenance_collects_staging_beside_selected_runtime() {
    let fixture = Fixture::new();
    fixture.write("selected/archive_staging/retired-identity/old.upload", b"legacy partial archive");
    fixture.write("selected/runtime/data/archive_staging/record", b"user data");
    let session = fixture.session_for(fixture.layout("selected/runtime", "selected/workspaces"), None);
    assert!(!fixture.0.join("selected/archive_staging/retired-identity/old.upload").exists());
    assert_eq!(fs::read(fixture.0.join("selected/runtime/data/archive_staging/record")).unwrap(), b"user data");
    drop(session);
}

/// Replays a legacy journal twice without replacing device files or skipping a same-named workspace.
#[test]
fn legacy_extra_file_resume_preserves_local_data() {
    for retained in [false, true] {
        let target = Fixture::new();
        target.write("profileInstalled", b"local");
        target.write("runtime/original", b"old");
        let host = NativeRescueHost::new(&target.0.join("runtime"), target.layout("runtime", "other/profileInstalled"), None).unwrap();
        let id = uuid::Uuid::new_v4().to_string();
        fs::create_dir_all(target.0.join("data-rescue").join(&id)).unwrap();
        let mut publications = Vec::new();
        let mut storage_nodes = Vec::new();
        let mut verified_files = Vec::new();
        for (role, root) in NativeRescueHost::publication_targets(&host.application, &host.roots, true).unwrap() {
            let mut plan = host.publication(&id, &role, root).unwrap();
            plan.staged = target.0.join(format!(".operit-rescue-{id}-{role}"));
            plan.retained = target.0.join(format!(".operit-retained-{id}-{role}"));
            fs::create_dir_all(&plan.staged).unwrap();
            if role == "application-other" {
                let folder = plan.staged.join("profileInstalled");
                fs::create_dir_all(&folder).unwrap();
                fs::write(folder.join("file"), b"project").unwrap();
                collect_files(&folder, "workspaces", &mut verified_files, &mut storage_nodes, &host).unwrap();
                verified_files[0].sha256 = format!("{:x}", Sha256::digest(b"project"));
            }
            publications.push(plan);
        }
        let mut extra = host.publication(&id, "application-profileInstalled", target.0.join("profileInstalled")).unwrap();
        // This interrupted application-wide import predates per-import directories.
        extra.staged = target.0.join(format!(".operit-rescue-{id}-application-profileInstalled"));
        extra.retained = target.0.join(format!(".operit-retained-{id}-application-profileInstalled"));
        fs::write(&extra.staged, b"foreign").unwrap();
        collect_files(&extra.staged, "application/profileInstalled", &mut verified_files, &mut storage_nodes, &host).unwrap();
        verified_files.last_mut().unwrap().sha256 = format!("{:x}", Sha256::digest(b"foreign"));
        if retained {
            fs::rename(&extra.target, &extra.retained).unwrap();
            extra.phase = "originalRetained".into();
        }
        publications.push(extra.clone());
        let mut journal = Journal {
            id, runtime_root: host.roots["runtime"].clone(), workspace_root: host.roots["workspaces"].clone(),
            cli_config_root: None, managed_roots_only: false, identity_id: None, publications, storage_nodes, verified_files,
            secret_envelope: None, secret_index: 0,
        };
        host.save_journal(&journal).unwrap();
        assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_err());
        fs::write(&extra.staged, b"corrupt").unwrap();
        assert!(host.resume_restore().unwrap_err().contains("integrity"));
        fs::write(&extra.staged, b"foreign").unwrap();
        host.verify_publication(&journal).unwrap();
        host.skip_legacy_extras(&mut journal).unwrap();
        let result = host.resume_restore().unwrap();
        assert_eq!(fs::read(&extra.target).unwrap(), b"local");
        assert_eq!(fs::read(&extra.staged).unwrap(), b"foreign");
        assert_eq!(fs::read(host.roots["workspaces"].join("file")).unwrap(), b"project");
        assert!(result["retainedData"].as_array().unwrap().iter().any(|p| Path::new(p.as_str().unwrap()).join("original").is_file()));
        assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_ok());
    }
}

/// Rejects changed published payloads on resume while retaining every displaced original.
#[test]
fn interrupted_import_rechecks_payloads_before_resuming() {
    let source = Fixture::new();
    source.write("runtime/new", b"verified payload");
    let source_secrets = Arc::new(Secrets::default());
    source_secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"verified secret".to_vec());
    let mut exporting = source.session(Some(source_secrets));
    let archive = exporting.execute(json!({"operation":"export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/old", b"untouched original");
    let secrets = Arc::new(Secrets::default());
    secrets.fail_writes.store(true, Ordering::SeqCst);
    let mut importing = target.session(Some(secrets.clone()));
    let id = transfer(&archive, &mut importing);
    assert!(importing.execute(json!({"operation":"restore","archiveId":id})).is_err());
    let journal: Journal = serde_json::from_slice(&fs::read(target.0.join("data-rescue/commit.json")).unwrap()).unwrap();
    let retained = journal.publications.iter().find(|plan| plan.target == target.0.join("runtime")).unwrap().retained.clone();
    target.write("runtime/new", b"tampered payload");
    secrets.fail_writes.store(false, Ordering::SeqCst);
    let error = importing.execute(json!({"operation":"resumeRestore"})).unwrap_err();
    assert!(error.starts_with("Pending import payload integrity check failed:"), "{error}");
    assert_eq!(fs::read(retained.join("old")).unwrap(), b"untouched original");
    assert!(target.0.join("data-rescue/commit.json").is_file());
    assert!(secrets.readSecret(SECRET_KEYS[0]).unwrap().is_none());
}

/// Rejects incomplete and aliased directory metadata before creating any staging tree.
#[test]
fn native_metadata_rejects_aliases_and_missing_ancestors() {
    let fixture = Fixture::new();
    fixture.write("runtime/original", b"must remain unchanged");
    let host = NativeRescueHost::new(&fixture.0.join("runtime"), fixture.roots(), None).unwrap();
    let payload = RescueFile { path: "runtime/folder/file".into(), byte_length: 0, sha256: "0".repeat(64) };
    let mut manifest = RescueManifest {
        format: "operit.data-rescue".into(), version: 1, layout: "operit.files.v1".into(),
        files: vec![payload, RescueFile { path: SYSTEM_SECRETS.into(), byte_length: 2, sha256: "0".repeat(64) }],
        metadata: json!({"storageNodes": [
            {"path":"runtime", "directory":true, "unixMode":null},
            {"path":"runtime/folder/file", "directory":false, "unixMode":null}
        ]}),
    };
    assert!(host.begin_restore(&uuid::Uuid::new_v4().to_string(), &manifest).unwrap_err().starts_with("Missing directory metadata:"));
    manifest.metadata["storageNodes"].as_array_mut().unwrap().extend([
        json!({"path":"runtime/folder", "directory":true, "unixMode":null}),
        json!({"path":"runtime/FOLDER", "directory":true, "unixMode":null}),
    ]);
    assert!(host.begin_restore(&uuid::Uuid::new_v4().to_string(), &manifest).unwrap_err().starts_with("Aliased or duplicate native destination:"));
    assert_eq!(fs::read(fixture.0.join("runtime/original")).unwrap(), b"must remain unchanged");
    assert!(!fixture.0.join("data-rescue").exists());
}

/// Exports a broken bootstrap without decoding it or opening any database.
#[test]
fn damaged_bootstrap_is_available_as_raw_data() {
    let fixture = Fixture::new();
    fixture.write("client/link/local_runtime_storage.json", b"{broken startup record");
    let mut session = fixture.session(None);
    let startup = session.describe_startup().unwrap();
    assert_eq!(STANDARD.decode(startup["bootstrapBase64"].as_str().unwrap()).unwrap(), b"{broken startup record");
    let archive = session.execute(json!({"operation":"export"})).unwrap();
    assert!(session.execute(json!({"operation":"inspect","archiveId":archive["archiveId"]})).is_ok());
}

/// Blocks concurrent runtime access and resumes a journal independently of damaged bootstrap.
#[test]
fn interrupted_publication_requires_explicit_resume_and_keeps_originals() {
    let source = Fixture::new();
    source.write("runtime/new", b"new data");
    let exporting_secrets = Arc::new(Secrets::default());
    exporting_secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"imported key".to_vec());
    let mut exporting = source.session(Some(exporting_secrets));
    let archive = exporting.execute(json!({"operation":"export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/old", b"original data");
    let secrets = Arc::new(Secrets::default());
    secrets.fail_writes.store(true, Ordering::SeqCst);
    {
        let mut importing = target.session(Some(secrets.clone()));
        assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_err());
        let id = transfer(&archive, &mut importing);
        let error = importing.execute(json!({"operation":"restore","archiveId":id})).unwrap_err();
        assert!(error.starts_with("injected secret write interruption"));
    }
    assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_err());
    target.write("client/link/local_runtime_storage.json", b"broken after interruption");
    secrets.fail_writes.store(false, Ordering::SeqCst);
    {
        let mut importing = NativeRescueSession::open(target.0.join("runtime"), Some(secrets)).unwrap();
        let description = importing.execute(json!({"operation": "configureAutomatic"})).unwrap();
        assert_eq!(description["roots"]["runtime"], json!(target.0.join("runtime")));
        assert_eq!(description["roots"]["workspaces"], json!(target.0.join("workspaces")));
        let restored = importing.execute(json!({"operation":"resumeRestore"})).unwrap();
        assert_eq!(restored["restored"], true);
        assert!(restored["retainedData"].as_array().unwrap().iter().any(|path| Path::new(path.as_str().unwrap()).join("old").is_file()));
    }
    assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_ok());
}


/// Abandons a fully published journal whose secret step failed: originals return, secrets revert.
#[test]
fn abort_after_published_failure_restores_originals_and_previous_secrets() {
    let source = Fixture::new();
    source.write("runtime/new", b"imported payload");
    let exporting_secrets = Arc::new(Secrets::default());
    exporting_secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"imported key".to_vec());
    let mut exporting = source.session(Some(exporting_secrets));
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/old", b"original data");
    target.write("workspaces/project/file", b"original workspace");
    let secrets = Arc::new(Secrets::default());
    secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"previous key".to_vec());
    secrets.fail_writes.store(true, Ordering::SeqCst);
    let mut importing = target.session(Some(secrets.clone()));
    let id = transfer(&archive, &mut importing);
    assert!(importing.execute(json!({"operation":"restore","archiveId":id})).is_err());
    // Import published every directory; only the secret step failed.
    assert_eq!(fs::read(target.0.join("runtime/new")).unwrap(), b"imported payload");
    assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_err());
    secrets.fail_writes.store(false, Ordering::SeqCst);
    let aborted = importing.execute(json!({"operation":"abortRestore"})).unwrap();
    assert_eq!(aborted["aborted"], true);
    assert_eq!(fs::read(target.0.join("runtime/old")).unwrap(), b"original data");
    assert!(!target.0.join("runtime/new").exists());
    assert_eq!(fs::read(target.0.join("workspaces/project/file")).unwrap(), b"original workspace");
    assert_eq!(secrets.readSecret(SECRET_KEYS[0]).unwrap().unwrap(), b"previous key");
    assert!(!target.0.join("data-rescue/commit.json").exists());
    let catalog = PathBuf::from(aborted["abortedCatalog"].as_str().unwrap());
    assert!(catalog.is_file());
    let parked: Vec<_> = aborted["importedData"].as_array().unwrap().iter()
        .map(|p| PathBuf::from(p.as_str().unwrap())).collect();
    assert!(parked.iter().any(|p| p.join("new").is_file()), "imported payload must be parked, not deleted");
    // A second abort has no journal left and reports the concrete missing catalog.
    assert!(importing.execute(json!({"operation":"abortRestore"})).is_err());
    drop(importing);
    assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_ok());
}

/// Aborts a mid-publication journal (some targets still originalRetained) and keeps untouched roots.
#[test]
fn abort_mid_publication_reverts_each_recorded_phase() {
    let source = Fixture::new();
    source.write("runtime/new", b"imported runtime");
    source.write("workspaces/new", b"imported workspace");
    let mut exporting = source.session(None);
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/old", b"original runtime");
    target.write("workspaces/old", b"original workspace");
    let mut importing = target.session(None);
    let id = transfer(&archive, &mut importing);
    importing.execute(json!({"operation":"restore","archiveId":id})).unwrap();
    // Rewind the journal to a crash between the two publications: runtime published, workspaces prepared.
    let completed_path = fs::read_dir(target.0.join("data-rescue")).unwrap()
        .map(|e| e.unwrap().path()).filter(|p| p.is_dir() && p.join("completed.json").is_file())
        .next().unwrap();
    let mut journal: Journal = serde_json::from_slice(&fs::read(completed_path.join("completed.json")).unwrap()).unwrap();
    for plan in journal.publications.iter_mut() {
        if plan.target == target.0.join("workspaces") {
            durable_rename(&plan.target, &plan.staged).unwrap();
            durable_rename(&plan.retained, &plan.target).unwrap();
            plan.phase = "originalRetained".into();
            durable_rename(&plan.target, &plan.retained).unwrap();
        }
    }
    fs::write(target.0.join("data-rescue/commit.json"), serde_json::to_vec(&journal).unwrap()).unwrap();
    fs::remove_file(completed_path.join("completed.json")).unwrap();
    let aborted = importing.execute(json!({"operation":"abortRestore"})).unwrap();
    assert_eq!(aborted["aborted"], true);
    assert_eq!(fs::read(target.0.join("runtime/old")).unwrap(), b"original runtime");
    assert_eq!(fs::read(target.0.join("workspaces/old")).unwrap(), b"original workspace");
    assert!(!target.0.join("runtime/new").exists());
    assert!(!target.0.join("workspaces/new").exists());
    assert!(!target.0.join("data-rescue/commit.json").exists());
    drop(importing);
    assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_ok());
}

/// Returns Host-private execution storage from the parked import back into the restored original.
#[test]
fn abort_reclaims_host_private_storage_into_restored_original() {
    let source = Fixture::new();
    source.write("runtime/new", b"imported runtime");
    let exporting_secrets = Arc::new(Secrets::default());
    exporting_secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"imported key".to_vec());
    let mut exporting = source.session(Some(exporting_secrets));
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/old", b"original runtime");
    target.write("runtime/terminal/rootfs/local/record", b"local Host environment");
    target.write("runtime/identities/local/sync/local_device_id", b"node identity");
    let secrets = Arc::new(Secrets::default());
    secrets.fail_writes.store(true, Ordering::SeqCst);
    let mut importing = target.session(Some(secrets.clone()));
    let id = transfer(&archive, &mut importing);
    assert!(importing.execute(json!({"operation":"restore","archiveId":id})).is_err());
    // After publish the private roots live inside the imported tree, not the retained original.
    assert!(target.0.join("runtime/terminal/rootfs/local/record").is_file());
    secrets.fail_writes.store(false, Ordering::SeqCst);
    let aborted = importing.execute(json!({"operation":"abortRestore"})).unwrap();
    assert_eq!(aborted["aborted"], true);
    assert_eq!(fs::read(target.0.join("runtime/old")).unwrap(), b"original runtime");
    assert_eq!(fs::read(target.0.join("runtime/terminal/rootfs/local/record")).unwrap(), b"local Host environment");
    assert_eq!(fs::read(target.0.join("runtime/identities/local/sync/local_device_id")).unwrap(), b"node identity");
    assert!(!target.0.join("runtime/new").exists());
    drop(importing);
    assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_ok());
}

/// An interrupted abort resumes from its persisted reverting checkpoint without double moves.
#[test]
fn interrupted_abort_resumes_from_reverting_checkpoint() {
    let source = Fixture::new();
    source.write("runtime/new", b"imported payload");
    let exporting_secrets = Arc::new(Secrets::default());
    exporting_secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"imported key".to_vec());
    let mut exporting = source.session(Some(exporting_secrets));
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/old", b"original data");
    let secrets = Arc::new(Secrets::default());
    secrets.fail_writes.store(true, Ordering::SeqCst);
    let mut importing = target.session(Some(secrets.clone()));
    let id = transfer(&archive, &mut importing);
    assert!(importing.execute(json!({"operation":"restore","archiveId":id})).is_err());
    secrets.fail_writes.store(false, Ordering::SeqCst);
    // Simulate a crash after the reverting checkpoint but before any rename.
    let journal_path = target.0.join("data-rescue/commit.json");
    let mut journal: Journal = serde_json::from_slice(&fs::read(&journal_path).unwrap()).unwrap();
    for plan in journal.publications.iter_mut() {
        if plan.phase == "published" { plan.phase = "reverting".into(); }
    }
    fs::write(&journal_path, serde_json::to_vec(&journal).unwrap()).unwrap();
    let aborted = importing.execute(json!({"operation":"abortRestore"})).unwrap();
    assert_eq!(aborted["aborted"], true);
    assert_eq!(fs::read(target.0.join("runtime/old")).unwrap(), b"original data");
    assert!(!target.0.join("runtime/new").exists());
    drop(importing);
    assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_ok());
}

/// Re-entering abort after the first secret was already reverted restores remaining secrets without skipping.
#[test]
fn abort_secret_revert_is_resumable_across_all_keys() {
    let source = Fixture::new();
    source.write("runtime/new", b"imported payload");
    let exporting_secrets = Arc::new(Secrets::default());
    exporting_secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"imported key0".to_vec());
    exporting_secrets.values.lock().unwrap().insert(SECRET_KEYS[1].into(), b"imported key1".to_vec());
    let mut exporting = source.session(Some(exporting_secrets));
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/old", b"original data");
    let secrets = Arc::new(Secrets::default());
    secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"previous key0".to_vec());
    secrets.values.lock().unwrap().insert(SECRET_KEYS[1].into(), b"previous key1".to_vec());
    let mut importing = target.session(Some(secrets.clone()));
    let id = transfer(&archive, &mut importing);
    importing.execute(json!({"operation":"restore","archiveId":id})).unwrap();
    // Simulate a crash during abort after reverting the last key while key0 still holds imported data.
    let completed_path = fs::read_dir(target.0.join("data-rescue")).unwrap()
        .map(|e| e.unwrap().path()).filter(|p| p.is_dir() && p.join("completed.json").is_file())
        .next().unwrap();
    let journal_path = target.0.join("data-rescue/commit.json");
    durable_rename(&completed_path.join("completed.json"), &journal_path).unwrap();
    let mut journal: Journal = serde_json::from_slice(&fs::read(&journal_path).unwrap()).unwrap();
    assert_eq!(journal.secret_index, SECRET_KEYS.len());
    assert_eq!(secrets.readSecret(SECRET_KEYS[0]).unwrap().unwrap(), b"imported key0");
    assert_eq!(secrets.readSecret(SECRET_KEYS[1]).unwrap().unwrap(), b"imported key1");
    secrets.values.lock().unwrap().insert(SECRET_KEYS[1].into(), b"previous key1".to_vec());
    journal.secret_index = 1;
    fs::write(&journal_path, serde_json::to_vec(&journal).unwrap()).unwrap();
    let aborted = importing.execute(json!({"operation":"abortRestore"})).unwrap();
    assert_eq!(aborted["aborted"], true);
    assert_eq!(secrets.readSecret(SECRET_KEYS[0]).unwrap().unwrap(), b"previous key0");
    assert_eq!(secrets.readSecret(SECRET_KEYS[1]).unwrap().unwrap(), b"previous key1");
}

/// Abort refuses a journal for a different identity or mismatched root layout before moving data.
#[test]
fn abort_rejects_mismatched_journal_roots_before_touching_data() {
    let source = Fixture::new();
    source.write("runtime/new", b"imported payload");
    let mut exporting = source.session(None);
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/old", b"original data");
    let mut importing = target.session(None);
    let id = transfer(&archive, &mut importing);
    importing.execute(json!({"operation":"restore","archiveId":id})).unwrap();
    // Forge a pending journal pointing at a different workspace root.
    let mut journal = Journal {
        id: uuid::Uuid::new_v4().to_string(),
        runtime_root: target.0.join("runtime"),
        workspace_root: target.0.join("elsewhere"),
        cli_config_root: None,
        managed_roots_only: true,
        identity_id: None,
        publications: Vec::new(),
        secret_envelope: None,
        secret_index: 0,
        verified_files: Vec::new(),
        storage_nodes: Vec::new(),
    };
    fs::write(target.0.join("data-rescue/commit.json"), serde_json::to_vec(&journal).unwrap()).unwrap();
    assert!(importing.execute(json!({"operation":"abortRestore"})).is_err());
    assert!(target.0.join("data-rescue/commit.json").exists());
}

/// A missing retained original produces an exact manual-recovery list and keeps the journal.
#[test]
fn abort_with_missing_retained_reports_manual_recovery_and_keeps_journal() {
    let source = Fixture::new();
    source.write("runtime/new", b"imported payload");
    let exporting_secrets = Arc::new(Secrets::default());
    exporting_secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"imported key".to_vec());
    let mut exporting = source.session(Some(exporting_secrets));
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/old", b"original data");
    let secrets = Arc::new(Secrets::default());
    secrets.fail_writes.store(true, Ordering::SeqCst);
    let mut importing = target.session(Some(secrets.clone()));
    let id = transfer(&archive, &mut importing);
    assert!(importing.execute(json!({"operation":"restore","archiveId":id})).is_err());
    secrets.fail_writes.store(false, Ordering::SeqCst);
    let journal: Journal = serde_json::from_slice(&fs::read(target.0.join("data-rescue/commit.json")).unwrap()).unwrap();
    let runtime_plan = journal.publications.iter().find(|p| p.target == target.0.join("runtime")).unwrap();
    fs::remove_dir_all(&runtime_plan.retained).unwrap();
    let error = importing.execute(json!({"operation":"abortRestore"})).unwrap_err();
    assert!(error.starts_with("Abort finished with unrecoverable originals"), "{error}");
    assert!(error.contains("runtime"), "{error}");
    assert!(target.0.join("data-rescue/commit.json").is_file(), "journal must stay for manual recovery");
    // Retry reports the same missing original instead of silently completing.
    let retry = importing.execute(json!({"operation":"abortRestore"})).unwrap_err();
    assert!(retry.starts_with("Abort finished with unrecoverable originals"), "{retry}");
}

/// Creates the directory aliases used by Unix application containers.
#[cfg(unix)]
fn directory_alias(target: &Path, alias: &Path) {
    std::os::unix::fs::symlink(target, alias).unwrap();
}

/// Creates a Windows directory junction without requiring symbolic-link privileges.
#[cfg(windows)]
fn directory_alias(target: &Path, alias: &Path) {
    let output = std::process::Command::new("cmd")
        .args(["/C", "mklink", "/J"])
        .arg(alias)
        .arg(target)
        .output()
        .unwrap();
    assert!(output.status.success(), "Cannot create test junction: {}", String::from_utf8_lossy(&output.stderr));
}

/// Resolves fresh-install destinations without creating them and rejects invalid directory roots.
#[test]
fn physical_roots_preserve_missing_directories() {
    let fixture = Fixture::new();
    assert_eq!(absolute_root(&fixture.0).unwrap(), fixture.0);
    for relative in ["runtime", "not-created/identities/default/runtime"] {
        let root = fixture.0.join(relative);
        assert_eq!(absolute_root(&root).unwrap(), root);
        assert!(!root.exists());
    }
    assert!(absolute_root(Path::new("relative/runtime")).is_err());
    let mut traversal = fixture.0.as_os_str().to_os_string();
    traversal.push(format!("{separator}..{separator}escape", separator = std::path::MAIN_SEPARATOR));
    assert!(absolute_root(Path::new(&traversal)).is_err());
    fixture.write("regular-file", b"not a directory");
    assert!(absolute_root(&fixture.0.join("regular-file")).is_err());
    assert!(absolute_root(&fixture.0.join("regular-file/runtime")).is_err());
}

/// Shares one storage lock across ancestor aliases before the runtime directory exists.
#[test]
fn ancestor_aliases_share_runtime_and_maintenance_leases() {
    let fixture = Fixture::new();
    let physical = fixture.0.join("physical");
    let application = physical.join("app/files");
    fs::create_dir_all(&application).unwrap();
    let alias = fixture.0.join("user-0");
    directory_alias(&physical, &alias);
    let aliased_runtime = alias.join("app/files/runtime");
    let runtime = application.join("runtime");
    assert!(!runtime.exists());
    assert_eq!(absolute_root(&aliased_runtime).unwrap(), runtime);
    let normal = StorageLease::acquire(&aliased_runtime, false).unwrap();
    assert!(StorageLease::acquire(&runtime, true).is_err());
    drop(normal);
    let mut session = NativeRescueSession::open(aliased_runtime.clone(), None).unwrap();
    assert_eq!(session.default_runtime, runtime);
    let described = session.execute(json!({
        "operation": "configure",
        "roots": RescueRoots {
            runtime_root: aliased_runtime.clone(),
            workspace_root: alias.join("app/files/workspaces"),
            cli_config_root: None,
        },
    })).unwrap();
    assert_eq!(described["applicationRoot"], json!(application));
    assert_eq!(described["roots"]["runtime"], json!(runtime));
    assert!(StorageLease::acquire(&aliased_runtime, false).is_err());
    assert!(StorageLease::acquire(&runtime, false).is_err());
    drop(session);
    assert!(StorageLease::acquire(&runtime, false).is_ok());
    fs::create_dir_all(&runtime).unwrap();
    assert_eq!(absolute_root(&aliased_runtime).unwrap(), runtime);
}

/// Maps ancestor aliases and nested roots into one physical publication tree.
#[test]
fn ancestor_aliases_share_overlapping_publication_roots() {
    let fixture = Fixture::new();
    let physical = fixture.0.join("physical");
    fs::create_dir_all(&physical).unwrap();
    let alias = fixture.0.join("alias");
    directory_alias(&physical, &alias);
    let roots = RescueRoots {
        runtime_root: physical.join("runtime"),
        workspace_root: alias.join("runtime/nested"),
        cli_config_root: None,
    };
    let host = NativeRescueHost::new(&fixture.0.join("application/runtime"), roots, None).unwrap();
    assert_eq!(host.roots["runtime"], physical.join("runtime"));
    assert_eq!(host.roots["workspaces"], physical.join("runtime/nested"));
    let id = uuid::Uuid::new_v4().to_string();
    assert_eq!(host.staged_path(&id, "runtime/nested/file").unwrap(), host.staged_path(&id, "workspaces/file").unwrap());
    assert_eq!(host.publication_roots.len(), 3);
}

/// Rejects root links and linked descendants even when ancestor aliases are accepted.
#[test]
fn root_links_and_descendant_links_are_rejected() {
    let fixture = Fixture::new();
    let external = fixture.0.join("external");
    fs::create_dir_all(&external).unwrap();
    let linked_root = fixture.0.join("linked-root");
    directory_alias(&external, &linked_root);
    let error = absolute_root(&linked_root).unwrap_err();
    assert!(error.starts_with("Filesystem links are not accepted at the rescue boundary:"));
    let runtime = fixture.0.join("runtime");
    fs::create_dir_all(&runtime).unwrap();
    directory_alias(&external, &runtime.join("linked-directory"));
    assert!(checked_descendant(&runtime, "linked-directory/secret").is_err());
    assert!(collect_files(&runtime, "runtime", &mut Vec::new(), &mut Vec::new(), &NativeRescueHost::new(&fixture.0.join("runtime"), fixture.roots(), None).unwrap()).is_err());
}

/// Reports dangling ancestor aliases without treating their targets as new data directories.
#[test]
fn dangling_ancestor_aliases_are_rejected() {
    let fixture = Fixture::new();
    let missing = fixture.0.join("missing-target");
    let alias = fixture.0.join("dangling-alias");
    directory_alias(&missing, &alias);
    assert!(absolute_root(&alias.join("runtime")).is_err());
    assert!(!missing.exists());
}

/// Restores shared and nested layouts without duplicate writes or overlapping directory moves.
#[test]
fn overlapping_roots_roundtrip_and_remain_portable() {
    for (runtime, workspaces) in [
        ("runtime", "runtime"),
        ("runtime", "runtime/workspaces"),
        ("workspaces/runtime", "workspaces"),
        ("storage/runtime", "storage/workspaces"),
        ("client", "client/workspaces"),
        ("runtime", "secure"),
    ] {
        let source = Fixture::new();
        source.write(&format!("{runtime}/identities/a/data"), &vec![31; 140_000]);
        source.write(&format!("{workspaces}/identities/a/project/file"), b"workspace payload");
        source.write("storage/extra", b"extra application data");
        let source_roots = source.layout(runtime, workspaces);
        source.write("client/link/local_runtime_storage.json", &serde_json::to_vec(&json!({
            "confirmed": true, "runtimeRoot": source_roots.runtime_root,
            "workspaceRoot": source_roots.workspace_root, "identities": [],
        })).unwrap());
        let mut exporting = NativeRescueSession::open(source.0.join("runtime"), None).unwrap();
        exporting.execute(json!({"operation": "configureAutomatic"})).unwrap();
        let archive = exporting.execute(json!({"operation": "export"})).unwrap();
        for (target_runtime, target_workspaces) in [(runtime, workspaces), ("runtime", "workspaces")] {
            let target = Fixture::new();
            target.write("storage/extra", b"local sibling");
            target.write(&format!("{target_runtime}/original"), b"original data");
            let roots = target.layout(target_runtime, target_workspaces);
            let mut importing = target.session_for(roots.clone(), None);
            let id = transfer(&archive, &mut importing);
            let restored = importing.execute(json!({"operation": "restore", "archiveId": id})).unwrap();
            assert_eq!(restored["restored"], true);
            assert_eq!(fs::read(roots.runtime_root.join("identities/a/data")).unwrap(), vec![31; 140_000]);
            assert_eq!(fs::read(roots.workspace_root.join("identities/a/project/file")).unwrap(), b"workspace payload");
            assert_eq!(fs::read(target.0.join("storage/extra")).unwrap(), b"local sibling");
            assert!(!roots.runtime_root.join("original").exists());
            let retained: Vec<_> = restored["retainedData"].as_array().unwrap().iter()
                .map(|path| PathBuf::from(path.as_str().unwrap())).collect();
            assert!(retained.iter().any(|root| {
                root.join("original").is_file() || root.join("runtime/original").is_file()
            }));
            let bootstrap: Value = serde_json::from_slice(&fs::read(target.0.join("client/link/local_runtime_storage.json")).unwrap()).unwrap();
            assert_eq!(bootstrap["runtimeRoot"], json!(roots.runtime_root));
            assert_eq!(bootstrap["workspaceRoot"], json!(roots.workspace_root));
            let completed: Journal = serde_json::from_slice(&fs::read(restored["retainedCatalog"].as_str().unwrap()).unwrap()).unwrap();
            for (index, plan) in completed.publications.iter().enumerate() {
                for other in completed.publications.iter().skip(index + 1) {
                    assert!(!plan.target.starts_with(&other.target) && !other.target.starts_with(&plan.target));
                }
            }
        }
    }
}

/// Rejects incompatible payload aliases before staging or changing the original data.
#[test]
fn shared_restore_destinations_reject_conflicting_payloads() {
    let source = Fixture::new();
    source.write("runtime/same", b"runtime content");
    source.write("workspaces/same", b"different workspace content");
    let mut exporting = source.session(None);
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    target.write("runtime/original", b"original data");
    let mut importing = target.session_for(target.layout("runtime", "runtime"), None);
    let id = transfer(&archive, &mut importing);
    let error = importing.execute(json!({"operation": "restore", "archiveId": id})).unwrap_err();
    assert!(error.starts_with("Conflicting archive entries share a destination:"), "{error}");
    assert_eq!(fs::read(target.0.join("runtime/original")).unwrap(), b"original data");
    assert!(!target.0.join("runtime/same").exists());
    assert!(!target.0.join("data-rescue/commit.json").exists());
}

/// Publishes external CLI profile roots once when they contain runtime and workspace storage.
#[test]
fn external_cli_profile_roots_share_one_publication_tree() {
    let source = Fixture::new();
    let source_storage = Fixture::new();
    source_storage.write("profile/runtime/data", &vec![41; 140_000]);
    source_storage.write("profile/runtime/workspaces/project/file", b"workspace payload");
    source_storage.write("profile/storage.json", br#"{"runtimeRoot":"old","workspaceRoot":"old","identities":[]}"#);
    let source_roots = RescueRoots {
        runtime_root: source_storage.0.join("profile/runtime"),
        workspace_root: source_storage.0.join("profile/runtime/workspaces"),
        cli_config_root: Some(source_storage.0.join("profile")),
    };
    let mut exporting = source.session_for(source_roots, None);
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    let target_storage = Fixture::new();
    target_storage.write("profile/original", b"original profile");
    let target_roots = RescueRoots {
        runtime_root: target_storage.0.join("profile/runtime"),
        workspace_root: target_storage.0.join("profile/runtime/workspaces"),
        cli_config_root: Some(target_storage.0.join("profile")),
    };
    let mut importing = target.session_for(target_roots.clone(), None);
    let id = transfer(&archive, &mut importing);
    let restored = importing.execute(json!({"operation": "restore", "archiveId": id})).unwrap();
    assert_eq!(fs::read(target_roots.runtime_root.join("data")).unwrap(), vec![41; 140_000]);
    assert_eq!(fs::read(target_roots.workspace_root.join("project/file")).unwrap(), b"workspace payload");
    let profile = target_storage.0.join("profile");
    let config: Value = serde_json::from_slice(&fs::read(profile.join("storage.json")).unwrap()).unwrap();
    assert_eq!(config["runtimeRoot"], json!(target_roots.runtime_root));
    assert_eq!(config["workspaceRoot"], json!(target_roots.workspace_root));
    let completed: Journal = serde_json::from_slice(&fs::read(restored["retainedCatalog"].as_str().unwrap()).unwrap()).unwrap();
    let external: Vec<_> = completed.publications.iter().filter(|plan| plan.target.starts_with(&target_storage.0)).collect();
    assert_eq!(external.len(), 1);
    assert_eq!(external[0].target, profile);
    assert_eq!(fs::read(external[0].retained.join("original")).unwrap(), b"original profile");
}

/// Resumes shared publication trees from recorded roots while retaining their displaced originals.
#[test]
fn overlapping_roots_resume_interrupted_publication() {
    let source = Fixture::new();
    source.write("runtime/new", b"runtime payload");
    source.write("workspaces/project/file", b"workspace payload");
    let exporting_secrets = Arc::new(Secrets::default());
    exporting_secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), b"imported key".to_vec());
    let mut exporting = source.session(Some(exporting_secrets));
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    for (runtime, workspaces) in [
        ("runtime", "runtime"),
        ("runtime", "runtime/workspaces"),
        ("storage/runtime", "storage/workspaces"),
        ("client", "client/workspaces"),
    ] {
        let target = Fixture::new();
        target.write(&format!("{runtime}/original"), b"original payload");
        target.write(&format!("{runtime}/terminal/rootfs/local/sdcard/record"), b"local Host environment");
        target.write(&format!("{runtime}/identities/local/config/preferences/terminal_profiles.json"), b"local Host profiles");
        let roots = target.layout(runtime, workspaces);
        let secrets = Arc::new(Secrets::default());
        secrets.fail_writes.store(true, Ordering::SeqCst);
        {
            let mut importing = target.session_for(roots.clone(), Some(secrets.clone()));
            let id = transfer(&archive, &mut importing);
            let error = importing.execute(json!({"operation": "restore", "archiveId": id})).unwrap_err();
            assert!(error.starts_with("injected secret write interruption"), "{error}");
        }
        assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_err());
        secrets.fail_writes.store(false, Ordering::SeqCst);
        let mut importing = NativeRescueSession::open(target.0.join("runtime"), Some(secrets.clone())).unwrap();
        let configured = importing.execute(json!({"operation": "configureAutomatic"})).unwrap();
        assert_eq!(configured["roots"]["runtime"], json!(roots.runtime_root));
        assert_eq!(configured["roots"]["workspaces"], json!(roots.workspace_root));
        let restored = importing.execute(json!({"operation": "resumeRestore"})).unwrap();
        assert_eq!(fs::read(roots.runtime_root.join("new")).unwrap(), b"runtime payload");
        assert_eq!(fs::read(roots.runtime_root.join("terminal/rootfs/local/sdcard/record")).unwrap(), b"local Host environment");
        assert_eq!(fs::read(roots.runtime_root.join("identities/local/config/preferences/terminal_profiles.json")).unwrap(), b"local Host profiles");
        assert_eq!(fs::read(roots.workspace_root.join("project/file")).unwrap(), b"workspace payload");
        assert!(restored["retainedData"].as_array().unwrap().iter().any(|path| {
            let retained = PathBuf::from(path.as_str().unwrap());
            retained.join("original").is_file() || retained.join("runtime/original").is_file()
        }));
        assert_eq!(secrets.readSecret(SECRET_KEYS[0]).unwrap().unwrap(), b"imported key");
        drop(importing);
        assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_ok());
    }
}

/// Allows vetted platform prefixes to be links while keeping rescue behavior intact.
#[test]
#[cfg(unix)]
fn platform_symlinked_ancestors_keep_startup_and_maintenance_available() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new();
    let application = fixture.0.join("application");
    fs::create_dir_all(application.join("runtime")).unwrap();
    fs::create_dir_all(application.join("workspaces")).unwrap();
    let alias = fixture.0.join("alias");
    symlink(&application, &alias).unwrap();
    if let Err(error) = StorageLease::acquire(&alias.join("runtime"), false) {
        panic!("a symlinked platform prefix must not block startup: {error}");
    }
    let mut session = NativeRescueSession::open(alias.join("runtime"), None).unwrap();
    session.execute(json!({"operation":"configure","roots":{
        "runtimeRoot": alias.join("runtime"),
        "workspaceRoot": alias.join("workspaces")
    }})).unwrap();
    let archive = session.execute(json!({"operation":"export"})).unwrap();
    assert!(Path::new(archive["fileReference"].as_str().unwrap()).is_file());
}

/// Continues to reject a redirected root and link components inside an accepted root.
#[test]
#[cfg(unix)]
fn direct_links_are_still_rejected_at_the_rescue_boundary() {
    use std::os::unix::fs::symlink;
    let fixture = Fixture::new();
    fixture.write("runtime/file", b"payload");
    let linked_root = fixture.0.join("linked-runtime");
    symlink(fixture.0.join("runtime"), &linked_root).unwrap();
    let mut linked = NativeRescueSession::open(fixture.0.join("runtime"), None).unwrap();
    let error = linked.execute(json!({"operation":"configure","roots":{
        "runtimeRoot": linked_root.clone(),
        "workspaceRoot": fixture.0.join("workspaces")
    }})).unwrap_err();
    assert!(error.starts_with("Filesystem links are not accepted at the rescue boundary:"), "{error}");
    drop(linked);
    match NativeRescueSession::open(linked_root.clone(), None) {
        Ok(_) => panic!("a redirected default runtime root must be rejected"),
        Err(error) => assert!(error.starts_with("Filesystem links are not accepted at the rescue boundary:"), "{error}"),
    }

    let mut session = NativeRescueSession::open(fixture.0.join("runtime"), None).unwrap();
    symlink(&fixture.0, fixture.0.join("runtime/escape")).unwrap();
    let error = session.execute(json!({"operation":"configure","roots":fixture.roots()})).unwrap_err();
    assert!(error.starts_with("Filesystem links require an explicit archival policy:"), "{error}");
}

/// Exports all identity preferences as plaintext and restores them without a backup password.
#[test]
fn rescue_exports_portable_preferences_without_mutating_sources() {
    use operit_store::PreferencesEncryption::PreferencesEncryption;
    for workspaces in ["workspaces", "runtime"] {
        let source = Fixture::new();
        let key = serde_json::to_vec(&json!({
            "format": "operit.preferences.encryption.key", "version": 1,
            "algorithm": "XChaCha20Poly1305", "keyId": "portable-test-key",
            "key": base64::engine::general_purpose::STANDARD_NO_PAD.encode([7u8; 32]),
        })).unwrap();
        let cipher = PreferencesEncryption::decodeKeyBytes(&key).unwrap();
        let storage_path = "runtime/config/preferences/model_configs.preferences.json";
        let plaintext = br#"{"api_key":"user-owned-token","models":[]}"#;
        let encrypted = cipher.encrypt(storage_path, plaintext).unwrap();
        for identity in ["a", "b"] {
            source.write(&format!("runtime/identities/{identity}/config/preferences/model_configs.preferences.json"), &encrypted);
        }
        let secrets = Arc::new(Secrets::default());
        secrets.values.lock().unwrap().insert(SECRET_KEYS[0].into(), key);
        let mut exporting = source.session_for(source.layout("runtime", workspaces), Some(secrets));
        let archive = exporting.execute(json!({"operation": "export"})).unwrap();
        let target = Fixture::new();
        let mut importing = target.session_for(target.layout("runtime", workspaces), Some(Arc::new(Secrets::default())));
        let id = transfer(&archive, &mut importing);
        let manifest = importing.execute(json!({"operation": "inspect", "archiveId": id})).unwrap();
        for identity in ["a", "b"] {
            let path = format!("runtime/identities/{identity}/config/preferences/model_configs.preferences.json");
            let record = manifest["files"].as_array().unwrap().iter().find(|file| file["path"] == path).unwrap();
            assert_eq!(record["byteLength"], plaintext.len());
            assert_eq!(record["sha256"], format!("{:x}", Sha256::digest(plaintext)));
            assert_eq!(fs::read(source.0.join(&path)).unwrap(), encrypted);
        }
        importing.execute(json!({"operation": "restore", "archiveId": id})).unwrap();
        for identity in ["a", "b"] {
            assert_eq!(fs::read(target.0.join(format!("runtime/identities/{identity}/config/preferences/model_configs.preferences.json"))).unwrap(), plaintext);
        }
    }
}

/// Reports the affected preference path when the original encryption key is unavailable.
#[test]
fn rescue_rejects_missing_preference_keys_explicitly() {
    use operit_store::PreferencesEncryption::PreferencesEncryption;
    let source = Fixture::new();
    let key = serde_json::to_vec(&json!({
        "format": "operit.preferences.encryption.key", "version": 1,
        "algorithm": "XChaCha20Poly1305", "keyId": "missing-test-key",
        "key": base64::engine::general_purpose::STANDARD_NO_PAD.encode([8u8; 32]),
    })).unwrap();
    let path = "runtime/config/preferences/model_configs.preferences.json";
    let bytes = PreferencesEncryption::decodeKeyBytes(&key).unwrap().encrypt(path, b"{}").unwrap();
    source.write(path, &bytes);
    let mut session = source.session(Some(Arc::new(Secrets::default())));
    let error = session.execute(json!({"operation": "export"})).unwrap_err();
    assert!(error.contains(path), "{error}");
    assert!(error.ends_with("Preferences encryption key is missing from the Host secret store"), "{error}");
    assert_eq!(fs::read(source.0.join(path)).unwrap(), bytes);
}

/// Uses recorded complete roots without parsing unrelated damaged application state.
#[test]
fn automatic_configuration_uses_recorded_custom_locations() {
    let fixture = Fixture::new();
    fixture.write("selected-runtime/identities/a/data", b"selected runtime");
    fixture.write("selected-workspaces/identities/a/file", b"selected workspace");
    fixture.write("runtime/unselected", b"not selected");
    let config = json!({
        "confirmed": true,
        "runtimeRoot": fixture.0.join("selected-runtime"),
        "workspaceRoot": fixture.0.join("selected-workspaces"),
        "identities": "damaged identity configuration",
    });
    fixture.write("client/link/local_runtime_storage.json", &serde_json::to_vec(&config).unwrap());
    let mut session = NativeRescueSession::open(fixture.0.join("runtime"), None).unwrap();
    let description = session.execute(json!({"operation": "configureAutomatic"})).unwrap();
    assert_eq!(description["roots"]["runtime"], config["runtimeRoot"]);
    assert_eq!(description["roots"]["workspaces"], config["workspaceRoot"]);
    let archive = session.execute(json!({"operation": "export"})).unwrap();
    let manifest = session.execute(json!({"operation": "inspect", "archiveId": archive["archiveId"]})).unwrap();
    assert!(manifest["files"].as_array().unwrap().iter().any(|file| file["path"] == "runtime/identities/a/data"));
    assert!(manifest["files"].as_array().unwrap().iter().any(|file| file["path"] == "workspaces/identities/a/file"));
}

/// Keeps a failed inventory from committing a partially configured service or masking its error.
#[test]
fn failed_configuration_preserves_the_error_and_allows_retry() {
    let fixture = Fixture::new();
    fixture.write("runtime/data", b"preserve this payload");
    let external = fixture.0.join("external");
    fs::create_dir_all(&external).unwrap();
    let linked = fixture.0.join("runtime/linked-directory");
    directory_alias(&external, &linked);
    let mut session = NativeRescueSession::open(fixture.0.join("runtime"), None).unwrap();
    let request = json!({"operation": "configure", "roots": fixture.roots()});
    let error = session.execute(request.clone()).unwrap_err();
    assert!(error.starts_with("Filesystem links require an explicit archival policy:"), "{error}");
    assert!(session.service.is_none());
    assert_eq!(session.execute(request.clone()).unwrap_err(), error);
    fs::create_dir_all(fixture.0.join("data-rescue")).unwrap();
    fs::rename(&linked, fixture.0.join("data-rescue/linked-directory")).unwrap();
    let description = session.execute(request).unwrap();
    assert_eq!(description["roots"]["runtime"], json!(fixture.0.join("runtime")));
    assert!(session.service.is_some());
    assert_eq!(fs::read(fixture.0.join("runtime/data")).unwrap(), b"preserve this payload");
}

/// Reports missing location records without assigning the platform's standard directories.
#[test]
fn automatic_configuration_rejects_missing_location_records() {
    let fixture = Fixture::new();
    fixture.write("runtime/data", b"must not select without a location record");
    let mut session = NativeRescueSession::open(fixture.0.join("runtime"), None).unwrap();
    let error = session.execute(json!({"operation": "configureAutomatic"})).unwrap_err();
    assert_eq!(error, "找不到应用的数据位置记录，无法自动定位数据。");
    assert!(session.service.is_none());
}

/// Keeps damaged location records intact and leaves the export service unconfigured.
#[test]
fn automatic_configuration_rejects_damaged_location_records() {
    let fixture = Fixture::new();
    let damaged = b"{damaged location record";
    fixture.write("client/link/local_runtime_storage.json", damaged);
    let mut session = NativeRescueSession::open(fixture.0.join("runtime"), None).unwrap();
    let error = session.execute(json!({"operation": "configureAutomatic"})).unwrap_err();
    assert!(error.starts_with("应用的数据位置记录损坏，无法自动定位数据："), "{error}");
    assert!(session.service.is_none());
    assert_eq!(fs::read(fixture.0.join("client/link/local_runtime_storage.json")).unwrap(), damaged);
}

/// Refuses unconfirmed storage settings rather than activating them implicitly.
#[test]
fn automatic_configuration_rejects_unconfirmed_location_records() {
    let fixture = Fixture::new();
    fixture.write("client/link/local_runtime_storage.json", &serde_json::to_vec(&json!({
        "confirmed": false, "runtimeRoot": fixture.0.join("runtime"),
        "workspaceRoot": fixture.0.join("workspaces"),
    })).unwrap());
    let mut session = NativeRescueSession::open(fixture.0.join("runtime"), None).unwrap();
    let error = session.execute(json!({"operation": "configureAutomatic"})).unwrap_err();
    assert_eq!(error, "应用尚未完成数据位置设置，无法自动定位数据。");
    assert!(session.service.is_none());
}

/// Captures shared-engine counters while exercising the production native storage Host.
struct RecordingHost { inner: NativeRescueHost, events: Mutex<Vec<RescueProgress>>, deny_export: bool }
impl RescueHost for RecordingHost {
    /// Retains a measured event for assertions without changing storage work.
    fn report_progress(&self, progress: RescueProgress) { self.events.lock().unwrap().push(progress); }
    /// Exposes the production native archive layout.
    fn layout(&self) -> &str { self.inner.layout() }
    /// Reads the production native metadata.
    fn describe(&self) -> Result<Value, String> { self.inner.describe() }
    /// Delegates export source classification to the native storage boundary.
    fn read_export_file(&self, path: &str, offset: u64, length: usize) -> Result<Vec<u8>, operit_data_rescue::archive::ArchiveReadError> {
        if self.deny_export && path == "runtime/denied.bin" && offset >= operit_data_rescue::CHUNK_BYTES as u64 {
            return Err(operit_data_rescue::archive::ArchiveReadError::Skip("permission denied".into()));
        }
        self.inner.read_export_file(path, offset, length)
    }
    /// Keeps native node declarations aligned with successfully copied payloads.
    fn export_metadata(&self, files: &[RescueFile]) -> Result<Value, String> { self.inner.export_metadata(files) }
    /// Enumerates the fixture through the production Host.
    fn list_files(&self) -> Result<Vec<RescueFile>, String> { self.inner.list_files() }
    /// Reads real bounded source ranges.
    fn read_file(&self, path: &str, offset: u64, length: usize) -> Result<Vec<u8>, String> { assert!(length <= operit_data_rescue::CHUNK_BYTES); self.inner.read_file(path, offset, length) }
    /// Converts preferences through the production key contract.
    fn export_preferences(&self, path: &str) -> Result<Option<Vec<u8>>, String> { self.inner.export_preferences(path) }
    /// Prepares a real isolated publication tree.
    fn begin_restore(&self, id: &str, manifest: &RescueManifest) -> Result<(), String> { self.inner.begin_restore(id, manifest) }
    /// Appends one measured restore chunk to real storage.
    fn write_restore(&self, id: &str, path: &str, chunk: &[u8]) -> Result<(), String> { self.inner.write_restore(id, path, chunk) }
    /// Flushes a real staged file.
    fn finish_restore_file(&self, id: &str, path: &str) -> Result<(), String> { self.inner.finish_restore_file(id, path) }
    /// Publishes the complete production journal.
    fn commit_restore(&self, id: &str, manifest: &RescueManifest) -> Result<Value, String> { self.inner.commit_restore(id, manifest) }
    /// Resumes a persisted production journal.
    fn resume_restore(&self) -> Result<Value, String> { self.inner.resume_restore() }
    /// Removes only fixture-owned uncommitted staging.
    fn discard_restore(&self, id: &str) -> Result<(), String> { self.inner.discard_restore(id) }
}

/// Requires exact chunk-based progress for packing, inspection, and extraction, including empty files.
#[test]
fn rescue_progress_tracks_real_payloads_through_export_and_restore() {
    let fixture = Fixture::new();
    fixture.write("runtime/data.bin", &vec![47u8; 196_625]);
    fixture.write("runtime/empty", &[]);
    let host = Arc::new(RecordingHost {
        inner: NativeRescueHost::new(&fixture.0.join("runtime"), fixture.roots(), None).unwrap(),
        events: Mutex::new(Vec::new()),
        deny_export: false,
    });
    let service = DataRescue { host: host.clone(), archives: Arc::new(NativeArchiveStagingHost::new(fixture.0.join("data-rescue/staging"))) };
    let archive = service.export().unwrap();
    let id = archive["archiveId"].as_str().unwrap();
    let manifest = service.inspect(id).unwrap();
    service.restore(id).unwrap();
    for phase in ["export", "verifyArchive", "restore"] {
        let events = host.events.lock().unwrap();
        let counters: Vec<_> = events.iter().filter(|event| event.phase == phase).collect();
        assert!(!counters.is_empty(), "missing {phase}");
        assert_eq!(counters[0].completed, 0);
        assert_eq!(counters.last().unwrap().completed, payload_bytes(&manifest.files).unwrap());
        for counter in &counters {
            assert_eq!(counter.total, if phase == "export" { None } else { Some(payload_bytes(&manifest.files).unwrap()) });
            assert_eq!(counter.unit, "bytes");
            if let Some(total) = counter.total { assert!(counter.completed <= total); }
        }
        // A new archive verification pass begins at zero before restore; each pass is measured separately.
        for pair in counters.windows(2).filter(|pair| pair[1].completed != 0) {
            assert!(pair[1].completed >= pair[0].completed);
            assert!(pair[1].completed - pair[0].completed <= operit_data_rescue::CHUNK_BYTES as u64);
        }
    }
    let publication = host.inner.progress.lock().unwrap().clone().unwrap();
    assert_eq!(publication.phase, "publish");
    assert_eq!(Some(publication.completed), publication.total);
}

/// A file losing access mid-copy cannot abort rescue or leave unmatched native node declarations.
#[test]
fn rescue_skips_inaccessible_payload_and_restores_readable_siblings() {
    let fixture = Fixture::new();
    fixture.write("runtime/denied.bin", &vec![42; operit_data_rescue::CHUNK_BYTES * 2]);
    fixture.write("runtime/readable.bin", b"preserved");
    let host = Arc::new(RecordingHost {
        inner: NativeRescueHost::new(&fixture.0.join("runtime"), fixture.roots(), None).unwrap(),
        events: Mutex::new(Vec::new()), deny_export: true,
    });
    let service = DataRescue { host: host.clone(), archives: Arc::new(NativeArchiveStagingHost::new(fixture.0.join("data-rescue/staging"))) };
    let archive = service.export().unwrap();
    let id = archive["archiveId"].as_str().unwrap();
    let manifest = service.inspect(id).unwrap();
    assert!(manifest.files.iter().any(|file| file.path == "runtime/readable.bin"));
    assert!(!manifest.files.iter().any(|file| file.path == "runtime/denied.bin"));
    assert!(manifest.metadata["skippedFiles"].as_array().unwrap().iter().any(|entry| entry["path"] == "runtime/denied.bin"));
    service.restore(id).unwrap();
    assert_eq!(fs::read(fixture.0.join("runtime/readable.bin")).unwrap(), b"preserved");
}

/// Copies an exported archive through the Host and reports the actual destination byte count.
#[test]
fn rescue_save_progress_matches_written_archive() {
    let fixture = Fixture::new();
    fixture.write("runtime/data.bin", &vec![9u8; 131_081]);
    let mut session = fixture.session(None);
    let archive = session.execute(json!({"operation": "export"})).unwrap();
    let destination = fixture.0.join("saved-backup.zip");
    session.execute(json!({"operation": "saveArchive", "archiveId": archive["archiveId"], "destination": destination})).unwrap();
    assert_eq!(fs::read(&destination).unwrap(), fs::read(archive["fileReference"].as_str().unwrap()).unwrap());
    let progress = session.progress().lock().unwrap().clone().unwrap();
    assert_eq!(progress.phase, "save");
    assert_eq!(Some(progress.completed), progress.total);
    assert_eq!(progress.completed, fs::metadata(destination).unwrap().len());
}

/// Rejects saving onto the staged archive before opening or truncating any output file.
#[test]
fn rescue_save_rejects_the_staged_archive_destination() {
    let fixture = Fixture::new();
    fixture.write("runtime/data", b"original payload");
    let mut session = fixture.session(None);
    let archive = session.execute(json!({"operation": "export"})).unwrap();
    let destination = PathBuf::from(archive["fileReference"].as_str().unwrap());
    let original = fs::read(&destination).unwrap();
    let error = session.execute(json!({
        "operation": "saveArchive", "archiveId": archive["archiveId"], "destination": destination,
    })).unwrap_err();
    assert_eq!(error, "Save destination is the staged archive");
    assert_eq!(fs::read(&destination).unwrap(), original);
}

/// Uses independent file-backed keys for the base runtime and each isolated identity.
#[test]
fn profile_file_keys_export_and_restore_every_identity_without_changing_sources() {
    use operit_store::PreferencesEncryption::PreferencesEncryption;
    let source = Fixture::new();
    let storage_path = "runtime/config/preferences/model_configs.preferences.json";
    let mut originals = Vec::new();
    for (index, profile) in ["runtime", "runtime/identities/a", "runtime/identities/b"].iter().enumerate() {
        let key = serde_json::to_vec(&json!({
            "format": "operit.preferences.encryption.key", "version": 1,
            "algorithm": "XChaCha20Poly1305", "keyId": format!("profile-{index}"),
            "key": base64::engine::general_purpose::STANDARD_NO_PAD.encode([index as u8 + 1; 32]),
        })).unwrap();
        let plaintext = serde_json::to_vec(&json!({"api_key": format!("profile-token-{index}")})).unwrap();
        let encrypted = PreferencesEncryption::decodeKeyBytes(&key).unwrap().encrypt(storage_path, &plaintext).unwrap();
        let path = format!("{profile}/config/preferences/model_configs.preferences.json");
        source.write(&path, &encrypted);
        source.write(&format!("{profile}/secrets/{}", SECRET_KEYS[0]), &key);
        originals.push((path, plaintext, encrypted));
    }
    let mut exporting = NativeRescueSession::open_file_secrets(source.0.join("runtime")).unwrap();
    exporting.execute(json!({"operation": "configure", "roots": source.roots()})).unwrap();
    let archive = exporting.execute(json!({"operation": "export"})).unwrap();
    let target = Fixture::new();
    let mut importing = NativeRescueSession::open_file_secrets(target.0.join("runtime")).unwrap();
    importing.execute(json!({"operation": "configure", "roots": target.roots()})).unwrap();
    let id = transfer(&archive, &mut importing);
    importing.execute(json!({"operation": "restore", "archiveId": id})).unwrap();
    for (path, plaintext, encrypted) in originals {
        assert_eq!(fs::read(source.0.join(&path)).unwrap(), encrypted);
        assert_eq!(fs::read(target.0.join(path)).unwrap(), plaintext);
    }
    for profile in ["runtime", "runtime/identities/a", "runtime/identities/b"] {
        let path = format!("{profile}/secrets/{}", SECRET_KEYS[0]);
        assert_eq!(fs::read(target.0.join(&path)).unwrap(), fs::read(source.0.join(path)).unwrap());
    }
}

/// Reports a missing profile-file key even when an obsolete secure-storage key still exists.
#[test]
fn profile_file_key_contract_rejects_missing_keys_without_reading_legacy_storage() {
    use operit_store::PreferencesEncryption::PreferencesEncryption;
    let source = Fixture::new();
    let key = serde_json::to_vec(&json!({
        "format": "operit.preferences.encryption.key", "version": 1,
        "algorithm": "XChaCha20Poly1305", "keyId": "obsolete-key",
        "key": base64::engine::general_purpose::STANDARD_NO_PAD.encode([7u8; 32]),
    })).unwrap();
    let storage_path = "runtime/config/preferences/model_configs.preferences.json";
    let encrypted = PreferencesEncryption::decodeKeyBytes(&key).unwrap().encrypt(storage_path, b"{}").unwrap();
    source.write("runtime/config/preferences/model_configs.preferences.json", &encrypted);
    source.write("secure/preferences_encryption_key.json", &key);
    let mut session = NativeRescueSession::open_file_secrets(source.0.join("runtime")).unwrap();
    session.execute(json!({"operation": "configure", "roots": source.roots()})).unwrap();
    assert_eq!(session.execute(json!({"operation": "export"})).unwrap_err(), format!(
        "{storage_path}: Cannot export preferences {storage_path}: Preferences encryption key is missing from the Host secret store"
    ));
    assert_eq!(fs::read(source.0.join("runtime/config/preferences/model_configs.preferences.json")).unwrap(), encrypted);
}

/// Keeps all normal processes protected while distinguishing maintenance conflicts from normal-startup conflicts.
#[test]
fn storage_leases_share_runtime_access_and_release_maintenance() {
    let fixture = Fixture::new();
    let runtime = fixture.0.join("runtime");
    let first = StorageLease::acquire(&runtime, false).unwrap();
    let second = StorageLease::acquire(&runtime, false).unwrap();
    let maintenance_error = StorageLease::acquire(&runtime, true).err().unwrap();
    drop(first);
    assert!(StorageLease::acquire(&runtime, true).is_err());
    drop(second);
    let maintenance = NativeRescueSession::open(runtime.clone(), None).unwrap();
    let runtime_error = StorageLease::acquire(&runtime, false).err().unwrap();
    assert_ne!(runtime_error, maintenance_error);
    assert!(!runtime_error.contains("Close all Operit windows"));
    drop(maintenance);
    let normal = StorageLease::acquire(&runtime, false).unwrap();
    drop(normal);
}

/// An explicit first identity is allowed once. Losing its established database cannot recreate it.
#[test]
fn bootstrap_first_launch_and_lost_database() {
    use operit_host_api::RuntimeSqliteHost;
    let fixture = Fixture::new();
    let runtime = fixture.0.join("runtime");
    let identity = runtime.join("identities/identity-a");
    let config = json!({"confirmed": true, "runtimeRoot":runtime, "workspaceRoot":fixture.0.join("workspaces"),
        "activeIdentityId":"identity-a", "identities":[{"id":"identity-a","name":"First","createdAt":123}],
        "updatedAt":123, "startupThemeMode":"dark"});
    assert!(bootstrap::read(&runtime).unwrap().is_none());
    bootstrap::write(&runtime, &config.to_string()).unwrap();
    bootstrap::check_startup(&runtime).unwrap();
    assert!(identity.join("identity.json").is_file());
    let db = identity.join("data/database/operit2.sqlite");
    assert!(!db.exists());
    let host = NativeRuntimeStorageHost::new(identity.clone(), fixture.0.join("workspaces"));
    host.openSqliteDatabase("runtime/data/database/operit2.sqlite").unwrap()
        .execute("CREATE TABLE chats(id TEXT)", vec![]).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&bootstrap::read(&runtime).unwrap().unwrap()).unwrap(), config);
    let mut added = config.clone();
    added["identities"].as_array_mut().unwrap().push(json!({"id":"identity-b","createdAt":456,"name":"Second"}));
    bootstrap::write(&runtime, &added.to_string()).unwrap();
    added["activeIdentityId"] = json!("identity-b");
    bootstrap::write(&runtime, &added.to_string()).unwrap();
    bootstrap::check_startup(&runtime).unwrap();
    bootstrap::write(&runtime, &config.to_string()).unwrap();
    assert_eq!(serde_json::from_str::<Value>(&bootstrap::read(&runtime).unwrap().unwrap()).unwrap(), config);
    assert!(runtime.join("identities/identity-b/identity.json").is_file());
    let workspace = fixture.0.join("workspaces/identities/identity-a");
    fs::create_dir_all(&workspace).unwrap();
    bootstrap::read(&runtime).unwrap();
    fs::rename(&workspace, fixture.0.join("original-workspace")).unwrap();
    assert!(bootstrap::check_startup(&runtime).is_err());
    fs::rename(fixture.0.join("original-workspace"), &workspace).unwrap();
    fs::rename(identity.join("data"), fixture.0.join("preserved")).unwrap();
    let before = fs::read(fixture.0.join("client/link/local_runtime_storage.json")).unwrap();
    assert!(bootstrap::check_startup(&runtime).is_err());
    assert!(bootstrap::read(&runtime).is_err());
    assert!(!db.exists());
    assert_eq!(fs::read(fixture.0.join("client/link/local_runtime_storage.json")).unwrap(), before);
}

/// Reads a legacy database, recovers its metadata and never creates a new registry automatically.
#[test]
fn bootstrap_rescue_preserves_existing_users() {
    use operit_host_api::RuntimeSqliteHost;
    let fixture = Fixture::new();
    let runtime = fixture.0.join("runtime");
    let identity = runtime.join("identities/identity-old");
    let host = NativeRuntimeStorageHost::new(identity.clone(), fixture.0.join("workspaces"));
    let mut db = host.openSqliteDatabase("runtime/data/database/operit2.sqlite").unwrap();
    db.execute("CREATE TABLE chats(id TEXT)", vec![]).unwrap();
    db.execute("INSERT INTO chats VALUES ('original')", vec![]).unwrap();
    drop(db);
    let db_path = identity.join("data/database/operit2.sqlite");
    let original = fs::read(&db_path).unwrap();
    let registry = fixture.0.join("client/link/local_runtime_storage.json");
    let config = json!({"confirmed":true,"runtimeRoot":runtime,"workspaceRoot":fixture.0.join("workspaces"),
        "activeIdentityId":"identity-old","identities":[{"id":"identity-old","name":"Alice","createdAt":7}],"updatedAt":8});
    fixture.write("client/link/local_runtime_storage.json",config.to_string().as_bytes());
    bootstrap::read(&runtime).unwrap();
    assert!(identity.join("identity.json").exists());
    fs::remove_file(&registry).unwrap();
    assert!(bootstrap::read(&runtime).is_err());
    let mut new_user = config.clone();
    new_user["confirmed"] = json!(false);
    assert!(bootstrap::write(&runtime, &new_user.to_string()).is_err());
    assert!(!registry.exists());
    for damaged in [None, Some(b"{invalid".as_slice())] {
        if let Some(bytes) = damaged { fs::write(&registry, bytes).unwrap(); }
        assert!(bootstrap::check_startup(&runtime).is_err());
        let mut session = NativeRescueSession::open(runtime.clone(), None).unwrap();
        let description = session.execute(json!({"operation":"configureAutomatic"})).unwrap();
        let candidate = &description["recoverableIdentities"][0];
        assert_eq!(candidate["chatCount"], 1);
        assert_eq!(candidate["name"], "Alice");
        assert_eq!(candidate["databaseBytes"], original.len());
        assert!(session.execute(json!({"operation":"recoverIdentity","identityId":"../identity-old"})).is_err());
        assert_eq!(fs::read(&registry).ok().as_deref(), damaged);
        session.execute(json!({"operation":"recoverIdentity","identityId":"identity-old"})).unwrap();
        let restored: Value = serde_json::from_str(&bootstrap::read(&runtime).unwrap().unwrap()).unwrap();
        assert_eq!(restored["activeIdentityId"], "identity-old");
        assert_eq!(restored["identities"], config["identities"]);
        assert_eq!(fs::read(&db_path).unwrap(), original);
    }
}

/// Proves the offline path can change activation without opening the missing package script.
#[test]
fn offline_plugin_activation() {
    use sha2::{Digest, Sha256};
    let fixture = Fixture::new();
    let runtime = fixture.0.join("runtime");
    let config = json!({"confirmed":true,"runtimeRoot":runtime,"workspaceRoot":fixture.0.join("workspaces"),
        "activeIdentityId":"identity-a","identities":[{"id":"identity-a","name":"First","createdAt":1}],"updatedAt":1});
    bootstrap::write(&runtime, &config.to_string()).unwrap();
    let mut session = fixture.session(None);
    let path = format!("runtime/identities/identity-a/extensions/device/records/package-{:x}.json", Sha256::digest(b"broken"));
    let record = json!({"kind":"package","schemaVersion":1,"id":"broken","scope":"device","sourceName":"missing.js",
        "settings":{"builtin":true,"members":["broken","child"],"enabledNames":["broken","child"],"disabledNames":[],"subpackageStates":{"child":true}}});
    fixture.write(&path, record.to_string().as_bytes());
    let list = json!({"operation":"listRescuePlugins"});
    assert_eq!(session.execute(list.clone()).unwrap()["plugins"][0]["enabled"], true);
    let toggle = json!({"operation":"setRescuePlugin","id":"broken","enabled":false});
    session.execute(toggle.clone()).unwrap();
    assert_eq!(session.execute(list).unwrap()["plugins"][0]["enabled"], false);
    let saved: Value = serde_json::from_slice(&fs::read(fixture.0.join(&path)).unwrap()).unwrap();
    assert_eq!(saved["settings"]["enabledNames"], json!([]));
    assert_eq!(saved["settings"]["disabledNames"], json!(["broken"]));
    assert_eq!(saved["settings"]["subpackageStates"]["child"], true);
    let on = json!({"operation":"setRescuePlugin","id":"broken","enabled":true});
    assert_eq!(session.execute(on).unwrap()["plugins"][0]["enabled"], true);
    fixture.write("data-rescue/commit.json", b"{}");
    assert!(session.execute(toggle).is_err());
}

/// Writes a registry without initializing any runtime or rewriting its descriptors.
fn write_identity_registry(fixture: &Fixture, ids: &[&str]) {
    let identities: Vec<_> = ids.iter().map(|id| json!({"id": id, "name": id, "createdAt": 1})).collect();
    let registry = json!({"confirmed": true, "runtimeRoot": fixture.0.join("runtime"),
        "workspaceRoot": fixture.0.join("workspaces"), "activeIdentityId": ids[0],
        "identities": identities, "updatedAt": 1});
    fixture.write("client/link/local_runtime_storage.json", &serde_json::to_vec(&registry).unwrap());
}

/// A damaged descriptor cannot block admission or settings writes for other identities.
#[test]
fn rescue_manages_identities_without_opening_a_damaged_sibling() {
    let fixture = Fixture::new();
    let runtime = fixture.0.join("runtime");
    write_identity_registry(&fixture, &["identity-bad", "identity-ok"]);
    let bad = "runtime/identities/identity-bad/identity.json";
    fixture.write(bad, b"{broken");
    fixture.write("runtime/identities/identity-ok/identity.json", br#"{"id":"identity-ok","name":"OK","createdAt":1,"pending":true}"#);
    assert!(bootstrap::check_startup(&runtime).is_err());
    let mut session = NativeRescueSession::open(runtime.clone(), None).unwrap();
    session.execute(json!({"operation":"configureAutomatic","scope":"identity"})).unwrap();
    let create = json!({"operation":"createIdentity","identity":{"id":"identity-new","name":"New","createdAt":42}});
    assert_eq!(session.execute(create.clone()).unwrap()["activeIdentityId"], "identity-new");
    assert!(session.execute(create).is_err());
    bootstrap::check_startup(&runtime).unwrap();
    assert!(session.execute(json!({"operation":"switchIdentity","identityId":"identity-bad"})).is_err());
    assert_eq!(session.execute(json!({"operation":"switchIdentity","identityId":"identity-ok"})).unwrap()["activeIdentityId"], "identity-ok");
    let config = bootstrap::read(&runtime).unwrap().unwrap();
    bootstrap::write(&runtime, &config).unwrap();
    assert!(session.execute(json!({"operation":"deleteIdentity","identityId":"identity-ok"})).is_err());
    let removed = session.execute(json!({"operation":"deleteIdentity","identityId":"identity-bad"})).unwrap();
    assert_eq!(removed["identities"].as_array().unwrap().len(), 2);
    assert_eq!(fs::read(fixture.0.join(bad)).unwrap(), b"{broken");
    drop(session);
    assert_eq!(serde_json::from_str::<Value>(&bootstrap::read(&runtime).unwrap().unwrap()).unwrap()["activeIdentityId"], "identity-ok");
}

/// Exports one runtime, guards shared keys, and preserves identity and Host-owned files on replacement.
#[test]
fn identity_snapshot_replaces_only_the_selected_runtime() {
    let fixture = Fixture::new();
    write_identity_registry(&fixture, &["identity-a", "identity-b"]);
    for (path, contents) in [
        ("runtime/identities/identity-a/data/record", "source"),
        ("runtime/identities/identity-a/identity.json", "source descriptor"),
        ("runtime/identities/identity-a/logs/log", "temporary"),
        ("runtime/identities/identity-b/data/old", "old payload"),
        ("runtime/identities/identity-b/identity.json", "destination descriptor"),
        ("runtime/identities/identity-b/terminal/rootfs/data", "destination environment"),
        ("runtime/identities/identity-b/data/local_workspaces/file", "private project"),
        ("workspaces/identities/identity-b/project", "destination workspace"),
    ] { fixture.write(path, contents.as_bytes()); }
    let plugin = format!("extensions/device/records/package-{:x}.json", Sha256::digest(b"broken"));
    let plugin_json = br#"{"kind":"package","schemaVersion":1,"id":"broken","scope":"device","sourceName":"missing.js","settings":{"builtin":true,"members":["broken"],"enabledNames":["broken"],"disabledNames":[],"subpackageStates":{}}}"#;
    fixture.write(&format!("runtime/identities/identity-a/{plugin}"), plugin_json);
    fixture.write(&format!("runtime/identities/identity-b/{plugin}"), plugin_json);
    let secrets = Arc::new(Secrets::default());
    secrets.writeSecret(SECRET_KEYS[0], b"shared").unwrap();
    let mut session = NativeRescueSession::open(fixture.0.join("runtime"), Some(secrets.clone())).unwrap();
    let description = session.execute(json!({"operation":"configureAutomatic","scope":"identity"})).unwrap();
    assert_eq!(description["activeIdentityId"], "identity-a");
    assert_eq!(description["identities"].as_array().unwrap().len(), 2);
    assert!(description["recoverableIdentities"].is_array());
    assert!(session.execute(json!({"operation":"export"})).is_err());
    assert!(session.execute(json!({"operation":"export","identityId":"../identity-a"})).is_err());
    let export = session.execute(json!({"operation":"export","identityId":"identity-a"})).unwrap();
    let archive = &export["archiveId"];
    let inspect = session.execute(json!({"operation":"inspect","identityId":"identity-b","archiveId":archive})).unwrap();
    assert_eq!(inspect["layout"], operit_data_rescue::snapshot::LAYOUT);
    assert_eq!(inspect["files"].as_array().unwrap().len(), 3);
    assert!(inspect["files"].as_array().unwrap().iter().any(|file| file["path"] == "runtime/data/record"));
    let restore = json!({"operation":"restore","identityId":"identity-b","archiveId":archive});
    secrets.writeSecret(SECRET_KEYS[0], b"other live key").unwrap();
    assert!(session.execute(restore.clone()).unwrap_err().contains("shared by other identities"));
    assert!(fixture.0.join("runtime/identities/identity-b/data/old").exists());
    secrets.writeSecret(SECRET_KEYS[0], b"shared").unwrap();
    assert_eq!(session.execute(restore).unwrap()["restored"], true);
    assert!(!fixture.0.join("runtime/identities/identity-b/data/old").exists());
    for (path, contents) in [
        ("runtime/identities/identity-a/data/record", "source"),
        ("runtime/identities/identity-a/identity.json", "source descriptor"),
        ("runtime/identities/identity-b/data/record", "source"),
        ("runtime/identities/identity-b/identity.json", "destination descriptor"),
        ("runtime/identities/identity-b/terminal/rootfs/data", "destination environment"),
        ("runtime/identities/identity-b/data/local_workspaces/file", "private project"),
        ("workspaces/identities/identity-b/project", "destination workspace"),
    ] { assert_eq!(fs::read(fixture.0.join(path)).unwrap(), contents.as_bytes()); }
    let report = session.execute(json!({"operation":"rescueStorage", "identityId":"identity-b"})).unwrap();
    assert!(report["usedBytes"].as_u64().unwrap() > 0);
    assert!(report["backupBytes"].as_u64().unwrap() > 0);
    assert!(report["availableBytes"].is_u64());
    assert_copy_retention(&fixture, "completed.json");
    assert_eq!(fs::read(fixture.0.join("runtime/identities/identity-b/data/record")).unwrap(), b"source");
    let destination = fixture.0.join("runtime/identities/identity-a/identity.json");
    assert!(session.execute(json!({"operation":"saveArchive","identityId":"identity-b","archiveId":archive,"destination":destination})).is_err());
    session.execute(json!({"operation":"setRescuePlugin","identityId":"identity-b","id":"broken","enabled":false})).unwrap();
    assert_eq!(fs::read(fixture.0.join(format!("runtime/identities/identity-a/{plugin}"))).unwrap(), plugin_json);
    let listed = session.execute(json!({"operation":"listRescuePlugins","identityId":"identity-b"})).unwrap();
    assert_eq!(listed["plugins"][0]["enabled"], false);
}

/// Persists the selected identity across an interrupted secret publication and a new session.
#[test]
fn identity_snapshot_resumes_for_the_journal_identity() {
    interrupted_identity_snapshot(false);
}

/// Simulates termination while extracting files, before any journal is durable.
#[test]
fn expired_staging_respects_pending_and_retained_data() {
    let fixture = Fixture::new();
    let runtime = fixture.roots().runtime_root;
    let id = uuid::Uuid::new_v4();
    let base = format!("data-rescue/{id}");
    fixture.write(&format!("{base}/staged/runtime/data"), b"partial");
    fixture.write(&format!("{base}/host-secrets.json"), b"partial");
    let dir = fixture.0.join(&base);
    let data = dir.join("staged/runtime/data");
    cleanup_expired_copies(&runtime).unwrap();
    assert!(data.exists());
    let later = std::time::SystemTime::now() + operit_host_native_storage::ARCHIVE_RETENTION
        + std::time::Duration::from_secs(60);
    fixture.write("data-rescue/commit.json", b"pending");
    storage::cleanup_at(&runtime, None, later).unwrap();
    assert!(data.exists());
    fs::remove_file(fixture.0.join("data-rescue/commit.json")).unwrap();
    fixture.write(&format!("{base}/retained/runtime/original"), b"original");
    storage::cleanup_at(&runtime, None, later).unwrap();
    assert!(dir.join("retained/runtime/original").exists());
    fs::remove_dir_all(dir.join("retained/runtime")).unwrap();
    storage::cleanup_at(&runtime, None, later).unwrap();
    assert!(!dir.exists());
}

/// Only the selected external publication with a matching local catalog is reclaimed.
#[test]
fn expired_staging_uses_selected_external_roots() {
    let fixture = Fixture::new();
    let external = Fixture::new();
    let mut roots = fixture.roots();
    roots.cli_config_root = Some(external.0.join("cli"));
    let runtime = roots.runtime_root.clone();
    let host = NativeRescueHost::new(&runtime, roots, None).unwrap();
    let id = uuid::Uuid::new_v4();
    let base = format!("data-rescue/{id}/staged");
    fixture.write(&format!("{base}/client/file"), b"partial");
    external.write(&format!("{base}/cli-config/file"), b"partial");
    external.write("cli/user", b"live");
    let later = std::time::SystemTime::now() + operit_host_native_storage::ARCHIVE_RETENTION
        + std::time::Duration::from_secs(60);
    storage::cleanup_at(&runtime, None, later).unwrap();
    assert!(!fixture.0.join(&base).exists());
    assert!(external.0.join(&base).exists());
    let local = NativeRescueHost::new(&runtime, fixture.roots(), None).unwrap();
    storage::cleanup_at(&runtime, Some(&local), later).unwrap();
    storage::cleanup_at(&runtime, Some(&host), later).unwrap();
    assert!(!external.0.join(&base).exists());
    assert!(external.0.join("cli/user").exists());
}

/// Recent recovery copies survive maintenance and expired copies are reclaimed automatically.
fn assert_copy_retention(fixture: &Fixture, name: &str) {
    let runtime = fixture.0.join("runtime");
    let record = fs::read_dir(fixture.0.join("data-rescue")).unwrap()
        .map(|entry| entry.unwrap().path().join(name)).find(|path| path.is_file()).unwrap();
    let journal: Journal = serde_json::from_slice(&fs::read(&record).unwrap()).unwrap();
    let plan = &journal.publications[0];
    let dir = record.parent().unwrap();
    assert_eq!(plan.staged, dir.join("staged/runtime"));
    assert_eq!(plan.retained, dir.join("retained/runtime"));
    let path = if name == "completed.json" { &plan.retained } else { &plan.staged };
    cleanup_expired_copies(&runtime).unwrap();
    assert!(path.is_dir());
    File::options().write(true).open(&record).unwrap().set_modified(std::time::SystemTime::now() - operit_host_native_storage::ARCHIVE_RETENTION).unwrap();
    cleanup_expired_copies(&runtime).unwrap();
    assert!(!path.exists());
    assert!(!record.exists());
    assert!(!dir.exists());
}

/// Checks that pending copies stay protected and aborted imports can be reclaimed.
#[test]
fn identity_snapshot_cleans_abandoned_copies() {
    interrupted_identity_snapshot(true);
}

/// Exercises either terminal state of a failed identity import.
fn interrupted_identity_snapshot(abort: bool) {
    let source = Fixture::new();
    write_identity_registry(&source, &["identity-source"]);
    source.write("runtime/identities/identity-source/data/record", b"source");
    let source_secrets = Arc::new(Secrets::default());
    source_secrets.writeSecret(SECRET_KEYS[0], b"restored key").unwrap();
    let setup = json!({"operation":"configureAutomatic","scope":"identity"});
    let mut exporting = NativeRescueSession::open(source.0.join("runtime"), Some(source_secrets)).unwrap();
    exporting.execute(setup.clone()).unwrap();
    let archive = exporting.execute(json!({"operation":"export","identityId":"identity-source"})).unwrap();
    let bytes = fs::read(archive["fileReference"].as_str().unwrap()).unwrap();

    let target = Fixture::new();
    write_identity_registry(&target, &["identity-target"]);
    target.write("runtime/identities/identity-target/identity.json", b"destination descriptor");
    let secrets = Arc::new(Secrets::default());
    let open = || NativeRescueSession::open(target.0.join("runtime"), Some(secrets.clone())).unwrap();
    let mut session = open();
    session.execute(setup.clone()).unwrap();
    let upload = session.execute(json!({"operation":"beginUpload","identityId":"identity-target","byteLength":bytes.len()})).unwrap();
    let archive = &upload["archiveId"];
    session.execute(json!({"operation":"uploadChunk","identityId":"identity-target","archiveId":archive,"bytes":STANDARD.encode(bytes)})).unwrap();
    session.execute(json!({"operation":"sealUpload","identityId":"identity-target","archiveId":archive})).unwrap();
    secrets.fail_writes.store(true, Ordering::SeqCst);
    assert!(session.execute(json!({"operation":"restore","identityId":"identity-target","archiveId":archive})).unwrap_err().contains("injected"));
    drop(session);
    assert!(StorageLease::acquire(&target.0.join("runtime"), false).is_err());

    let mut session = open();
    assert_eq!(session.execute(setup).unwrap()["pendingIdentityId"], "identity-target");
    assert!(session.execute(json!({"operation":"resumeRestore","identityId":"identity-other"})).is_err());
    assert!(session.execute(json!({"operation":"createIdentity","identity":{"id":"identity-new","name":"New","createdAt":42}})).is_err());
    secrets.fail_writes.store(false, Ordering::SeqCst);
    let usage = json!({"operation":"rescueStorage", "identityId":"identity-target"});
    assert!(session.execute(usage).unwrap()["backupBytes"].is_null());
    cleanup_expired_copies(&target.0.join("runtime")).unwrap();
    if abort {
        session.execute(json!({"operation":"abortRestore", "identityId":"identity-target"})).unwrap();
        assert_copy_retention(&target, "aborted.json");
        assert_eq!(fs::read(target.0.join("runtime/identities/identity-target/identity.json")).unwrap(), b"destination descriptor");
        return;
    }
    assert_eq!(session.execute(json!({"operation":"resumeRestore","identityId":"identity-target"})).unwrap()["restored"], true);
    assert_eq!(secrets.readSecret(SECRET_KEYS[0]).unwrap().unwrap(), b"restored key");
    assert_eq!(fs::read(target.0.join("runtime/identities/identity-target/identity.json")).unwrap(), b"destination descriptor");
    assert!(!target.0.join("data-rescue/commit.json").exists());
}

/// Checks the selected identity, tail limit and independent missing client log.
#[test]
fn diagnostic_logs_are_bounded_and_identity_scoped() {
    let fixture = Fixture::new();
    write_identity_registry(&fixture, &["identity-a", "identity-b"]);
    fixture.write("runtime/identities/identity-a/logs/client.log", b"other identity");
    fixture.write("runtime/identities/identity-b/logs/operit.log", format!("old{}new", "x".repeat(1024 * 1024)).as_bytes());
    let mut session = NativeRescueSession::open(fixture.0.join("runtime"), None).unwrap();
    session.execute(json!({"operation":"configureAutomatic","scope":"identity"})).unwrap();
    let result = session.execute(json!({"operation":"diagnosticLogs","identityId":"identity-b"})).unwrap();
    let core = result["core"].as_str().unwrap();
    assert!(core.ends_with("new") && !core.contains("old"));
    assert_eq!(core.lines().last().unwrap().len(), 1024 * 1024);
    assert!(result["client"].is_null() && result["clientError"].is_string());
}

#[cfg(any(windows, target_os = "linux", target_os = "macos"))]
mod desktop_registry {
    use super::*;
    use bootstrap::{desktop::{self, CliProfile}, Identity};

    /// Constructs one complete CLI profile in an isolated fixture.
    fn profile(fixture: &Fixture, suffix: &str) -> CliProfile {
        let id = format!("identity-{suffix}");
        CliProfile {
            runtime_root: fixture.0.join("runtime"),
            workspace_root: fixture.0.join("workspaces"),
            active_identity_id: id.clone(),
            identities: vec![Identity {id, name: suffix.into(), created_at: 1}],
        }
    }

    /// A first CLI launch must immediately produce a valid Flutter selection.
    #[test]
    fn cli_first_launch_is_readable_by_flutter() {
        let fixture = Fixture::new();
        let runtime = fixture.0.join("runtime");
        let dir = fixture.0.join("cli");
        let cli = desktop::update_cli(&runtime, &dir, || profile(&fixture, "first"), |_| Ok(())).unwrap();
        bootstrap::check_startup(&runtime).unwrap();
        let gui: Value = serde_json::from_str(&bootstrap::read(&runtime).unwrap().unwrap()).unwrap();
        assert_eq!(gui["activeIdentityId"], cli.active_identity_id);
        assert_eq!(gui["identities"][0]["id"], cli.active_identity_id);
        assert_eq!(desktop::rescue_roots(&runtime, &dir).unwrap().runtime_root, runtime);
    }

    /// Merges legacy metadata once, retains both selections and rejects stale GUI writes.
    #[test]
    fn migration_and_edits_preserve_frontend_ownership() {
        let fixture = Fixture::new();
        let dir = fixture.0.join("cli");
        let runtime = fixture.0.join("runtime");
        let mut gui = json!(profile(&fixture, "gui"));
        gui["confirmed"] = json!(true);
        gui["updatedAt"] = json!(10);
        gui["startupThemeMode"] = json!("dark");
        bootstrap::write(&runtime, &gui.to_string()).unwrap();
        fixture.write("cli/storage.json", &serde_json::to_vec(&profile(&fixture, "cli")).unwrap());
        let edit = |op: fn(&mut CliProfile) -> Result<(), String>| {
            desktop::update_cli(&runtime, &dir, || panic!("existing installation"), op).unwrap()
        };
        let cli = edit(|_| Ok(()));
        assert_eq!(cli.identities.len(), 2);
        assert_eq!(cli.active_identity_id, "identity-cli");
        assert_eq!(serde_json::from_slice::<Value>(&fs::read(dir.join("storage.json")).unwrap()).unwrap(),
            json!({"activeIdentityId":"identity-cli"}));
        gui["expectedUpdatedAt"] = json!(10);
        assert!(bootstrap::write(&runtime, &gui.to_string()).is_err());
        edit(|cli| {
            cli.identities[1].name = "renamed".into();
            cli.identities.push(Identity {id: "identity-new".into(), name: "new".into(), created_at: 2});
            Ok(())
        });
        edit(|cli| { cli.active_identity_id = "identity-new".into(); Ok(()) });
        let mut saved: Value = serde_json::from_str(&bootstrap::read(&runtime).unwrap().unwrap()).unwrap();
        assert_eq!(saved["activeIdentityId"], "identity-gui");
        assert_eq!(saved["startupThemeMode"], "dark");
        assert_eq!(saved["identities"][1]["name"], "renamed");
        assert_eq!(saved["identities"][2]["id"], "identity-new");
        saved["expectedUpdatedAt"] = saved["updatedAt"].clone();
        saved["identities"].as_array_mut().unwrap().remove(1);
        bootstrap::write(&runtime, &saved.to_string()).unwrap();
        let cli = edit(|_| Ok(()));
        assert_eq!(cli.active_identity_id, "identity-new");
        assert_eq!(cli.identities.len(), 2);
        assert!(runtime.join("identities/identity-cli/identity.json").exists());
    }

    /// Invalid roots must leave the full legacy record intact, including custom paths.
    #[test]
    fn migration_preserves_custom_roots_and_rejects_conflicts() {
        let fixture = Fixture::new();
        let runtime = fixture.0.join("runtime");
        let dir = fixture.0.join("cli");
        let mut old = profile(&fixture, "original");
        old.runtime_root = fixture.0.join("custom-runtime");
        old.workspace_root = fixture.0.join("custom-workspaces");
        fixture.write("cli/storage.json", &serde_json::to_vec(&old).unwrap());
        let load = || desktop::update_cli(&runtime, &dir, || panic!(), |_| Ok(()));
        assert_eq!(load().unwrap(), old);
        let conflicting = serde_json::to_vec(&profile(&fixture, "other")).unwrap();
        fixture.write("cli/storage.json", &conflicting);
        assert!(load().is_err());
        assert_eq!(fs::read(dir.join("storage.json")).unwrap(), conflicting);
        let saved: Value = serde_json::from_str(&bootstrap::read(&runtime).unwrap().unwrap()).unwrap();
        assert_eq!(saved["runtimeRoot"], json!(old.runtime_root));
        assert_eq!(saved["workspaceRoot"], json!(old.workspace_root));
    }
}
