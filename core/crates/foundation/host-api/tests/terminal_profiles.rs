use std::collections::BTreeMap;
use std::path::PathBuf;
use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
use std::sync::{Arc, Mutex};

use operit_host_api::ProfileTerminalHost::ProfileTerminalHost;
use operit_host_api::RuntimeStorageLayout::{
    runtimeStorageOwnership, RuntimeStorageOwnership, TERMINAL_PROFILES_PATH,
};
use operit_host_api::*;

#[derive(Default)]
struct MemoryStorage(Mutex<BTreeMap<String, Vec<u8>>>, AtomicBool);

impl RuntimeStorageHost for MemoryStorage {
    /// Keeps the fixture independent of native filesystem paths.
    fn runtimeRootDir(&self) -> Option<PathBuf> {
        None
    }
    /// Keeps the fixture independent of native workspaces.
    fn workspaceRootDir(&self) -> Option<PathBuf> {
        None
    }
    /// Reads exactly the requested durable record.
    fn readBytes(&self, path: &str) -> HostResult<Vec<u8>> {
        self.0
            .lock()
            .unwrap()
            .get(path)
            .cloned()
            .ok_or_else(|| HostError::new("missing record"))
    }
    /// Writes the complete record in one fixture transaction.
    fn writeBytes(&self, path: &str, bytes: &[u8]) -> HostResult<()> {
        self.0.lock().unwrap().insert(path.into(), bytes.into());
        Ok(())
    }
    /// Models a durable atomic replacement.
    fn writeBytesAtomically(&self, path: &str, bytes: &[u8]) -> HostResult<()> {
        if self.1.load(Ordering::Relaxed) {
            return Err(HostError::new("Profile storage is full"));
        }
        self.writeBytes(path, bytes)
    }
    /// Rejects append operations outside this registry's storage contract.
    fn appendBytes(&self, _: &str, _: &[u8]) -> HostResult<()> {
        panic!("unexpected append")
    }
    /// Models the in-memory store's completed flush.
    fn flushFile(&self, _: &str) -> HostResult<()> {
        Ok(())
    }
    /// Rejects destructive operations outside this registry's storage contract.
    fn delete(&self, _: &str, _: bool) -> HostResult<()> {
        panic!("unexpected delete")
    }
    /// Checks whether profiles have ever been persisted on this device.
    fn exists(&self, path: &str) -> HostResult<bool> {
        Ok(self.0.lock().unwrap().contains_key(path))
    }
    /// Rejects storage scans; the registry must read its exact declared path.
    fn list(&self, _: &str) -> HostResult<Vec<RuntimeStorageEntry>> {
        panic!("unexpected scan")
    }
}

static NEXT_SESSION: AtomicUsize = AtomicUsize::new(1);

#[derive(Default)]
struct TestTerminal {
    rootfs: String,
    descriptionSuffix: String,
    sessions: Mutex<BTreeMap<String, TerminalSessionListEntry>>,
    installations: Arc<Mutex<std::collections::BTreeSet<String>>>,
    closeAttempts: AtomicUsize,
    failClose: AtomicBool,
    failRemoval: AtomicBool,
}

