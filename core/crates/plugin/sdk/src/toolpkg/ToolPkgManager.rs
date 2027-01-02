use std::collections::{BTreeMap, BTreeSet};
use std::hash::{Hash, Hasher};
use std::io::Read;
use std::sync::atomic::{AtomicUsize, Ordering as AtomicOrdering};
use std::sync::{Arc, Mutex};

use arc_swap::{ArcSwap, Guard};

use operit_vfs::VisualFileSystem::VisualFileSystem;
use serde_json::Value;

use crate::javascript::{JsExecutionCompletion, JsExecutionFuture, JsExecutionEngine, ToolPkgExecutionContext, ToolPkgTextResourceHost};
use crate::package::ToolPackage;
use crate::toolpkg::ToolPkgHooks::{ToolPkgHookDispatcher, ToolPkgHookInvocation};
use crate::toolpkg::ToolPkgParser::{
    ToolPkgContainerRuntime, ToolPkgDependencyIssue, ToolPkgLoadResult, ToolPkgManifestRequirement, ToolPkgSourceType, ToolPkgSubpackageRuntime,
};

fn container_activated(runtime: &ToolPkgContainerRuntime, enabled: impl Fn(&str) -> bool) -> bool {
    enabled(&runtime.packageName) || runtime.subpackages.iter().any(|child| enabled(&child.packageName))
}

fn dependency_version_matches(requirement: &ToolPkgManifestRequirement, version: &str) -> bool {
    [(requirement.minVersion.as_deref(), true), (requirement.maxVersion.as_deref(), false)]
        .into_iter().all(|(bound, minimum)| bound.is_none_or(|bound|
            operit_util::GithubReleaseUtil::GithubReleaseUtil::compareVersions(version, bound)
                .is_ok_and(|order| if minimum { order >= 0 } else { order <= 0 })))
}

/// Listener notified when the set of active ToolPkg containers changes.
pub type ToolPkgRuntimeChangeListener = Arc<dyn Fn(Vec<ToolPkgContainerRuntime>) + Send + Sync>;

/// Listener notified with container package names whose source fingerprint changed.
static TOOL_PKG_MANAGER_NEXT_IDENTITY: std::sync::atomic::AtomicU64 = std::sync::atomic::AtomicU64::new(1);

pub type ToolPkgCodeRevisionListener = Arc<dyn Fn(Vec<String>) + Send + Sync>;

/// Keeps a code-revision subscription active until dropped.
pub struct ToolPkgCodeRevisionSubscription {
    id: usize,
    listeners: Arc<Mutex<BTreeMap<usize, ToolPkgCodeRevisionListener>>>,
}

impl Drop for ToolPkgCodeRevisionSubscription {
    fn drop(&mut self) {
        if let Ok(mut listeners) = self.listeners.lock() {
            listeners.remove(&self.id);
        }
    }
}

/// Creates JavaScript engines used to execute ToolPkg hooks and UI scripts.
pub trait ToolPkgExecutionEngineFactory: Send + Sync {
    /// Creates one isolated JavaScript engine without a ToolPkg package environment.
    #[allow(non_snake_case)]
    fn createExecutionEngine(&self) -> JsExecutionCompletion<Result<Arc<dyn JsExecutionEngine>, String>>;

    /// Creates one isolated JavaScript engine for a ToolPkg execution context.
    #[allow(non_snake_case)]
    fn createToolPkgExecutionEngine(
        &self,
        context: ToolPkgExecutionContext,
    ) -> JsExecutionCompletion<Result<Arc<dyn JsExecutionEngine>, String>>;

    /// Acquires an isolated prepared engine for a package through asynchronous scheduling.
    #[allow(non_snake_case)]
    fn acquireToolPkgExecutionEngine(
        &self,
        context: ToolPkgExecutionContext,
    ) -> JsExecutionFuture<Result<Arc<dyn JsExecutionEngine>, String>>;
}

/// Resolves embedded ToolPkg archive bytes owned by the embedding application.
pub trait ToolPkgAssetSource: Send + Sync {
    /// Returns the bytes of one embedded ToolPkg archive by asset name.
    #[allow(non_snake_case)]
    fn toolPkgAssetBytes(&self, assetName: &str) -> Option<Vec<u8>>;
}

/// Associates one cached JavaScript engine with its owning ToolPkg container.
#[derive(Clone)]
struct ToolPkgExecutionEngineEntry {
    containerPackageName: String,
    engine: Arc<dyn JsExecutionEngine>,
    activeLeases: usize,
    /// Container-owned main realms survive the end of an individual invocation.
    containerOwned: bool,
}

/// Holds one execution lease until the associated asynchronous operation finishes or is cancelled.
pub struct ToolPkgExecutionEngineLease {
    manager: ToolPkgManager,
    contextKey: String,
    containerPackageName: String,
    engine: Arc<dyn JsExecutionEngine>,
}

impl Drop for ToolPkgExecutionEngineLease {
    /// Releases the execution lease after the caller stops owning the asynchronous operation.
    fn drop(&mut self) {
        self.manager
            .releaseExecutionEngineLease(&self.contextKey, &self.containerPackageName, Some(&self.engine));
    }
}

/// Tracks live engines and revocation generations together.
#[derive(Clone, Default)]
struct ToolPkgExecutionEngineRegistry {
    mainScripts: BTreeMap<String, String>,
    entries: BTreeMap<String, ToolPkgExecutionEngineEntry>,
    packageGenerations: BTreeMap<String, u64>,
    factoryGeneration: u64,
    closed: bool,
}

impl ToolPkgExecutionEngineRegistry {
    /// Returns the generations that must survive engine creation before publication.
    fn generation(&self, owner: &str) -> ExecutionEngineGeneration {
        (self.factoryGeneration, self.packageGeneration(owner))
    }

    /// Returns the current revocation generation for a container.
    fn packageGeneration(&self, owner: &str) -> u64 {
        self.packageGenerations.get(owner).copied().unwrap_or(0)
    }

    /// Removes matching entries for shutdown after the snapshot is published.
    fn detach(&mut self, should_remove: impl Fn(&ToolPkgExecutionEngineEntry) -> bool) -> Vec<Arc<dyn JsExecutionEngine>> {
        self.entries.extract_if(.., |_, entry| should_remove(entry))
            .map(|(_, entry)| entry.engine).collect()
    }

    /// Revokes contexts and cached sources for the selected containers.
    fn revokeContainers(&mut self, names: &[String]) -> Vec<Arc<dyn JsExecutionEngine>> {
        for name in names {
            self.mainScripts.remove(name);
            *self.packageGenerations.entry(name.clone()).or_insert(0) += 1;
        }
        self.detach(|entry| names.contains(&entry.containerPackageName))
    }
}

type ExecutionEngineGeneration = (u64, u64);

/// Holds catalog declarations and their prepared source fingerprints.
#[derive(Clone, Default)]
pub struct PreparedToolPkgRuntimeMaps {
    containers: BTreeMap<String, ToolPkgContainerRuntime>,
    subpackages: BTreeMap<String, ToolPkgSubpackageRuntime>,
    revisions: BTreeMap<String, Option<u64>>,
}

/// Publishes catalog declarations and execution generations together.
#[derive(Clone, Default)]
struct ToolPkgState {
    catalog: Arc<PreparedToolPkgRuntimeMaps>,
    engines: Arc<ToolPkgExecutionEngineRegistry>,
}

/// Manages loaded ToolPkg runtimes, resources, listeners, and execution engines.
#[derive(Clone)]
pub struct ToolPkgManager {
    state: Arc<ArcSwap<ToolPkgState>>,
    runtimeChangeListeners: Arc<ArcSwap<Vec<ToolPkgRuntimeChangeListener>>>,
    codeRevisionListeners: Arc<Mutex<BTreeMap<usize, ToolPkgCodeRevisionListener>>>,
    nextCodeRevisionListenerId: Arc<AtomicUsize>,
    identityId: u64,
    executionEngineFactory: Arc<dyn ToolPkgExecutionEngineFactory>,
    assetSource: Arc<dyn ToolPkgAssetSource>,
    filesystem: Arc<VisualFileSystem>,
}

impl ToolPkgManager {
    /// Creates a ToolPkg manager from application-supplied execution and asset interfaces.
    pub fn new(
        executionEngineFactory: Arc<dyn ToolPkgExecutionEngineFactory>,
        assetSource: Arc<dyn ToolPkgAssetSource>,
        filesystem: Arc<VisualFileSystem>,
    ) -> Self {
        Self {
            state: Arc::new(ArcSwap::from_pointee(ToolPkgState::default())),
            runtimeChangeListeners: Arc::new(ArcSwap::from_pointee(Vec::new())),
            codeRevisionListeners: Arc::new(Mutex::new(BTreeMap::new())),
            nextCodeRevisionListenerId: Arc::new(AtomicUsize::new(1)),
            identityId: TOOL_PKG_MANAGER_NEXT_IDENTITY.fetch_add(1, AtomicOrdering::Relaxed),            executionEngineFactory,
            assetSource,
            filesystem,
        }
    }

    /// Applies a pure transition and returns the result of the committed snapshot.
    fn updateState<R>(&self, change: impl Fn(&mut ToolPkgState) -> R) -> R {
        let mut previous = self.state.load_full();
        loop {
            let mut next = (*previous).clone();
            let result = change(&mut next);
            let observed = self.state.compare_and_swap(&previous, Arc::new(next));
            if Arc::ptr_eq(&previous, &observed) {
                return result;
            }
            previous = Guard::into_inner(observed);
        }
    }

    /// Replaces the JavaScript engine factory and destroys cached engines.
    #[allow(non_snake_case)]
    pub fn updateExecutionEngineFactory(
        &mut self,
        executionEngineFactory: Arc<dyn ToolPkgExecutionEngineFactory>,
    ) {
        self.removeExecutionEnginesMatching(|_| true, |registry| registry.factoryGeneration += 1);
        self.executionEngineFactory = executionEngineFactory;
    }

    /// Ends the owning Core lifetime, including in-flight and container-owned realms.
    /// The closed registry also rejects work scheduled before an identity/root switch.
    #[allow(non_snake_case)]
    pub fn shutdownExecutionEngines(&self) {
        self.removeExecutionEnginesMatching(|_| true, |registry| {
            registry.closed = true;
            registry.mainScripts.clear();
            registry.factoryGeneration += 1;
        });
    }

    /// Returns whether a package name belongs to a registered ToolPkg container.
    #[allow(non_snake_case)]
    pub fn isToolPkgContainer(&self, packageName: &str) -> bool {
        self.state.load().catalog.containers
            .contains_key(packageName.trim())
    }

    /// Returns whether a package name resolves to a ToolPkg subpackage.
    #[allow(non_snake_case)]
    pub fn hasSubpackage(&self, packageName: &str) -> bool {
        self.state.load().catalog.subpackages
            .contains_key(packageName.trim())
    }

    /// Returns all registered ToolPkg container runtimes in stable name order.
    #[allow(non_snake_case)]
    pub fn getToolPkgContainerRuntimes(&self) -> Vec<ToolPkgContainerRuntime> {
        let mut runtimes = self.state.load().catalog.containers
            .values()
            .cloned()
            .collect::<Vec<_>>();
        runtimes.sort_by(|left, right| left.packageName.cmp(&right.packageName));
        runtimes
    }

    /// Returns the registered ToolPkg container map keyed by package name.
    #[allow(non_snake_case)]
    pub fn getToolPkgContainerRuntimeMap(&self) -> BTreeMap<String, ToolPkgContainerRuntime> {
        self.state.load().catalog.containers
            .clone()
    }

    /// Returns the registered ToolPkg subpackage map keyed by package name.
    #[allow(non_snake_case)]
    pub fn getToolPkgSubpackageRuntimeMap(&self) -> BTreeMap<String, ToolPkgSubpackageRuntime> {
        self.state.load().catalog.subpackages
            .clone()
    }

    /// Returns one registered ToolPkg container runtime by package name.
    #[allow(non_snake_case)]
    pub fn getToolPkgContainerRuntime(
        &self,
        containerPackageName: &str,
    ) -> Option<ToolPkgContainerRuntime> {
        self.state.load().catalog.containers
            .get(containerPackageName.trim())
            .cloned()
    }

    /// Resolves one ToolPkg subpackage runtime by package name.
    #[allow(non_snake_case)]
    pub fn resolveToolPkgSubpackageRuntimeInternal(
        &self,
        packageName: &str,
    ) -> Option<ToolPkgSubpackageRuntime> {
        self.state.load().catalog.subpackages
            .get(packageName.trim())
            .cloned()
    }

    /// Validates whether a loaded ToolPkg can be registered without name conflicts.
    #[allow(non_snake_case)]
    pub fn canRegisterToolPkg(
        &self,
        loadResult: &ToolPkgLoadResult,
        availablePackages: &BTreeMap<String, ToolPackage>,
    ) -> bool {
        let state = self.state.load();
        let containers = &state.catalog.containers;
        let subpackages = &state.catalog.subpackages;
        Self::canRegisterToolPkgInRegistry(loadResult, availablePackages, &containers, &subpackages, None)
    }

    /// Validates an existing container replacement without changing the live registry.
    #[allow(non_snake_case)]
    pub fn canRegisterToolPkgReplacing(
        &self,
        oldContainerName: &str,
        loadResult: &ToolPkgLoadResult,
        availablePackages: &BTreeMap<String, ToolPackage>,
    ) -> bool {
        let state = self.state.load();
        let containers = &state.catalog.containers;
        let subpackages = &state.catalog.subpackages;
        containers.contains_key(oldContainerName) && Self::canRegisterToolPkgInRegistry(
            loadResult, availablePackages, &containers, &subpackages, Some(oldContainerName),
        )
    }

    /// Checks installs, replacements and scans against the same immutable ownership rules.
    #[allow(non_snake_case)]
    pub fn canRegisterToolPkgInRegistry(
        loadResult: &ToolPkgLoadResult,
        availablePackages: &BTreeMap<String, ToolPackage>,
        containers: &BTreeMap<String, ToolPkgContainerRuntime>,
        subpackages: &BTreeMap<String, ToolPkgSubpackageRuntime>,
        replacing: Option<&str>,
    ) -> bool {
        let canonicalName = |name: &str| {
            !name.is_empty() && name == name.trim() && !name.chars().any(char::is_control)
        };
        let containerName = loadResult.containerPackage.name.as_str();
        if !canonicalName(containerName)
            || loadResult.containerRuntime.packageName != containerName
            || replacing.is_some_and(|name| name != containerName)
        {
            return false;
        }
        let mut packageNames = BTreeSet::new();
        for package in &loadResult.subpackagePackages {
            let name = package.name.as_str();
            if !canonicalName(name) || name == containerName || !packageNames.insert(name) {
                return false;
            }
        }
        let mut runtimeNames = BTreeSet::new();
        for runtime in &loadResult.containerRuntime.subpackages {
            let name = runtime.packageName.as_str();
            if !canonicalName(name)
                || runtime.containerPackageName != containerName
                || !runtimeNames.insert(name)
            {
                return false;
            }
        }
        if packageNames != runtimeNames {
            return false;
        }
        if subpackages.contains_key(containerName)
            || (replacing.is_none() && (containers.contains_key(containerName)
                || availablePackages.contains_key(containerName)))
            || availablePackages.get(containerName)
                .is_some_and(|package| package.name != containerName)
        {
            return false;
        }
        let oldContainer = replacing.and_then(|name| containers.get(name));
        // Removed children must still belong to the installation being replaced.
        if oldContainer.is_some_and(|old| old.packageName != containerName || old.subpackages.iter().any(|child| {
            !canonicalName(&child.packageName) || child.containerPackageName != containerName
                || !subpackages.get(&child.packageName).is_some_and(|mapped|
                    mapped.packageName == child.packageName && mapped.containerPackageName == containerName)
                || containers.contains_key(&child.packageName)
                || availablePackages.get(&child.packageName).is_some_and(|package| package.name != child.packageName)
        })) {
            return false;
        }
        let oldChildNames: BTreeSet<_> = oldContainer.into_iter().flat_map(|old| &old.subpackages)
            .map(|child| child.packageName.as_str())
            .collect();
        for name in packageNames {
            let ownsPreviousChild = oldChildNames.contains(name);
            if containers.contains_key(name)
                || (subpackages.contains_key(name) && !ownsPreviousChild)
                || (availablePackages.contains_key(name) && !ownsPreviousChild)
                || availablePackages.get(name).is_some_and(|package| package.name != name)
            {
                return false;
            }
        }
        true
    }

