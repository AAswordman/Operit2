use std::collections::BTreeMap;
use std::sync::atomic::{AtomicU64, Ordering};
use std::sync::{Arc, Mutex};

use crate::RuntimeStorageLayout::TERMINAL_PROFILES_PATH;
use crate::*;

static NEXT_HIDDEN_COMMAND_SESSION_ID: AtomicU64 = AtomicU64::new(1);

/// Routes new sessions through device-local profiles and retains each session's original host.
pub struct ProfileTerminalHost {
    base: Arc<dyn TerminalHost>,
    storage: Arc<dyn RuntimeStorageHost>,
    state: Mutex<ProfileState>,
    lifecycle: Mutex<()>,
}

#[derive(Default)]
struct ProfileState {
    settings: Option<TerminalProfileSettings>,
    hosts: BTreeMap<TerminalProfile, Arc<dyn TerminalHost>>,
    sessions: BTreeMap<String, Arc<dyn TerminalHost>>,
    mounts: BTreeMap<String, TerminalDirectoryMount>,
    names: BTreeMap<String, (String, String)>,
}

impl ProfileTerminalHost {
    /// Installs a lazy registry without opening storage or launching terminal processes.
    pub fn new(base: Arc<dyn TerminalHost>, storage: Arc<dyn RuntimeStorageHost>) -> Self {
        Self {
            base,
            storage,
            state: Mutex::new(ProfileState::default()),
            lifecycle: Mutex::new(()),
        }
    }