impl TerminalHost for TestTerminal {
    /// Publishes a deterministic fixture instance without performing network or filesystem IO.
    fn installTerminalDistribution(
        &self,
        _: &str,
        instanceId: &str,
        name: &str,
        _: HttpDownloadControl,
        _: TerminalInstallProgressCallback,
    ) -> HostResult<TerminalProfile> {
        assert!(self.installations.lock().unwrap().insert(instanceId.into()));
        let mut installed = profile(&format!("/downloaded-rootfs/{instanceId}"));
        installed.id = instanceId.into();
        installed.name = name.into();
        installed.terminalType = "shell".into();
        Ok(installed)
    }
    /// Records rollback so storage failures cannot leave an unregistered installed instance.
    fn discardTerminalDistribution(&self, instanceId: &str) -> HostResult<()> {
        assert!(self.installations.lock().unwrap().remove(instanceId));
        Ok(())
    }
    /// Resolves deterministic fixture paths without adding native IO to registry tests.
    fn terminalDistributionProfileIds(&self, instanceId: &str, profiles: &[TerminalProfile]) -> HostResult<Vec<String>> {
        if !self.installations.lock().unwrap().contains(instanceId) {
            return Err(HostError::new("Unknown managed instance"));
        }
        let rootfs = format!("/downloaded-rootfs/{instanceId}");
        Ok(profiles.iter().filter(|profile| profile.options.get("rootfs") == Some(&rootfs))
            .map(|profile| profile.id.clone()).collect())
    }
    /// Models a failed filesystem deletion independently of durable profile writes.
    fn removeTerminalDistribution(&self, instanceId: &str) -> HostResult<()> {
        if self.failRemoval.load(Ordering::Relaxed) { return Err(HostError::new("Filesystem is busy")); }
        assert!(self.installations.lock().unwrap().remove(instanceId));
        Ok(())
    }
    /// Exposes two implementations sharing one interpreter to exercise exact backend selection.
    fn terminalInfo(&self) -> HostResult<TerminalInfo> {
        Ok(TerminalInfo {
            platform: "test".into(),
            terminal: "native".into(),
            terminalType: "shell".into(),
            types: ["native", "alternate"]
                .into_iter()
                .map(|terminal| TerminalTypeInfo {
                    nameKey: Some(format!("terminal.test.{terminal}")),
                    terminal: terminal.into(),
                    terminalType: "shell".into(),
                    available: true,
                    description: format!("{terminal}{}", self.descriptionSuffix),
                })
                .collect(),
        })
    }
    /// Declares one host-owned field for custom environment tests.
    fn terminalProfileSupport(&self) -> HostResult<Vec<TerminalProfileSupport>> {
        Ok(self
            .terminalInfo()?
            .types
            .into_iter()
            .map(|entry| TerminalProfileSupport {
                terminal: entry.terminal,
                terminalType: entry.terminalType,
                fields: vec!["rootfs".into()],
                fieldChoices: None,
            })
            .collect())
    }
    /// Creates an isolated environment with an immutable launch value.
    fn configuredTerminal(&self, profile: &TerminalProfile) -> HostResult<Arc<dyn TerminalHost>> {
        Ok(Arc::new(Self {
            rootfs: profile.options["rootfs"].clone(),
            descriptionSuffix: self.descriptionSuffix.clone(),
            sessions: Mutex::default(),
            installations: self.installations.clone(),
            closeAttempts: AtomicUsize::new(0),
            failClose: AtomicBool::new(false),
            failRemoval: AtomicBool::new(false),
        }))
    }
    /// Labels directory resolution with the exact configured environment.
    fn resolveWorkingDirectory(
        &self,
        _: &str,
        _: &str,
        directory: &str,
        resolve: &dyn Fn(&str) -> HostResult<String>,
    ) -> HostResult<String> {
        resolve(directory).map(|directory| format!("{}{directory}", self.rootfs))
    }
    /// Allocates a distinct session ID and records the selected implementation.
    fn startPtySession(
        &self,
        name: &str,
        terminal: &str,
        kind: &str,
        directory: &str,
        _: u16,
        _: u16,
    ) -> HostResult<String> {
        let id = format!("session-{}", NEXT_SESSION.fetch_add(1, Ordering::Relaxed));
        self.sessions.lock().unwrap().insert(
            id.clone(),
            TerminalSessionListEntry {
                sessionId: id.clone(),
                sessionName: name.into(),
                platform: "test".into(),
                terminal: terminal.into(),
                terminalType: kind.into(),
                sessionKind: "pty".into(),
                workingDir: directory.into(),
                commandRunning: false,
            },
        );
        Ok(id)
    }
    /// Returns a value identifying the environment that owns this session.
    /// Exposes explicit EOF or unsupported capability without a timer.
    fn nextPtySessionOutput<'a>(&'a self, _: &'a str) -> operit_host_api::TerminalPtyOutputFuture<'a> {
        Box::pin(async { Ok(None) })
    }