    /// Registers a loaded ToolPkg and returns its executable subpackages.
    #[allow(non_snake_case)]
    pub fn registerToolPkg(&mut self, loadResult: ToolPkgLoadResult) -> Vec<ToolPackage> {
        let runtime = &loadResult.containerRuntime;
        let name = &loadResult.containerPackage.name;
        let revision = self.runtimeRevision(runtime);
        let (removed, codeChanged) = self.updateState(|state| {
            let catalog = Arc::make_mut(&mut state.catalog);
            let previousRevision = catalog.revisions.get(name).copied().flatten();
            let codeChanged = previousRevision.is_some() && previousRevision != revision && revision.is_some();
            catalog.revisions.insert(name.clone(), revision);
            catalog.containers.insert(name.clone(), runtime.clone());
            for child in &runtime.subpackages {
                catalog.subpackages.insert(child.packageName.clone(), child.clone());
            }
            (Arc::make_mut(&mut state.engines).revokeContainers(std::slice::from_ref(name)), codeChanged)
        });
        if codeChanged {
            self.emitCodeRevision(vec![name.clone()]);
        }
        for engine in removed { engine.destroy(); }
        loadResult.subpackagePackages
    }

    /// Removes a ToolPkg container and its subpackage runtime mappings.
    #[allow(non_snake_case)]
    pub fn removeToolPkgContainer(
        &mut self,
        containerPackageName: &str,
    ) -> Option<ToolPkgContainerRuntime> {
        let (runtime, removed) = self.updateState(|state| {
            let catalog = Arc::make_mut(&mut state.catalog);
            let runtime = catalog.containers.remove(containerPackageName.trim())?;
            for child in &runtime.subpackages {
                catalog.subpackages.remove(child.packageName.trim());
            }
            catalog.revisions.remove(&runtime.packageName);
            let removed = Arc::make_mut(&mut state.engines).revokeContainers(std::slice::from_ref(&runtime.packageName));
            Some((runtime, removed))
        })?;
        for engine in removed { engine.destroy(); }
        Some(runtime)
    }

    /// Preserves unchanged container realms; changed/removed sources revoke every owned context.
    #[allow(non_snake_case)]
    pub fn replaceRuntimeMaps(
        &mut self,
        containers: BTreeMap<String, ToolPkgContainerRuntime>,
        subpackageByPackageName: BTreeMap<String, ToolPkgSubpackageRuntime>,
    ) {
        let prepared = self.prepareRuntimeMaps(containers, subpackageByPackageName);
        for engine in self.publishRuntimeMaps(prepared) {
            engine.destroy();
        }
    }

    /// Reads source revisions without retaining the runtime owner's registry lock.
    #[allow(non_snake_case)]
    pub fn prepareRuntimeMaps(
        &self,
        containers: BTreeMap<String, ToolPkgContainerRuntime>,
        subpackages: BTreeMap<String, ToolPkgSubpackageRuntime>,
    ) -> PreparedToolPkgRuntimeMaps {
        let revisions = containers.iter()
            .map(|(name, runtime)| (name.clone(), self.runtimeRevision(runtime)))
            .collect::<BTreeMap<_, _>>();
        PreparedToolPkgRuntimeMaps { containers, subpackages, revisions }
    }

    /// Publishes declarations and detaches revoked engines for destruction after owner locks release.
    #[allow(non_snake_case)]
    pub fn publishRuntimeMaps(&mut self, prepared: PreparedToolPkgRuntimeMaps) -> Vec<Arc<dyn JsExecutionEngine>> {
        let prepared = Arc::new(prepared);
        let (retired, codeChanged) = self.updateState(|state| {
            let revoked = state.catalog.revisions.iter().filter_map(|(name, revision)| {
                (revision.is_none() || prepared.revisions.get(name) != Some(revision)).then(|| name.clone())
            }).collect::<Vec<_>>();
            let mut codeChanged = prepared.revisions.iter().filter_map(|(name, revision)| {
                match (state.catalog.revisions.get(name).copied().flatten(), *revision) {
                    (Some(previous), Some(current)) if previous != current => Some(name.clone()),
                    _ => None,
                }
            }).collect::<Vec<_>>();
            codeChanged.sort();
            state.catalog = prepared.clone();
            (Arc::make_mut(&mut state.engines).revokeContainers(&revoked), codeChanged)
        });
        if !codeChanged.is_empty() {
            self.emitCodeRevision(codeChanged);
        }
        retired
    }

    /// Returns a process-unique key shared by clones of this manager's live state.
    pub fn identityKey(&self) -> u64 {
        self.identityId
    }

    /// Observes source fingerprint changes for already-installed containers.
    pub fn addCodeRevisionListener(
        &self,
        listener: ToolPkgCodeRevisionListener,
    ) -> ToolPkgCodeRevisionSubscription {
        let id = self.nextCodeRevisionListenerId.fetch_add(1, AtomicOrdering::Relaxed);
        self.codeRevisionListeners.lock().expect("code revision listener lock").insert(id, listener);
        ToolPkgCodeRevisionSubscription { id, listeners: self.codeRevisionListeners.clone() }
    }

    fn emitCodeRevision(&self, names: Vec<String>) {
        if names.is_empty() { return; }
        let listeners = self.codeRevisionListeners.lock().map(|map| map.values().cloned().collect::<Vec<_>>()).unwrap_or_default();
        for listener in listeners {
            listener(names.clone());
        }
    }

    /// Fingerprints source content at catalog boundaries, never on the invocation hot path.
    /// Embedded assets are immutable for this process. Directory contents must be checked:
    /// replacing a child can leave both the manifest version and parent mtime unchanged.
    #[allow(non_snake_case)]
    fn runtimeRevision(&self, runtime: &ToolPkgContainerRuntime) -> Option<u64> {
        let mut hash = std::collections::hash_map::DefaultHasher::new();
        let mut metadata = serde_json::to_value(runtime).ok()?;
        // Localized text uses HashMap; fresh scans must hash identical content identically.
        metadata.sort_all_objects();
        serde_json::to_vec(&metadata).ok()?.hash(&mut hash);
        if runtime.sourceType != ToolPkgSourceType::ASSET {
            self.hashSource(&runtime.sourcePath, 0, &mut hash)?;
        }
        Some(hash.finish())
    }

    #[allow(non_snake_case)]
    fn hashSource(&self, path: &str, depth: usize, hash: &mut impl Hasher) -> Option<()> {
        // Fail closed on pathological/symlink directory trees rather than recurse forever.
        if depth > 64 { return None; }
        let info = self.filesystem.fileExists(path).ok()?;
        if !info.exists { return None; }
        path.hash(hash);
        if info.isDirectory {
            let mut entries = self.filesystem.listFiles(path).ok()?;
            entries.sort_by(|a, b| a.name.cmp(&b.name));
            for entry in entries {
                if entry.name == "." || entry.name == ".." { continue; }
                self.hashSource(&joinToolPkgSourcePath(path, &entry.name), depth + 1, hash)?;
            }
        } else {
            self.filesystem.readFileBytes(path).ok()?.hash(hash);
        }
        Some(())
    }

    /// Checks the same effective graph used by hooks, APIs and package discovery.
    #[allow(non_snake_case)]
    pub fn isEnabledToolPkgContainer(
        &self,
        packageName: &str,
        enabledPackageNames: &[String],
    ) -> bool {
        let state = self.state.load();
        let containers = &state.catalog.containers;
        let noSuspensions = BTreeSet::new();
        let suspended = containers.values().filter(|runtime| !runtime.suspends.is_empty()
            && Self::containerEnabled(&containers, &runtime.packageName, enabledPackageNames, &noSuspensions))
            .flat_map(|runtime| runtime.suspends.iter().map(String::as_str)).collect();
        Self::containerEnabled(&containers, packageName, enabledPackageNames, &suspended)
    }

    /// Checks requested activation and prerequisites before applying environment exclusions.
    #[allow(non_snake_case)]
    fn isRequestedToolPkgContainer(
        &self,
        packageName: &str,
        enabledPackageNames: &[String],
    ) -> bool {
        let state = self.state.load();
        let containers = &state.catalog.containers;
        Self::containerEnabled(&containers, packageName, enabledPackageNames, &BTreeSet::new())
    }

    /// Checks one borrowed dependency tree without cloning scripts or constructing catalog diagnostics.
    #[allow(non_snake_case)]
    fn containerEnabled(
        containers: &BTreeMap<String, ToolPkgContainerRuntime>,
        packageName: &str,
        enabledPackageNames: &[String],
        suspended: &BTreeSet<&str>,
    ) -> bool {
        let Some(owner) = containers.get(packageName.trim()) else { return false; };
        let activated = |runtime: &ToolPkgContainerRuntime| !suspended.contains(runtime.packageName.as_str())
            && container_activated(runtime, |name| enabledPackageNames.iter().any(|enabled| enabled == name));
        if !activated(owner) { return false; }
        if owner.requires.is_empty() { return true; }

        // Recheck the live graph on every call, but don't clone the catalog or
        // build diagnostics for packages outside this owner's dependency tree.
        let mut visiting = BTreeSet::new();
        let mut resolved = BTreeSet::new();
        let mut stack = vec![(owner, owner.requires.iter())];
        visiting.insert(owner.packageName.as_str());
        while let Some((current, requirements)) = stack.last_mut() {
            let Some(requirement) = requirements.next() else {
                let name = current.packageName.as_str();
                visiting.remove(name);
                resolved.insert(name);
                stack.pop();
                continue;
            };
            let id = requirement.id.trim();
            let Some(dependency) = containers.get(id) else { return false; };
            if !dependency_version_matches(requirement, &dependency.version) { return false; }
            if resolved.contains(id) { continue; }
            if !activated(dependency) || !visiting.insert(id) { return false; }
            stack.push((dependency, dependency.requires.iter()));
        }
        true
    }

    /// Sorts prerequisites before dependents and annotates every unsatisfied dependency.
    #[allow(non_snake_case)]
    pub fn resolveToolPkgDependencies(&self, enabledPackageNames: &[String]) -> Vec<ToolPkgContainerRuntime> {
        let mut pending = self.getToolPkgContainerRuntimeMap();
        let names = BTreeSet::from_iter(enabledPackageNames.iter().map(String::as_str));
        let enabled = pending.values().filter(|runtime| container_activated(runtime, |name| names.contains(name)))
            .map(|runtime| runtime.packageName.clone()).collect::<BTreeSet<_>>();
        let mut suspendedBy = BTreeMap::new();
        for runtime in pending.values().filter(|runtime| !runtime.suspends.is_empty()
            && self.isRequestedToolPkgContainer(&runtime.packageName, enabledPackageNames)) {
            for target in runtime.suspends.iter().filter(|id| enabled.contains(*id)) {
                suspendedBy.insert(target.clone(), runtime.packageName.clone());
            }
        }
        let mut issues = BTreeMap::new();
        for runtime in pending.values() {
            let mut dependencyIssues: Vec<_> = runtime.requires.iter().filter_map(|requirement| {
                let id = requirement.id.trim();
                let dependency = pending.get(id);
                let code = match dependency {
                    None => "missing",
                    Some(dependency) if !dependency_version_matches(requirement, &dependency.version) => "version_incompatible",
                    Some(_) if suspendedBy.contains_key(id) => "suspended",
                    Some(_) if !enabled.contains(id) => "disabled",
                    Some(_) => return None,
                };
                Some(ToolPkgDependencyIssue {
                    id: id.to_string(), code: code.to_string(),
                    requiredMinVersion: requirement.minVersion.clone(),
                    requiredMaxVersion: requirement.maxVersion.clone(),
                    installedVersion: dependency.map(|dependency| dependency.version.clone()),
                    enabled: enabled.contains(id),
                })
            }).collect();
            if let Some(owner) = suspendedBy.get(&runtime.packageName) {
                dependencyIssues.push(ToolPkgDependencyIssue {
                    id: owner.clone(), code: "suspended_by".into(), enabled: true,
                    ..Default::default()
                });
            }
            issues.insert(runtime.packageName.clone(), dependencyIssues);
        }
        for runtime in pending.values_mut() {
            runtime.dependencyIssues = issues.remove(&runtime.packageName).expect("Dependency issues were computed for every container");
        }
        let mut ordered = Vec::new();
        let mut resolved = BTreeSet::new();
        while let Some(name) = pending.iter().find(|(_, runtime)| runtime.dependencyIssues.is_empty()
            && runtime.requires.iter().all(|requirement| resolved.contains(requirement.id.trim())))
            .map(|(name, _)| name.clone()) {
            resolved.insert(name.clone());
            ordered.push(pending.remove(&name).expect("Selected container is pending"));
        }
        // Keep blocked containers visible in the catalog, but never in the executable projection.
        let versions = pending.iter().map(|(name, runtime)| (name.clone(), runtime.version.clone())).collect::<BTreeMap<_, _>>();
        for runtime in pending.values_mut() {
            for requirement in &runtime.requires {
                let id = requirement.id.trim();
                if resolved.contains(id) || runtime.dependencyIssues.iter().any(|issue| issue.id == id) { continue; }
                runtime.dependencyIssues.push(ToolPkgDependencyIssue {
                    id: id.to_string(), code: "unresolved".to_string(),
                    requiredMinVersion: requirement.minVersion.clone(),
                    requiredMaxVersion: requirement.maxVersion.clone(),
                    installedVersion: Some(versions[id].clone()),
                    enabled: enabled.contains(id),
                });
            }
        }
        // A pause propagates only when it explains every outstanding requirement.
        // Never classify a cycle or a missing dependency as a temporary pause.
        loop {
            let paused = pending.values().filter(|runtime| runtime.dependencyIssues.iter()
                .all(|issue| matches!(issue.code.as_str(), "suspended" | "suspended_by")))
                .map(|runtime| runtime.packageName.clone()).collect::<BTreeSet<_>>();
            let mut changed = false;
            for runtime in pending.values_mut() {
                for issue in &mut runtime.dependencyIssues {
                    if issue.code == "unresolved" && paused.contains(&issue.id) {
                        issue.code = "suspended".into();
                        changed = true;
                    }
                }
            }
            if !changed { break; }
        }
        ordered.extend(pending.into_values());
        ordered
    }

    /// Returns executable containers in dependency order, including enabled child owners.
    #[allow(non_snake_case)]
    pub fn getEnabledToolPkgContainerRuntimes(
        &self,
        enabledPackageNames: &[String],
    ) -> Vec<ToolPkgContainerRuntime> {
        let runtimes = self.resolveToolPkgDependencies(enabledPackageNames);
        let names = BTreeSet::from_iter(enabledPackageNames.iter().map(String::as_str));
        runtimes
            .into_iter().filter(|runtime| runtime.dependencyIssues.is_empty()
                && container_activated(runtime, |name| names.contains(name))).collect()
    }