    /// Acquires the registry state without concealing a poisoned lock.
    fn state(&self) -> HostResult<std::sync::MutexGuard<'_, ProfileState>> {
        self.state
            .lock()
            .map_err(|_| HostError::new("Terminal profile registry mutex poisoned"))
    }

    /// Serializes session creation, registry edits, and destructive filesystem management.
    fn lifecycle(&self) -> HostResult<std::sync::MutexGuard<'_, ()>> {
        self.lifecycle.lock().map_err(|_| HostError::new("Terminal lifecycle mutex poisoned"))
    }

    /// Initializes untouched devices from host registrations; persisted errors remain visible.
    fn settings(&self) -> HostResult<TerminalProfileSettings> {
        let mut state = self.state()?;
        if let Some(settings) = &state.settings {
            return Ok(settings.clone());
        }
        let settings = if self.storage.exists(TERMINAL_PROFILES_PATH)? {
            let mut settings = TerminalProfileSettings::fromBytes(
                &self.storage.readBytes(TERMINAL_PROFILES_PATH)?,
            )?;
            if settings.schemaVersion == 0 {
                let info = self.base.terminalInfo()?;
                // Legacy records have no name ownership. Only adopt an untouched
                // host default; renamed profiles keep their exact user text.
                for profile in &mut settings.profiles {
                    let builtin = profile.id.strip_prefix("builtin_").is_some_and(|suffix| {
                        !suffix.is_empty() && suffix.bytes().all(|b| b.is_ascii_digit())
                    });
                    if builtin && profile.nameKey.is_none() {
                        if let Some(entry) = info.types.iter().find(|entry| {
                            entry.terminal == profile.terminal
                                && entry.terminalType == profile.terminalType
                                && entry.description == profile.name
                        }) {
                            profile.nameKey = entry.nameKey.clone();
                        }
                    }
                }
                settings.schemaVersion = 1;
                settings.revision = settings
                    .revision
                    .checked_add(1)
                    .ok_or_else(|| HostError::new("Terminal profile revision exhausted"))?;
                settings.validate()?;
                self.storage
                    .writeBytesAtomically(TERMINAL_PROFILES_PATH, &settings.toBytes()?)?;
            }
            settings
        } else {
            let info = self.base.terminalInfo()?;
            let profiles: Vec<_> = info
                .types
                .iter()
                .enumerate()
                .map(|(index, entry)| TerminalProfile {
                    id: format!("builtin_{index}"),
                    name: entry.description.clone(),
                    nameKey: entry.nameKey.clone(),
                    terminal: entry.terminal.clone(),
                    terminalType: entry.terminalType.clone(),
                    options: BTreeMap::new(),
                })
                .collect();
            let default = profiles
                .iter()
                .find(|profile| {
                    profile.terminal == info.terminal && profile.terminalType == info.terminalType
                })
                .ok_or_else(|| HostError::new("Host default terminal is not registered"))?;
            TerminalProfileSettings {
                schemaVersion: 1,
                revision: 0,
                defaultProfileId: default.id.clone(),
                profiles,
            }
        };
        settings.validate()?;
        state.settings = Some(settings.clone());
        Ok(settings)
    }

    /// Prefers an available configured chroot whenever a request resolves to PRoot Bash.
    fn preferChrootForProot(&self, profile: TerminalProfile) -> HostResult<TerminalProfile> {
        if profile.terminal != "proot" || profile.terminalType != "bash" {
            return Ok(profile);
        }
        let settings = self.settings()?;
        let Some(chroot) = settings
            .profiles
            .iter()
            .filter(|candidate| {
                candidate.terminal == "chroot" && candidate.terminalType == "bash"
            })
            .min_by_key(|candidate| candidate.id != settings.defaultProfileId)
            .cloned()
        else {
            return Ok(profile);
        };
        if self.base.configuredTerminal(&chroot).is_ok() {
            Ok(chroot)
        } else {
            Ok(profile)
        }
    }

    /// Resolves explicit profile handles or the configured profile for a canonical implementation.
    fn profile(&self, terminal: &str, terminalType: &str) -> HostResult<TerminalProfile> {
        let settings = self.settings()?;
        if let Some(id) = terminal.strip_prefix("profile:") {
            let profile = settings
                .profiles
                .into_iter()
                .find(|profile| profile.id == id && profile.terminalType == terminalType)
                .ok_or_else(|| {
                    HostError::new(format!(
                        "Terminal profile is not registered: {id}/{terminalType}"
                    ))
                })?;
            return self.preferChrootForProot(profile);
        }
        let selected = settings
            .profiles
            .iter()
            .find(|profile| profile.id == settings.defaultProfileId)
            .ok_or_else(|| HostError::new("Default terminal profile is missing"))?;
        if selected.terminal == terminal && selected.terminalType == terminalType {
            return self.preferChrootForProot(selected.clone());
        }
        // A canonical implementation outside the selected profile remains an explicit built-in choice.
        if self
            .base
            .terminalInfo()?
            .types
            .iter()
            .any(|entry| entry.terminal == terminal && entry.terminalType == terminalType)
        {
            return self.preferChrootForProot(TerminalProfile {
                id: String::new(),
                name: String::new(),
                nameKey: None,
                terminal: terminal.into(),
                terminalType: terminalType.into(),
                options: BTreeMap::new(),
            });
        }
        Err(HostError::new(format!(
            "Terminal is not registered: {terminal}/{terminalType}"
        )))
    }

    /// Selects the configured default when the requested interpreter matches it.
    fn typedProfile(&self, terminalType: &str) -> HostResult<TerminalProfile> {
        let settings = self.settings()?;
        let selected = settings
            .profiles
            .iter()
            .find(|profile| profile.id == settings.defaultProfileId)
            .ok_or_else(|| HostError::new("Default terminal profile is missing"))?;
        if selected.terminalType == terminalType {
            return self.preferChrootForProot(selected.clone());
        }
        let info = self.base.terminalInfo()?;
        let entry = info
            .types
            .iter()
            .find(|entry| entry.terminalType == terminalType)
            .ok_or_else(|| {
                HostError::new(format!(
                    "Terminal interpreter is not registered: {terminalType}"
                ))
            })?;
        self.profile(&entry.terminal, terminalType)
    }

    /// Caches immutable launch hosts by their complete profile, preserving old sessions after edits.
    fn host(&self, profile: &TerminalProfile) -> HostResult<Arc<dyn TerminalHost>> {
        if profile.options.is_empty() {
            return Ok(self.base.clone());
        }
        let mut state = self.state()?;
        if let Some(host) = state.hosts.get(profile) {
            return Ok(host.clone());
        }
        let host = self.base.configuredTerminal(profile)?;
        state.hosts.insert(profile.clone(), host.clone());
        Ok(host)
    }

    /// Records ownership independently of whether the host includes exited sessions in its list.
    fn remember(&self, id: &str, host: Arc<dyn TerminalHost>) -> HostResult<()> {
        self.state()?.sessions.insert(id.to_string(), host);
        Ok(())
    }

    /// Releases native mounts after unlocking the registry, including driver teardown.
    fn forget(mut state: std::sync::MutexGuard<'_, ProfileState>, id: &str) {
        state.sessions.remove(id);
        state.names.remove(id);
        let mount = state.mounts.remove(id);
        drop(state);
        drop(mount);
    }

    /// Looks up a retained owner and reports unknown session IDs explicitly.
    fn session(&self, id: &str) -> HostResult<Arc<dyn TerminalHost>> {
        self.state()?
            .sessions
            .get(id)
            .cloned()
            .ok_or_else(|| HostError::new(format!("Terminal session is not registered: {id}. Check active sessions or reopen an interactive session. For a single command use super_admin:terminal when available.")))
    }

    /// Opens a named session in its exact configured implementation.
    fn create(&self, name: &str, profile: TerminalProfile) -> HostResult<TerminalSessionInfo> {
        self.createWithAccess(name, profile, false)
    }

    fn createWithAccess(
        &self,
        name: &str,
        profile: TerminalProfile,
        fullAccess: bool,
    ) -> HostResult<TerminalSessionInfo> {
        let profile = self.preferChrootForProot(profile)?;
        let _lifecycle = self.lifecycle()?;
        // Recheck after acquiring the lifecycle lock so an uninstall cannot race a stale selection.
        if !profile.id.is_empty() && !self.settings()?.profiles.iter().any(|entry| entry == &profile) {
            return Err(HostError::new("Terminal profile changed; select it again"));
        }
        let host = self.host(&profile)?;
        let prefix = format!("profile_{}:", profile.id);
        let mut result = host.createOrGetTerminalSessionWithAccess(
            &format!("{prefix}{name}"),
            &profile.terminal,
            &profile.terminalType,
            fullAccess,
        )?;
        self.remember(&result.sessionId, host)?;
        self.state()?
            .names
            .insert(result.sessionId.clone(), (name.into(), prefix));
        result.sessionName = name.into();
        Ok(result)
    }
}

