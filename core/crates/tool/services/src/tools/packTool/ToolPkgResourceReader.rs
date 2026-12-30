use std::collections::BTreeMap;
use std::path::{Path, PathBuf};
use std::sync::{Arc, LazyLock};

use arc_swap::ArcSwap;

use operit_vfs::VisualFileSystem::VisualFileSystem;
use operit_plugin_sdk::toolpkg::ToolPkgParser::{
    ToolPkgArchiveParser, ToolPkgContainerRuntime, ToolPkgSourceType,
};
use operit_store::RuntimeStorePaths::RuntimeStorePaths;
use operit_util::AppLogger::AppLogger;
use operit_util::in_flight::{Claim, InFlight};

use super::text_resource_cache::{read_text_resources, ToolPkgTextResourceCache};
use super::{bundledPluginAssetByName, vfsPathString, javaStringHashCodeHex};
use crate::runtime_support::ToolRuntimeSupport;

use super::PACKAGE_MANAGER_LOG_TAG;

/// Captures resource capabilities without retaining or copying the package manager.
#[derive(Clone)]
#[allow(non_snake_case)]
pub(super) struct ToolPkgResourceReader {
    pub(super) storePaths: RuntimeStorePaths,
    pub(super) filesystem: Arc<VisualFileSystem>,
    pub(super) scheduler: Arc<dyn operit_host_api::HostRuntimeTaskSchedulerHost>,
    pub(super) runtimeSupport: Arc<dyn ToolRuntimeSupport>,
    pub(super) toolPkgArchiveCache: Arc<ToolPkgArchiveCache>,
    pub(super) toolPkgTextResourceCache: Arc<ToolPkgTextResourceCache>,
}

type PackageRevisions = Arc<ArcSwap<BTreeMap<String, Arc<ExtractedRevision>>>>;

/// Publishes only fully extracted revision directories and detaches invalidated packages.
#[derive(Default)]
pub(super) struct ToolPkgArchiveCache(ArcSwap<BTreeMap<String, PackageRevisions>>);

// The identity owner can have concurrent managers, readers and unpublished extractions.
static LIVE_REVISIONS: LazyLock<InFlight> = LazyLock::new(InFlight::default);

struct ExtractedRevision {
    _claim: Claim<'static>,
    filesystem: Arc<VisualFileSystem>,
    root: PathBuf,
}

impl Drop for ExtractedRevision {
    /// Removes a directory once its cache entry and all in-flight readers release it.
    fn drop(&mut self) {
        if let Err(error) = self.filesystem.deleteFile(&vfsPathString(&self.root), true) {
            AppLogger::e(PACKAGE_MANAGER_LOG_TAG, &error);
        }
    }
}

impl ToolPkgArchiveCache {
    /// Captures the current package generation before any extraction begins.
    fn revisions(&self, package: &str) -> PackageRevisions {
        if let Some(revisions) = self.0.load().get(package) { return revisions.clone(); }
        let revisions = PackageRevisions::default();
        let previous = self.0.rcu(|current| {
            if current.contains_key(package) { return current.clone(); }
            let mut packages = (**current).clone();
            packages.insert(package.to_owned(), revisions.clone());
            Arc::new(packages)
        });
        previous.get(package).cloned().unwrap_or(revisions)
    }

    /// Prevents in-flight extraction from publishing into the next package generation.
    fn invalidate(&self, package: &str) {
        self.0.rcu(|current| {
            let mut packages = (**current).clone();
            packages.remove(package);
            packages
        });
    }
}

impl ToolPkgResourceReader {
    /// Checks the original package/hash/UUID format and the process suffix on new native caches.
    fn mayCollectRevision(&self, name: &str) -> bool {
        let Some((base, suffix)) = name.rsplit_once('-') else { return false; };
        let Some((package, _)) = base.rsplit_once('-') else { return false; };
        if Self::toolPkgCacheDirName(package) != base { return false; }
        let (uuid, owner) = match suffix.split_once('.') {
            Some((uuid, pid)) => {
                let Ok(pid) = pid.parse::<std::num::NonZeroU32>() else { return false; };
                (uuid, Some(pid.get()))
            }
            None => (suffix, None),
        };
        let Ok(id) = uuid::Uuid::parse_str(uuid) else { return false; };
        if id.get_version_num() != 4 || id.get_variant() != uuid::Variant::RFC4122
            || id.simple().to_string() != uuid { return false; }
        match owner {
            Some(pid) if Some(pid) != self.scheduler.runtimeProcessId() => self.scheduler.processHasExited(pid),
            _ => true,
        }
    }