    /// Registers a listener and immediately sends the current active containers.
    #[allow(non_snake_case)]
    pub fn addToolPkgRuntimeChangeListener(
        &self,
        listener: ToolPkgRuntimeChangeListener,
        activeContainers: Vec<ToolPkgContainerRuntime>,
    ) {
        self.runtimeChangeListeners.rcu(|listeners| {
            let mut next = (**listeners).clone();
            next.push(listener.clone());
            next
        });
        listener(activeContainers);
    }

    /// Notifies every registered runtime change listener.
    #[allow(non_snake_case)]
    pub fn notifyToolPkgRuntimeChangeListeners(
        &self,
        activeContainers: Vec<ToolPkgContainerRuntime>,
    ) {
        let listeners = self.runtimeChangeListeners.load_full();
        for listener in listeners.iter() {
            listener(activeContainers.clone());
        }
    }

    /// Returns the main script of an enabled ToolPkg container.
    #[allow(non_snake_case)]
    pub fn getToolPkgMainScriptInternal(
        &self,
        containerPackageName: &str,
        enabledPackageNames: &[String],
    ) -> Option<String> {
        let normalizedContainerPackageName = containerPackageName.trim();
        let runtime = self.getToolPkgContainerRuntime(normalizedContainerPackageName)?;
        if !self.isEnabledToolPkgContainer(normalizedContainerPackageName, enabledPackageNames)
            || runtime.mainEntry.trim().is_empty() {
            return None;
        }
        self.readToolPkgMainScript(&runtime)
    }

    /// Returns the main script of one registered ToolPkg container for runtime IPC dispatch.
    #[allow(non_snake_case)]
    pub fn getRegisteredToolPkgMainScript(&self, containerPackageName: &str) -> Option<String> {
        let runtime = self.getToolPkgContainerRuntime(containerPackageName)?;
        if runtime.mainEntry.trim().is_empty() {
            return None;
        }
        self.readToolPkgMainScript(&runtime)
    }

    /// Reads a text resource from an enabled ToolPkg container or subpackage.
    #[allow(non_snake_case)]
    pub fn readToolPkgTextResource(
        &self,
        packageNameOrSubpackageId: &str,
        resourcePath: &str,
        enabledPackageNames: &[String],
    ) -> Option<String> {
        let normalizedPackageName = packageNameOrSubpackageId.trim();
        let enabledPackageNames = BTreeSet::from_iter(enabledPackageNames.iter().cloned());
        let runtime = self
            .getToolPkgContainerRuntime(normalizedPackageName)
            .or_else(|| {
                let subpackage =
                    self.resolveToolPkgSubpackageRuntimeInternal(normalizedPackageName)?;
                self.getToolPkgContainerRuntime(&subpackage.containerPackageName)
            })?;
        let enabled = enabledPackageNames.contains(&runtime.packageName)
            || runtime
                .subpackages
                .iter()
                .any(|subpackage| enabledPackageNames.contains(&subpackage.packageName));
        if !enabled {
            return None;
        }
        self.readToolPkgResourceText(&runtime, resourcePath)
    }

    /// Returns a cached execution engine or creates one with explicit container ownership.
    #[allow(non_snake_case)]
    pub async fn getToolPkgExecutionEngine(
        &self,
        contextKey: &str,
        containerPackageName: &str,
    ) -> Result<Arc<dyn JsExecutionEngine>, String> {
        self.executionEngineWithLease(contextKey, containerPackageName, false, false).await
    }

    /// Acquires one counted lease for a ToolPkg JavaScript execution context.
    #[allow(non_snake_case)]
    pub async fn acquireToolPkgExecutionEngine(&self, contextKey: &str, containerPackageName: &str) -> Result<(), String> {
        self.executionEngineWithLease(contextKey, containerPackageName, true, false).await.map(|_| ())
    }

    /// Acquires an execution lease whose lifetime is coupled to the caller's asynchronous work.
    #[allow(non_snake_case)]
    pub async fn leaseToolPkgExecutionEngine(
        &self,
        contextKey: &str,
        containerPackageName: &str,
    ) -> Result<(Arc<dyn JsExecutionEngine>, ToolPkgExecutionEngineLease), String> {
        self.leaseExecutionEngine(contextKey, containerPackageName, false).await
    }

    /// Main hooks, public APIs and package calls share the container-owned main realm.
    #[allow(non_snake_case)]
    pub async fn leaseToolPkgMainExecutionEngine(
        &self, containerPackageName: &str,
    ) -> Result<(Arc<dyn JsExecutionEngine>, ToolPkgExecutionEngineLease), String> {
        let contextKey = format!("toolpkg_main:{}", containerPackageName.trim());
        self.leaseExecutionEngine(&contextKey, containerPackageName, true).await
    }

    #[allow(non_snake_case)]
    async fn leaseExecutionEngine(
        &self, contextKey: &str, containerPackageName: &str, containerOwned: bool,
    ) -> Result<(Arc<dyn JsExecutionEngine>, ToolPkgExecutionEngineLease), String> {
        let engine = self.executionEngineWithLease(contextKey, containerPackageName, true, containerOwned).await?;
        Ok((
            engine.clone(),
            ToolPkgExecutionEngineLease {
                manager: self.clone(),
                contextKey: contextKey.trim().to_string(),
                containerPackageName: containerPackageName.trim().to_string(),
                engine,
            },
        ))
    }

    /// Creates the worker between capturing and validating its execution generation.
    #[allow(non_snake_case)]
    async fn executionEngineWithLease(
        &self,
        contextKey: &str,
        containerPackageName: &str,
        acquireLease: bool,
        containerOwned: bool,
    ) -> Result<Arc<dyn JsExecutionEngine>, String> {
        let (existing, generation) = self.cachedExecutionEngine(contextKey, containerPackageName, acquireLease, containerOwned)?;
        if let Some(engine) = existing { return Ok(engine); }
        let context = self.executionContext(contextKey, containerPackageName)?;
        let created = self.executionEngineFactory.createToolPkgExecutionEngine(context).await?;
        self.publishExecutionEngine(contextKey, containerPackageName, acquireLease, containerOwned, generation, created)
    }

    /// Acquires a counted page lease after asynchronous engine preparation.
    #[allow(non_snake_case)]
    pub async fn acquireToolPkgExecutionEngineAsync(
        &self, contextKey: &str, containerPackageName: &str,
    ) -> Result<(), String> {
        let (existing, generation) = self.cachedExecutionEngine(contextKey, containerPackageName, true, false)?;
        if existing.is_some() { return Ok(()); }
        let context = self.executionContext(contextKey, containerPackageName)?;
        let created = self.executionEngineFactory.acquireToolPkgExecutionEngine(context).await?;
        self.publishExecutionEngine(contextKey, containerPackageName, true, false, generation, created).map(|_| ())
    }

    /// Validates an explicit owner and counts a lease only for an existing matching entry.
    #[allow(non_snake_case)]
    fn cachedExecutionEngine(
        &self, contextKey: &str, containerPackageName: &str, acquireLease: bool, containerOwned: bool,
    ) -> Result<(Option<Arc<dyn JsExecutionEngine>>, ExecutionEngineGeneration), String> {
        let normalizedKey = contextKey.trim();
        let normalizedContainer = containerPackageName.trim();
        if normalizedKey.is_empty() { return Err("ToolPkg execution context key is required".into()); }
        if normalizedContainer.is_empty() { return Err("ToolPkg execution container is required".into()); }
        self.updateState(|state| {
            let engines = Arc::make_mut(&mut state.engines);
            if engines.closed { return Err("ToolPkg execution owner has shut down".into()); }
            let generation = engines.generation(normalizedContainer);
            if let Some(entry) = engines.entries.get_mut(normalizedKey) {
                if entry.containerPackageName != normalizedContainer { return Err("ToolPkg execution context belongs to a different container".into()); }
                if acquireLease { entry.activeLeases += 1; }
                entry.containerOwned |= containerOwned;
                return Ok((Some(entry.engine.clone()), generation));
            }
            Ok((None, generation))
        })
    }

    /// Captures the registered package identity and resource owner for a new execution context.
    #[allow(non_snake_case)]
    fn executionContext(&self, contextKey: &str, containerPackageName: &str) -> Result<ToolPkgExecutionContext, String> {
        let normalizedKey = contextKey.trim();
        let normalizedContainer = containerPackageName.trim();
        let apiVersion = self.state.load().catalog.containers
            .get(normalizedContainer)
            .ok_or_else(|| format!("ToolPkg execution context requires a registered container: {normalizedContainer}"))?
            .apiVersion.clone();
        Ok(ToolPkgExecutionContext {
            context_key: normalizedKey.to_string(), container_package_name: normalizedContainer.to_string(),
            api_version: apiVersion, text_resource_host: Arc::new(self.clone()),
        })
    }

    /// Publishes a bound engine and destroys an unused worker after publication.
    #[allow(non_snake_case)]
    fn publishExecutionEngine(
        &self, contextKey: &str, containerPackageName: &str, acquireLease: bool, containerOwned: bool,
        generation: ExecutionEngineGeneration, created: Arc<dyn JsExecutionEngine>,
    ) -> Result<Arc<dyn JsExecutionEngine>, String> {
        let normalizedKey = contextKey.trim();
        let normalizedContainer = containerPackageName.trim();
        let winner = self.updateState(|state| {
            let engines = Arc::make_mut(&mut state.engines);
            if generation != engines.generation(normalizedContainer) {
                Err("ToolPkg execution context was revoked during engine acquisition".to_string())
            } else if let Some(entry) = engines.entries.get_mut(normalizedKey) {
                if entry.containerPackageName != normalizedContainer {
                    Err("ToolPkg execution context belongs to a different container".to_string())
                } else {
                    if acquireLease { entry.activeLeases += 1; }
                    entry.containerOwned |= containerOwned;
                    Ok(Some(entry.engine.clone()))
                }
            } else {
                engines.entries.insert(normalizedKey.to_string(), ToolPkgExecutionEngineEntry {
                    containerPackageName: normalizedContainer.to_string(),
                    engine: created.clone(), activeLeases: usize::from(acquireLease),
                    containerOwned: containerOwned || !acquireLease,
                });
                Ok(None)
            }
        });
        let winner = match winner {
            Ok(winner) => winner,
            Err(error) => { created.destroy(); return Err(error); }
        };
        if let Some(winner) = winner {
            created.destroy();
            Ok(winner)
        } else {
            Ok(created)
        }
    }

    /// Finds a cached ToolPkg execution engine without creating one.
    #[allow(non_snake_case)]
    pub fn findToolPkgExecutionEngine(
        &self,
        contextKey: &str,
        containerPackageName: &str,
    ) -> Option<Arc<dyn JsExecutionEngine>> {
        let normalizedKey = contextKey.trim();
        let normalizedContainer = containerPackageName.trim();
        if normalizedKey.is_empty() || normalizedContainer.is_empty() {
            return None;
        }
        let state = self.state.load();
        let engines = &state.engines;
        let entry = engines.entries.get(normalizedKey)?;
        (entry.containerPackageName == normalizedContainer).then(|| entry.engine.clone())
    }

    /// Releases one counted lease for a ToolPkg JavaScript execution context.
    #[allow(non_snake_case)]
    pub fn releaseToolPkgExecutionEngine(&self, contextKey: &str, containerPackageName: &str) {
        self.releaseExecutionEngineLease(contextKey, containerPackageName, None);
    }

    /// An old in-flight call must not decrement a replacement realm's lease count.
    #[allow(non_snake_case)]
    fn releaseExecutionEngineLease(
        &self, contextKey: &str, containerPackageName: &str,
        expectedEngine: Option<&Arc<dyn JsExecutionEngine>>,
    ) {
        let normalizedKey = contextKey.trim();
        let normalizedContainer = containerPackageName.trim();
        if normalizedKey.is_empty() || normalizedContainer.is_empty() { return; }
        let removed = self.updateState(|state| {
            let engines = Arc::make_mut(&mut state.engines);
            let Some(entry) = engines.entries.get_mut(normalizedKey) else {
                return None;
            };
            if entry.containerPackageName != normalizedContainer || entry.activeLeases == 0
                || expectedEngine.is_some_and(|expected| !Arc::ptr_eq(expected, &entry.engine)) {
                return None;
            }
            entry.activeLeases -= 1;
            if entry.activeLeases == 0 && !entry.containerOwned {
                engines.entries.remove(normalizedKey)
            } else {
                None
            }
        });
        if let Some(entry) = removed {
            entry.engine.destroy();
        }
    }

    /// Revokes every context, including leased contexts, when a container is disabled or removed.
    #[allow(non_snake_case)]
    pub fn revokeContainerExecutionContexts(&self, containerPackageName: &str) {
        let normalizedContainer = containerPackageName.trim();
        if normalizedContainer.is_empty() {
            return;
        }
        self.removeExecutionEnginesMatching(
            |entry| entry.containerPackageName == normalizedContainer,
            |registry| {
                registry.mainScripts.remove(normalizedContainer);
                *registry.packageGenerations.entry(normalizedContainer.to_string()).or_insert(0) += 1;
            },
        );
    }

    /// Removes selected registry entries before destroying their workers.
    #[allow(non_snake_case)]
    fn removeExecutionEnginesMatching(
        &self,
        shouldRemove: impl Fn(&ToolPkgExecutionEngineEntry) -> bool,
        revoke: impl Fn(&mut ToolPkgExecutionEngineRegistry),
    ) {
        for engine in self.takeExecutionEnginesMatching(shouldRemove, revoke) {
            engine.destroy();
        }
    }

    /// Detaches worker handles without running their shutdown callbacks while an owner is locked.
    #[allow(non_snake_case)]
    fn takeExecutionEnginesMatching(
        &self,
        shouldRemove: impl Fn(&ToolPkgExecutionEngineEntry) -> bool,
        revoke: impl Fn(&mut ToolPkgExecutionEngineRegistry),
    ) -> Vec<Arc<dyn JsExecutionEngine>> {
        self.updateState(|state| {
            let engines = Arc::make_mut(&mut state.engines);
            revoke(engines);
            engines.detach(&shouldRemove)
        })
    }

    /// Caches main source if its catalog generation survives the file read.
    #[allow(non_snake_case)]
    fn readToolPkgMainScript(&self, runtime: &ToolPkgContainerRuntime) -> Option<String> {
        let state = self.state.load_full();
        let registered = state.catalog.containers.get(&runtime.packageName)?;
        if registered.sourceType != runtime.sourceType || registered.sourcePath != runtime.sourcePath
            || registered.mainEntry != runtime.mainEntry || state.engines.closed {
            return None;
        }
        if let Some(script) = state.engines.mainScripts.get(&runtime.packageName) {
            return Some(script.clone());
        }
        let generation = state.engines.packageGeneration(&runtime.packageName);
        let script = self.readToolPkgResourceText(runtime, &runtime.mainEntry)?;
        self.updateState(|state| {
            let engines = Arc::make_mut(&mut state.engines);
            if engines.closed || engines.packageGeneration(&runtime.packageName) != generation {
                return None;
            }
            Some(engines.mainScripts.entry(runtime.packageName.clone()).or_insert_with(|| script.clone()).clone())
        })
    }

    /// Reads one ToolPkg resource as UTF-8 text.
    #[allow(non_snake_case)]
    fn readToolPkgResourceText(
        &self,
        runtime: &ToolPkgContainerRuntime,
        resourcePath: &str,
    ) -> Option<String> {
        let bytes = self.readToolPkgResourceBytes(runtime, resourcePath)?;
        crate::toolpkg::ToolPkgProtection::decodeUtf8(&bytes).ok()
    }