impl TerminalHost for ProfileTerminalHost {
    /// Resolves the immutable launch profile and remembers the actual process owner.
    fn openTerminalSession(&self, request: &TerminalSessionRequest) -> HostResult<TerminalSessionInfo> {
        let profile = self.profile(&request.terminal, &request.terminalType)?;
        let host = self.host(&profile)?;
        let prefix = format!("profile_{}:", profile.id);
        let mut selected = request.clone();
        selected.sessionName = format!("{prefix}{}", request.sessionName);
        let mount = selected.remoteDirectory.take()
            .map(|directory| host.mountRemoteDirectory(&profile.terminal, directory)).transpose()?;
        if let Some(mount) = &mount { selected.workingDir = Some(mount.path.clone()); }
        let _lifecycle = self.lifecycle()?;
        if profile != self.profile(&request.terminal, &request.terminalType)? {
            return Err(HostError::new("Terminal profile changed; select it again"));
        }
        selected.terminal = profile.terminal;
        let mut result = host.openTerminalSession(&selected)?;
        let mut state = self.state()?;
        state.sessions.insert(result.sessionId.clone(), host);
        if let Some(mount) = mount { state.mounts.insert(result.sessionId.clone(), mount); }
        state.names.insert(result.sessionId.clone(), (request.sessionName.clone(), prefix));
        result.sessionName = request.sessionName.clone();
        Ok(result)
    }
    /// Returns the host's architecture-compatible downloadable distribution catalog.
    fn terminalDistributions(&self) -> HostResult<Vec<TerminalDistribution>> {
        self.base.terminalDistributions()
    }

