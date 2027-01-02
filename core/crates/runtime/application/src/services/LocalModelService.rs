#![allow(non_snake_case)]

use std::collections::BTreeMap;

use std::sync::Arc;
use tokio::sync::Mutex;

use super::ServiceSnapshot::ServiceSnapshot;

use operit_host_api::HostManager::HostManager;
use operit_host_api::TimeUtils::currentTimeMillis;
use operit_host_api::{HttpDownloadControl, HttpHost, RuntimeStorageHost};
use operit_local_models::LocalEngineCatalog::LocalEngineCatalog;
use operit_local_models::LocalEngineDownload::{
    LocalEngineDownloadProgress, LocalEngineDownloadProgressCallback, LocalEngineInstallRequest,
    LocalEngineInstaller,
};
use operit_local_models::LocalEngineManifest::{
    LocalEngineArtifact, LocalEngineDelivery, LocalEngineManifest, LocalPlatformTarget,
};
use operit_local_models::LocalModelCatalog::LocalModelCatalog;
use operit_local_models::LocalModelHub::{LocalModelHubClient, LocalModelHubRepoSummary};
use operit_local_models::LocalModelDownload::{
    LocalModelDownloadProgress, LocalModelDownloadProgressCallback, LocalModelInstallRequest,
    LocalModelInstaller,
};
use operit_local_models::LocalModelManifest::{
    LocalEngineKind, LocalModelManifest, LocalModelSourceKind,
};
use operit_local_models::LocalModelRegistry::{
    InstalledLocalEngine, InstalledLocalModel, LocalModelRegistrySnapshot,
};
use operit_local_models::LocalModelRegistryStore::LocalModelRegistryStore;
use operit_local_models::LocalModelStorage::buildLocalEngineStoragePath;
use operit_util::stream::ReverseStream::ReverseStream;
use serde::{Deserialize, Serialize};

#[path = "LocalModelFileImport.rs"]
mod file_import;
use file_import::LocalModelFileImport;

/// One distinct value as it appeared in a masked request, with a non-reversible hint.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalRedactionItem {
    pub label: String,
    pub preview: String,
    pub token: String,
    pub count: u32,
}

/// One accepted provider request, including repeated values from its chat history.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalRedactionRecord {
    pub timeMs: i64,
    pub total: u32,
    pub items: Vec<LocalRedactionItem>,
    pub inputTokens: Option<u64>,
    pub elapsedMicros: Option<u64>,
}

/// Keeps recent masked records in the device-owned model tree, separate from settings and sync.
async fn redactionHistory(storage: &dyn RuntimeStorageHost, append: Option<LocalRedactionRecord>) -> Result<Vec<LocalRedactionRecord>, String> {
    use operit_util::RuntimeStorageLayout::RUNTIME_LOCAL_MODELS_DIR_PATH;
    static WRITER: Mutex<()> = Mutex::const_new(());
    let _guard = WRITER.lock().await;
    let path = format!("{RUNTIME_LOCAL_MODELS_DIR_PATH}/redaction-history.json");
    let mut records: Vec<LocalRedactionRecord> = if storage.exists(&path).map_err(errorString)? {
        serde_json::from_slice(&storage.readBytes(&path).map_err(errorString)?).map_err(errorString)?
    } else {
        Vec::new()
    };
    let previous = records.len();
    let writing = append.is_some();
    if let Some(record) = append { records.insert(0, record); }
    retainRecentRedactions(&mut records, currentTimeMillis());
    if writing || previous != records.len() {
        let bytes = serde_json::to_vec(&records).map_err(errorString)?;
        storage.writeBytesAtomically(&path, &bytes).map_err(errorString)?;
    }
    Ok(records)
}

/// Prunes expired records on both reads and writes and caps the size of the local ledger.
fn retainRecentRedactions(records: &mut Vec<LocalRedactionRecord>, now: i64) {
    records.retain(|record| record.timeMs > now - 86_400_000 && record.timeMs <= now);
    records.truncate(100);
}

/// Accepts only already masked hints and the exact placeholders sent to the provider.
pub(super) async fn recordRedaction(storage: &dyn RuntimeStorageHost, activity: operit_providers::PrivacyActivity) -> Result<(), String> {
    let items = activity.items.into_iter().map(|item| LocalRedactionItem {
        label: item.label, preview: item.preview, token: item.token, count: item.count,
    }).collect();
    let record = LocalRedactionRecord {
        timeMs: currentTimeMillis(),
        total: activity.total,
        items,
        inputTokens: Some(activity.input_tokens),
        elapsedMicros: activity.elapsed_micros,
    };
    redactionHistory(storage, Some(record)).await.map(|_| ())
}