    /// Reads one ToolPkg resource as raw bytes.
    #[allow(non_snake_case)]
    pub fn readToolPkgResourceBytes(
        &self,
        runtime: &ToolPkgContainerRuntime,
        resourcePath: &str,
    ) -> Option<Vec<u8>> {
        let normalizedResourcePath = normalizeToolPkgEntryPath(resourcePath)?;
        match runtime.sourceType {
            ToolPkgSourceType::EXTERNAL | ToolPkgSourceType::MARKET => {
                let sourceInfo = self.filesystem.fileExists(&runtime.sourcePath).ok()?;
                if sourceInfo.isDirectory {
                    let resourceFile =
                        joinToolPkgSourcePath(&runtime.sourcePath, &normalizedResourcePath);
                    let bytes = self.filesystem.readFileBytes(&resourceFile).ok()?;
                    return crate::toolpkg::ToolPkgProtection::decryptIfNeeded(&bytes).ok();
                }
                if sourceInfo.exists
                    && runtime
                        .sourcePath
                        .to_ascii_lowercase()
                        .ends_with(".toolpkg")
                {
                    let archiveBytes = self
                        .filesystem
                        .readFileBytes(&runtime.sourcePath)
                        .ok()?;
                    let mut archive =
                        zip::ZipArchive::new(std::io::Cursor::new(archiveBytes)).ok()?;
                    let mut entry = archive.by_name(&normalizedResourcePath).ok()?;
                    let mut bytes = Vec::new();
                    entry.read_to_end(&mut bytes).ok()?;
                    return crate::toolpkg::ToolPkgProtection::decryptIfNeeded(&bytes).ok();
                }
                None
            }
            ToolPkgSourceType::ASSET => {
                let assetBytes = self.assetSource.toolPkgAssetBytes(&runtime.sourcePath)?;
                let cursor = std::io::Cursor::new(assetBytes);
                let mut archive = zip::ZipArchive::new(cursor).ok()?;
                let mut entry = archive.by_name(&normalizedResourcePath).ok()?;
                let mut bytes = Vec::new();
                entry.read_to_end(&mut bytes).ok()?;
                crate::toolpkg::ToolPkgProtection::decryptIfNeeded(&bytes).ok()
            }
        }
    }
}

impl ToolPkgTextResourceHost for ToolPkgManager {
    /// Reads one UTF-8 resource through the registered ToolPkg source host.
    fn read_toolpkg_text_resource(
        &self,
        package_name_or_subpackage_id: &str,
        resource_path: &str,
    ) -> Result<Option<String>, String> {
        let normalizedPackageName = package_name_or_subpackage_id.trim();
        let runtime = self
            .getToolPkgContainerRuntime(normalizedPackageName)
            .or_else(|| {
                let subpackage =
                    self.resolveToolPkgSubpackageRuntimeInternal(normalizedPackageName)?;
                self.getToolPkgContainerRuntime(&subpackage.containerPackageName)
            })
            .ok_or_else(|| format!("ToolPkg container not found: {normalizedPackageName}"))?;
        Ok(self.readToolPkgResourceText(&runtime, resource_path))
    }
}

/// Joins a normalized ToolPkg entry beneath one host-owned source directory.
fn joinToolPkgSourcePath(sourcePath: &str, entryPath: &str) -> String {
    format!("{}/{}", sourcePath.trim_end_matches(['/', '\\']), entryPath)
}

impl ToolPkgHookDispatcher for ToolPkgManager {
    /// Preserves typed failures and applies a deadline only to an explicitly timed before hook.
    #[allow(non_snake_case)]
    fn dispatchToolPkgHook(
        &self,
        enabledPackageNames: &[String],
        invocation: ToolPkgHookInvocation,
    ) -> crate::javascript::JsExecutionCompletion<
        crate::execution_result::JsExecutionResult<Option<String>>,
    > {
        let prepared = self.prepareToolPkgHook(enabledPackageNames, &invocation);
        let manager = self.clone();
        Box::pin(async move {
            let invalid_request = crate::execution_result::JsExecutionError::invalid_request;
            let (context_key, package, script, params) = prepared.map_err(invalid_request)?;
            let (engine, _lease) = if context_key == format!("toolpkg_main:{package}") {
                manager.leaseToolPkgMainExecutionEngine(&package).await
            } else {
                manager.leaseToolPkgExecutionEngine(&context_key, &package).await
            }.map_err(invalid_request)?;
            match invocation.timeoutMillis {
                Some(timeout) => {
                    engine
                        .execute_script_function_with_timeout_millis(
                            &script,
                            &invocation.functionName,
                            &params,
                            &invocation.envOverrides,
                            invocation.onIntermediateResult,
                            invocation.dispatchIntermediateOnMain,
                            timeout,
                        )
                        .await
                }
                None => {
                    engine
                        .execute_script_function(
                            &script,
                            &invocation.functionName,
                            &params,
                            &invocation.envOverrides,
                            invocation.onIntermediateResult,
                            invocation.dispatchIntermediateOnMain,
                        )
                        .await
                }
            }
        })
    }
}

impl ToolPkgManager {
    /// Uses the same typed lifecycle contract for asynchronous hook dispatch.
    #[allow(non_snake_case)]
    pub async fn dispatchToolPkgHookAsync(
        &self,
        enabledPackageNames: &[String],
        invocation: ToolPkgHookInvocation,
    ) -> crate::execution_result::JsExecutionResult<Option<String>> {
        self.dispatchToolPkgHook(enabledPackageNames, invocation)
            .await
    }

    /// Resolves the engine, script, and event parameters shared by hook execution APIs.
    #[allow(non_snake_case)]
    fn prepareToolPkgHook(
        &self,
        enabledPackageNames: &[String],
        invocation: &ToolPkgHookInvocation,
    ) -> Result<(
        String,
        String,
        String,
        BTreeMap<String, Value>,
    ), String> {
        let containerPackageName = invocation.containerPackageName.trim();
        let runtime = self
            .getToolPkgContainerRuntime(containerPackageName)
            .ok_or_else(|| format!("ToolPkg container not found: {containerPackageName}"))?;
        let script = self
            .getToolPkgMainScriptInternal(&runtime.packageName, enabledPackageNames)
            .ok_or_else(|| {
                format!(
                    "ToolPkg main script is unavailable: {}",
                    runtime.packageName
                )
            })?;

        let eventName = invocation
            .eventName
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .unwrap_or(invocation.event.as_str());
        let mut params = BTreeMap::<String, Value>::new();
        params.insert("event".to_string(), Value::String(eventName.to_string()));
        params.insert(
            "eventName".to_string(),
            Value::String(eventName.to_string()),
        );
        params.insert("eventPayload".to_string(), invocation.eventPayload.clone());
        params.insert(
            "timestampMs".to_string(),
            Value::Number(serde_json::Number::from(invocation.timestampMs)),
        );
        params.insert(
            "functionName".to_string(),
            Value::String(invocation.functionName.clone()),
        );
        params.insert(
            "toolPkgId".to_string(),
            Value::String(runtime.packageName.clone()),
        );
        params.insert(
            "containerPackageName".to_string(),
            Value::String(runtime.packageName.clone()),
        );
        params.insert(
            "__operit_toolpkg_api_version".to_string(),
            Value::String(runtime.apiVersion.clone()),
        );
        params.insert(
            "__operit_ui_package_name".to_string(),
            Value::String(runtime.packageName.clone()),
        );
        params.insert(
            "__operit_script_screen".to_string(),
            Value::String(runtime.mainEntry.clone()),
        );
        if let Some(pluginId) = invocation
            .pluginId
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            params.insert("pluginId".to_string(), Value::String(pluginId.to_string()));
        }
        if let Some(chatId) = invocation
            .eventPayload
            .get("chatId")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            params.insert(
                "__operit_package_chat_id".to_string(),
                Value::String(chatId.to_string()),
            );
        }
        if let Some(functionSource) = invocation
            .inlineFunctionSource
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            params.insert(
                "__operit_inline_function_name".to_string(),
                Value::String(invocation.functionName.clone()),
            );
            params.insert(
                "__operit_inline_function_source".to_string(),
                Value::String(functionSource.to_string()),
            );
        }
        if let Some(contextKey) = invocation
            .executionContextKey
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            params.insert(
                "__operit_execution_context_key".to_string(),
                Value::String(contextKey.to_string()),
            );
        }
        if let Some(runtimeKind) = invocation
            .runtimeKind
            .as_deref()
            .map(str::trim)
            .filter(|value| !value.is_empty())
        {
            params.insert(
                "__operit_toolpkg_runtime_kind".to_string(),
                Value::String(runtimeKind.to_ascii_lowercase()),
            );
        }

        let contextKey = resolveToolPkgExecutionContextKey(&runtime.packageName, &params);
        Ok((contextKey, runtime.packageName.clone(), script, params))
    }
}

/// Resolves the execution context key encoded in hook parameters.
#[allow(non_snake_case)]
fn resolveToolPkgExecutionContextKey(
    containerPackageName: &str,
    params: &BTreeMap<String, Value>,
) -> String {
    params
        .get("__operit_execution_context_key")
        .and_then(Value::as_str)
        .map(str::trim)
        .filter(|value| !value.is_empty())
        .map(ToString::to_string)
        .unwrap_or_else(|| format!("toolpkg_main:{containerPackageName}"))
}

/// Normalizes a ToolPkg entry path and rejects parent-directory traversal.
#[allow(non_snake_case)]
fn normalizeToolPkgEntryPath(rawPath: &str) -> Option<String> {
    let normalized = rawPath
        .trim()
        .replace('\\', "/")
        .split('/')
        .filter(|segment| !segment.is_empty() && *segment != ".")
        .collect::<Vec<_>>()
        .join("/");
    if normalized.is_empty()
        || normalized.starts_with('/')
        || normalized.split('/').any(|segment| segment == "..")
    {
        return None;
    }
    Some(normalized)
}

#[cfg(test)]
mod tests {
    use std::sync::Mutex;
    use operit_host_api::FileSystemHost;
    /// Asserts that an immediate mock completion is ready on its first poll.
    fn pollReadyCompletion<T>(mut completion: crate::javascript::JsExecutionCompletion<T>) -> T {
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        match std::future::Future::poll(completion.as_mut(), &mut context) {
            std::task::Poll::Ready(value) => value,
            std::task::Poll::Pending => panic!("immediate mock completion must be ready"),
        }
    }

    use std::io::Write;
    use std::sync::atomic::{AtomicBool, AtomicUsize, Ordering};
    use std::time::Duration;

    use super::*;
    use crate::execution_result::JsExecutionResult;
    use crate::javascript::ToolPkgMainRegistrationCapture;
    use operit_host_api::{
        FileEntry, FileExistence, FileInfo, FindFilesRequest, GrepCodeRequest, GrepCodeResult,
        HostEnvironmentDescriptor, HostError, HostResult,
    };

    /// Rejects filesystem operations because these engine lifecycle tests do not access files.
    #[derive(Default)]
    struct TestFileSystemHost {
        files: Mutex<BTreeMap<String, Vec<u8>>>,
        byteReadCount: AtomicUsize,
    }

    impl TestFileSystemHost {
        /// Returns the explicit error used for unsupported test filesystem operations.
        fn unsupported<T>() -> HostResult<T> {
            Err(HostError::new("filesystem access is not used by this test"))
        }
    }

    #[operit_host_api::async_trait]
    impl FileSystemHost for TestFileSystemHost {
        /// Returns the test host label.
        fn envLabel(&self) -> &str {
            "test"
        }

        /// Returns the test environment descriptor.
        fn environmentDescriptor(&self) -> HostEnvironmentDescriptor {
            HostEnvironmentDescriptor::linux()
        }

        /// Rejects path validation.
        fn validatePath(&self, _path: &str, _paramName: &str) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects directory listing.
        fn listFiles(&self, path: &str) -> HostResult<Vec<FileEntry>> {
            let prefix = format!("{}/", path.trim_end_matches('/'));
            Ok(self.files.lock().unwrap().iter().filter_map(|(name, bytes)| {
                let child = name.strip_prefix(&prefix)?;
                (!child.contains('/')).then(|| FileEntry {
                    name: child.to_string(), isDirectory: false, size: bytes.len() as i64,
                    permissions: String::new(), lastModified: "unchanged".into(),
                })
            }).collect())
        }

        /// Rejects text reads.
        fn readFile(&self, _path: &str) -> HostResult<String> {
            Self::unsupported()
        }

        /// Rejects bounded text reads.
        fn readFileWithLimit(&self, _path: &str, _maxBytes: usize) -> HostResult<String> {
            Self::unsupported()
        }

        /// Counts and returns the explicitly registered test bytes.
        fn readFileBytes(&self, path: &str) -> HostResult<Vec<u8>> {
            self.byteReadCount.fetch_add(1, Ordering::Relaxed);
            self.files.lock().unwrap().get(path).cloned()
                .ok_or_else(|| HostError::new("file missing"))
        }

        /// Rejects text writes.
        fn writeFile(&self, _path: &str, _content: &str, _append: bool) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects byte writes.
        fn writeFileBytes(&self, _path: &str, _content: &[u8]) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects deletion.
        fn deleteFile(&self, _path: &str, _recursive: bool) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects file existence checks.
        fn fileExists(&self, path: &str) -> HostResult<FileExistence> {
            let files = self.files.lock().unwrap();
            if let Some(bytes) = files.get(path) {
                return Ok(FileExistence { exists: true, isDirectory: false, size: bytes.len() as i64 });
            }
            let prefix = format!("{}/", path.trim_end_matches('/'));
            Ok(FileExistence { exists: files.keys().any(|key| key.starts_with(&prefix)), isDirectory: true, size: 0 })
        }

        /// Rejects moves.
        fn moveFile(&self, _source: &str, _destination: &str) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects copies.
        fn copyFile(&self, _source: &str, _destination: &str, _recursive: bool) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects directory creation.
        fn makeDirectory(&self, _path: &str, _createParents: bool) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects file searching.
        fn findFiles(&self, _request: FindFilesRequest) -> HostResult<Vec<String>> {
            Self::unsupported()
        }

        /// Rejects file metadata reads.
        fn fileInfo(&self, _path: &str) -> HostResult<FileInfo> {
            Self::unsupported()
        }

        /// Rejects code searches.
        fn grepCode(&self, _request: GrepCodeRequest) -> HostResult<GrepCodeResult> {
            Self::unsupported()
        }

        /// Rejects archive creation.
        fn zipFiles(&self, _source: &str, _destination: &str) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects archive extraction.
        fn unzipFiles(&self, _source: &str, _destination: &str) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects host file opening.
        async fn openFile(&self, _path: &str) -> HostResult<()> {
            Self::unsupported()
        }

        /// Rejects host file sharing.
        async fn shareFile(&self, _path: &str, _title: &str) -> HostResult<()> {
            Self::unsupported()
        }
    }

    /// Records whether a test execution engine was destroyed.
    #[derive(Default)]
    struct RecordingExecutionEngine {
        destroyed: AtomicBool,
        asyncHookParams: Mutex<Option<BTreeMap<String, Value>>>,
    }

    impl JsExecutionEngine for RecordingExecutionEngine {
        /// Records hook parameters and yields once through the canonical host execution API.
        fn execute_script_function(
            &self,
            _script: &str,
            _function_name: &str,
            params: &BTreeMap<String, Value>,
            _env_overrides: &BTreeMap<String, String>,
            _on_intermediate_result: Option<Arc<dyn Fn(String) + Send + Sync>>,
            _dispatch_intermediate_on_main: bool,
        ) -> crate::javascript::JsExecutionCompletion<JsExecutionResult<Option<String>>> {
            *self
                .asyncHookParams
                .lock()
                .expect("async hook params mutex poisoned") = Some(params.clone());
            let mut yielded = false;
            Box::pin(std::future::poll_fn(move |context| {
                if yielded {
                    return std::task::Poll::Ready(Ok(Some("hook completed".to_string())));
                }
                yielded = true;
                context.waker().wake_by_ref();
                std::task::Poll::Pending
            }))
        }