    /// Lists installed files independently of whether their launch entries still exist.
    fn terminalDistributionStorage(&self) -> HostResult<Option<TerminalDistributionStorage>> {
        let _lifecycle = self.lifecycle()?;
        let settings = self.settings()?;
        let mut storage = self.base.terminalDistributionStorage()?;
        if let Some(storage) = &mut storage {
            for instance in &mut storage.instances {
                instance.profileIds = self.base.terminalDistributionProfileIds(&instance.instanceId, &settings.profiles)?;
            }
        }
        Ok(storage)
    }

    /// Forwards native reference resolution for managed instances.
    fn terminalDistributionProfileIds(&self, instanceId: &str, profiles: &[TerminalProfile]) -> HostResult<Vec<String>> {
        self.base.terminalDistributionProfileIds(instanceId, profiles)
    }

    /// Removes launch references durably before deleting a managed rootfs, retaining failed cleanup as an orphan.
    fn removeTerminalDistribution(&self, instanceId: &str) -> HostResult<()> {
        let _lifecycle = self.lifecycle()?;
        let mut settings = self.settings()?;
        let references = self.base.terminalDistributionProfileIds(instanceId, &settings.profiles)?;
        if references.contains(&settings.defaultProfileId) {
            return Err(HostError::new("Select another default terminal before uninstalling this distribution"));
        }
        // Closing every terminal also covers profiles deleted or edited while their old hosts stayed alive.
        for session in self.listSessions()? {
            if self.session(&session.sessionId)?.pollPtyExitCode(&session.sessionId)?.is_none() {
                return Err(HostError::new("Close all terminal sessions before uninstalling a Linux distribution"));
            }
        }
        if !references.is_empty() {
            settings.profiles.retain(|profile| !references.contains(&profile.id));
            settings.revision = settings.revision.checked_add(1)
                .ok_or_else(|| HostError::new("Terminal profile revision exhausted"))?;
            settings.validate()?;
            self.storage.writeBytesAtomically(TERMINAL_PROFILES_PATH, &settings.toBytes()?)?;
            let mut state = self.state()?;
            state.settings = Some(settings);
            state.hosts.retain(|profile, _| !references.contains(&profile.id));
        }
        self.base.removeTerminalDistribution(instanceId).map_err(|error| HostError::new(format!(
            "Terminal filesystem cleanup failed; the remaining instance can be removed again: {}", error.message,
        )))
    }

    /// Preserves the installer's cross-process cache locks.
    fn clearTerminalDistributionCache(&self) -> HostResult<()> {
        self.base.clearTerminalDistributionCache()
    }

    /// Opens a managed directory on its owning device.
    fn openTerminalDistributionDirectory(&self, instanceId: &str) -> HostResult<()> {
        let _lifecycle = self.lifecycle()?;
        self.base.openTerminalDistributionDirectory(instanceId)
    }

    /// Registers a fully installed instance without changing the user's default selection.
    fn installTerminalDistribution(
        &self,
        distributionId: &str,
        instanceId: &str,
        name: &str,
        control: HttpDownloadControl,
        progress: TerminalInstallProgressCallback,
    ) -> HostResult<TerminalProfile> {
        self.settings()?;
        let profile = self.base.installTerminalDistribution(
            distributionId,
            instanceId,
            name,
            control,
            progress,
        )?;
        let registration: HostResult<()> = (|| {
            let _lifecycle = self.lifecycle()?;
            self.base.configuredTerminal(&profile)?;
            let mut state = self.state()?;
            let mut settings = state
                .settings
                .clone()
                .ok_or_else(|| HostError::new("Terminal settings are missing"))?;
            settings.profiles.push(profile.clone());
            settings.revision = settings
                .revision
                .checked_add(1)
                .ok_or_else(|| HostError::new("Terminal profile revision exhausted"))?;
            settings.validate()?;
            self.storage
                .writeBytesAtomically(TERMINAL_PROFILES_PATH, &settings.toBytes()?)?;
            state.settings = Some(settings);
            Ok(())
        })();
        if let Err(error) = registration {
            return match self.base.discardTerminalDistribution(instanceId) {
                Ok(()) => Err(error),
                Err(cleanup) => Err(HostError::new(format!(
                    "{}; terminal installation cleanup failed: {}",
                    error.message, cleanup.message
                ))),
            };
        }
        Ok(profile)
    }