    fn readPtySession(&self, id: &str) -> HostResult<Vec<u8>> {
        assert!(self.sessions.lock().unwrap().contains_key(id));
        Ok(self.rootfs.as_bytes().to_vec())
    }
    /// Counts accepted bytes for retained-owner routing checks.
    fn writePtySession(&self, _: &str, bytes: &[u8]) -> HostResult<usize> {
        Ok(bytes.len())
    }
    /// Accepts resize requests in the fixture.
    fn resizePtySession(&self, _: &str, _: u16, _: u16) -> HostResult<()> {
        Ok(())
    }
    /// Keeps test sessions running until explicitly closed.
    fn pollPtyExitCode(&self, _: &str) -> HostResult<Option<i32>> {
        Ok(None)
    }

    /// Keeps fixture sessions alive without a timer.
    fn waitPtyExitCode<'a>(&'a self, _: &'a str) -> operit_host_api::HostOperationFuture<'a, i32> {
        Box::pin(std::future::pending())
    }

    /// Rejects duplicate closes, matching strict production hosts.
    fn closePtySession(&self, id: &str) -> HostResult<()> {
        self.closeAttempts.fetch_add(1, Ordering::Relaxed);
        if self.failClose.load(Ordering::Relaxed) {
            return Err(HostError::new("Fixture terminal close failed"));
        }
        self.sessions
            .lock()
            .unwrap()
            .remove(id)
            .ok_or_else(|| HostError::new("session already closed"))?;
        Ok(())
    }
    /// Lists sessions belonging to this exact environment.
    fn listSessions(&self) -> HostResult<Vec<TerminalSessionListEntry>> {
        Ok(self.sessions.lock().unwrap().values().cloned().collect())
    }
    /// Starts the fixture's canonical native interpreter.
    fn createOrGetSession(&self, name: &str) -> HostResult<TerminalSessionInfo> {
        self.createOrGetTypedSession(name, "shell")
    }
    /// Starts the canonical implementation for a typed request.
    fn createOrGetTypedSession(&self, name: &str, kind: &str) -> HostResult<TerminalSessionInfo> {
        self.createOrGetTerminalSession(name, "native", kind)
    }
    /// Reuses a name only inside the same immutable environment and exact implementation.
    fn createOrGetTerminalSession(
        &self,
        name: &str,
        terminal: &str,
        kind: &str,
    ) -> HostResult<TerminalSessionInfo> {
        let existing = self
            .listSessions()?
            .into_iter()
            .find(|entry| entry.sessionName == name && entry.terminal == terminal);
        let (id, is_new) = match existing {
            Some(entry) => (entry.sessionId, false),
            None => (
                self.startPtySession(name, terminal, kind, "/", 24, 80)?,
                true,
            ),
        };
        Ok(TerminalSessionInfo {
            sessionId: id,
            sessionName: name.into(),
            platform: "test".into(),
            terminal: terminal.into(),
            terminalType: kind.into(),
            isNewSession: is_new,
        })
    }
    /// Returns the environment identity as command output.
    fn executeInSession(
        &self,
        id: &str,
        command: &str,
        _: u64,
    ) -> HostResult<TerminalCommandOutput> {
        let entry = self.sessions.lock().unwrap()[id].clone();
        Ok(TerminalCommandOutput {
            command: command.into(),
            output: self.rootfs.clone(),
            exitCode: 0,
            sessionId: id.into(),
            platform: entry.platform,
            terminal: entry.terminal,
            terminalType: entry.terminalType,
            timedOut: false,
        })
    }
    /// Rejects bypassing the configured profile through the raw host's default hidden executor.
    fn executeHiddenCommand(
        &self,
        _: &str,
        _: &str,
        _: u64,
    ) -> HostResult<HiddenTerminalCommandOutput> {
        panic!("profile default was bypassed")
    }
    /// Accepts fixture input without changing the owning environment.
    fn inputInSession(
        &self,
        id: &str,
        _: Option<&str>,
        _: Option<&str>,
    ) -> HostResult<TerminalInputOutput> {
        Ok(TerminalInputOutput {
            sessionId: id.into(),
            acceptedChars: 0,
        })
    }
    /// Closes a named fixture session using the same strict release behavior.
    fn closeSession(&self, id: &str) -> HostResult<TerminalCloseOutput> {
        self.closePtySession(id)?;
        Ok(TerminalCloseOutput {
            sessionId: id.into(),
            success: true,
            message: "closed".into(),
        })
    }
    /// Rejects unused screen queries in these profile tests.
    fn getSessionScreen(&self, _: &str) -> HostResult<TerminalScreenOutput> {
        panic!("unexpected screen query")
    }
}