        /// Returns no script result for exact-deadline registry tests.
        fn execute_script_function_with_timeout_millis(
            &self,
            _script: &str,
            _function_name: &str,
            _params: &BTreeMap<String, Value>,
            _env_overrides: &BTreeMap<String, String>,
            _on_intermediate_result: Option<Arc<dyn Fn(String) + Send + Sync>>,
            _dispatch_intermediate_on_main: bool,
            _timeout_millis: u64,
        ) -> crate::javascript::JsExecutionCompletion<JsExecutionResult<Option<String>>> {
            let result = (|| Ok(None))();
            Box::pin(std::future::ready(result))
        }

        /// Records hook parameters and yields once before completing asynchronous execution.
        fn execute_script_function_async(
            &self,
            _script: String,
            _function_name: String,
            params: BTreeMap<String, Value>,
            _env_overrides: BTreeMap<String, String>,
            _on_intermediate_result: Option<Arc<dyn Fn(String) + Send + Sync>>,
            _dispatch_intermediate_on_main: bool,
        ) -> crate::javascript::JsExecutionFuture<JsExecutionResult<Option<String>>> {
            self.execute_script_function(
                &_script,
                &_function_name,
                &params,
                &_env_overrides,
                _on_intermediate_result,
                _dispatch_intermediate_on_main,
            )
        }

        /// Returns an empty ToolPkg registration capture for registry tests.
        fn execute_toolpkg_main_registration_function_with_text_resources(
            &self,
            _script: &str,
            _function_name: &str,
            _params: &BTreeMap<String, Value>,
            _text_resources: Option<Arc<dyn crate::javascript::ToolPkgTextResourceHost>>,
        ) -> crate::javascript::JsExecutionCompletion<JsExecutionResult<ToolPkgMainRegistrationCapture>> {
            Box::pin(std::future::ready(Ok(ToolPkgMainRegistrationCapture::default())))
        }

        /// Rejects live-session rendering in this recording-only engine.
        fn execute_compose_dsl_script_stream_async(
            &self, _script: String, _runtime_options: BTreeMap<String, Value>,
            _env_overrides: BTreeMap<String, String>, _text_resources: Arc<BTreeMap<String, String>>,
            _on_response: Arc<dyn Fn(operit_host_api::HostJavaScriptValue) + Send + Sync>,
        ) -> crate::javascript::JsExecutionFuture<JsExecutionResult<Option<Value>>> {
            Box::pin(async { Err(crate::execution_result::JsExecutionError::invalid_request("This recording engine does not execute live Compose sessions")) })
        }

        /// Returns no Compose DSL action result asynchronously for registry tests.
        fn dispatch_compose_dsl_action_stream_async(
            &self,
            _action_id: String,
            _payload: Option<Value>,
            _runtime_options: BTreeMap<String, Value>,
            _env_overrides: BTreeMap<String, String>,
            _on_intermediate_result: Arc<dyn Fn(operit_host_api::HostJavaScriptValue) + Send + Sync>,
        ) -> crate::javascript::JsExecutionFuture<JsExecutionResult<Option<Value>>> {
            Box::pin(async { Ok(None) })
        }

        /// Marks this test execution engine as destroyed.
        fn destroy(&self) {
            self.destroyed.store(true, Ordering::Release);
        }
    }

    /// Creates recording engines and retains them for lifecycle assertions.
    #[derive(Default)]
    struct RecordingExecutionEngineFactory {
        engines: Mutex<Vec<Arc<RecordingExecutionEngine>>>,
        contexts: Mutex<Vec<ToolPkgExecutionContext>>,
        onCreate: Mutex<Option<Arc<dyn Fn() + Send + Sync>>>,
        creationError: Mutex<Option<String>>,
    }

    impl ToolPkgExecutionEngineFactory for RecordingExecutionEngineFactory {
        /// Creates one generic recording execution engine.
        #[allow(non_snake_case)]
        fn createExecutionEngine(&self) -> JsExecutionCompletion<Result<Arc<dyn JsExecutionEngine>, String>> {
            let result = (|| -> Result<Arc<dyn JsExecutionEngine>, String> {
                Ok(Arc::new(RecordingExecutionEngine::default()))
            })();
            Box::pin(std::future::ready(result))
        }

        /// Creates one recording execution engine with its ToolPkg context.
        #[allow(non_snake_case)]
        fn createToolPkgExecutionEngine(
            &self,
            context: ToolPkgExecutionContext,
        ) -> JsExecutionCompletion<Result<Arc<dyn JsExecutionEngine>, String>> {
            let result = (|| -> Result<Arc<dyn JsExecutionEngine>, String> {
                if let Some(error) = self.creationError.lock().unwrap().clone() { return Err(error); }
                let callback = self.onCreate.lock().unwrap().clone();
                if let Some(callback) = callback { callback(); }
                let engine = Arc::new(RecordingExecutionEngine::default());
                self.contexts
                    .lock()
                    .expect("recording context factory mutex poisoned")
                    .push(context);
                self.engines
                    .lock()
                    .expect("recording engine factory mutex poisoned")
                    .push(engine.clone());
                Ok(engine)
            })();
            Box::pin(std::future::ready(result))
        }

        /// Completes the asynchronous factory contract with this consumer's explicit engine implementation.
        #[allow(non_snake_case)]
        fn acquireToolPkgExecutionEngine(
            &self, context: ToolPkgExecutionContext,
        ) -> crate::javascript::JsExecutionFuture<Result<Arc<dyn JsExecutionEngine>, String>> {
            self.createToolPkgExecutionEngine(context)
        }
    }

    /// Supplies no assets because registry tests only exercise engine ownership.
    struct EmptyAssetSource;

    impl ToolPkgAssetSource for EmptyAssetSource {
        /// Returns no embedded ToolPkg archive.
        #[allow(non_snake_case)]
        fn toolPkgAssetBytes(&self, _assetName: &str) -> Option<Vec<u8>> {
            None
        }
    }

    /// Supplies a minimal ToolPkg archive containing main and shared JavaScript modules.
    struct SnapshotAssetSource;

    impl ToolPkgAssetSource for SnapshotAssetSource {
        /// Returns a ToolPkg archive used to verify main-hook resource snapshots.
        #[allow(non_snake_case)]
        fn toolPkgAssetBytes(&self, _assetName: &str) -> Option<Vec<u8>> {
            let mut archiveBytes = Vec::new();
            let mut archive = zip::ZipWriter::new(std::io::Cursor::new(&mut archiveBytes));
            let options = zip::write::SimpleFileOptions::default()
                .compression_method(zip::CompressionMethod::Deflated);
            archive
                .start_file("dist/main.js", options)
                .expect("snapshot test main entry should start");
            archive
                .write_all(b"exports.onInputMenuToggle = function() { return []; };")
                .expect("snapshot test main entry should be written");
            archive
                .start_file("dist/shared.js", options)
                .expect("snapshot test shared entry should start");
            archive
                .write_all(b"exports.createDefinition = function() { return {}; };")
                .expect("snapshot test shared entry should be written");
            archive
                .finish()
                .expect("snapshot test ToolPkg archive should finish");
            Some(archiveBytes)
        }
    }

    /// Creates one manager and its recording engine factory.
    fn recordingManager() -> (ToolPkgManager, Arc<RecordingExecutionEngineFactory>) {
        let factory = Arc::new(RecordingExecutionEngineFactory::default());
        let mut manager = ToolPkgManager::new(
            factory.clone(),
            Arc::new(EmptyAssetSource),
            Arc::new(operit_vfs::VisualFileSystem::VisualFileSystem::builtinOnly(Arc::new(TestFileSystemHost::default()), "/".into(), "/workspaces".into())),
        );
        // Engine ownership checks require genuine registered containers, not
        // fabricated engines for undeclared package IDs.
        for name in ["package_a", "package_b"] {
            manager.registerToolPkg(ToolPkgLoadResult {
                containerPackage: ToolPackage { name: name.to_string(), ..ToolPackage::default() },
                containerRuntime: ToolPkgContainerRuntime {
                    packageName: name.to_string(), mainEntry: "dist/main.js".to_string(),
                    ..ToolPkgContainerRuntime::default()
                },
                ..ToolPkgLoadResult::default()
            });
        }
        (manager, factory)
    }

    fn replacement_load_result(container_name: &str, child_names: &[&str]) -> ToolPkgLoadResult {
        ToolPkgLoadResult {
            containerPackage: ToolPackage { name: container_name.into(), ..Default::default() },
            subpackagePackages: child_names.iter().map(|name| ToolPackage {
                name: (*name).into(), ..Default::default()
            }).collect(),
            containerRuntime: ToolPkgContainerRuntime {
                packageName: container_name.into(),
                mainEntry: "dist/main.js".into(),
                subpackages: child_names.iter().map(|name| ToolPkgSubpackageRuntime {
                    packageName: (*name).into(),
                    containerPackageName: container_name.into(),
                    subpackageId: (*name).into(),
                    ..Default::default()
                }).collect(),
                ..Default::default()
            },
            ..Default::default()
        }
    }

    fn replacement_validation_fixture() -> (ToolPkgManager, BTreeMap<String, ToolPackage>) {
        let (mut manager, _) = recordingManager();
        let mut packages = BTreeMap::new();
        for loaded in [
            replacement_load_result("package_a", &["own_child", "removed_child"]),
            replacement_load_result("package_b", &["foreign_child"]),
        ] {
            packages.insert(loaded.containerPackage.name.clone(), loaded.containerPackage.clone());
            for child in &loaded.subpackagePackages {
                packages.insert(child.name.clone(), child.clone());
            }
            manager.registerToolPkg(loaded);
        }
        packages.insert("standalone".into(), ToolPackage {
            name: "standalone".into(), ..Default::default()
        });
        (manager, packages)
    }

    fn replacement_registry_snapshot(manager: &ToolPkgManager) -> Value {
        serde_json::json!({
            "containers": manager.getToolPkgContainerRuntimeMap(),
            "subpackages": manager.getToolPkgSubpackageRuntimeMap(),
            "revisions": manager.state.load().catalog.revisions.clone(),
        })
    }

    #[test]
    fn replace_validation_allows_only_its_own_container_and_children() {
        let (manager, packages) = replacement_validation_fixture();
        let before = replacement_registry_snapshot(&manager);
        for children in [&["own_child", "new_child"][..], &[][..]] {
            let replacement = replacement_load_result("package_a", children);
            assert!(manager.canRegisterToolPkgReplacing("package_a", &replacement, &packages));
            assert!(!manager.canRegisterToolPkg(&replacement, &packages));
        }
        assert_eq!(replacement_registry_snapshot(&manager), before);
    }

    #[test]
    fn replace_validation_rejects_other_containers_standalone_and_children() {
        let (manager, packages) = replacement_validation_fixture();
        let before = replacement_registry_snapshot(&manager);
        for name in ["package_b", "standalone", "foreign_child"] {
            let replacement = replacement_load_result("package_a", &["own_child", name]);
            let mut available = packages.clone();
            if name != "standalone" {
                // Runtime ownership must reject these names even without an available entry.
                available.remove(name);
            }
            assert!(!manager.canRegisterToolPkgReplacing("package_a", &replacement, &available));
        }
        let replacement = replacement_load_result("package_b", &[]);
        assert!(!manager.canRegisterToolPkgReplacing("package_a", &replacement, &packages));
        assert!(!manager.canRegisterToolPkgReplacing(
            "missing", &replacement_load_result("missing", &[]), &packages,
        ));
        assert_eq!(replacement_registry_snapshot(&manager), before);

        manager.updateState(|state| { Arc::make_mut(&mut state.catalog).subpackages
            .get_mut("own_child").unwrap().containerPackageName = "package_b".into(); });
        let before = replacement_registry_snapshot(&manager);
        let replacement = replacement_load_result("package_a", &["own_child"]);
        assert!(!manager.canRegisterToolPkgReplacing("package_a", &replacement, &packages));
        assert_eq!(replacement_registry_snapshot(&manager), before);
    }

    #[test]
    fn replace_validation_checks_ownership_of_removed_children() {
        for missing in [false, true] {
            let (manager, packages) = replacement_validation_fixture();
            manager.updateState(|state| {
                let children = &mut Arc::make_mut(&mut state.catalog).subpackages;
                if missing {
                    children.remove("removed_child");
                } else {
                    children.get_mut("removed_child").unwrap().containerPackageName = "package_b".into();
                }
            });
            let before = replacement_registry_snapshot(&manager);
            for children in [&["own_child"][..], &[][..]] {
                let replacement = replacement_load_result("package_a", children);
                assert!(!manager.canRegisterToolPkgReplacing("package_a", &replacement, &packages));
                assert_eq!(replacement_registry_snapshot(&manager), before);
            }
        }
    }

    #[test]
    fn replace_validation_rejects_invalid_or_duplicate_member_names() {
        let (manager, packages) = replacement_validation_fixture();
        let before = replacement_registry_snapshot(&manager);
        for name in ["", " ", " child", "child ", "child\nname", "package_a"] {
            let replacement = replacement_load_result("package_a", &[name]);
            assert!(!manager.canRegisterToolPkgReplacing("package_a", &replacement, &packages));
        }
        let duplicate = replacement_load_result("package_a", &["own_child", "own_child"]);
        assert!(!manager.canRegisterToolPkgReplacing("package_a", &duplicate, &packages));

        let valid = replacement_load_result("package_a", &["own_child"]);
        let mut missing_runtime = valid.clone();
        missing_runtime.containerRuntime.subpackages.clear();
        let mut duplicate_runtime = valid.clone();
        duplicate_runtime.containerRuntime.subpackages.push(valid.containerRuntime.subpackages[0].clone());
        let mut foreign_owner = valid.clone();
        foreign_owner.containerRuntime.subpackages[0].containerPackageName = "package_b".into();
        let mut different_runtime_name = valid.clone();
        different_runtime_name.containerRuntime.subpackages[0].packageName = "another_child".into();
        let mut different_container = valid.clone();
        different_container.containerRuntime.packageName = "package_b".into();
        for invalid in [missing_runtime, duplicate_runtime, foreign_owner, different_runtime_name, different_container] {
            assert!(!manager.canRegisterToolPkgReplacing("package_a", &invalid, &packages));
        }
        assert!(!manager.canRegisterToolPkgReplacing(" package_a", &valid, &packages));
        assert_eq!(replacement_registry_snapshot(&manager), before);
    }