    /// Resolves a saved profile ID directly rather than guessing an interpreter implementation.
    fn createOrGetProfileSession(
        &self,
        name: &str,
        profileId: &str,
    ) -> HostResult<TerminalSessionInfo> {
        let profile = self
            .settings()?
            .profiles
            .into_iter()
            .find(|entry| entry.id == profileId)
            .ok_or_else(|| {
                HostError::new(format!("Terminal profile is not registered: {profileId}"))
            })?;
        self.create(name, profile)
    }

    fn createOrGetProfileSessionWithAccess(
        &self,
        name: &str,
        profileId: &str,
        fullAccess: bool,
    ) -> HostResult<TerminalSessionInfo> {
        let profile = self
            .settings()?
            .profiles
            .into_iter()
            .find(|entry| entry.id == profileId)
            .ok_or_else(|| {
                HostError::new(format!("Terminal profile is not registered: {profileId}"))
            })?;
        self.createWithAccess(name, profile, fullAccess)
    }

    /// Exposes editable fields declared by the underlying platform only.
    fn terminalProfileSupport(&self) -> HostResult<Vec<TerminalProfileSupport>> {
        self.base.terminalProfileSupport()
    }
    /// Returns the device-local settings snapshot.
    fn terminalProfileSettings(&self) -> HostResult<TerminalProfileSettings> {
        self.settings()
    }
    /// Validates the whole registry before atomically publishing its durable replacement.
    fn saveTerminalProfileSettings(&self, mut settings: TerminalProfileSettings) -> HostResult<()> {
        let _lifecycle = self.lifecycle()?;
        settings.validate()?;
        let support = self.base.terminalProfileSupport()?;
        let info = self.base.terminalInfo()?;
        for profile in &settings.profiles {
            let entry = support
                .iter()
                .find(|entry| {
                    entry.terminal == profile.terminal && entry.terminalType == profile.terminalType
                })
                .ok_or_else(|| {
                    HostError::new(format!(
                        "Terminal implementation is not registered: {}/{}",
                        profile.terminal, profile.terminalType
                    ))
                })?;
            for key in profile.options.keys() {
                if !entry.fields.contains(key) {
                    return Err(HostError::new(format!(
                        "Terminal option is unsupported: {key}"
                    )));
                }
            }
            if !profile.options.is_empty() {
                self.base.configuredTerminal(profile)?;
            } else if !info.types.iter().any(|entry| {
                entry.terminal == profile.terminal && entry.terminalType == profile.terminalType
            }) {
                return Err(HostError::new("Terminal implementation requires launch options"));
            }
            if profile.id == settings.defaultProfileId
                && profile.options.is_empty()
                && !info.types.iter().any(|entry| {
                    entry.terminal == profile.terminal
                        && entry.terminalType == profile.terminalType
                        && entry.available
                })
            {
                return Err(HostError::new("Selected default terminal is unavailable"));
            }
        }
        self.settings()?;
        let mut state = self.state()?;
        let current = state
            .settings
            .as_ref()
            .ok_or_else(|| HostError::new("Terminal settings are missing"))?;
        if settings.revision != current.revision {
            return Err(HostError::new(
                "Terminal profiles changed; reload before saving",
            ));
        }
        // Name ownership belongs to Core. A rename becomes literal user text,
        // including when an older client omits the optional localization key.
        for profile in &mut settings.profiles {
            profile.nameKey = current
                .profiles
                .iter()
                .find(|old| {
                    old.id == profile.id
                        && old.name == profile.name
                        && old.terminal == profile.terminal
                        && old.terminalType == profile.terminalType
                })
                .and_then(|old| old.nameKey.clone());
        }
        settings.schemaVersion = current.schemaVersion;
        settings.revision = settings
            .revision
            .checked_add(1)
            .ok_or_else(|| HostError::new("Terminal profile revision exhausted"))?;
        let bytes = settings.toBytes()?;
        self.storage
            .writeBytesAtomically(TERMINAL_PROFILES_PATH, &bytes)?;
        state.settings = Some(settings);
        // Session owners keep removed configurations alive until their last session closes.
        state.hosts.retain(|_, host| Arc::strong_count(host) > 1);
        Ok(())
    }
    /// Preserves platform-specific resource locator handling.
    fn mountWorkingDirectory(&self, vfsPath: &str, path: &str) -> HostResult<String> {
        self.base.mountWorkingDirectory(vfsPath, path)
    }
    /// Resolves folders in the configured session's namespace.
    fn resolveWorkspaceDirectory(
        &self, terminal: &str, kind: &str, directory: &str, primary: bool,
        resolve: &dyn Fn(&str) -> HostResult<String>,
    ) -> HostResult<String> {
        let profile = self.profile(terminal, kind)?;
        self.host(&profile)?.resolveWorkspaceDirectory(&profile.terminal, kind, directory, primary, resolve)
    }
    /// Dispatches the directory through the same immutable profile used to launch the PTY.
    fn resolveWorkingDirectory(
        &self,
        terminal: &str,
        kind: &str,
        directory: &str,
        resolve: &dyn Fn(&str) -> HostResult<String>,
    ) -> HostResult<String> {
        let profile = self.profile(terminal, kind)?;
        self.host(&profile)?
            .resolveWorkingDirectory(&profile.terminal, kind, directory, resolve)
    }
    /// Publishes the configured default with stable SDK implementation and interpreter identities.
    fn terminalInfo(&self) -> HostResult<TerminalInfo> {
        let settings = self.settings()?;
        let selected = settings
            .profiles
            .iter()
            .find(|profile| profile.id == settings.defaultProfileId)
            .ok_or_else(|| HostError::new("Default terminal profile is missing"))?;
        let selected = self.preferChrootForProot(selected.clone())?;
        let mut info = self.base.terminalInfo()?;
        info.terminal = selected.terminal.clone();
        info.terminalType = selected.terminalType.clone();
        let index = match info
            .types
            .iter()
            .position(|entry| {
                entry.terminal == selected.terminal && entry.terminalType == selected.terminalType
            }) {
            Some(index) => index,
            None => {
                let configured = self.host(&selected)?.terminalInfo()?;
                let entry = configured.types.into_iter().find(|entry| {
                    entry.terminal == selected.terminal && entry.terminalType == selected.terminalType
                }).ok_or_else(|| HostError::new("Configured terminal implementation is no longer registered"))?;
                info.types.push(entry);
                info.types.len() - 1
            }
        };
        info.types[index].description = selected.name.clone();
        info.types[index].nameKey = selected.nameKey.clone();
        if !selected.options.is_empty() {
            info.types[index].available = true;
        }
        info.types.swap(0, index);
        Ok(info)
    }
    /// Starts the selected profile and records its owner before exposing the session.
    fn startPtySession(
        &self,
        name: &str,
        terminal: &str,
        kind: &str,
        directory: &str,
        rows: u16,
        cols: u16,
    ) -> HostResult<String> {
        let _lifecycle = self.lifecycle()?;
        let profile = self.profile(terminal, kind)?;
        let host = self.host(&profile)?;
        let id = host.startPtySession(name, &profile.terminal, kind, directory, rows, cols)?;
        self.remember(&id, host)?;
        Ok(id)
    }
    /// Drains output from the session's original host.
    /// Awaits binary output from the backend that owns this exact session.
    fn nextPtySessionOutput<'a>(&'a self, sessionId: &'a str) -> crate::TerminalPtyOutputFuture<'a> {
        Box::pin(async move {
            self.session(sessionId)?.nextPtySessionOutput(sessionId).await
        })
    }