/// Creates a custom environment profile with stable public interpreter identities.
fn profile(rootfs: &str) -> TerminalProfile {
    TerminalProfile {
        id: "ubuntu".into(),
        name: "Ubuntu".into(),
        nameKey: None,
        terminal: "native".into(),
        terminalType: "shell".into(),
        options: BTreeMap::from([("rootfs".into(), rootfs.into())]),
    }
}

/// Exercises real registry routing and persistence across edits, deletion, and restart.
#[test]
fn changed_and_removed_profiles_retain_session_owners() {
    let storage = Arc::new(MemoryStorage::default());
    let registry = ProfileTerminalHost::new(Arc::new(TestTerminal::default()), storage.clone());
    let mut original = registry.terminalProfileSettings().unwrap();
    let mut settings = original.clone();
    settings.profiles.push(profile("/ubuntu-a"));
    settings.defaultProfileId = "ubuntu".into();
    registry
        .saveTerminalProfileSettings(settings.clone())
        .unwrap();
    settings = registry.terminalProfileSettings().unwrap();
    let a = registry.createOrGetSession("agent").unwrap();
    assert_eq!(
        registry
            .executeHiddenCommand("pwd", "agent", 100)
            .unwrap()
            .output,
        "/ubuntu-a"
    );
    settings
        .profiles
        .last_mut()
        .unwrap()
        .options
        .insert("rootfs".into(), "/ubuntu-b".into());
    registry
        .saveTerminalProfileSettings(settings.clone())
        .unwrap();
    settings = registry.terminalProfileSettings().unwrap();
    let b = registry.createOrGetSession("agent").unwrap();
    assert_ne!(a.sessionId, b.sessionId);
    assert_eq!(registry.readPtySession(&a.sessionId).unwrap(), b"/ubuntu-a");
    assert_eq!(registry.readPtySession(&b.sessionId).unwrap(), b"/ubuntu-b");
    let reopened = ProfileTerminalHost::new(Arc::new(TestTerminal::default()), storage.clone());
    assert_eq!(reopened.terminalProfileSettings().unwrap(), settings);
    original.revision = settings.revision;
    registry.saveTerminalProfileSettings(original).unwrap();
    assert_eq!(registry.readPtySession(&a.sessionId).unwrap(), b"/ubuntu-a");
    assert_eq!(registry.writePtySession(&b.sessionId, b"exit").unwrap(), 4);
    registry.closePtySession(&a.sessionId).unwrap();
    registry.closePtySession(&a.sessionId).unwrap();
    assert_eq!(
        runtimeStorageOwnership(TERMINAL_PROFILES_PATH).unwrap(),
        RuntimeStorageOwnership::CoreNode
    );
}

/// Lets separate clients release the same PTY without invoking the strict host twice.
#[test]
fn repeated_pty_close_releases_the_host_once() {
    let host = Arc::new(TestTerminal::default());
    let registry = ProfileTerminalHost::new(host.clone(), Arc::new(MemoryStorage::default()));
    let session = registry.createOrGetSession("shared").unwrap();

    registry.closePtySession(&session.sessionId).unwrap();
    registry.closePtySession(&session.sessionId).unwrap();

    assert_eq!(host.closeAttempts.load(Ordering::Relaxed), 1);
    assert!(registry.listSessions().unwrap().is_empty());
    assert!(registry.readPtySession(&session.sessionId).is_err());
}

/// Treats absent PTY ownership as closed while retaining strict read lookup rules.
#[test]
fn absent_pty_close_does_not_call_the_host() {
    let host = Arc::new(TestTerminal::default());
    let registry = ProfileTerminalHost::new(host.clone(), Arc::new(MemoryStorage::default()));

    registry.closePtySession("absent").unwrap();

    assert_eq!(host.closeAttempts.load(Ordering::Relaxed), 0);
    assert!(registry.readPtySession("absent").is_err());
}