    /// Queues filesystem cleanup after publication so registry users never wait for deletion.
    pub(super) fn scheduleRevisionCleanup(self) {
        let scheduler = self.scheduler.clone();
        let task = Box::new(move || {
            if let Err(error) = self.removeAbandonedRevisions() {
                AppLogger::e(PACKAGE_MANAGER_LOG_TAG, &error);
            }
        });
        if let Err(error) = scheduler.scheduleHostRuntimeTask("operit-toolpkg-cleanup", task) {
            AppLogger::e(PACKAGE_MANAGER_LOG_TAG, &error.to_string());
        }
    }

    /// Reclaims interrupted extractions during the identity owner's initial registry scan.
    fn removeAbandonedRevisions(&self) -> Result<(), String> {
        let root = self.storePaths.toolpkg_cache_dir();
        let path = vfsPathString(&root);
        if !self.filesystem.fileExists(&path)?.exists { return Ok(()); }
        for entry in self.filesystem.listFiles(&path)? {
            if !entry.isDirectory || !self.mayCollectRevision(&entry.name) { continue; }
            let path = vfsPathString(&root.join(entry.name));
            let Ok(_claim) = LIVE_REVISIONS.claim(&path) else { continue; };
            if let Err(error) = self.filesystem.deleteFile(&path, true) {
                AppLogger::e(PACKAGE_MANAGER_LOG_TAG, &format!("Cannot remove {path}: {error}"));
            }
        }
        Ok(())
    }

    /// Returns the virtual cache root for package resources.
    #[allow(non_snake_case)]
    fn toolPkgCacheRootDir(&self) -> PathBuf {
        let dir = self.storePaths.toolpkg_cache_dir();
        let _ = self.filesystem.makeDirectory(&vfsPathString(&dir), true);
        dir
    }

    /// Builds the stable directory name for one package.
    #[allow(non_snake_case)]
    fn toolPkgCacheDirName(packageName: &str) -> String {
        let normalized = packageName.trim();
        let safeName = normalized
            .chars()
            .map(|ch| {
                if ch.is_ascii_alphanumeric() || matches!(ch, '.' | '_' | '-') {
                    ch
                } else {
                    '_'
                }
            })
            .collect::<String>();
        let safeName = if safeName.trim().is_empty() {
            "toolpkg".to_string()
        } else {
            safeName
        };
        let hash = javaStringHashCodeHex(normalized);
        format!("{safeName}-{hash}")
    }

    /// Invalidates text snapshots and retires the package's extracted revisions.
    #[allow(non_snake_case)]
    pub(super) fn deleteToolPkgCacheDir(&self, packageName: &str) -> Result<(), String> {
        self.toolPkgArchiveCache.invalidate(packageName);
        self.toolPkgTextResourceCache.invalidate(packageName);
        let legacy = self.storePaths.toolpkg_cache_dir().join(Self::toolPkgCacheDirName(packageName));
        let path = vfsPathString(&legacy);
        if self.filesystem.fileExists(&path)?.exists {
            self.filesystem.deleteFile(&path, true)?;
        }
        Ok(())
    }

    /// Extracts into a private directory and publishes only the winning complete revision.
    #[allow(non_snake_case)]
    fn ensureArchiveRevision(
        &self,
        packageName: &str,
        signature: &str,
        mainEntry: &str,
        extractArchive: impl FnOnce(&Path) -> bool,
    ) -> Option<Arc<ExtractedRevision>> {
        let revisions = self.toolPkgArchiveCache.revisions(packageName);
        if let Some(revision) = revisions.load().get(signature) { return Some(revision.clone()); }
        let mut name = format!("{}-{}", Self::toolPkgCacheDirName(packageName), uuid::Uuid::new_v4().simple());
        if let Some(pid) = self.scheduler.runtimeProcessId() { name.push_str(&format!(".{pid}")); }
        let root = self.toolPkgCacheRootDir().join(name);
        let claim = LIVE_REVISIONS.claim(&vfsPathString(&root)).ok()?;
        self.filesystem.makeDirectory(claim.key(), true).ok()?;
        let revision = Arc::new(ExtractedRevision { _claim: claim, filesystem: self.filesystem.clone(), root });
        if !extractArchive(&revision.root) { return None; }
        if !mainEntry.is_empty() && !self.filesystem.fileExists(&vfsPathString(&revision.root.join(mainEntry)))
            .is_ok_and(|info| info.exists && !info.isDirectory) { return None; }
        let previous = revisions.rcu(|current| {
            if current.contains_key(signature) { return current.clone(); }
            let mut entries = (**current).clone();
            entries.insert(signature.to_string(), revision.clone());
            Arc::new(entries)
        });
        Some(previous.get(signature).cloned().unwrap_or(revision))
    }