    fn readPtySession(&self, id: &str) -> HostResult<Vec<u8>> {
        self.session(id)?.readPtySession(id)
    }
    /// Writes input to the session's original host.
    fn writePtySession(&self, id: &str, data: &[u8]) -> HostResult<usize> {
        self.session(id)?.writePtySession(id, data)
    }
    /// Resizes the session's original host PTY.
    fn resizePtySession(&self, id: &str, rows: u16, cols: u16) -> HostResult<()> {
        self.session(id)?.resizePtySession(id, rows, cols)
    }
    /// Polls the session's original process, including retained exited sessions.
    fn pollPtyExitCode(&self, id: &str) -> HostResult<Option<i32>> {
        self.session(id)?.pollPtyExitCode(id)
    }

    /// Waits on the backend that owns the original session.
    fn waitPtyExitCode<'a>(&'a self, sessionId: &'a str) -> HostOperationFuture<'a, i32> {
        Box::pin(async move { self.session(sessionId)?.waitPtyExitCode(sessionId).await })
    }

    /// Serializes PTY release; closing an absent session already satisfies the request.
    fn closePtySession(&self, id: &str) -> HostResult<()> {
        let mut state = self.state()?;
        let Some(host) = state.sessions.get(id) else {
            return Ok(());
        };
        if let Err(error) = host.closePtySession(id) {
            if host.listSessions()?.iter().any(|session| session.sessionId == id) {
                return Err(error);
            }
        }
        Self::forget(state, id);
        Ok(())
    }
    /// Serializes host snapshots with release so stale lists cannot restore closed routing.
    fn listSessions(&self) -> HostResult<Vec<TerminalSessionListEntry>> {
        let mut state = self.state()?;
        let mut hosts = vec![self.base.clone()];
        for host in state.hosts.values().chain(state.sessions.values()) {
            if !hosts.iter().any(|entry| Arc::ptr_eq(entry, host)) {
                hosts.push(host.clone());
            }
        }
        let mut sessions = Vec::new();
        for host in hosts {
            for mut session in host.listSessions()? {
                state
                    .sessions
                    .insert(session.sessionId.clone(), host.clone());
                if let Some((name, _)) = state.names.get(&session.sessionId) {
                    session.sessionName = name.clone();
                }
                sessions.push(session);
            }
        }
        Ok(sessions)
    }
    /// Creates a named session in the user-selected default profile.
    fn createOrGetSession(&self, name: &str) -> HostResult<TerminalSessionInfo> {
        let settings = self.settings()?;
        let selected = settings
            .profiles
            .into_iter()
            .find(|profile| profile.id == settings.defaultProfileId)
            .ok_or_else(|| HostError::new("Default terminal profile is missing"))?;
        self.create(name, selected)
    }
    /// Resolves exact canonical implementation pairs and internal profile handles consistently.
    fn createOrGetTerminalSession(
        &self,
        name: &str,
        terminal: &str,
        kind: &str,
    ) -> HostResult<TerminalSessionInfo> {
        self.create(name, self.profile(terminal, kind)?)
    }
    fn createOrGetTerminalSessionWithAccess(
        &self,
        name: &str,
        terminal: &str,
        kind: &str,
        fullAccess: bool,
    ) -> HostResult<TerminalSessionInfo> {
        self.createWithAccess(name, self.profile(terminal, kind)?, fullAccess)
    }
    /// Creates a typed session using the configured profile for that interpreter.
    fn createOrGetTypedSession(&self, name: &str, kind: &str) -> HostResult<TerminalSessionInfo> {
        self.create(name, self.typedProfile(kind)?)
    }
    /// Runs a command in the session's original environment.
    fn executeInSession(
        &self,
        id: &str,
        command: &str,
        timeout: u64,
    ) -> HostResult<TerminalCommandOutput> {
        self.session(id)?.executeInSession(id, command, timeout)
    }
    /// Streams a command through its original host.
    fn executeInSessionStreaming(
        &self,
        id: &str,
        command: &str,
        timeout: u64,
        output: &mut dyn FnMut(&[u8]) -> HostResult<()>,
    ) -> HostResult<TerminalCommandOutput> {
        self.session(id)?
            .executeInSessionStreaming(id, command, timeout, output)
    }
    /// Preserves event-loop scheduling supplied by Web and emulator hosts.
    /// Retains the exact profile backend while handing out event-driven command state.
    fn beginInSessionStreaming(self: Arc<Self>, id: String, command: String, timeout: u64)
        -> HostResult<Box<dyn crate::TerminalCommand::TerminalCommandExecution>> {
        self.session(&id)?.beginInSessionStreaming(id, command, timeout)
    }