/// Starts two clients together and verifies that ownership is released atomically.
#[test]
fn concurrent_pty_closes_release_the_host_once() {
    let host = Arc::new(TestTerminal::default());
    let registry = ProfileTerminalHost::new(host.clone(), Arc::new(MemoryStorage::default()));
    let session = registry.createOrGetSession("shared").unwrap();
    let start = std::sync::Barrier::new(3);

    std::thread::scope(|scope| {
        let first = scope.spawn(|| {
            start.wait();
            registry.closePtySession(&session.sessionId)
        });
        let second = scope.spawn(|| {
            start.wait();
            registry.closePtySession(&session.sessionId)
        });
        start.wait();
        first.join().unwrap().unwrap();
        second.join().unwrap().unwrap();
    });

    assert_eq!(host.closeAttempts.load(Ordering::Relaxed), 1);
    assert!(registry.listSessions().unwrap().is_empty());
}

/// Preserves the original error and routing until the underlying host actually closes.
#[test]
fn failed_pty_close_keeps_session_ownership() {
    let host = Arc::new(TestTerminal::default());
    let registry = ProfileTerminalHost::new(host.clone(), Arc::new(MemoryStorage::default()));
    let session = registry.createOrGetSession("shared").unwrap();
    host.failClose.store(true, Ordering::Relaxed);

    assert_eq!(
        registry
            .closePtySession(&session.sessionId)
            .unwrap_err()
            .message,
        "Fixture terminal close failed",
    );
    assert!(registry.readPtySession(&session.sessionId).is_ok());
    assert_eq!(registry.listSessions().unwrap()[0].sessionName, "shared");

    host.failClose.store(false, Ordering::Relaxed);
    registry.closePtySession(&session.sessionId).unwrap();
    registry.closePtySession(&session.sessionId).unwrap();
    assert_eq!(host.closeAttempts.load(Ordering::Relaxed), 2);
}

/// Accepts a workspace release after a tool already closed the same named session.
#[test]
fn pty_close_after_named_close_does_not_release_twice() {
    let host = Arc::new(TestTerminal::default());
    let registry = ProfileTerminalHost::new(host.clone(), Arc::new(MemoryStorage::default()));
    let session = registry.createOrGetSession("shared").unwrap();

    registry.closeSession(&session.sessionId).unwrap();
    registry.closePtySession(&session.sessionId).unwrap();

    assert_eq!(host.closeAttempts.load(Ordering::Relaxed), 1);
}

/// Verifies exact implementation selection for defaults sharing the shell interpreter.
#[test]
fn default_selection_preserves_explicit_backend() {
    let registry = ProfileTerminalHost::new(
        Arc::new(TestTerminal::default()),
        Arc::new(MemoryStorage::default()),
    );
    let mut settings = registry.terminalProfileSettings().unwrap();
    settings.defaultProfileId = settings.profiles[1].id.clone();
    registry.saveTerminalProfileSettings(settings).unwrap();
    assert_eq!(
        registry.terminalInfo().unwrap().types[0].terminal,
        "alternate"
    );
    assert_eq!(
        registry
            .createOrGetTypedSession("agent", "shell")
            .unwrap()
            .terminal,
        "alternate"
    );
    assert_eq!(
        registry
            .executeHiddenCommand("pwd", "hidden", 100)
            .unwrap()
            .terminal,
        "alternate"
    );
}

/// Invalid profiles must neither replace durable bytes nor silently select another default.
#[test]
fn invalid_registry_does_not_overwrite_saved_configuration() {
    let storage = Arc::new(MemoryStorage::default());
    let registry = ProfileTerminalHost::new(Arc::new(TestTerminal::default()), storage.clone());
    let mut original = registry.terminalProfileSettings().unwrap();
    registry
        .saveTerminalProfileSettings(original.clone())
        .unwrap();
    original = registry.terminalProfileSettings().unwrap();
    let bytes = storage.readBytes(TERMINAL_PROFILES_PATH).unwrap();
    let mut invalid = original.clone();
    invalid.defaultProfileId = "missing".into();
    assert!(registry.saveTerminalProfileSettings(invalid).is_err());
    let mut invalid = original.clone();
    invalid.profiles[0]
        .options
        .insert("unsupported".into(), "value".into());
    assert!(registry.saveTerminalProfileSettings(invalid).is_err());
    assert_eq!(registry.terminalProfileSettings().unwrap(), original);
    assert_eq!(storage.readBytes(TERMINAL_PROFILES_PATH).unwrap(), bytes);
    storage
        .writeBytes(TERMINAL_PROFILES_PATH, b"{broken")
        .unwrap();
    let reopened = ProfileTerminalHost::new(Arc::new(TestTerminal::default()), storage);
    assert!(reopened.terminalProfileSettings().is_err());
}