    #[test]
    fn explicit_container_removal_revokes_active_contexts() {
        let (mut manager, factory) = recordingManager();
        let (_, main_lease) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
        let (_, page_lease) = finishImmediateAcquisition(manager.leaseToolPkgExecutionEngine("sidebar", "package_a")).unwrap();
        let (other, other_lease) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_b")).unwrap();
        let old_runtime = manager.removeToolPkgContainer("package_a").unwrap();
        assert!(factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
        assert!(factory.engines.lock().unwrap()[1].destroyed.load(Ordering::Acquire));
        assert!(manager.findToolPkgExecutionEngine("toolpkg_main:package_a", "package_a").is_none());
        assert!(Arc::ptr_eq(&other, &manager.findToolPkgExecutionEngine("toolpkg_main:package_b", "package_b").unwrap()));
        manager.registerToolPkg(ToolPkgLoadResult {
            containerPackage: ToolPackage { name: "package_a".into(), ..Default::default() },
            containerRuntime: old_runtime,
            ..Default::default()
        });
        let (replacement, replacement_lease) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
        drop(main_lease);
        drop(page_lease);
        assert!(Arc::ptr_eq(&replacement, &manager.findToolPkgExecutionEngine("toolpkg_main:package_a", "package_a").unwrap()));
        assert!(!factory.engines.lock().unwrap()[3].destroyed.load(Ordering::Acquire));
        assert!(!factory.engines.lock().unwrap()[2].destroyed.load(Ordering::Acquire));
        drop(replacement_lease);
        drop(other_lease);
    }

    /// Creates a registered dependency graph without requiring archive files.
    fn dependency_manager(graph: &[(&str, &[&str])]) -> ToolPkgManager {
        let (mut manager, _) = recordingManager();
        manager.updateState(|state| { Arc::make_mut(&mut state.catalog).containers.clear(); });
        for (name, dependencies) in graph {
            manager.registerToolPkg(ToolPkgLoadResult {
                containerPackage: ToolPackage { name: (*name).into(), ..Default::default() },
                containerRuntime: ToolPkgContainerRuntime {
                    packageName: (*name).into(), version: "1.0.0".into(), mainEntry: "main.js".into(),
                    requires: dependencies.iter().map(|id| crate::toolpkg::ToolPkgParser::ToolPkgManifestRequirement {
                        id: (*id).into(), ..Default::default()
                    }).collect(), ..Default::default()
                }, ..Default::default()
            });
        }
        manager
    }

    /// Orders a diamond graph before its consumers regardless of registration or alphabetical order.
    #[test]
    fn dependencies_order_executable_containers() {
        let manager = dependency_manager(&[("a", &["c", "b"]), ("c", &["z"]), ("b", &["z"]), ("z", &[])]);
        let enabled = vec!["a".into(), "b".into(), "c".into(), "z".into()];
        assert_eq!(manager.getEnabledToolPkgContainerRuntimes(&enabled).iter()
            .map(|runtime| runtime.packageName.as_str()).collect::<Vec<_>>(), ["z", "b", "c", "a"]);
        assert!(manager.resolveToolPkgDependencies(&enabled).iter().all(|runtime| runtime.dependencyIssues.is_empty()));
    }

    /// Suspends an owner, its children and all dependent plugins without changing requested activation.
    #[test]
    fn environment_suspension_preserves_activation_preferences() {
        let manager = dependency_manager(&[("coding", &[]), ("characters", &[]),
            ("waifu", &["characters"]), ("voice", &["waifu"]), ("terminal", &[])]);
        manager.updateState(|state| { Arc::make_mut(&mut state.catalog).containers.get_mut("coding").unwrap().suspends = vec!["characters".into()]; });
        manager.updateState(|state| { Arc::make_mut(&mut state.catalog).containers.get_mut("characters").unwrap().subpackages.push(ToolPkgSubpackageRuntime {
            packageName: "memory".into(), containerPackageName: "characters".into(), ..Default::default()
        }); });
        let requested = vec!["characters".into(), "waifu".into(), "voice".into(), "terminal".into(), "memory".into()];
        assert_eq!(manager.getEnabledToolPkgContainerRuntimes(&requested).len(), 4);
        let mut coding = requested.clone();
        coding.push("coding".into());
        assert_eq!(manager.getEnabledToolPkgContainerRuntimes(&coding).iter()
            .map(|runtime| runtime.packageName.as_str()).collect::<Vec<_>>(), ["coding", "terminal"]);
        let disabled = manager.resolveToolPkgDependencies(&["coding".into()]);
        assert!(disabled.iter().find(|r| r.packageName == "characters").unwrap().dependencyIssues.is_empty());
        let resolved = manager.resolveToolPkgDependencies(&coding);
        for (name, code) in [("characters", "suspended_by"), ("waifu", "suspended"), ("voice", "suspended")] {
            let runtime = resolved.iter().find(|r| r.packageName == name).unwrap();
            assert_eq!(runtime.dependencyIssues[0].code, code);
        }
        for owner in ["characters", "waifu", "voice"] {
            assert!(!manager.isEnabledToolPkgContainer(owner, &coding));
            assert!(manager.getToolPkgMainScriptInternal(owner, &coding).is_none());
        }
        assert_eq!(manager.getEnabledToolPkgContainerRuntimes(&requested).len(), 4);
    }

    /// Checks admission against the complete catalog for every activation combination.
    #[test]
    fn owner_admission_matches_catalog_with_each_activation_combination() {
        let manager = dependency_manager(&[("a", &["b", "c"]), ("b", &["d"]), ("c", &["d"]),
            ("d", &[]), ("cycle", &["cycle"]), ("missing", &["absent"]),
            ("coding", &["c"]), ("other", &[])]);
        manager.updateState(|state| { Arc::make_mut(&mut state.catalog).containers.get_mut("d").unwrap().subpackages.push(ToolPkgSubpackageRuntime {
            packageName: "child".into(), containerPackageName: "d".into(), ..Default::default()
        }); });
        manager.updateState(|state| { Arc::make_mut(&mut state.catalog).containers.get_mut("coding").unwrap().suspends = vec!["d".into()]; });
        manager.updateState(|state| { Arc::make_mut(&mut state.catalog).containers.get_mut("other").unwrap().suspends = vec!["coding".into()]; });
        let names = ["a", "b", "c", "d", "cycle", "missing", "child", "coding", "other"];
        for mask in 0..1 << names.len() {
            let enabled = names.iter().enumerate().filter(|(index, _)| mask & (1 << index) != 0)
                .map(|(_, name)| (*name).into()).collect::<Vec<_>>();
            let active = manager.getEnabledToolPkgContainerRuntimes(&enabled);
            for name in names {
                assert_eq!(manager.isEnabledToolPkgContainer(name, &enabled),
                    active.iter().any(|runtime| runtime.packageName == name), "{name}, {enabled:?}");
            }
        }
    }

    /// Measures the former catalog-cloning admission path with realistic owned hook payloads.
    #[test]
    #[ignore = "manual admission performance comparison"]
    fn owner_admission_payload_benchmark() {
        let manager = dependency_manager(&[("coding", &[]), ("characters", &[]), ("review", &[])]);
        manager.updateState(|state| {
            let containers = &mut Arc::make_mut(&mut state.catalog).containers;
            containers.get_mut("coding").unwrap().suspends = vec!["characters".into()];
            let template = containers.get("review").unwrap().clone();
            for index in 0..40 {
                let mut runtime = template.clone();
                runtime.packageName = format!("plugin-{index}");
                runtime.messageProcessingPlugins.push(crate::toolpkg::ToolPkgParser::ToolPkgFunctionHookRuntime {
                    id: "display".into(), function: "display".into(),
                    functionSource: Some("x".repeat(128 * 1024)),
                });
                containers.insert(runtime.packageName.clone(), runtime);
            }
        });
        let enabled = manager.getToolPkgContainerRuntimes().into_iter().map(|runtime| runtime.packageName).collect::<Vec<_>>();
        let iterations = 1000;
        let started = std::time::Instant::now();
        for _ in 0..iterations {
            assert!(std::hint::black_box(manager.getEnabledToolPkgContainerRuntimes(&enabled))
                .iter().any(|runtime| runtime.packageName == "review"));
        }
        let previous = started.elapsed();
        let started = std::time::Instant::now();
        for _ in 0..iterations {
            assert!(std::hint::black_box(manager.isEnabledToolPkgContainer("review", &enabled)));
        }
        eprintln!("ADMISSION_BENCH iterations={iterations} oldMs={:.3} newMs={:.3}", previous.as_secs_f64() * 1000.0, started.elapsed().as_secs_f64() * 1000.0);
    }

    /// Reports cycles, self-dependencies and missing prerequisites without activating their consumers.
    #[test]
    fn dependencies_report_unresolvable_graphs() {
        let manager = dependency_manager(&[("a", &["b"]), ("b", &["a"]), ("consumer", &["a"]),
            ("self", &["self"]), ("missing", &["absent"]), ("blocked", &["missing"]), ("valid", &[])]);
        let enabled = manager.getToolPkgContainerRuntimes().iter().map(|runtime| runtime.packageName.clone()).collect::<Vec<_>>();
        let active = manager.getEnabledToolPkgContainerRuntimes(&enabled);
        assert_eq!(active.iter().map(|runtime| runtime.packageName.as_str()).collect::<Vec<_>>(), ["valid"]);
        for runtime in manager.resolveToolPkgDependencies(&enabled).iter().filter(|runtime| runtime.packageName != "valid") {
            assert_eq!(runtime.dependencyIssues.len(), 1, "{}", runtime.packageName);
            assert_eq!(runtime.dependencyIssues[0].code, if runtime.packageName == "missing" { "missing" } else { "unresolved" });
            assert!(!manager.isEnabledToolPkgContainer(&runtime.packageName, &enabled));
            assert!(manager.getToolPkgMainScriptInternal(&runtime.packageName, &enabled).is_none());
        }
    }

    /// Recomputes transitive activation after enabling, upgrading or removing a prerequisite.
    #[test]
    fn dependencies_recover_after_prerequisite_changes() {
        let manager = dependency_manager(&[("a", &["b"]), ("b", &["z"]), ("z", &[])]);
        let enabled = vec!["a".into(), "b".into()];
        let catalog = manager.resolveToolPkgDependencies(&enabled);
        assert_eq!(catalog.iter().find(|runtime| runtime.packageName == "b").unwrap().dependencyIssues[0].code, "disabled");
        assert!(manager.getEnabledToolPkgContainerRuntimes(&enabled).is_empty());
        let enabled = vec!["a".into(), "b".into(), "z".into()];
        assert_eq!(manager.getEnabledToolPkgContainerRuntimes(&enabled).len(), 3);
        for (minimum, maximum, version, compatible) in [
            (Some("2.0.0"), None, "1.0.0", false), (None, Some("1.0.0"), "2.0.0", false),
            (Some("1.0.0"), Some("1.0.0"), "1.0.0", true), (Some("1.0.0"), None, "invalid", false),
        ] {
            manager.updateState(|state| {
                let containers = &mut Arc::make_mut(&mut state.catalog).containers;
                let requirement = &mut containers.get_mut("b").unwrap().requires[0];
                requirement.minVersion = minimum.map(str::to_string);
                requirement.maxVersion = maximum.map(str::to_string);
                containers.get_mut("z").unwrap().version = version.into();
            });
            assert_eq!(manager.isEnabledToolPkgContainer("a", &enabled), compatible);
            let catalog = manager.resolveToolPkgDependencies(&enabled);
            let issues = &catalog.iter().find(|runtime| runtime.packageName == "b").unwrap().dependencyIssues;
            if compatible { assert!(issues.is_empty()); } else { assert_eq!(issues[0].code, "version_incompatible"); }
        }
        manager.updateState(|state| { Arc::make_mut(&mut state.catalog).containers.remove("z"); });
        assert!(manager.getEnabledToolPkgContainerRuntimes(&enabled).is_empty());
    }

    /// Keeps container activation consistent for hooks and execution owners when only a child is enabled.
    #[test]
    fn containerActivationIncludesEnabledSubpackageAndRejectsInactiveOwners() {
        let (mut manager, _) = recordingManager();
        let owner = "com.operit.daily_life";
        let child = "daily_life";
        manager.registerToolPkg(ToolPkgLoadResult {
            containerPackage: ToolPackage { name: owner.into(), ..ToolPackage::default() },
            containerRuntime: ToolPkgContainerRuntime {
                packageName: owner.into(), mainEntry: "dist/main.js".into(),
                subpackages: vec![ToolPkgSubpackageRuntime {
                    packageName: child.into(), containerPackageName: owner.into(),
                    subpackageId: child.into(), ..ToolPkgSubpackageRuntime::default()
                }],
                ..ToolPkgContainerRuntime::default()
            },
            ..ToolPkgLoadResult::default()
        });
        for enabled in [owner, child] {
            let active = manager.getEnabledToolPkgContainerRuntimes(&[enabled.into()]);
            assert_eq!(active.len(), 1);
            assert_eq!(active[0].packageName, owner);
        }
        assert!(manager.getEnabledToolPkgContainerRuntimes(&[]).is_empty());
        assert!(manager.getEnabledToolPkgContainerRuntimes(&["unregistered-child".into()]).is_empty());
    }

    /// Creates a manager whose ToolPkg archive exposes modules for resource snapshot assertions.
    fn snapshotRecordingManager() -> (ToolPkgManager, Arc<RecordingExecutionEngineFactory>) {
        let factory = Arc::new(RecordingExecutionEngineFactory::default());
        let manager = ToolPkgManager::new(
            factory.clone(),
            Arc::new(SnapshotAssetSource),
            Arc::new(operit_vfs::VisualFileSystem::VisualFileSystem::builtinOnly(Arc::new(TestFileSystemHost::default()), "/".into(), "/workspaces".into())),
        );
        (manager, factory)
    }

    /// Verifies an opaque context key cannot be reused under a different container owner.
    #[test]
    fn rejectsContextOwnershipMismatch() {
        let (manager, _) = recordingManager();
        finishImmediateAcquisition(manager.getToolPkgExecutionEngine("opaque-main-context", "package_a")).unwrap();
        assert_eq!(finishImmediateAcquisition(manager.getToolPkgExecutionEngine("opaque-main-context", "package_b")).err().unwrap(), "ToolPkg execution context belongs to a different container");
    }

    /// Verifies each acquired context lease keeps the engine alive until released.
    #[test]
    fn retainsExecutionEngineUntilEveryLeaseIsReleased() {
        let (manager, factory) = recordingManager();
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("shared-ui-context", "package_a"));
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("shared-ui-context", "package_a"));

        manager.releaseToolPkgExecutionEngine("shared-ui-context", "package_a");

        let engines = factory
            .engines
            .lock()
            .expect("recording engine factory mutex poisoned");
        assert_eq!(engines.len(), 1);
        assert!(!engines[0].destroyed.load(Ordering::Acquire));
        drop(engines);
        assert!(manager
            .findToolPkgExecutionEngine("shared-ui-context", "package_a")
            .is_some());

        manager.releaseToolPkgExecutionEngine("shared-ui-context", "package_a");