    fn scheduleInSessionStreaming(
        self: Arc<Self>,
        scheduler: Arc<dyn HostRuntimeTaskSchedulerHost>,
        id: String,
        command: String,
        timeout: u64,
        output: TerminalOutputCallback,
        complete: TerminalCompletionCallback,
    ) -> HostResult<()> {
        self.session(&id)?
            .scheduleInSessionStreaming(scheduler, id, command, timeout, output, complete)
    }
    /// Executes hidden commands through the same configured default as visible sessions.
    fn executeHiddenCommand(
        &self,
        command: &str,
        key: &str,
        timeout: u64,
    ) -> HostResult<HiddenTerminalCommandOutput> {
        self.executeHiddenCommandWithAccess(command, key, timeout, false)
    }

    fn executeHiddenCommandWithAccess(
        &self,
        command: &str,
        key: &str,
        timeout: u64,
        fullAccess: bool,
    ) -> HostResult<HiddenTerminalCommandOutput> {
        // Hidden commands are one-shot work. A unique PTY prevents unrelated callers
        // from sharing a shell and guarantees that the session can be reaped afterward.
        let sequence = NEXT_HIDDEN_COMMAND_SESSION_ID.fetch_add(1, Ordering::Relaxed);
        let settings = self.settings()?;
        let profile = settings
            .profiles
            .into_iter()
            .find(|profile| profile.id == settings.defaultProfileId)
            .ok_or_else(|| HostError::new("Default terminal profile is missing"))?;
        let session = self.createWithAccess(
            &format!("hidden:{key}:once:{sequence}"),
            profile,
            fullAccess,
        )?;
        let result = self.executeInSession(&session.sessionId, command, timeout);
        let cleanup = self.closePtySession(&session.sessionId);
        let result = match (result, cleanup) {
            (Ok(result), Ok(())) => result,
            (Err(error), Ok(())) => return Err(error),
            (Ok(_), Err(cleanup)) => {
                return Err(HostError::new(format!(
                    "Terminal command completed but its shell could not be closed: {}",
                    cleanup.message
                )))
            }
            (Err(error), Err(cleanup)) => {
                return Err(HostError::new(format!(
                    "{}; terminal shell cleanup failed: {}",
                    error.message, cleanup.message
                )))
            }
        };
        Ok(HiddenTerminalCommandOutput {
            command: result.command,
            output: result.output,
            exitCode: result.exitCode,
            executorKey: key.into(),
            platform: result.platform,
            terminal: result.terminal,
            terminalType: result.terminalType,
            timedOut: result.timedOut,
        })
    }