/// Rejects stale saves instead of deleting profiles added by another editor or installer.
#[test]
fn stale_registry_cannot_overwrite_newer_profiles() {
    let registry = ProfileTerminalHost::new(
        Arc::new(TestTerminal::default()),
        Arc::new(MemoryStorage::default()),
    );
    let stale = registry.terminalProfileSettings().unwrap();
    let mut changed = stale.clone();
    changed.profiles.push(profile("/ubuntu-a"));
    registry.saveTerminalProfileSettings(changed).unwrap();
    assert!(registry
        .saveTerminalProfileSettings(stale)
        .unwrap_err()
        .message
        .contains("reload"));
    let current = registry.terminalProfileSettings().unwrap();
    assert_eq!(current.revision, 1);
    assert!(current.profiles.iter().any(|entry| entry.id == "ubuntu"));
}

/// Keeps same-interpreter profile instances isolated even when both use the built-in host.
#[test]
fn same_interpreter_profiles_have_independent_named_sessions() {
    let registry = ProfileTerminalHost::new(
        Arc::new(TestTerminal::default()),
        Arc::new(MemoryStorage::default()),
    );
    let mut settings = registry.terminalProfileSettings().unwrap();
    let first = settings.profiles[0].clone();
    let mut second = first.clone();
    second.id = "second".into();
    second.name = "Second shell".into();
    settings.profiles.push(second);
    registry.saveTerminalProfileSettings(settings).unwrap();
    assert!(registry
        .terminalProfileSettings().unwrap().profiles.iter()
        .find(|profile| profile.id == "second").unwrap().nameKey.is_none());
    let a = registry
        .createOrGetProfileSession("agent", &first.id)
        .unwrap();
    let b = registry
        .createOrGetProfileSession("agent", "second")
        .unwrap();
    assert_ne!(a.sessionId, b.sessionId);
    assert_eq!(a.sessionName, "agent");
    assert_eq!(b.sessionName, "agent");
    assert_eq!(
        registry
            .createOrGetProfileSession("agent", &first.id)
            .unwrap()
            .sessionId,
        a.sessionId
    );
    assert!(registry
        .createOrGetProfileSession("agent", "missing")
        .is_err());
}

/// Registers successful downloads and rolls back only the new instance when persistence fails.
#[test]
fn installation_registration_is_transactional_and_does_not_change_default() {
    let host = Arc::new(TestTerminal::default());
    let storage = Arc::new(MemoryStorage::default());
    let registry = ProfileTerminalHost::new(host.clone(), storage.clone());
    let original = registry.terminalProfileSettings().unwrap();
    registry
        .installTerminalDistribution(
            "ubuntu",
            "instance_a",
            "Ubuntu A",
            HttpDownloadControl::new(),
            Arc::new(|_| {}),
        )
        .unwrap();
    let installed = registry.terminalProfileSettings().unwrap();
    assert_eq!(installed.defaultProfileId, original.defaultProfileId);
    assert!(installed
        .profiles
        .iter()
        .any(|entry| entry.id == "instance_a"));
    storage.1.store(true, Ordering::Relaxed);
    let error = registry
        .installTerminalDistribution(
            "ubuntu",
            "instance_b",
            "Ubuntu B",
            HttpDownloadControl::new(),
            Arc::new(|_| {}),
        )
        .unwrap_err();
    assert!(error.message.contains("storage is full"));
    assert_eq!(registry.terminalProfileSettings().unwrap(), installed);
    assert_eq!(
        *host.installations.lock().unwrap(),
        std::collections::BTreeSet::from(["instance_a".to_string()])
    );
}