        let engines = factory
            .engines
            .lock()
            .expect("recording engine factory mutex poisoned");
        assert!(engines[0].destroyed.load(Ordering::Acquire));
        assert!(manager
            .findToolPkgExecutionEngine("shared-ui-context", "package_a")
            .is_none());
    }

    /// Regression: tab disposal can consult/release the registry while a new
    /// sidebar worker waits for package-manager authentication during startup.
    #[test]
    fn workerStartupDoesNotHoldExecutionRegistryLock() {
        let (manager, factory) = recordingManager();
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("old-sidebar", "package_a"));
        let duringStartup = manager.clone();
        *factory.onCreate.lock().unwrap() = Some(Arc::new(move || {
            duringStartup.releaseToolPkgExecutionEngine("old-sidebar", "package_a");
        }));
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("new-sidebar", "package_a"));
        assert!(manager.findToolPkgExecutionEngine("old-sidebar", "package_a").is_none());
        assert!(manager.findToolPkgExecutionEngine("new-sidebar", "package_a").is_some());
        *factory.onCreate.lock().unwrap() = None;
        manager.releaseToolPkgExecutionEngine("new-sidebar", "package_a");
    }

    /// Racing creations reuse one winner, count both leases, and dispose the
    /// losing worker without holding the registry mutex.
    #[test]
    fn concurrentStartupKeepsBothLeasesAndDestroysUnusedWorker() {
        let (manager, factory) = recordingManager();
        let barrier = Arc::new(std::sync::Barrier::new(2));
        *factory.onCreate.lock().unwrap() = Some(Arc::new(move || { barrier.wait(); }));
        std::thread::scope(|scope| {
            for _ in 0..2 {
                let manager = manager.clone();
                scope.spawn(move || finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("same-sidebar", "package_a")));
            }
        });
        *factory.onCreate.lock().unwrap() = None;
        let destroyed = || factory.engines.lock().unwrap().iter().filter(|engine| engine.destroyed.load(Ordering::Acquire)).count();
        assert_eq!(factory.engines.lock().unwrap().len(), 2);
        assert_eq!(destroyed(), 1);
        manager.releaseToolPkgExecutionEngine("same-sidebar", "package_a");
        assert!(manager.findToolPkgExecutionEngine("same-sidebar", "package_a").is_some());
        manager.releaseToolPkgExecutionEngine("same-sidebar", "package_a");
        assert_eq!(destroyed(), 2);
    }

    /// Replaces the current catalog through the same entry point used by package scans.
    fn rescanRuntimeCatalog(manager: &mut ToolPkgManager) {
        let containers = manager.getToolPkgContainerRuntimeMap();
        let subpackages = manager.getToolPkgSubpackageRuntimeMap();
        manager.replaceRuntimeMaps(containers, subpackages);
    }

    /// Keeps both container-owned main realms and leased pages through unchanged catalog scans.
    #[test]
    fn catalogScanPreservesMainRealmsAndLeasedContexts() {
        let (manager, factory) = recordingManager();
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("package-a-sidebar", "package_a")).unwrap();
        let sidebar = manager.findToolPkgExecutionEngine("package-a-sidebar", "package_a").unwrap();
        finishImmediateAcquisition(manager.getToolPkgExecutionEngine("package-a-main", "package_a")).unwrap();
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("package-b-provider", "package_b")).unwrap();
        let provider = manager.findToolPkgExecutionEngine("package-b-provider", "package_b").unwrap();
        finishImmediateAcquisition(manager.getToolPkgExecutionEngine("package-b-main", "package_b")).unwrap();

        rescanRuntimeCatalog(&mut manager.clone());

        assert!(Arc::ptr_eq(&sidebar, &manager.findToolPkgExecutionEngine("package-a-sidebar", "package_a").unwrap()));
        assert!(Arc::ptr_eq(&provider, &manager.findToolPkgExecutionEngine("package-b-provider", "package_b").unwrap()));
        assert!(manager.findToolPkgExecutionEngine("package-a-main", "package_a").is_some());
        assert!(manager.findToolPkgExecutionEngine("package-b-main", "package_b").is_some());
        {
            let engines = factory.engines.lock().unwrap();
            assert!(!engines[0].destroyed.load(Ordering::Acquire));
            assert!(!engines[1].destroyed.load(Ordering::Acquire));
            assert!(!engines[2].destroyed.load(Ordering::Acquire));
            assert!(!engines[3].destroyed.load(Ordering::Acquire));
        }
        manager.releaseToolPkgExecutionEngine("package-a-sidebar", "package_a");
        manager.releaseToolPkgExecutionEngine("package-b-provider", "package_b");
        manager.revokeContainerExecutionContexts("package_a");
        manager.revokeContainerExecutionContexts("package_b");
        assert!(factory.engines.lock().unwrap().iter().all(|engine| engine.destroyed.load(Ordering::Acquire)));
    }

    /// Preserves a live sidebar when fresh scans deserialize identical multilingual metadata.
    #[test]
    fn multilingualCatalogRescanPreservesSidebarRealm() {
        let (mut manager, factory) = recordingManager();
        let mut containers = manager.getToolPkgContainerRuntimeMap();
        let runtime = containers.get_mut("package_a").unwrap();
        runtime.displayName = serde_json::from_value(serde_json::json!({
            "zh": "角色卡", "en": "Characters", "default": "Characters",
            "ja": "キャラクター", "fr": "Personnages", "de": "Charaktere"
        })).unwrap();
        runtime.description = runtime.displayName.clone();
        let snapshot = serde_json::to_value(&containers).unwrap();
        let subpackages = manager.getToolPkgSubpackageRuntimeMap();
        manager.replaceRuntimeMaps(containers, subpackages.clone());
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("character-sidebar", "package_a")).unwrap();
        let sidebar = manager.findToolPkgExecutionEngine("character-sidebar", "package_a").unwrap();
        let (_, mainLease) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
        drop(mainLease);
        for _ in 0..32 {
            let rescanned = serde_json::from_value(snapshot.clone()).unwrap();
            manager.replaceRuntimeMaps(rescanned, subpackages.clone());
            let current = manager.findToolPkgExecutionEngine("character-sidebar", "package_a")
                .expect("unchanged multilingual metadata must preserve the sidebar");
            assert!(Arc::ptr_eq(&sidebar, &current));
            assert!(factory.engines.lock().unwrap().iter()
                .all(|engine| !engine.destroyed.load(Ordering::Acquire)));
        }
        let mut changed: BTreeMap<String, ToolPkgContainerRuntime> =
            serde_json::from_value(snapshot).unwrap();
        changed.get_mut("package_a").unwrap().displayName.values
            .insert("en".into(), "Updated characters".into());
        manager.replaceRuntimeMaps(changed, subpackages);
        assert!(manager.findToolPkgExecutionEngine("character-sidebar", "package_a").is_none());
        assert!(factory.engines.lock().unwrap().iter()
            .all(|engine| engine.destroyed.load(Ordering::Acquire)));
    }

    /// Preserves engine identity and every counted lease across repeated catalog replacement.
    #[test]
    fn catalogReplacementKeepsLeasedContextUntilLastRelease() {
        let (mut manager, factory) = recordingManager();
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("shared-sidebar", "package_a")).unwrap();
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("shared-sidebar", "package_a")).unwrap();
        let engine = manager.findToolPkgExecutionEngine("shared-sidebar", "package_a").unwrap();
        let containers = manager.getToolPkgContainerRuntimeMap();
        let subpackages = manager.getToolPkgSubpackageRuntimeMap();

        manager.replaceRuntimeMaps(containers, subpackages);
        rescanRuntimeCatalog(&mut manager);
        assert!(Arc::ptr_eq(&engine, &manager.findToolPkgExecutionEngine("shared-sidebar", "package_a").unwrap()));
        assert_eq!(factory.engines.lock().unwrap().len(), 1);

        manager.releaseToolPkgExecutionEngine("shared-sidebar", "package_a");
        rescanRuntimeCatalog(&mut manager);
        assert!(!factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
        assert!(manager.findToolPkgExecutionEngine("shared-sidebar", "package_a").is_some());

        manager.releaseToolPkgExecutionEngine("shared-sidebar", "package_a");
        assert!(factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
        assert!(manager.findToolPkgExecutionEngine("shared-sidebar", "package_a").is_none());
    }

    /// Revokes leased and cached contexts for one container without affecting other owners.
    #[test]
    fn containerRevocationIncludesLeasesAndPreservesOtherOwners() {
        let (manager, factory) = recordingManager();
        finishImmediateAcquisition(manager.getToolPkgExecutionEngine("package-a-main", "package_a"));
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("package-a-xml-node", "package_a")).unwrap();
        finishImmediateAcquisition(manager.getToolPkgExecutionEngine("package-b-provider", "package_b"));

        manager.revokeContainerExecutionContexts("package_a");

        let engines = factory
            .engines
            .lock()
            .expect("recording engine factory mutex poisoned");
        assert!(engines[0].destroyed.load(Ordering::Acquire));
        assert!(engines[1].destroyed.load(Ordering::Acquire));
        assert!(!engines[2].destroyed.load(Ordering::Acquire));
        assert!(manager
            .findToolPkgExecutionEngine("package-a-main", "package_a")
            .is_none());
        assert!(manager
            .findToolPkgExecutionEngine("package-b-provider", "package_b")
            .is_some());
    }

    /// Verifies a cloned IPC runtime view remains usable while its external owner lock is held.
    #[test]
    fn clonedRuntimeViewDoesNotAcquireExternalOwnerLock() {
        let (mut manager, _) = recordingManager();
        manager.registerToolPkg(ToolPkgLoadResult {
            containerPackage: ToolPackage {
                name: "package_a".to_string(),
                ..ToolPackage::default()
            },
            containerRuntime: ToolPkgContainerRuntime {
                packageName: "package_a".to_string(),
                mainEntry: "dist/main.js".to_string(),
                ..ToolPkgContainerRuntime::default()
            },
            ..ToolPkgLoadResult::default()
        });
        let runtimeView = manager.clone();
        let externalOwner = Arc::new(Mutex::new(manager));
        let ownerGuard = externalOwner
            .lock()
            .expect("external ToolPkg owner mutex poisoned");
        let (sender, receiver) = std::sync::mpsc::channel();
        let worker = std::thread::spawn(move || {
            let runtime = runtimeView.getToolPkgContainerRuntime("package_a");
            sender
                .send(runtime.map(|value| value.packageName))
                .expect("runtime view result receiver must remain connected");
        });

        assert_eq!(
            receiver
                .recv_timeout(Duration::from_secs(1))
                .expect("runtime view must not wait for the external owner lock"),
            Some("package_a".to_string())
        );
        drop(ownerGuard);
        worker.join().expect("runtime view worker must finish");
    }

    /// Verifies navigation hooks yield to the caller and preserve their event payload.
    #[test]
    fn asyncNavigationHookYieldsUntilHostExecutionCompletes() {
        let (mut manager, factory) = snapshotRecordingManager();
        manager.registerToolPkg(ToolPkgLoadResult {
            containerPackage: ToolPackage {
                name: "snapshot_package".to_string(),
                ..ToolPackage::default()
            },
            containerRuntime: ToolPkgContainerRuntime {
                packageName: "snapshot_package".to_string(),
                mainEntry: "dist/main.js".to_string(),
                sourceType: ToolPkgSourceType::ASSET,
                sourcePath: "snapshot-package.toolpkg".to_string(),
                ..ToolPkgContainerRuntime::default()
            },
            ..ToolPkgLoadResult::default()
        });
        let enabled = vec!["snapshot_package".to_string()];
        let payload = serde_json::json!({"entryId": "open_bing_with_action"});
        let mut execution = Box::pin(manager.dispatchToolPkgHookAsync(
            &enabled,
            ToolPkgHookInvocation {
                containerPackageName: "snapshot_package".to_string(),
                functionName: "openBingFromSidebar".to_string(),
                event: "toolpkg_navigation_entry_action".to_string(),
                eventName: Some("navigation_entry_action".to_string()),
                pluginId: Some("open_bing_with_action".to_string()),
                inlineFunctionSource: None,
                eventPayload: payload.clone(),
                executionContextKey: None,
                runtimeKind: None,
                envOverrides: BTreeMap::new(),
                timestampMs: 1,
                timeoutMillis: None,
                dispatchIntermediateOnMain: true,
                onIntermediateResult: None,
            },
        ));
        let mut context = std::task::Context::from_waker(std::task::Waker::noop());
        assert!(std::future::Future::poll(execution.as_mut(), &mut context).is_pending());
        assert_eq!(
            std::future::Future::poll(execution.as_mut(), &mut context),
            std::task::Poll::Ready(Ok(Some("hook completed".to_string())))
        );
        let engines = factory
            .engines
            .lock()
            .expect("recording engine mutex poisoned");
        let params = engines[0]
            .asyncHookParams
            .lock()
            .expect("async hook params mutex poisoned");
        let params = params
            .as_ref()
            .expect("hook must use asynchronous host execution");
        assert_eq!(params["eventPayload"], payload);
        assert_eq!(params["event"], "navigation_entry_action");
        assert_eq!(params["functionName"], "openBingFromSidebar");
    }

    /// Verifies ToolPkg contexts resolve modules through their bound resource host.
    #[test]
    fn createsToolPkgExecutionEngineWithResourceHost() {
        let (mut manager, factory) = snapshotRecordingManager();
        manager.registerToolPkg(ToolPkgLoadResult {
            containerPackage: ToolPackage {
                name: "snapshot_package".to_string(),
                ..ToolPackage::default()
            },
            containerRuntime: ToolPkgContainerRuntime {
                packageName: "snapshot_package".to_string(),
                mainEntry: "dist/main.js".to_string(),
                sourceType: ToolPkgSourceType::ASSET,
                sourcePath: "snapshot-package.toolpkg".to_string(),
                ..ToolPkgContainerRuntime::default()
            },
            ..ToolPkgLoadResult::default()
        });

        pollReadyCompletion(manager.dispatchToolPkgHook(
            &["snapshot_package".to_string()],
            ToolPkgHookInvocation {
                containerPackageName: "snapshot_package".to_string(),
                functionName: "onInputMenuToggle".to_string(),
                event: "input_menu_toggle".to_string(),
                eventName: None,
                pluginId: Some("snapshot_hook".to_string()),
                inlineFunctionSource: None,
                eventPayload: Value::Object(Default::default()),
                executionContextKey: None,
                runtimeKind: None,
                envOverrides: BTreeMap::new(),
                timestampMs: 1,
                timeoutMillis: Some(1_000),
                dispatchIntermediateOnMain: true,
                onIntermediateResult: None,
            },
        ))
        .expect("snapshot ToolPkg hook dispatch must succeed");

        let contexts = factory
            .contexts
            .lock()
            .expect("recording context factory mutex poisoned");
        let context = contexts
            .first()
            .expect("ToolPkg hook execution must create a bound context");
        assert_eq!(context.context_key, "toolpkg_main:snapshot_package");
        assert_eq!(context.container_package_name, "snapshot_package");
        assert!(context
            .text_resource_host
            .read_toolpkg_text_resource("snapshot_package", "dist/main.js")
            .expect("bound host must read the main module")
            .expect("main module must exist")
            .contains("onInputMenuToggle"));
        assert!(context
            .text_resource_host
            .read_toolpkg_text_resource("snapshot_package", "dist/shared.js")
            .expect("bound host must read the shared module")
            .expect("shared module must exist")
            .contains("createDefinition"));
    }
    struct AcquisitionTestWaker;

    impl std::task::Wake for AcquisitionTestWaker {
        /// Keeps immediately completing factory tests independent of an async executor.
        fn wake(self: Arc<Self>) {}
    }

    /// Polls the recording factory's immediate asynchronous acquisition exactly once.
    fn finishImmediateAcquisition<T>(future: impl std::future::Future<Output = T>) -> T {
        let waker = std::task::Waker::from(Arc::new(AcquisitionTestWaker));
        let mut context = std::task::Context::from_waker(&waker);
        let mut future = std::pin::pin!(future);
        match future.as_mut().poll(&mut context) {
            std::task::Poll::Ready(result) => result,
            std::task::Poll::Pending => panic!("Recording factory must complete immediately"),
        }
    }

    /// Asynchronous acquisition preserves counted leases and reuses the live page context.
    #[test]
    fn asynchronousAcquisitionKeepsCountedLeases() {
        let (manager, factory) = recordingManager();
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngineAsync("async-page", "package_a")).unwrap();
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngineAsync("async-page", "package_a")).unwrap();
        assert_eq!(factory.engines.lock().unwrap().len(), 1);
        manager.releaseToolPkgExecutionEngine("async-page", "package_a");
        assert!(manager.findToolPkgExecutionEngine("async-page", "package_a").is_some());
        manager.releaseToolPkgExecutionEngine("async-page", "package_a");
        assert!(factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
    }

    /// Revoking a container while preparation is pending prevents publication of a stale engine.
    #[test]
    fn asynchronousAcquisitionRejectsRevokedContainer() {
        let (manager, factory) = recordingManager();
        let revoker = manager.clone();
        *factory.onCreate.lock().unwrap() = Some(Arc::new(move || {
            revoker.revokeContainerExecutionContexts("package_a");
        }));
        let result = finishImmediateAcquisition(manager.acquireToolPkgExecutionEngineAsync("async-revoked", "package_a"));
        assert_eq!(result.unwrap_err(), "ToolPkg execution context was revoked during engine acquisition");
        assert!(manager.findToolPkgExecutionEngine("async-revoked", "package_a").is_none());
        assert!(factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
        *factory.onCreate.lock().unwrap() = None;
    }

    /// Factory failures leave no published page context or counted lease.
    #[test]
    fn asynchronousAcquisitionPreservesFactoryError() {
        let (manager, factory) = recordingManager();
        *factory.creationError.lock().unwrap() = Some("prepared bootstrap failed".into());
        let result = finishImmediateAcquisition(manager.acquireToolPkgExecutionEngineAsync("async-error", "package_a"));
        assert_eq!(result.unwrap_err(), "prepared bootstrap failed");
        assert!(manager.findToolPkgExecutionEngine("async-error", "package_a").is_none());
        assert!(factory.engines.lock().unwrap().is_empty());
    }

    /// Verifies failed startup creates no cached engine and consumes no context lease.
    #[test]
    fn failedInitializationDoesNotRegisterAnEngineOrLease() {
        let (manager, factory) = recordingManager();
        *factory.creationError.lock().unwrap() = Some("duplicate tool catalog".into());
        assert_eq!(finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("failed-sidebar", "package_a")).unwrap_err(), "duplicate tool catalog");
        assert!(manager.findToolPkgExecutionEngine("failed-sidebar", "package_a").is_none());
        assert!(factory.engines.lock().unwrap().is_empty());
        *factory.creationError.lock().unwrap() = None;
        finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("failed-sidebar", "package_a")).unwrap();
        manager.releaseToolPkgExecutionEngine("failed-sidebar", "package_a");
        assert!(manager.findToolPkgExecutionEngine("failed-sidebar", "package_a").is_none());
        assert!(factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
    }

    /// Verifies a racing different owner rejects the losing engine and disposes it outside the registry lock.
    #[test]
    fn concurrentDifferentOwnerDisposesRejectedWorker() {
        let (manager, factory) = recordingManager();
        let competing = manager.clone();
        let weakFactory = Arc::downgrade(&factory);
        *factory.onCreate.lock().unwrap() = Some(Arc::new(move || {
            weakFactory.upgrade().unwrap().onCreate.lock().unwrap().take();
            finishImmediateAcquisition(competing.acquireToolPkgExecutionEngine("raced-sidebar", "package_b")).unwrap();
        }));
        assert_eq!(finishImmediateAcquisition(manager.acquireToolPkgExecutionEngine("raced-sidebar", "package_a")).unwrap_err(),
            "ToolPkg execution context belongs to a different container");
        assert_eq!(finishImmediateAcquisition(manager.getToolPkgExecutionEngine("raced-sidebar", "package_a")).err().unwrap(),
            "ToolPkg execution context belongs to a different container");
        assert!(manager.findToolPkgExecutionEngine("raced-sidebar", "package_b").is_some());
        let engines = factory.engines.lock().unwrap().clone();
        assert_eq!(engines.len(), 2);
        assert!(!engines[0].destroyed.load(Ordering::Acquire));
        assert!(engines[1].destroyed.load(Ordering::Acquire));
        manager.releaseToolPkgExecutionEngine("raced-sidebar", "package_b");
        assert!(engines[0].destroyed.load(Ordering::Acquire));
    }

    #[test]
    fn mainInvocationsKeepRealmAfterCompletionAndCancellation() {
        let (mut manager, factory) = recordingManager();
        let (first, lease) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
        drop(lease);
        rescanRuntimeCatalog(&mut manager);
        for _ in 0..3 {
            let (next, lease) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
            assert!(Arc::ptr_eq(&first, &next));
            // Dropping the future cancels the call; the container still owns the realm.
            drop(async move { let _lease = lease; std::future::pending::<()>().await });
        }
        assert_eq!(factory.engines.lock().unwrap().len(), 1);
        assert!(!factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
        manager.revokeContainerExecutionContexts("package_a");
        assert!(factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
    }

    #[test]
    fn transientLeaseDestroysRealmWhenLastCallEnds() {
        let (manager, factory) = recordingManager();
        let (_, first) = finishImmediateAcquisition(manager.leaseToolPkgExecutionEngine("temporary", "package_a")).unwrap();
        let (_, second) = finishImmediateAcquisition(manager.leaseToolPkgExecutionEngine("temporary", "package_a")).unwrap();
        drop(first);
        assert!(!factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
        drop(second);
        assert!(factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
    }

    #[test]
    fn staleLeaseCannotReleaseReplacementRealm() {
        let (manager, factory) = recordingManager();
        let (_, stale) = finishImmediateAcquisition(manager.leaseToolPkgExecutionEngine("same-key", "package_a")).unwrap();
        manager.revokeContainerExecutionContexts("package_a");
        let (_, current) = finishImmediateAcquisition(manager.leaseToolPkgExecutionEngine("same-key", "package_a")).unwrap();
        drop(stale);
        assert!(!factory.engines.lock().unwrap()[1].destroyed.load(Ordering::Acquire));
        drop(current);
        assert!(factory.engines.lock().unwrap()[1].destroyed.load(Ordering::Acquire));
    }

    #[test]
    fn changedCatalogRevokesMainAndActivePageOnlyForChangedOwner() {
        let (mut manager, factory) = recordingManager();
        let (_, stale) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
        let (_, page) = finishImmediateAcquisition(manager.leaseToolPkgExecutionEngine("sidebar", "package_a")).unwrap();
        let (other, otherLease) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_b")).unwrap();
        drop(otherLease);
        let mut containers = manager.getToolPkgContainerRuntimeMap();
        containers.get_mut("package_a").unwrap().mainEntry = "dist/updated-main.js".into();
        let subpackages = manager.getToolPkgSubpackageRuntimeMap();
        manager.replaceRuntimeMaps(containers, subpackages);
        assert!(factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
        assert!(factory.engines.lock().unwrap()[1].destroyed.load(Ordering::Acquire));
        assert!(Arc::ptr_eq(&other, &manager.findToolPkgExecutionEngine("toolpkg_main:package_b", "package_b").unwrap()));
        let (_, replacement) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
        drop(stale);
        drop(page);
        drop(replacement);
        assert!(!factory.engines.lock().unwrap()[3].destroyed.load(Ordering::Acquire));
        manager.removeToolPkgContainer("package_a");
        assert!(factory.engines.lock().unwrap()[3].destroyed.load(Ordering::Acquire));
        manager.updateExecutionEngineFactory(Arc::new(RecordingExecutionEngineFactory::default()));
        assert!(factory.engines.lock().unwrap()[2].destroyed.load(Ordering::Acquire));
    }

    /// Creates a real compressed main-script archive for source-generation tests.
    fn mainScriptArchive(script: &str) -> Vec<u8> {
        let mut archive = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
        archive.start_file("main.js", zip::write::SimpleFileOptions::default()
            .compression_method(zip::CompressionMethod::Deflated)).unwrap();
        archive.write_all(script.as_bytes()).unwrap();
        archive.finish().unwrap().into_inner()
    }

    /// Reads main code once per catalog generation and invalidates both directory and archive snapshots.
    #[test]
    fn mainScriptSourcesFollowCatalogGenerationAndShutdown() {
        for (source, file, archived) in [("/plugin", "/plugin/main.js", false), ("/plugin.toolpkg", "/plugin.toolpkg", true)] {
            let (mut manager, _) = recordingManager();
            let fs = Arc::new(TestFileSystemHost::default());
            let old = "exports.read = () => 1;";
            let new = "exports.read = () => 2;";
            let bytes = if archived { mainScriptArchive(old) } else { old.as_bytes().to_vec() };
            fs.files.lock().unwrap().insert(file.into(), bytes);
            manager.filesystem = Arc::new(operit_vfs::VisualFileSystem::VisualFileSystem::builtinOnly(fs.clone(), "/".into(), "/workspaces".into()));
            let mut runtime = manager.getToolPkgContainerRuntime("package_a").unwrap();
            runtime.sourceType = ToolPkgSourceType::EXTERNAL;
            runtime.sourcePath = format!("/operitapp/data{source}");
            runtime.mainEntry = "main.js".into();
            manager.registerToolPkg(ToolPkgLoadResult {
                containerPackage: ToolPackage { name: "package_a".into(), ..ToolPackage::default() },
                containerRuntime: runtime, ..ToolPkgLoadResult::default()
            });
            fs.byteReadCount.store(0, Ordering::Relaxed);
            for _ in 0..9 {
                assert_eq!(manager.getRegisteredToolPkgMainScript("package_a").as_deref(), Some(old));
                assert_eq!(manager.getToolPkgMainScriptInternal("package_a", &["package_a".into()]).as_deref(), Some(old));
            }
            assert_eq!(fs.byteReadCount.load(Ordering::Relaxed), 1);
            let bytes = if archived { mainScriptArchive(new) } else { new.as_bytes().to_vec() };
            fs.files.lock().unwrap().insert(file.into(), bytes);
            rescanRuntimeCatalog(&mut manager);
            fs.byteReadCount.store(0, Ordering::Relaxed);
            assert_eq!(manager.getRegisteredToolPkgMainScript("package_a").as_deref(), Some(new));
            assert_eq!(fs.byteReadCount.load(Ordering::Relaxed), 1);
            manager.shutdownExecutionEngines();
            assert!(manager.getRegisteredToolPkgMainScript("package_a").is_none());
        }
    }

    /// Same-size edits with an unchanged manifest and parent mtime still replace the realm.
    #[test]
    fn catalogSourceEditsRevokeDirectoryAndArchiveRealmsWithoutVersionChanges() {
        for source in ["/plugin", "/plugin.toolpkg"] {
            let (mut manager, factory) = recordingManager();
            let fs = Arc::new(TestFileSystemHost::default());
            let file = if source.ends_with(".toolpkg") { source.to_string() } else { format!("{source}/main.js") };
            fs.files.lock().unwrap().insert(file.clone(), b"old-code".to_vec());
            manager.filesystem = Arc::new(operit_vfs::VisualFileSystem::VisualFileSystem::builtinOnly(fs.clone(), "/".into(), "/workspaces".into()));
            let mut runtime = manager.getToolPkgContainerRuntime("package_a").unwrap();
            runtime.sourceType = ToolPkgSourceType::EXTERNAL;
            runtime.sourcePath = format!("/operitapp/data{source}");
            manager.registerToolPkg(ToolPkgLoadResult {
                containerPackage: ToolPackage { name: "package_a".into(), ..ToolPackage::default() },
                containerRuntime: runtime, ..ToolPkgLoadResult::default()
            });
            let (_, stale) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
            rescanRuntimeCatalog(&mut manager);
            assert!(!factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
            fs.files.lock().unwrap().insert(file.clone(), b"new-code".to_vec());
            rescanRuntimeCatalog(&mut manager);
            assert!(factory.engines.lock().unwrap()[0].destroyed.load(Ordering::Acquire));
            let (_, current) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
            drop(stale);
            drop(current);
            assert!(!factory.engines.lock().unwrap()[1].destroyed.load(Ordering::Acquire));
            fs.files.lock().unwrap().remove(&file);
            rescanRuntimeCatalog(&mut manager);
            assert!(factory.engines.lock().unwrap()[1].destroyed.load(Ordering::Acquire));
        }
    }

    #[test]
    fn coreShutdownDestroysAllRealmsAndRejectsLateCalls() {
        let (manager, factory) = recordingManager();
        let (_, main) = finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).unwrap();
        let (_, page) = finishImmediateAcquisition(manager.leaseToolPkgExecutionEngine("sidebar", "package_b")).unwrap();
        manager.shutdownExecutionEngines();
        assert!(factory.engines.lock().unwrap().iter().all(|engine| engine.destroyed.load(Ordering::Acquire)));
        drop(main);
        drop(page);
        assert_eq!(finishImmediateAcquisition(manager.leaseToolPkgMainExecutionEngine("package_a")).err().unwrap(),
            "ToolPkg execution owner has shut down");
        manager.shutdownExecutionEngines();
    }

    /// Emits only when an existing container's source fingerprint actually changes.
    #[test]
    fn codeRevisionListenerReportsOnlyChangedExistingCode() {
        let (mut manager, _) = recordingManager();
        let fs = Arc::new(TestFileSystemHost::default());
        fs.files.lock().unwrap().insert("/packages/a.toolpkg".into(), mainScriptArchive("exports.v = 1;"));
        fs.files.lock().unwrap().insert("/packages/b.toolpkg".into(), mainScriptArchive("exports.v = 1;"));
        manager.filesystem = Arc::new(operit_vfs::VisualFileSystem::VisualFileSystem::builtinOnly(fs.clone(), "/".into(), "/workspaces".into()));
        for name in ["package_a", "package_b"] {
            let mut runtime = manager.getToolPkgContainerRuntime(name).unwrap();
            runtime.sourceType = ToolPkgSourceType::EXTERNAL;
            runtime.sourcePath = format!("/operitapp/data/packages/{}.toolpkg", name.strip_prefix("package_").unwrap());
            manager.registerToolPkg(ToolPkgLoadResult {
                containerPackage: ToolPackage { name: name.into(), ..ToolPackage::default() },
                containerRuntime: runtime,
                ..ToolPkgLoadResult::default()
            });
        }

        let events = Arc::new(Mutex::new(Vec::<Vec<String>>::new()));
        let sink = events.clone();
        let _subscription = manager.addCodeRevisionListener(Arc::new(move |names| {
            sink.lock().unwrap().push(names);
        }));

        // Identical rescan publishes nothing.
        let containers = manager.getToolPkgContainerRuntimeMap();
        let subpackages = manager.getToolPkgSubpackageRuntimeMap();
        manager.replaceRuntimeMaps(containers, subpackages);
        assert!(events.lock().unwrap().is_empty(), "identical rescan must not emit code updates");

        // Package A source bytes change -> only package_a is emitted.
        fs.files.lock().unwrap().insert("/packages/a.toolpkg".into(), mainScriptArchive("exports.v = 2;"));
        let prepared = manager.prepareRuntimeMaps(
            manager.getToolPkgContainerRuntimeMap(),
            manager.getToolPkgSubpackageRuntimeMap(),
        );
        let _ = manager.publishRuntimeMaps(prepared);
        assert_eq!(*events.lock().unwrap(), vec![vec!["package_a".to_string()]]);

        // Direct re-register of package_b with changed source emits package_b once.
        fs.files.lock().unwrap().insert("/packages/b.toolpkg".into(), mainScriptArchive("exports.v = 3;"));
        let mut runtime_b = manager.getToolPkgContainerRuntime("package_b").unwrap();
        runtime_b.version = "2.0.0".into();
        manager.registerToolPkg(ToolPkgLoadResult {
            containerPackage: ToolPackage { name: "package_b".into(), ..ToolPackage::default() },
            containerRuntime: runtime_b,
            ..ToolPkgLoadResult::default()
        });
        assert_eq!(events.lock().unwrap().last().unwrap(), &vec!["package_b".to_string()]);

        // Unchanged repeated publish / re-register never emits code revisions
        // (enable/disable sets live outside catalog revisions and never touch fingerprints).
        events.lock().unwrap().clear();
        let containers_now = manager.getToolPkgContainerRuntimeMap();
        let subpackages_now = manager.getToolPkgSubpackageRuntimeMap();
        manager.replaceRuntimeMaps(containers_now.clone(), subpackages_now.clone());
        let prepared_again = manager.prepareRuntimeMaps(containers_now, subpackages_now);
        let _ = manager.publishRuntimeMaps(prepared_again);
        assert!(events.lock().unwrap().is_empty(), "unchanged repeated publish/rescan must not emit");

        // Clones share identity; separately created managers never share identity (no pointer ABA).
        let cloned = manager.clone();
        assert_eq!(manager.identityKey(), cloned.identityKey());
        let (other, _) = recordingManager();
        assert_ne!(manager.identityKey(), other.identityKey());
        assert_ne!(manager.identityKey(), 0);
    }

}