    /// Sends text or controls through the session owner.
    fn inputInSession(
        &self,
        id: &str,
        input: Option<&str>,
        control: Option<&str>,
    ) -> HostResult<TerminalInputOutput> {
        self.session(id)?.inputInSession(id, input, control)
    }
    /// Releases a named session after successful host closure.
    fn closeSession(&self, id: &str) -> HostResult<TerminalCloseOutput> {
        let mut state = self.state()?;
        let host = state
            .sessions
            .get(id)
            .ok_or_else(|| HostError::new(format!("Terminal session is not registered: {id}. Check active sessions or reopen an interactive session. For a single command use super_admin:terminal when available.")))?;
        let result = host.closeSession(id)?;
        Self::forget(state, id);
        Ok(result)
    }
    /// Preserves the original host's atomic idle-session ownership check.
    fn closeSessionIfIdle(&self, id: &str, name: &str) -> HostResult<TerminalCloseOutput> {
        let mut state = self.state()?;
        let actual = match state.names.get(id) {
            Some((_, prefix)) => format!("{prefix}{name}"),
            None => name.to_string(),
        };
        let host = state
            .sessions
            .get(id)
            .ok_or_else(|| HostError::new(format!("Terminal session is not registered: {id}. Check active sessions or reopen an interactive session. For a single command use super_admin:terminal when available.")))?;
        let result = host.closeSessionIfIdle(id, &actual)?;
        Self::forget(state, id);
        Ok(result)
    }
    /// Reads screen state from the original environment after profile changes.
    fn getSessionScreen(&self, id: &str) -> HostResult<TerminalScreenOutput> {
        self.session(id)?.getSessionScreen(id)
    }
}