/// Refuses default and live-session deletion, including a session whose profile has already been removed.
#[test]
fn uninstall_protects_default_and_orphaned_running_sessions() {
    let host = Arc::new(TestTerminal::default());
    let registry = ProfileTerminalHost::new(host.clone(), Arc::new(MemoryStorage::default()));
    registry.installTerminalDistribution("ubuntu", "instance_a", "Ubuntu", HttpDownloadControl::new(), Arc::new(|_| {})).unwrap();
    let mut settings = registry.terminalProfileSettings().unwrap();
    let original_default = settings.defaultProfileId.clone();
    settings.defaultProfileId = "instance_a".into();
    registry.saveTerminalProfileSettings(settings).unwrap();
    assert!(registry.removeTerminalDistribution("instance_a").unwrap_err().message.contains("default"));
    let mut settings = registry.terminalProfileSettings().unwrap();
    settings.defaultProfileId = original_default;
    registry.saveTerminalProfileSettings(settings).unwrap();
    let session = registry.createOrGetProfileSession("work", "instance_a").unwrap();
    let mut settings = registry.terminalProfileSettings().unwrap();
    settings.profiles.retain(|profile| profile.id != "instance_a");
    registry.saveTerminalProfileSettings(settings).unwrap();
    assert!(registry.removeTerminalDistribution("instance_a").unwrap_err().message.contains("Close all"));
    assert!(host.installations.lock().unwrap().contains("instance_a"));
    registry.closePtySession(&session.sessionId).unwrap();
    registry.removeTerminalDistribution("instance_a").unwrap();
    assert!(host.installations.lock().unwrap().is_empty());
}

/// Preserves files on registry write failure and leaves failed physical cleanup discoverable for retry.
#[test]
fn uninstall_persists_references_before_deletion_and_allows_cleanup_retry() {
    let host = Arc::new(TestTerminal::default());
    let storage = Arc::new(MemoryStorage::default());
    let registry = ProfileTerminalHost::new(host.clone(), storage.clone());
    registry.installTerminalDistribution("ubuntu", "instance_a", "Ubuntu", HttpDownloadControl::new(), Arc::new(|_| {})).unwrap();
    let installed = registry.terminalProfileSettings().unwrap();
    storage.1.store(true, Ordering::Relaxed);
    assert!(registry.removeTerminalDistribution("instance_a").is_err());
    assert_eq!(registry.terminalProfileSettings().unwrap(), installed);
    assert!(host.installations.lock().unwrap().contains("instance_a"));
    storage.1.store(false, Ordering::Relaxed);
    host.failRemoval.store(true, Ordering::Relaxed);
    assert!(registry.removeTerminalDistribution("instance_a").unwrap_err().message.contains("cleanup failed"));
    let settings = registry.terminalProfileSettings().unwrap();
    assert!(!settings.profiles.iter().any(|profile| profile.id == "instance_a"));
    assert!(host.installations.lock().unwrap().contains("instance_a"));
    host.failRemoval.store(false, Ordering::Relaxed);
    registry.removeTerminalDistribution("instance_a").unwrap();
    assert!(host.installations.lock().unwrap().is_empty());
}