/// Device-local status independent of the currently selected chat model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalRedactionSettings {
    pub enabled: bool,
    pub installed: bool,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct LocalModelCatalogStatus {
    pub manifest: LocalModelManifest,
    pub installedModel: Option<InstalledLocalModel>,
    pub engineManifest: Option<LocalEngineManifest>,
    pub installedEngine: Option<InstalledLocalEngine>,
    pub platformCompatible: bool,
    pub inferenceBindingKey: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct LocalModelBundleInstallResult {
    pub installedModel: InstalledLocalModel,
    pub installedEngine: InstalledLocalEngine,
    pub modelDownloadedBytes: u64,
    pub engineDownloadedBytes: u64,
}

/// Describes one selected file in the order its bytes will arrive.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub struct LocalModelImportFile {
    pub name: String,
    pub byteLength: u64,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum LocalModelInstallPhase {
    Preparing,
    Engine,
    Model,
    Cancelling,
    Cancelled,
    Completed,
    Failed,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct LocalModelInstallStatus {
    pub operationId: String,
    pub modelId: String,
    pub version: String,
    pub phase: LocalModelInstallPhase,
    pub currentFile: Option<String>,
    pub downloadedBytes: u64,
    pub totalBytes: u64,
    pub error: Option<String>,
}

#[derive(Clone)]
struct LocalModelInstallOperation {
    status: LocalModelInstallStatus,
    engineControl: HttpDownloadControl,
    modelControl: HttpDownloadControl,
}

#[derive(Clone, Debug, PartialEq, Eq, PartialOrd, Ord)]
struct LocalEngineInstallLockKey {
    storageIdentity: usize,
    engineId: String,
    version: String,
    target: String,
}

static LOCAL_MODEL_INSTALL_OPERATIONS: ServiceSnapshot<BTreeMap<String, LocalModelInstallOperation>> =
    ServiceSnapshot::empty();
static LOCAL_ENGINE_INSTALL_LOCKS: ServiceSnapshot<BTreeMap<LocalEngineInstallLockKey, Arc<Mutex<()>>>> =
    ServiceSnapshot::empty();

#[derive(Clone)]
/// Manages the local model and engine asset repository.
pub struct LocalModelService {
    context: HostManager,
    storageIdentity: usize,
    runtimeStorageHost: Arc<dyn RuntimeStorageHost>,
    httpHost: Arc<dyn HttpHost>,
}

impl LocalModelService {
    /// Creates the local model service from application host context.
    pub fn getInstance(context: &HostManager) -> Result<Self, String> {
        let runtimeStorageHost = context
            .runtimeStorageHost
            .as_ref()
            .ok_or_else(|| "RuntimeStorageHost is required for local models".to_string())?;
        let storageIdentity = Arc::as_ptr(runtimeStorageHost) as *const () as usize;
        let httpHost = context
            .httpHost
            .as_ref()
            .ok_or_else(|| "HttpHost is required for local model downloads".to_string())?
            .clone();
        Ok(Self {
            context: context.clone(),
            storageIdentity,
            runtimeStorageHost: runtimeStorageHost.clone(),
            httpHost,
        })
    }

    /// Returns model catalog entries with installed model and engine state.
    pub async fn getCatalogStatus(&self) -> Result<Vec<LocalModelCatalogStatus>, String> {
        let target = LocalPlatformTarget::current()?;
        let registry = self.registryStore()?.read().map_err(errorString)?;
        let mut statuses = Vec::new();
        for manifest in allCatalogManifests(&registry) {
            let installedModel = registry
                .getInstalledModel(&manifest.id, &manifest.version)
                .cloned();
            let engineManifest = self.engineManifestForModel(&manifest)?;
            let platformCompatible = manifest.supportsPlatform(&target.platform)
                && engineManifest
                    .as_ref()
                    .and_then(|engine| engine.artifactForTarget(&target))
                    .is_some();
            let installedEngine = match manifest.engineRequirement.as_ref() {
                Some(requirement) => registry
                    .getInstalledEngine(&requirement.engineId, &requirement.version, &target)
                    .filter(|installed| {
                        engineManifest
                            .as_ref()
                            .and_then(|engine| engine.artifactForTarget(&target))
                            == Some(&installed.artifact)
                    })
                    .cloned(),
                None => None,
            };
            let inferenceBindingKey = if installedModel.as_ref().is_some_and(|model| model.manifest.kind == operit_local_models::LocalModelManifest::LocalModelKind::Chat) {
                Some(super::LocalLlmService::ensureLocalLlmBinding(self.runtimeStorageHost.clone(), &manifest.registryKey()).await?)
            } else { None };
            statuses.push(LocalModelCatalogStatus {
                manifest, installedModel, engineManifest, installedEngine, platformCompatible, inferenceBindingKey,
            });
        }
        Ok(statuses)
    }

    /// Runs a prompt through the installed model's own inference Binding.
    pub async fn runChatInference(
        &self,
        modelId: String,
        version: String,
        prompt: String,
        settings: operit_model::ModelConfigData::LocalModelRuntimeSettings,
    ) -> Result<operit_local_models::LocalInference::LocalChatResponse, String> {
        let modelBinding = format!("{modelId}@{version}");
        let key = super::LocalLlmService::ensureLocalLlmBinding(
            self.runtimeStorageHost.clone(),
            &modelBinding,
        ).await?;
        super::LocalLlmService::generateRoutedLocalLlm(self.context.clone(), key, modelBinding,
            serde_json::json!({"messages":[{"role":"user", "content":prompt}], "max_tokens":256, "enable_thinking":false}).to_string(),
            serde_json::to_string(&settings).map_err(errorString)?, None).await
    }

    /// Stops pending local chat work and releases cached model weights on this device.
    pub async fn unloadChatModel(&self) -> Result<(), String> {
        super::LocalLlmService::unloadLocalLlm(&self.context).await
    }

    /// Returns the shared local model and engine registry snapshot.
    pub fn getRegistry(&self) -> Result<LocalModelRegistrySnapshot, String> {
        self.registryStore()?.read().map_err(errorString)
    }

    /// Lists recent requests checked on this device, including those without matches.
    pub async fn getRedactionHistory(&self) -> Result<Vec<LocalRedactionRecord>, String> {
        redactionHistory(self.runtimeStorageHost.as_ref(), None).await
    }

    /// Reads the switch and the pinned model installation on this Core.
    pub fn getRedactionSettings(&self) -> Result<LocalRedactionSettings, String> {
        self.redactionSettings(&self.getRegistry()?)
    }

    /// Changes only the device registry, without downloading or enabling any chat model.
    pub async fn setRedactionEnabled(&self, enabled: bool) -> Result<LocalRedactionSettings, String> {
        self.registryStore()?.update(|registry| {
            let mut settings = self.redactionSettings(registry)?;
            if enabled && !settings.installed {
                return Err("Install the local privacy model before enabling redaction".to_string());
            }
            registry.redactionEnabled = enabled;
            settings.enabled = enabled;
            Ok(settings)
        }).await.map_err(errorString)?
    }

    /// Checks all required files so a removed asset is visible before the next send.
    fn redactionSettings(&self, registry: &LocalModelRegistrySnapshot) -> Result<LocalRedactionSettings, String> {
        let manifest = LocalModelCatalog::redaction();
        let mut settings = LocalRedactionSettings { enabled: registry.redactionEnabled, installed: false };
        let Some(model) = registry.getInstalledModel(&manifest.id, &manifest.version) else {
            return Ok(settings);
        };
        let target = LocalPlatformTarget::current()?;
        let engine = manifest.engineRequirement.as_ref().ok_or("Privacy engine is missing")?;
        if registry.getInstalledEngine(&engine.engineId, &engine.version, &target).is_none() {
            return Ok(settings);
        }
        for file in &manifest.files {
            let path = format!("{}/{}", model.storagePath, file.relativePath);
            if !self.runtimeStorageHost.exists(&path).map_err(errorString)? {
                return Ok(settings);
            }
        }
        settings.installed = true;
        Ok(settings)
    }

    /// Returns the preferred model download source kind.
    pub fn getPreferredSource(&self) -> Result<LocalModelSourceKind, String> {
        let registry = self.registryStore()?.read().map_err(errorString)?;
        Ok(registry.preferredSource())
    }

    /// Sets and persists the preferred model download source kind.
    pub async fn setPreferredSource(
        &self,
        sourceKind: LocalModelSourceKind,
    ) -> Result<LocalModelRegistrySnapshot, String> {
        self.registryStore()?
            .update(|registry| {
                registry.setPreferredSource(sourceKind);
                registry.clone()
            })
            .await
            .map_err(errorString)
    }

    /// Searches Hugging Face or ModelScope for compatible model repositories.
    pub async fn searchHubModels(
        &self,
        query: String,
        sourceKind: Option<LocalModelSourceKind>,
    ) -> Result<Vec<LocalModelHubRepoSummary>, String> {
        let activeSource = match sourceKind {
            Some(kind) => kind,
            None => self.getPreferredSource()?,
        };
        let hubClient = LocalModelHubClient::new(self.httpHost.clone());
        hubClient.searchRepositories(activeSource, &query, 20).await
    }

    /// Inspects one remote repository on Hugging Face or ModelScope and imports it into the local catalog.
    pub async fn importModelFromHub(
        &self,
        repository: String,
        revision: Option<String>,
        sourceKind: Option<LocalModelSourceKind>,
    ) -> Result<LocalModelCatalogStatus, String> {
        let activeSource = match sourceKind {
            Some(kind) => kind,
            None => self.getPreferredSource()?,
        };
        let hubClient = LocalModelHubClient::new(self.httpHost.clone());
        let manifest = hubClient.inspectRepositoryManifest(
            activeSource,
            &repository,
            revision.as_deref(),
        ).await?;
        self.registryStore()?
            .update(|registry| registry.upsertCustomModel(manifest.clone()))
            .await
            .map_err(errorString)?;
        self.catalogStatus(&manifest.id, &manifest.version).await
    }

    /// Lists embedded engines that can accept model files on this runtime.
    pub fn getFileImportEngines(&self) -> Result<Vec<LocalEngineKind>, String> {
        let target = LocalPlatformTarget::current()?;
        Ok([LocalEngineKind::LlamaCpp, LocalEngineKind::Mnn]
            .into_iter()
            .filter(|engine| self.fileImportEngine(engine, &target).is_some())
            .collect())
    }

    /// Streams files in selection order, followed by an empty completion chunk, into a new installed chat model.
    pub async fn importModelFromFiles(
        &self,
        engine: LocalEngineKind,
        displayName: String,
        files: Vec<LocalModelImportFile>,
        bytes: ReverseStream<Vec<u8>>,
    ) -> Result<(), String> {
        let target = LocalPlatformTarget::current()?;
        let (engineManifest, artifact) = self
            .fileImportEngine(&engine, &target)
            .ok_or("This runtime cannot import files for the selected local engine")?;
        let writers = self
            .context
            .runtimeStorageWriteHost
            .as_ref()
            .ok_or("Local model imports require runtime file storage")?;
        let import = LocalModelFileImport::new(engine, &engineManifest, displayName, files)?;
        let enginePath = buildLocalEngineStoragePath(&engineManifest.id, &engineManifest.version, &target)
            .map_err(errorString)?;
        let engineLock = engineInstallLock(engineInstallLockKey(
            self.storageIdentity,
            &engineManifest.id,
            &engineManifest.version,
            &target,
        ))?;
        let store = self.registryStore()?;
        let result = async {
            let manifest = import
            .receive(self.runtimeStorageHost.as_ref(), writers.as_ref(), bytes)
            .await?;
                let _guard = engineLock.lock().await;
                let installedAtMs = currentTimeMillis();
                store
                    .update(|registry| {
                        let registered = registry.getInstalledEngine(
                            &engineManifest.id,
                            &engineManifest.version,
                            &target,
                        );
                        if !registered.is_some_and(|installed| installed.artifact == artifact) {
                            registry.upsertEngine(InstalledLocalEngine {
                                manifest: engineManifest,
                                artifact,
                                storagePath: enginePath,
                                installedAtMs,
                                verifiedAtMs: Some(installedAtMs),
                            });
                        }
                        registry.upsertCustomModel(manifest.clone());
                        registry.upsert(InstalledLocalModel {
                            manifest,
                            storagePath: import.storagePath.clone(),
                            installedAtMs,
                            verifiedAtMs: Some(installedAtMs),
                        });
                    })
                    .await
                    .map_err(errorString)
            }.await;
        if result.is_err() {
            if let Err(cleanup) = self.runtimeStorageHost.delete(&import.storagePath, true) {
                operit_host_api::logHostError("LocalModelImport", &cleanup.to_string());
            }
        }
        result
    }

    /// Resolves the bundled engine artifact for one supported file import format.
    fn fileImportEngine(
        &self,
        engine: &LocalEngineKind,
        target: &LocalPlatformTarget,
    ) -> Option<(LocalEngineManifest, LocalEngineArtifact)> {
        if self.context.localInferenceHost.is_none()
            || self.context.runtimeStorageWriteHost.is_none()
        {
            return None;
        }
        let manifest = match engine {
            LocalEngineKind::LlamaCpp => LocalEngineCatalog::llamaCpp(),
            LocalEngineKind::Mnn => LocalEngineCatalog::mnn(),
            _ => return None,
        };
        let artifact = manifest.artifactForTarget(target)?.clone();
        (artifact.delivery == LocalEngineDelivery::Embedded).then_some((manifest, artifact))
    }

    /// Removes one custom imported model from the local catalog and deletes any installed artifacts.
    pub async fn removeCustomModel(&self, modelId: String, version: String) -> Result<(), String> {
        let store = self.registryStore()?;
        let registry = store.read().map_err(errorString)?;
        if registry.getCustomModel(&modelId, &version).is_none() {
            return Err(format!(
                "custom local model catalog entry not found: {}@{}",
                modelId.trim(),
                version.trim()
            ));
        }
        self.deleteModel(modelId.clone(), version.clone()).await?;
        store
            .update(|registry| registry.removeCustomModel(&modelId, &version))
            .await
            .map_err(errorString)?;
        Ok(())
    }

    /// Returns the current local engine platform target.
    pub fn getPlatformTarget(&self) -> Result<LocalPlatformTarget, String> {
        LocalPlatformTarget::current()
    }

    /// Installs one model and its exact platform engine dependency.
    pub async fn installModel(
        &self,
        modelId: String,
        version: String,
    ) -> Result<LocalModelBundleInstallResult, String> {
        let manifest = self.catalogModel(&modelId, &version)?;
        if manifest.sources.is_empty() {
            return Err("This model was imported from device files. Select the files to import it again.".into());
        }
        self.requirePlatformCompatibleModel(&manifest)?;
        let requirement = manifest.engineRequirement.as_ref().ok_or_else(|| {
            format!(
                "local model engine requirement is missing: {}@{}",
                manifest.id, manifest.version
            )
        })?;
        let engineManifest = self.catalogEngine(&requirement.engineId, &requirement.version)?;
        let target = LocalPlatformTarget::current()?;
        let engineArtifact = engineManifest.artifactForTarget(&target).ok_or_else(|| {
            format!(
                "local engine artifact is unavailable for target: {}@{}#{}",
                engineManifest.id,
                engineManifest.version,
                target.storageSegment()
            )
        })?;
        let operationId = installOperationId(&manifest.id, &manifest.version);
        let engineLock = engineInstallLock(engineInstallLockKey(
            self.storageIdentity,
            &engineManifest.id,
            &engineManifest.version,
            &target,
        ))?;
        let (engineControl, modelControl, engineResult) = {
            let _engineInstallGuard = engineLock.lock().await;
            let engineInstaller = self.engineInstaller()?;
            let currentRegistry = engineInstaller.readRegistry().map_err(errorString)?;
            let engineInstalled = currentRegistry
                .getInstalledEngine(&engineManifest.id, &engineManifest.version, &target)
                .map(|installed| installed.artifact == *engineArtifact)
                .unwrap_or(false);
            let engineDownloadBytes = match (&engineArtifact.delivery, engineInstalled) {
                (_, true) | (LocalEngineDelivery::Embedded, false) => 0,
                (LocalEngineDelivery::DownloadArchive, false) => engineArtifact.byteSize,
            };
            let totalBytes = engineDownloadBytes
                .checked_add(manifest.declaredByteSize())
                .ok_or_else(|| {
                    format!(
                        "local model installation byte total overflowed: {}",
                        manifest.registryKey()
                    )
                })?;
            let (engineControl, modelControl) = registerInstallOperation(
                operationId.clone(),
                manifest.id.clone(),
                manifest.version.clone(),
                totalBytes,
            )?;
            let engineResult = self.installRequiredEngine(
                engineManifest,
                target,
                engineInstaller,
                engineInstalled,
                operationId.clone(),
                engineControl.clone(),
            ).await;
            (engineControl, modelControl, engineResult)
        };
        let result = match engineResult {
            Ok((installedEngine, engineDownloadedBytes)) => self.performInstall(
                manifest,
                installedEngine,
                engineDownloadedBytes,
                operationId.clone(),
                engineControl,
                modelControl,
            ).await,
            Err(error) => Err(error),
        };
        match result {
            Ok(result) => {
                completeInstallOperation(&operationId, &result)?;
                Ok(result)
            }
            Err(error) => {
                failInstallOperation(&operationId, &error)?;
                Err(error)
            }
        }
    }

    /// Returns every installation operation retained by this runtime process.
    pub fn getInstallStatuses(&self) -> Result<Vec<LocalModelInstallStatus>, String> {
        let operations = LOCAL_MODEL_INSTALL_OPERATIONS.read();
        Ok(operations
            .values()
            .map(|operation| operation.status.clone())
            .collect())
    }

    /// Returns one installation operation by exact model id and version.
    pub fn getInstallStatus(
        &self,
        modelId: String,
        version: String,
    ) -> Result<Option<LocalModelInstallStatus>, String> {
        let operationId = installOperationId(modelId.trim(), version.trim());
        let operations = LOCAL_MODEL_INSTALL_OPERATIONS.read();
        Ok(operations
            .get(&operationId)
            .map(|operation| operation.status.clone()))
    }

    /// Requests cancellation for one active model and engine installation.
    pub fn cancelInstall(
        &self,
        modelId: String,
        version: String,
    ) -> Result<LocalModelInstallStatus, String> {
        let operationId = installOperationId(modelId.trim(), version.trim());
        let (status, engineControl, modelControl) = LOCAL_MODEL_INSTALL_OPERATIONS.update(|operations| {
            let operation = operations.get_mut(&operationId)
                .ok_or_else(|| format!("local model install operation not found: {operationId}"))?;
            if isTerminalInstallPhase(&operation.status.phase) {
                return Err(format!("local model install operation is not active: {operationId}"));
            }
            operation.status.phase = LocalModelInstallPhase::Cancelling;
            Ok((operation.status.clone(), operation.engineControl.clone(), operation.modelControl.clone()))
        })?;
        engineControl.cancel();
        modelControl.cancel();
        Ok(status)
    }

    /// Installs or verifies the engine required by one registered model installation.
    async fn installRequiredEngine(
        &self,
        engineManifest: LocalEngineManifest,
        target: LocalPlatformTarget,
        engineInstaller: LocalEngineInstaller,
        engineInstalled: bool,
        operationId: String,
        engineControl: HttpDownloadControl,
    ) -> Result<(InstalledLocalEngine, u64), String> {
        match engineInstalled {
            true => engineInstaller
                .verifyInstalledEngine(
                    &engineManifest.id,
                    &engineManifest.version,
                    &target,
                    currentTimeMillis(),
                )
                .await
                .map(|installedEngine| (installedEngine, 0))
                .map_err(errorString),
            false => engineInstaller
                .install(
                    LocalEngineInstallRequest {
                        manifest: engineManifest,
                        target,
                        installedAtMs: currentTimeMillis(),
                    },
                    engineControl,
                    engineInstallProgressCallback(operationId),
                )
                .await
                .map(|result| (result.installedEngine, result.downloadedBytes))
                .map_err(errorString),
        }
    }

    /// Downloads and registers one model after its required engine has been resolved.
    async fn performInstall(
        &self,
        manifest: LocalModelManifest,
        installedEngine: InstalledLocalEngine,
        engineDownloadedBytes: u64,
        operationId: String,
        engineControl: HttpDownloadControl,
        modelControl: HttpDownloadControl,
    ) -> Result<LocalModelBundleInstallResult, String> {
        if engineControl.isCancelled() || modelControl.isCancelled() {
            return Err(format!("local model installation cancelled: {operationId}"));
        }
        let preferredSourceKind = self
            .registryStore()?
            .read()
            .map_err(errorString)?
            .preferredSourceKind;
        let modelResult = self.modelInstaller()?.install(
            LocalModelInstallRequest {
                manifest,
                installedAtMs: currentTimeMillis(),
                preferredSourceKind,
            },
            modelControl,
            modelInstallProgressCallback(operationId, engineDownloadedBytes),
        ).await;
        let modelResult = modelResult.map_err(errorString)?;
        if modelResult.installedModel.manifest.kind == operit_local_models::LocalModelManifest::LocalModelKind::Chat {
            super::LocalLlmService::ensureLocalLlmBinding(self.runtimeStorageHost.clone(), &modelResult.installedModel.manifest.registryKey()).await?;
        }
        Ok(LocalModelBundleInstallResult {
            installedModel: modelResult.installedModel,
            installedEngine,
            modelDownloadedBytes: modelResult.downloadedBytes,
            engineDownloadedBytes,
        })
    }

    /// Verifies one installed model and its exact platform engine.
    pub async fn verifyModel(
        &self,
        modelId: String,
        version: String,
    ) -> Result<LocalModelCatalogStatus, String> {
        let manifest = self.catalogModel(&modelId, &version)?;
        self.requirePlatformCompatibleModel(&manifest)?;
        self.modelInstaller()?
            .verifyInstalledModel(&modelId, &version, currentTimeMillis())
            .await
            .map_err(errorString)?;
        let requirement = manifest.engineRequirement.as_ref().ok_or_else(|| {
            format!("local model engine requirement is missing: {modelId}@{version}")
        })?;
        self.engineInstaller()?
            .verifyInstalledEngine(
                &requirement.engineId,
                &requirement.version,
                &LocalPlatformTarget::current()?,
                currentTimeMillis(),
            )
            .await
            .map_err(errorString)?;
        self.catalogStatus(&modelId, &version).await
    }

    /// Deletes one installed or retained local model download from the asset repository.
    pub async fn deleteModel(&self, modelId: String, version: String) -> Result<(), String> {
        let operationId = installOperationId(&modelId, &version);
        removeTerminalInstallOperation(&operationId)?;
        let manifest = self.catalogModel(&modelId, &version)?;
        if manifest.kind == operit_local_models::LocalModelManifest::LocalModelKind::Chat {
            self.unloadChatModel().await?;
        }
        let target = LocalPlatformTarget::current()?;
        let modelInstaller = self.modelInstaller()?;
        let registry = modelInstaller.readRegistry().map_err(errorString)?;
        if registry.getInstalledModel(&modelId, &version).is_some() {
            modelInstaller
                .deleteInstalledModel(&modelId, &version)
                .await
                .map_err(errorString)?;
        } else {
            modelInstaller
                .removePendingInstallArtifacts(&manifest)
                .map_err(errorString)?;
        }
        if let Some(requirement) = manifest.engineRequirement.as_ref() {
            if registry
                .getInstalledEngine(&requirement.engineId, &requirement.version, &target)
                .is_none()
            {
                let engineManifest =
                    self.catalogEngine(&requirement.engineId, &requirement.version)?;
                self.engineInstaller()?
                    .removePendingInstallArtifacts(&engineManifest, &target)
                    .map_err(errorString)?;
            }
        }
        Ok(())
    }

    /// Deletes one engine target that is not required by installed models.
    pub async fn deleteEngine(&self, engineId: String, version: String) -> Result<(), String> {
        let target = LocalPlatformTarget::current()?;
        let engineLock = engineInstallLock(engineInstallLockKey(
            self.storageIdentity,
            &engineId,
            &version,
            &target,
        ))?;
        let _guard = engineLock.lock().await;
        let registry = self.modelInstaller()?.readRegistry().map_err(errorString)?;
        let dependentModels = registry
            .installedModels
            .iter()
            .filter(|model| match model.manifest.engineRequirement.as_ref() {
                Some(requirement) => {
                    requirement.engineId == engineId.trim() && requirement.version == version.trim()
                }
                None => false,
            })
            .map(|model| model.manifest.registryKey())
            .collect::<Vec<_>>();
        if !dependentModels.is_empty() {
            return Err(format!(
                "local engine is required by installed models: {}",
                dependentModels.join(", ")
            ));
        }
        self.engineInstaller()?
            .deleteInstalledEngine(&engineId, &version, &target)
            .await
            .map_err(errorString)?;
        Ok(())
    }

    /// Returns one catalog status by exact model id and version.
    async fn catalogStatus(
        &self,
        modelId: &str,
        version: &str,
    ) -> Result<LocalModelCatalogStatus, String> {
        self.getCatalogStatus().await?
            .into_iter()
            .find(|status| status.manifest.id == modelId && status.manifest.version == version)
            .ok_or_else(|| format!("local model catalog entry not found: {modelId}@{version}"))
    }

    /// Returns one model manifest from the built-in or custom imported catalog.
    fn catalogModel(&self, modelId: &str, version: &str) -> Result<LocalModelManifest, String> {
        let registry = self.registryStore()?.read().map_err(errorString)?;
        allCatalogManifests(&registry)
            .into_iter()
            .find(|manifest| manifest.id == modelId.trim() && manifest.version == version.trim())
            .ok_or_else(|| format!("local model catalog entry not found: {modelId}@{version}"))
    }

    /// Returns one engine manifest from the built-in catalog.
    fn catalogEngine(&self, engineId: &str, version: &str) -> Result<LocalEngineManifest, String> {
        LocalEngineCatalog::manifests()
            .into_iter()
            .find(|manifest| manifest.id == engineId.trim() && manifest.version == version.trim())
            .ok_or_else(|| format!("local engine catalog entry not found: {engineId}@{version}"))
    }

    /// Returns the engine catalog manifest referenced by one model.
    fn engineManifestForModel(
        &self,
        model: &LocalModelManifest,
    ) -> Result<Option<LocalEngineManifest>, String> {
        match model.engineRequirement.as_ref() {
            Some(requirement) => self
                .catalogEngine(&requirement.engineId, &requirement.version)
                .map(Some),
            None => Ok(None),
        }
    }

    /// Requires one catalog model to have a driver for the current platform.
    fn requirePlatformCompatibleModel(&self, model: &LocalModelManifest) -> Result<(), String> {
        let target = LocalPlatformTarget::current()?;
        if !model.supportsPlatform(&target.platform) {
            return Err(format!(
                "local model driver is unavailable for target: {}#{}",
                model.registryKey(),
                target.storageSegment()
            ));
        }
        Ok(())
    }

    /// Creates a model installer for this runtime root.
    fn modelInstaller(&self) -> Result<LocalModelInstaller, String> {
        LocalModelInstaller::withFilesystem(
            self.runtimeStorageHost.clone(),
            self.httpHost.clone(),
            self.context.vfs()?,
        )
        .map_err(errorString)
    }

    /// Creates an engine installer for this runtime root.
    fn engineInstaller(&self) -> Result<LocalEngineInstaller, String> {
        LocalEngineInstaller::withFilesystem(
            self.runtimeStorageHost.clone(),
            self.httpHost.clone(),
            self.context.vfs()?,
        )
        .map_err(errorString)
    }

    /// Creates the registry store for this runtime root.
    fn registryStore(&self) -> Result<LocalModelRegistryStore, String> {
        Ok(LocalModelRegistryStore::forRuntimeStorage(
            self.runtimeStorageHost.clone(),
        ))
    }
}

/// Merges built-in catalog manifests with custom imported manifests.
fn allCatalogManifests(registry: &LocalModelRegistrySnapshot) -> Vec<LocalModelManifest> {
    let mut manifests = LocalModelCatalog::manifests();
    for custom in &registry.customModels {
        if !manifests
            .iter()
            .any(|existing| existing.id == custom.id && existing.version == custom.version)
        {
            manifests.push(custom.clone());
        }
    }
    manifests
}

/// Converts one displayable error into a string.
fn errorString(error: impl std::fmt::Display) -> String {
    error.to_string()
}

/// Returns the exclusive installation lock assigned to one engine artifact location.
fn engineInstallLock(key: LocalEngineInstallLockKey) -> Result<Arc<Mutex<()>>, String> {
    if let Some(lock) = LOCAL_ENGINE_INSTALL_LOCKS.read().get(&key) { return Ok(lock.clone()); }
    Ok(LOCAL_ENGINE_INSTALL_LOCKS.update(|locks| {
        locks.entry(key.clone()).or_insert_with(|| Arc::new(Mutex::new(()))).clone()
    }))
}

/// Builds the exact engine artifact location identity used for installation exclusion.
fn engineInstallLockKey(
    storageIdentity: usize,
    engineId: &str,
    version: &str,
    target: &LocalPlatformTarget,
) -> LocalEngineInstallLockKey {
    LocalEngineInstallLockKey {
        storageIdentity,
        engineId: engineId.trim().to_string(),
        version: version.trim().to_string(),
        target: target.storageSegment(),
    }
}

/// Builds the stable operation id for one exact model release.
fn installOperationId(modelId: &str, version: &str) -> String {
    format!("{}@{}", modelId.trim(), version.trim())
}

/// Returns whether one installation phase is terminal.
fn isTerminalInstallPhase(phase: &LocalModelInstallPhase) -> bool {
    matches!(
        phase,
        LocalModelInstallPhase::Cancelled
            | LocalModelInstallPhase::Completed
            | LocalModelInstallPhase::Failed
    )
}

/// Registers one active installation and returns its shared control tokens.
fn registerInstallOperation(
    operationId: String,
    modelId: String,
    version: String,
    totalBytes: u64,
) -> Result<(HttpDownloadControl, HttpDownloadControl), String> {
    LOCAL_MODEL_INSTALL_OPERATIONS.update(|operations| {
        if let Some(operation) = operations.get(&operationId) {
            if !isTerminalInstallPhase(&operation.status.phase) {
                return Err(format!(
                    "local model install operation is already active: {operationId}"
                ));
            }
        }
        let engineControl = HttpDownloadControl::new();
        let modelControl = HttpDownloadControl::new();
        operations.insert(
            operationId.clone(),
            LocalModelInstallOperation {
                status: LocalModelInstallStatus {
                    operationId: operationId.clone(),
                    modelId: modelId.clone(),
                    version: version.clone(),
                    phase: LocalModelInstallPhase::Preparing,
                    currentFile: None,
                    downloadedBytes: 0,
                    totalBytes,
                    error: None,
                },
                engineControl: engineControl.clone(),
                modelControl: modelControl.clone(),
            },
        );
        Ok((engineControl, modelControl))
    })
}

/// Marks one installation as complete with its exact downloaded byte count.
fn completeInstallOperation(
    operationId: &str,
    result: &LocalModelBundleInstallResult,
) -> Result<(), String> {
    LOCAL_MODEL_INSTALL_OPERATIONS.update(|operations| {
        let operation = operations
            .get_mut(operationId)
            .ok_or_else(|| format!("local model install operation not found: {operationId}"))?;
        operation.status.phase = LocalModelInstallPhase::Completed;
        operation.status.currentFile = None;
        operation.status.downloadedBytes = result
            .engineDownloadedBytes
            .checked_add(result.modelDownloadedBytes)
            .ok_or_else(|| format!("local model installed byte total overflowed: {operationId}"))?;
        operation.status.error = None;
        Ok(())
    })
}

/// Marks one installation as cancelled or failed from its control state.
fn failInstallOperation(operationId: &str, errorMessage: &str) -> Result<(), String> {
    LOCAL_MODEL_INSTALL_OPERATIONS.update(|operations| {
        let operation = operations
            .get_mut(operationId)
            .ok_or_else(|| format!("local model install operation not found: {operationId}"))?;
        let cancelled = operation.status.phase == LocalModelInstallPhase::Cancelling
            || operation.engineControl.isCancelled() || operation.modelControl.isCancelled();
        operation.status.phase = match cancelled {
            true => LocalModelInstallPhase::Cancelled,
            false => LocalModelInstallPhase::Failed,
        };
        operation.status.currentFile = None;
        operation.status.error = match cancelled {
            true => None,
            false => Some(errorMessage.to_string()),
        };
        Ok(())
    })
}

/// Removes one terminal installation operation after its retained files are deleted.
fn removeTerminalInstallOperation(operationId: &str) -> Result<(), String> {
    LOCAL_MODEL_INSTALL_OPERATIONS.update(|operations| {
        if let Some(operation) = operations.get(operationId) {
            if !isTerminalInstallPhase(&operation.status.phase) {
                return Err(format!(
                    "local model installation must be cancelled before deletion: {operationId}"
                ));
            }
        }
        operations.remove(operationId);
        Ok(())
    })
}

/// Updates one active installation from a concrete download progress event.
fn updateInstallProgress(
    operationId: &str,
    phase: LocalModelInstallPhase,
    currentFile: Option<String>,
    downloadedBytes: Option<u64>,
) {
    LOCAL_MODEL_INSTALL_OPERATIONS.update(|operations| {
        let operation = operations
            .get_mut(operationId)
            .expect("local model install operation must exist while progress is emitted");
        if isTerminalInstallPhase(&operation.status.phase) {
            return;
        }
        if operation.status.phase != LocalModelInstallPhase::Cancelling {
            operation.status.phase = phase.clone();
        }
        operation.status.currentFile = currentFile.clone();
        if let Some(downloadedBytes) = downloadedBytes {
            operation.status.downloadedBytes = operation.status.downloadedBytes.max(downloadedBytes);
        }
    })
}

/// Maps engine download progress into the shared bundle operation state.
fn engineInstallProgressCallback(operationId: String) -> LocalEngineDownloadProgressCallback {
    Arc::new(move |progress| match progress {
        LocalEngineDownloadProgress::Started { .. } => {
            updateInstallProgress(&operationId, LocalModelInstallPhase::Engine, None, Some(0))
        }
        LocalEngineDownloadProgress::Downloading {
            downloadedBytes, ..
        } => updateInstallProgress(
            &operationId,
            LocalModelInstallPhase::Engine,
            None,
            Some(downloadedBytes),
        ),
        LocalEngineDownloadProgress::Extracting { .. } => {
            updateInstallProgress(&operationId, LocalModelInstallPhase::Engine, None, None)
        }
        LocalEngineDownloadProgress::Completed {
            downloadedBytes, ..
        } => updateInstallProgress(
            &operationId,
            LocalModelInstallPhase::Engine,
            None,
            Some(downloadedBytes),
        ),
    })
}

/// Maps model download progress into the shared bundle operation state.
fn modelInstallProgressCallback(
    operationId: String,
    engineDownloadedBytes: u64,
) -> LocalModelDownloadProgressCallback {
    Arc::new(move |progress| match progress {
        LocalModelDownloadProgress::Started { .. } => updateInstallProgress(
            &operationId,
            LocalModelInstallPhase::Model,
            None,
            Some(engineDownloadedBytes),
        ),
        LocalModelDownloadProgress::FileStarted { relativePath, .. } => updateInstallProgress(
            &operationId,
            LocalModelInstallPhase::Model,
            Some(relativePath),
            Some(engineDownloadedBytes),
        ),
        LocalModelDownloadProgress::FileProgress {
            relativePath,
            downloadedBytes,
            ..
        }
        | LocalModelDownloadProgress::FileDownloaded {
            relativePath,
            downloadedBytes,
            ..
        } => updateInstallProgress(
            &operationId,
            LocalModelInstallPhase::Model,
            Some(relativePath),
            Some(
                engineDownloadedBytes
                    .checked_add(downloadedBytes)
                    .expect("local model progress byte total must fit in u64"),
            ),
        ),
        LocalModelDownloadProgress::Extracting { .. } => {
            updateInstallProgress(&operationId, LocalModelInstallPhase::Model, None, None)
        }
        LocalModelDownloadProgress::Completed {
            downloadedBytes, ..
        } => updateInstallProgress(
            &operationId,
            LocalModelInstallPhase::Model,
            None,
            Some(
                engineDownloadedBytes
                    .checked_add(downloadedBytes)
                    .expect("local model progress byte total must fit in u64"),
            ),
        ),
    })
}

#[cfg(test)]
mod tests {
    use super::*;
    use std::sync::atomic::{AtomicU64, Ordering};

    /// Verifies the rolling activity window and the device record limit.
    #[test]
    fn privacy_redaction_keeps_only_the_last_day() {
        let now = 100_000_000;
        let mut records: Vec<_> = [now, now - 86_399_999, now - 86_400_000, now + 1].into_iter()
            .map(|timeMs| LocalRedactionRecord { timeMs, total: 1, items: vec![], inputTokens: None, elapsedMicros: None }).collect();
        retainRecentRedactions(&mut records, now);
        assert_eq!(records.iter().map(|r| r.timeMs).collect::<Vec<_>>(), [now, now - 86_399_999]);
        records.resize(101, records[1].clone());
        retainRecentRedactions(&mut records, now);
        assert_eq!(records.len(), 100);
        assert_eq!(records[0].timeMs, now);
    }

    static TEST_OPERATION_SEQUENCE: AtomicU64 = AtomicU64::new(0);

    /// Verifies identical engine targets use one exclusive installation lock.
    #[test]
    fn identicalEngineTargetsShareInstallLock() {
        let sequence = TEST_OPERATION_SEQUENCE.fetch_add(1, Ordering::SeqCst);
        let storageIdentity = sequence as usize;
        let key = LocalEngineInstallLockKey {
            storageIdentity,
            engineId: "engine-a".to_string(),
            version: "1".to_string(),
            target: "android-arm64".to_string(),
        };
        let first = engineInstallLock(key.clone()).unwrap();
        let second = engineInstallLock(key).unwrap();
        let different = engineInstallLock(LocalEngineInstallLockKey {
            storageIdentity,
            engineId: "engine-a".to_string(),
            version: "1".to_string(),
            target: "android-x86_64".to_string(),
        })
        .unwrap();

        assert!(Arc::ptr_eq(&first, &second));
        assert!(!Arc::ptr_eq(&first, &different));
        let guard = first.try_lock().unwrap();
        assert!(second.try_lock().is_err());
        drop(guard);
    }

    /// Verifies engine and model callbacks publish monotonic aggregate bytes.
    #[test]
    fn installProgressAggregatesAcrossEngineAndModelDownloads() {
        let operationId = uniqueTestOperationId("progress");
        registerInstallOperation(
            operationId.clone(),
            operationId.clone(),
            "1".to_string(),
            300,
        )
        .unwrap();

        let engineProgress = engineInstallProgressCallback(operationId.clone());
        engineProgress(LocalEngineDownloadProgress::Downloading {
            downloadedBytes: 100,
            totalBytes: 100,
        });
        let modelProgress = modelInstallProgressCallback(operationId.clone(), 100);
        modelProgress(LocalModelDownloadProgress::FileProgress {
            relativePath: "model.bin".to_string(),
            fileBytes: 80,
            totalFileBytes: 200,
            downloadedBytes: 180,
            totalBytes: 200,
        });
        modelProgress(LocalModelDownloadProgress::FileProgress {
            relativePath: "model.bin".to_string(),
            fileBytes: 40,
            totalFileBytes: 200,
            downloadedBytes: 40,
            totalBytes: 200,
        });

        let status = testInstallStatus(&operationId);
        assert_eq!(status.phase, LocalModelInstallPhase::Model);
        assert_eq!(status.currentFile.as_deref(), Some("model.bin"));
        assert_eq!(status.downloadedBytes, 280);
        assert_eq!(status.totalBytes, 300);
        removeTestInstallOperation(&operationId);
    }

    /// Verifies duplicate active operations are rejected by stable operation id.
    #[test]
    fn duplicateActiveInstallOperationIsRejected() {
        let operationId = uniqueTestOperationId("duplicate");
        registerInstallOperation(
            operationId.clone(),
            operationId.clone(),
            "1".to_string(),
            10,
        )
        .unwrap();
        let error = registerInstallOperation(
            operationId.clone(),
            operationId.clone(),
            "1".to_string(),
            10,
        )
        .unwrap_err();

        assert_eq!(
            error,
            format!("local model install operation is already active: {operationId}")
        );
        removeTestInstallOperation(&operationId);
    }

    /// Verifies cancellation tokens determine the terminal cancelled state.
    #[test]
    fn cancelledControlProducesCancelledInstallStatus() {
        let operationId = uniqueTestOperationId("cancelled");
        let (engineControl, _) = registerInstallOperation(
            operationId.clone(),
            operationId.clone(),
            "1".to_string(),
            10,
        )
        .unwrap();
        engineControl.cancel();
        failInstallOperation(&operationId, "download interrupted").unwrap();

        let status = testInstallStatus(&operationId);
        assert_eq!(status.phase, LocalModelInstallPhase::Cancelled);
        assert_eq!(status.error, None);
        removeTestInstallOperation(&operationId);
    }

    /// Builds one unique operation id for parallel runtime tests.
    fn uniqueTestOperationId(label: &str) -> String {
        let sequence = TEST_OPERATION_SEQUENCE.fetch_add(1, Ordering::SeqCst);
        format!("test-{label}-{}-{sequence}@1", std::process::id())
    }

    /// Returns one test operation status from the shared table.
    fn testInstallStatus(operationId: &str) -> LocalModelInstallStatus {
        LOCAL_MODEL_INSTALL_OPERATIONS.read()
            .get(operationId)
            .unwrap()
            .status
            .clone()
    }

    /// Removes one test operation from the shared table.
    fn removeTestInstallOperation(operationId: &str) {
        LOCAL_MODEL_INSTALL_OPERATIONS.update(|operations| operations.remove(operationId));
    }
}