    /// Validates mutable sources and reuses build-time fingerprints for immutable assets.
    /// Performs the resource cache operation.
    #[allow(non_snake_case)]
    fn buildToolPkgCacheSignature(
        &self,
        sourceType: &ToolPkgSourceType,
        sourcePath: &str,
        version: &str,
        mainEntry: &str,
    ) -> Option<String> {
        match sourceType {
            ToolPkgSourceType::EXTERNAL | ToolPkgSourceType::MARKET => {
                let sourceFile = PathBuf::from(sourcePath);
                let metadata = self.filesystem.fileInfo(sourcePath).ok()?;
                if !metadata.exists {
                    return None;
                }
                Some(format!(
                    "{}|{}|{}|{}|{}|{}",
                    if *sourceType == ToolPkgSourceType::MARKET {
                        "market"
                    } else {
                        "external"
                    },
                    sourceFile.to_string_lossy(),
                    metadata.size,
                    metadata.lastModified,
                    version,
                    mainEntry
                ))
            }
            ToolPkgSourceType::ASSET => {
                let asset = bundledPluginAssetByName(self.runtimeSupport.as_ref(), sourcePath)?;
                Some(format!(
                    "asset|{}|{}|{}|{}|{}",
                    sourcePath,
                    asset.source.len(),
                    asset.sha256,
                    version,
                    mainEntry
                ))
            }
        }
    }

    /// Computes the source signature for one captured package revision.
    #[allow(non_snake_case)]
    fn buildToolPkgCacheSignatureForRuntime(
        &self,
        runtime: &ToolPkgContainerRuntime,
    ) -> Option<String> {
        self.buildToolPkgCacheSignature(
            &runtime.sourceType,
            &runtime.sourcePath,
            &runtime.version,
            &runtime.mainEntry,
        )
    }

    /// Extracts the captured archive using host filesystem capabilities.
    #[allow(non_snake_case)]
    fn extractToolPkgArchive(
        &self,
        runtime: &ToolPkgContainerRuntime,
        destinationDir: &Path,
    ) -> bool {
        match runtime.sourceType {
            ToolPkgSourceType::EXTERNAL | ToolPkgSourceType::MARKET => {
                if self
                    .filesystem
                    .fileExists(&runtime.sourcePath)
                    .map(|info| info.exists && info.isDirectory)
                    .unwrap_or(false)
                {
                    return self
                        .filesystem
                        .copyFile(&runtime.sourcePath, &vfsPathString(destinationDir), true)
                        .is_ok();
                }
                ToolPkgArchiveParser::extractZipEntriesFromExternal(
                    self.filesystem.as_ref(),
                    &runtime.sourcePath,
                    &destinationDir.to_string_lossy(),
                )
            }
            ToolPkgSourceType::ASSET => {
                let Some(asset) =
                    bundledPluginAssetByName(self.runtimeSupport.as_ref(), &runtime.sourcePath)
                else {
                    return false;
                };
                let bytes = match asset.readBytes() {
                    Ok(bytes) => bytes,
                    Err(error) => {
                        AppLogger::e(PACKAGE_MANAGER_LOG_TAG, &error);
                        return false;
                    }
                };
                ToolPkgArchiveParser::extractZipEntriesFromAssetBytes(
                    &bytes,
                    self.filesystem.as_ref(),
                    &destinationDir.to_string_lossy(),
                )
            }
        }
    }

    /// Ensures the captured package revision has an extracted cache.
    #[allow(non_snake_case)]
    pub(super) fn ensureToolPkgCache(&self, runtime: &ToolPkgContainerRuntime) -> Option<PathBuf> {
        self.ensureExtractedRevision(runtime).map(|revision| revision.root.clone())
    }

    /// Resolves an extracted snapshot and keeps its directory alive for the caller.
    fn ensureExtractedRevision(&self, runtime: &ToolPkgContainerRuntime) -> Option<Arc<ExtractedRevision>> {
        let signature = self.buildToolPkgCacheSignatureForRuntime(runtime)?;
        self.ensureArchiveRevision(
            &runtime.packageName,
            &signature,
            &runtime.mainEntry,
            |destinationDir| self.extractToolPkgArchive(runtime, destinationDir),
        )
    }