/// Localization identity survives arbitrary changes to host description prose.
#[test]
fn name_keys_survive_description_changes_and_user_renames_are_literal() {
    let storage = Arc::new(MemoryStorage::default());
    let registry = ProfileTerminalHost::new(Arc::new(TestTerminal::default()), storage.clone());
    let settings = registry.terminalProfileSettings().unwrap();
    assert_eq!(settings.schemaVersion, 1);
    assert_eq!(
        settings.profiles[0].nameKey.as_deref(),
        Some("terminal.test.native")
    );
    registry.saveTerminalProfileSettings(settings).unwrap();

    let changed = ProfileTerminalHost::new(
        Arc::new(TestTerminal {
            descriptionSuffix: " completely rewritten".into(),
            ..Default::default()
        }),
        storage.clone(),
    );
    let mut settings = changed.terminalProfileSettings().unwrap();
    assert_eq!(
        settings.profiles[0].nameKey.as_deref(),
        Some("terminal.test.native")
    );
    assert_eq!(
        changed.terminalInfo().unwrap().types[0].nameKey,
        settings.profiles[0].nameKey
    );
    // Old clients can omit the key without erasing Core-owned name metadata.
    settings.profiles[0].nameKey = None;
    changed.saveTerminalProfileSettings(settings).unwrap();
    let mut renamed = changed.terminalProfileSettings().unwrap();
    assert!(renamed.profiles[0].nameKey.is_some());
    renamed.profiles[0].name = "My shell".into();
    changed.saveTerminalProfileSettings(renamed).unwrap();
    let renamed = changed.terminalProfileSettings().unwrap();
    assert_eq!(renamed.profiles[0].nameKey, None);
    assert_eq!(renamed.profiles[0].name, "My shell");
    let restarted = ProfileTerminalHost::new(Arc::new(TestTerminal::default()), storage);
    assert_eq!(restarted.terminalProfileSettings().unwrap(), renamed);
}

/// Legacy name ownership is inferred once and persisted independently of UI locale.
#[test]
fn legacy_profiles_migrate_only_untouched_defaults_once() {
    let storage = Arc::new(MemoryStorage::default());
    storage.writeBytes(TERMINAL_PROFILES_PATH, br#"{
        "revision": 0,
        "defaultProfileId": "builtin_0",
        "profiles": [
            {"id":"builtin_0", "name":"native", "terminal":"native", "terminalType":"shell", "options":{}},
            {"id":"builtin_1", "name":"My custom terminal", "terminal":"alternate", "terminalType":"shell", "options":{}},
            {"id":"user_native", "name":"native", "terminal":"native", "terminalType":"shell", "options":{}}
        ]
    }"#).unwrap();

    let registry = ProfileTerminalHost::new(Arc::new(TestTerminal::default()), storage.clone());
    let mut migrated = registry.terminalProfileSettings().unwrap();
    assert_eq!(migrated.schemaVersion, 1);
    assert_eq!(migrated.revision, 1);
    assert!(migrated.profiles[0].nameKey.is_some());
    assert_eq!(migrated.profiles[1].name, "My custom terminal");
    assert_eq!(migrated.profiles[1].nameKey, None);
    assert_eq!(migrated.profiles[2].nameKey, None);
    assert_eq!(
        TerminalProfileSettings::fromBytes(&storage.readBytes(TERMINAL_PROFILES_PATH).unwrap())
            .unwrap(),
        migrated
    );

    // Renaming a built-in to another host's fallback remains a custom name.
    migrated.profiles[1].name = "alternate".into();
    registry.saveTerminalProfileSettings(migrated).unwrap();
    let current = registry.terminalProfileSettings().unwrap();
    let restarted = ProfileTerminalHost::new(Arc::new(TestTerminal::default()), storage);
    assert_eq!(restarted.terminalProfileSettings().unwrap(), current);
    assert_eq!(current.profiles[1].nameKey, None);
}

/// A failed migration leaves the original bytes available for an explicit retry.
#[test]
fn legacy_migration_storage_failure_preserves_the_original_registry() {
    let storage = Arc::new(MemoryStorage::default());
    let legacy = br#"{
        "revision":7, "defaultProfileId":"builtin_0", "profiles":[
            {"id":"builtin_0", "name":"native", "terminal":"native", "terminalType":"shell", "options":{}}
        ]
    }"#;
    storage.writeBytes(TERMINAL_PROFILES_PATH, legacy).unwrap();
    storage.1.store(true, Ordering::Relaxed);
    let registry = ProfileTerminalHost::new(Arc::new(TestTerminal::default()), storage.clone());
    assert!(registry
        .terminalProfileSettings()
        .unwrap_err()
        .message
        .contains("storage is full"));
    assert_eq!(storage.readBytes(TERMINAL_PROFILES_PATH).unwrap(), legacy);
    storage.1.store(false, Ordering::Relaxed);
    let migrated = registry.terminalProfileSettings().unwrap();
    assert_eq!(migrated.revision, 8);
    assert_eq!(migrated.schemaVersion, 1);
    assert!(migrated.profiles[0].nameKey.is_some());
}