    /// Shares immutable text resources across sessions of the same package revision.
    #[allow(non_snake_case)]
    pub async fn toolPkgTextResources(
        &self,
        runtime: &ToolPkgContainerRuntime,
    ) -> Result<Arc<BTreeMap<String, String>>, String> {
        let packageName = &runtime.packageName;
        let signature = self
            .buildToolPkgCacheSignatureForRuntime(&runtime)
            .ok_or_else(|| format!("ToolPkg package source is unavailable: {packageName}"))?;
        let (resources, _) =
            self.toolPkgTextResourceCache
                .get_or_load(packageName, &signature, async || {
                    let directorySource = runtime.sourceType != ToolPkgSourceType::ASSET
                        && self.filesystem.fileExists(&runtime.sourcePath)?.isDirectory;
                    if directorySource {
                        return read_text_resources(self.filesystem.as_ref(), Path::new(&runtime.sourcePath));
                    }
                    let revision = self.ensureArchiveRevision(
                        packageName, &signature, &runtime.mainEntry,
                        |destination| self.extractToolPkgArchive(runtime, destination),
                    ).ok_or_else(|| format!("ToolPkg package cache is unavailable: {packageName}"))?;
                    read_text_resources(self.filesystem.as_ref(), &revision.root)
                }).await?;
        Ok(resources)
    }

    /// Loads only the declared main entry through the revision-scoped text cache.
    #[allow(non_snake_case)]
    pub(super) async fn mainScript(&self, runtime: &ToolPkgContainerRuntime) -> Result<String, String> {
        self.textResource(runtime, &runtime.mainEntry).await
    }

    /// Caches one requested text resource from the shared extracted revision.
    #[allow(non_snake_case)]
    async fn textResource(
        &self,
        runtime: &ToolPkgContainerRuntime,
        resourcePath: &str,
    ) -> Result<String, String> {
        let path = ToolPkgArchiveParser::normalizeResourcePath(resourcePath)
            .ok_or_else(|| format!("Invalid ToolPkg resource path: {resourcePath}"))?;
        let signature = self
            .buildToolPkgCacheSignatureForRuntime(runtime)
            .ok_or_else(|| {
                format!(
                    "ToolPkg package source is unavailable: {}",
                    runtime.packageName
                )
            })?;
        let (text, _) = self.toolPkgTextResourceCache.get_or_load_text(
            &runtime.packageName,
            &signature,
            &path.to_ascii_lowercase(),
            async || { self.readSourceText(runtime, &signature, &path) },
        ).await?;
        Ok(text)
    }

    /// Reads runtime text from the captured directory or extracted revision.
    #[allow(non_snake_case)]
    fn readSourceText(&self, runtime: &ToolPkgContainerRuntime, signature: &str, path: &str) -> Result<String, String> {
        let bytes = if runtime.sourceType != ToolPkgSourceType::ASSET
            && self.filesystem.fileExists(&runtime.sourcePath)?.isDirectory {
            self.filesystem.readFileBytes(&vfsPathString(&Path::new(&runtime.sourcePath).join(path)))?
        } else {
            let revision = self.ensureArchiveRevision(
                &runtime.packageName, signature, &runtime.mainEntry,
                |destination| self.extractToolPkgArchive(runtime, destination),
            ).ok_or("ToolPkg resource cache is unavailable")?;
            self.filesystem.readFileBytes(&vfsPathString(&revision.root.join(path)))?
        };
        operit_plugin_sdk::toolpkg::ToolPkgProtection::decodeUtf8(&bytes)
    }

    /// Resolves a normalized resource path inside the validated cache.
    #[allow(non_snake_case)]
    pub(crate) fn resolveToolPkgResourceFile(
        &self,
        runtime: &ToolPkgContainerRuntime,
        normalizedResourcePath: &str,
    ) -> Option<PathBuf> {
        let revision = self.ensureExtractedRevision(runtime)?;
        let normalizedPath = ToolPkgArchiveParser::normalizeResourcePath(normalizedResourcePath)?;
        let resourceFile = revision.root.join(normalizedPath);
        if !self
            .filesystem
            .fileExists(&vfsPathString(&resourceFile))
            .map(|info| info.exists)
            .unwrap_or(false)
        {
            return None;
        }
        Some(resourceFile)
    }

    /// Reads and decrypts a cached resource through the host filesystem.
    #[allow(non_snake_case)]
    pub(crate) fn readToolPkgResourceBytes(
        &self,
        runtime: &ToolPkgContainerRuntime,
        normalizedResourcePath: &str,
    ) -> Option<Vec<u8>> {
        let revision = self.ensureExtractedRevision(runtime)?;
        let normalizedPath = ToolPkgArchiveParser::normalizeResourcePath(normalizedResourcePath)?;
        let resourceFile = revision.root.join(normalizedPath);
        if !self
            .filesystem
            .fileExists(&vfsPathString(&resourceFile))
            .map(|info| info.exists && !info.isDirectory)
            .unwrap_or(false)
        {
            return None;
        }
        let bytes = self
            .filesystem
            .readFileBytes(&vfsPathString(&resourceFile))
            .ok()?;
        operit_plugin_sdk::toolpkg::ToolPkgProtection::decryptIfNeeded(&bytes).ok()
    }
}
