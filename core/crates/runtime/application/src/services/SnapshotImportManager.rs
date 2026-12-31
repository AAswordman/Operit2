use std::sync::Arc;

use operit_host_api::{
    HostManager::{defaultHostRuntimeTaskSchedulerHost, HostManager},
    HostRuntimeTaskSchedulerHost, HostSecretStore, RuntimeSqliteHost, RuntimeStorageHost,
    RuntimeStorageWriteHost,
};
use operit_store::db::AppDatabase::AppDatabase;
use operit_store::RuntimeStorePaths::RuntimeStorePaths;

use crate::core::application::NodeIdentityReplacement;

use crate::data::backup::Operit1SnapshotImportManager::{
    observeOperit1SnapshotImportProgress, publishOperit1SnapshotImportProgress,
    Operit1ModelConfigImportResult, Operit1ModelConfigSnapshotPreview,
    Operit1SnapshotImportManager, Operit1SnapshotImportProgress, Operit1SnapshotImportResult,
    Operit1SnapshotPreview,
};
use crate::data::backup::RawSnapshotBackupManager::{
    RawSnapshotBackupManager, RawSnapshotManifest,
};
use crate::services::ArchiveTransferManager::{
    ArchiveTransferManager, StagedArchive, StagedArchiveFile,
};

use super::ArchiveTransferManager::ArchiveExportWriter;
use crate::data::archive::ArchiveSource::ArchiveSourceReader;
use crate::data::backup::JsonBatch::MODEL_BYTES;
use crate::data::backup::{ChatJson, JsonBatch, ModelJson};
use crate::data::preferences::ModelConfigManager::ModelConfigManager;
use operit_store::repository::ChatHistoryManager::ChatHistoryManager;
use serde::{Deserialize, Serialize};
use std::io::{BufReader, BufWriter};

/// Describes a validated JSON transfer without moving its payload over the proxy.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct JsonTransferPreview {
    pub kind: String,
    pub name: String,
    pub messageCount: i32,
    pub itemCount: i32,
}

/// Identifies one saved model within its owning provider.
#[derive(Clone, Debug, Deserialize, Serialize, PartialEq, Eq, Hash)]
pub struct JsonModelSelection {
    pub providerId: String,
    pub modelId: String,
}

/// Describes a selectable model without sending the provider endpoint or profile to the UI.
#[derive(Clone, Debug, Deserialize, Serialize)]
pub struct JsonModelOption {
    pub providerName: String,
    pub selection: JsonModelSelection,
}

/// Applies snapshot-specific parsing and restore operations to a staged archive.
#[derive(Clone)]
pub struct SnapshotImportManager {
    archiveTransferManager: ArchiveTransferManager,
    storageHost: Arc<dyn RuntimeStorageHost>,
    storageWriteHost: Arc<dyn RuntimeStorageWriteHost>,
    sqliteHost: Arc<dyn RuntimeSqliteHost>,
    secretStore: Option<Arc<dyn HostSecretStore>>,
}

impl SnapshotImportManager {
    /// Creates a snapshot importer bound to the runtime owner's archive transfer service.
    #[allow(non_snake_case)]
    pub fn getInstance(hostManager: &HostManager) -> Result<Self, String> {
        Ok(Self {
            archiveTransferManager: ArchiveTransferManager::getInstance(hostManager)?,
            secretStore: hostManager.hostSecretStore.clone(),
            storageHost: hostManager.runtimeStorageHost.clone().ok_or_else(|| {
                "RuntimeStorageHost is not registered for snapshot operations".to_string()
            })?,
            storageWriteHost: hostManager.runtimeStorageWriteHost.clone().ok_or_else(|| {
                "RuntimeStorageWriteHost is not registered for snapshot restore".to_string()
            })?,
            sqliteHost: hostManager.runtimeSqliteHost.clone().ok_or_else(|| {
                "RuntimeSqliteHost is not registered for snapshot operations".to_string()
            })?,
        })
    }

    /// Streams one conversation and all its revisions into an independent JSON file.
    pub async fn exportChatJson(&self, chatId: String) -> Result<StagedArchiveFile, String> {
        self.exportJson(move |manager, writer| Box::pin(async move {
            ChatJson::exportChat(&manager.chatStore().await?, chatId, writer).await
        }))
        .await
    }

    /// Lists only models whose provider settings can be transferred independently.
    pub async fn listJsonModels(&self) -> Result<Vec<JsonModelOption>, String> {
        self.jsonTask(
            |manager| Box::pin(async move {
                let store = ModelConfigManager::withStorage(manager.storageHost.clone());
                let mut options = Vec::new();
                for id in store.getProviderIds().map_err(|e| e.to_string())? {
                    let provider = store.getProviderProfile(&id).await.map_err(|e| e.to_string())?;
                    if !ModelJson::canExportProvider(&provider) {
                        continue;
                    }
                    for model in provider.models {
                        options.push(JsonModelOption {
                            providerName: provider.name.clone(),
                            selection: JsonModelSelection {
                                providerId: id.clone(),
                                modelId: model.id,
                            },
                        });
                    }
                }
                Ok(options)
            }),
            |_, _| {},
        )
        .await
    }

    /// Exports one portable model without the provider's accounts or credentials.
    pub async fn exportModelJson(
        &self,
        providerId: String,
        modelId: String,
    ) -> Result<StagedArchiveFile, String> {
        self.exportJson(move |manager, writer| Box::pin(async move {
            let models = ModelConfigManager::withStorage(manager.storageHost.clone());
            ModelJson::exportModel(
                &models,
                &providerId,
                &modelId,
                ChatJson::LimitedWriter::new(writer, MODEL_BYTES),
            ).await
        }))
        .await
    }

    /// Writes a homogeneous array of portable conversations in selection order.
    pub async fn exportChatsJson(&self, chatIds: Vec<String>) -> Result<StagedArchiveFile, String> {
        self.exportJson(move |manager, writer| Box::pin(async move {
            let mut store = manager.chatStore().await?;
            JsonBatch::write(writer, chatIds, &mut store, |out, store, id| {
                Box::pin(ChatJson::exportChat(store, id, out))
            })
            .await
        }))
        .await
    }

    /// Writes each selected model without exporting credentials or unrelated provider models.
    pub async fn exportModelsJson(
        &self,
        models: Vec<JsonModelSelection>,
    ) -> Result<StagedArchiveFile, String> {
        self.exportJson(move |manager, writer| Box::pin(async move {
            let store = ModelConfigManager::withStorage(manager.storageHost.clone());
            let mut context = (store, None::<operit_model::ModelConfigData::ProviderProfile>);
            JsonBatch::write(writer, models, &mut context, |out, (store, provider), item| {
                Box::pin(async move {
                    if provider.as_ref().map(|p| &p.id) != Some(&item.providerId) {
                        *provider = Some(
                            store
                                .getProviderProfile(&item.providerId)
                                .await
                                .map_err(|e| e.to_string())?,
                        );
                    }
                    ModelJson::writeModel(
                        provider.as_ref().expect("provider loaded above"),
                        &item.modelId,
                        ChatJson::LimitedWriter::new(out, MODEL_BYTES),
                    )
                })
            })
            .await
        }))
        .await
    }

    /// Validates the complete sealed file before presenting its import confirmation.
    pub async fn inspectJson(&self, archive: StagedArchive) -> Result<JsonTransferPreview, String> {
        self.jsonTask(
            move |manager| Box::pin(async move { JsonBatch::inspect(&mut manager.jsonReader(&archive)?) }),
            |_, _| {},
        )
        .await
    }

    /// Validates every entry before creating fresh identities in the local store.
    pub async fn importJson(&self, archive: StagedArchive) -> Result<Vec<String>, String> {
        let manager = self.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        defaultHostRuntimeTaskSchedulerHost().scheduleHostRuntimeBlockingAsyncTask(
            "json-import",
            Box::new(move || Box::pin(async move {
                let result = manager.importJsonArchive(archive).await;
                let _ = sender.send(result);
            })),
        ).map_err(|error| error.to_string())?;
        receiver.await.map_err(|error| error.to_string())?
    }

    /// Validates a staged archive and acquires one edit guard for a streamed model batch.
    async fn importJsonArchive(&self, archive: StagedArchive) -> Result<Vec<String>, String> {
        let mut reader = self.jsonReader(&archive)?;
        let preview = JsonBatch::inspect(&mut reader)?;
        match preview.kind.as_str() {
            "chat" | "chats" => {
                let store = self.chatStore().await?;
                JsonBatch::import(&mut reader, async |entry, input| {
                    let ChatJson::Document::Chat { title, .. } = entry else {
                        return Err("Expected a conversation".into());
                    };
                    store.importChatMessages(title, |emit| ChatJson::readChat(input, emit)).await
                }).await
            }
            "model" | "models" => {
                let store = ModelConfigManager::withStorage(self.storageHost.clone());
                let mut transaction = super::ToolPkgProviderAuthService::ToolPkgProviderAuthService::beginProfileEdit(&self.storageHost).await;
                JsonBatch::import(&mut reader, async |_, input| {
                    ModelJson::importModel(&store, &mut transaction, input).await
                }).await
            }
            _ => Err("Unsupported JSON archive".into()),
        }
    }

    /// Opens the current runtime owner's shared chat store.
    async fn chatStore(&self) -> Result<ChatHistoryManager, String> {
        ChatHistoryManager::getInstanceWithStorage(
            self.storageHost.clone(),
            self.sqliteHost.clone(),
            RuntimeStorePaths::default(),
        ).await
        .map_err(|error| error.to_string())
    }

    /// Buffers host range reads before serde requests individual UTF-8 bytes.
    fn jsonReader(
        &self,
        archive: &StagedArchive,
    ) -> Result<BufReader<ArchiveSourceReader>, String> {
        let source = self.archiveTransferManager.openStagedArchive(archive)?;
        Ok(BufReader::with_capacity(
            64 * 1024,
            ArchiveSourceReader::new(source),
        ))
    }

    /// Releases newly staged output when its caller disconnects during generation.
    async fn exportJson(
        &self,
        generate: impl for<'a> FnOnce(
                &'a Self,
                &'a mut BufWriter<ArchiveExportWriter>,
            ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<(), String>> + Send + 'a>>
            + Send
            + 'static,
    ) -> Result<StagedArchiveFile, String> {
        let manager = self.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeBlockingAsyncTask(
                "json-transfer",
                Box::new(move || Box::pin(async move {
                    let result = manager.archiveTransferManager
                        .exportArchive(async |writer| generate(&manager, writer).await)
                        .await;
                    if let Err(Ok(file)) = sender.send(result) {
                        if let Err(error) = manager.archiveTransferManager
                            .discardArchiveUpload(file.archive.archiveId)
                        {
                            operit_host_api::logHostError("JsonExport", &error);
                        }
                    }
                })),
            )
            .map_err(|error| error.to_string())?;
        receiver.await.map_err(|error| error.to_string())?
    }

    /// Runs JSON transfer work on the host's storage scheduler.
    async fn jsonTask<T: Send + 'static>(
        &self,
        run: impl FnOnce(Self) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<T, String>> + Send>>
            + Send
            + 'static,
        undelivered: impl FnOnce(&Self, T) + Send + 'static,
    ) -> Result<T, String> {
        let manager = self.clone();
        let (sender, receiver) = tokio::sync::oneshot::channel();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeBlockingAsyncTask(
                "json-transfer",
                Box::new(move || Box::pin(async move {
                    if let Err(Ok(value)) = sender.send(run(manager.clone()).await) {
                        undelivered(&manager, value);
                    }
                })),
            )
            .map_err(|error| error.to_string())?;
        receiver.await.map_err(|error| error.to_string())?
    }

    /// Streams a raw snapshot into host storage and returns only its sealed file reference.
    #[allow(non_snake_case)]
    pub async fn exportRawSnapshot(&self) -> Result<StagedArchiveFile, String> {
        let transfer = self.archiveTransferManager.clone();
        let backup = RawSnapshotBackupManager::new(
            self.storageHost.clone(),
            self.storageWriteHost.clone(),
            self.secretStore.clone(),
        );
        let (sender, receiver) = tokio::sync::oneshot::channel();
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeAsyncTask(
                "raw-snapshot-export",
                Box::new(move || {
                    Box::pin(async move {
                        let result = transfer.exportArchive(async |writer| backup.exportSnapshot(writer)).await;
                        if let Err(undelivered) = sender.send(result) {
                            if let Ok(file) = undelivered {
                                if let Err(error) =
                                    transfer.discardArchiveUpload(file.archive.archiveId)
                                {
                                    operit_host_api::logHostError("SnapshotExport", &error);
                                }
                            }
                        }
                    })
                }),
            )
            .map_err(|error| format!("Unable to schedule snapshot export: {error}"))?;
        receiver
            .await
            .map_err(|error| format!("Snapshot export returned no result: {error}"))?
    }

    /// Reads raw snapshot metadata from a sealed archive without changing runtime storage.
    #[allow(non_snake_case)]
    pub fn inspectRawSnapshot(
        &self,
        archive: StagedArchive,
    ) -> Result<RawSnapshotManifest, String> {
        RawSnapshotBackupManager::new(
            self.storageHost.clone(),
            self.storageWriteHost.clone(),
            self.secretStore.clone(),
        )
        .inspectSnapshotSource(self.archiveTransferManager.openStagedArchive(&archive)?)
    }

    /// Restores one sealed raw snapshot after closing the active database handle.
    #[allow(non_snake_case)]
    pub async fn restoreRawSnapshot(&self, archive: StagedArchive) -> Result<(), String> {
        let source = self.archiveTransferManager.openStagedArchive(&archive)?;
        AppDatabase::closeDatabase();
        RawSnapshotBackupManager::new(
            self.storageHost.clone(),
            self.storageWriteHost.clone(),
            self.secretStore.clone(),
        )
        .restoreSnapshotSource(source).await
    }

    /// Derives the old owner from the sealed archive, never from a caller-supplied node id.
    #[allow(non_snake_case)]
    pub async fn restoreAndRebindRawSnapshot(&self, archive: StagedArchive) -> Result<(), String> {
        let source = self.archiveTransferManager.openStagedArchive(&archive)?;
        AppDatabase::closeDatabase();
        RawSnapshotBackupManager::new(
            self.storageHost.clone(), self.storageWriteHost.clone(), self.secretStore.clone(),
        ).restoreWithIdentity(source, true).await
    }

    /// List unresolved owners after restoring an archive without exporter metadata.
    pub async fn detachedSnapshotOwners(&self) -> Result<Vec<String>, String> {
        NodeIdentityReplacement::detachedOwners(self.storageHost.clone()).await
    }

    /// Recheck the user's choice against current ownership before scheduling the restart.
    pub async fn repairSnapshotOwner(&self, sourceNodeId: String) -> Result<(), String> {
        if !self.detachedSnapshotOwners().await?.contains(&sourceNodeId) {
            return Err("The selected owner is not a detached snapshot device".into());
        }
        NodeIdentityReplacement::prepareSnapshotRebind(self.storageHost.clone(), sourceNodeId).await
    }

    /// Previews an Operit1 model-configuration snapshot from a sealed archive.
    #[allow(non_snake_case)]
    pub fn inspectOperit1ModelConfigSnapshot(
        &self,
        archive: StagedArchive,
    ) -> Result<Operit1ModelConfigSnapshotPreview, String> {
        self.operit1Importer().inspectModelConfigSnapshotSource(
            self.archiveTransferManager.openStagedArchive(&archive)?,
        )
    }

    /// Previews an Operit1 full snapshot from a sealed archive.
    #[allow(non_snake_case)]
    pub fn inspectOperit1Snapshot(
        &self,
        archive: StagedArchive,
    ) -> Result<Operit1SnapshotPreview, String> {
        self.operit1Importer()
            .inspectSnapshotSource(self.archiveTransferManager.openStagedArchive(&archive)?)
    }

    /// Imports an Operit1 model configuration from a sealed archive into the selected profile.
    #[allow(non_snake_case)]
    pub async fn importOperit1ModelConfigSnapshot(
        &self,
        archive: StagedArchive,
        configId: String,
        modelId: String,
    ) -> Result<Operit1ModelConfigImportResult, String> {
        self.operit1Importer().importModelConfigSnapshotSource(
            self.archiveTransferManager.openStagedArchive(&archive)?,
            configId,
            modelId,
        ).await
    }

    /// Imports one sealed Operit1 snapshot and publishes progress events.
    #[allow(non_snake_case)]
    pub async fn importOperit1Snapshot(
        &self,
        archive: StagedArchive,
        sections: Option<Vec<String>>,
    ) -> Result<Operit1SnapshotImportResult, String> {
        let source = self.archiveTransferManager.openStagedArchive(&archive)?;
        let importer = self.operit1Importer();
        let (resultSender, resultReceiver) = tokio::sync::oneshot::channel();
        // Run SQLite on the host storage worker. Keep the sender outside the panic boundary.
        defaultHostRuntimeTaskSchedulerHost()
            .scheduleHostRuntimeBlockingAsyncTask(
                "operit1-snapshot-import",
                Box::new(move || {
                    Box::pin(async move {
                        let outcome = operit_link::isolation::future("Operit1 snapshot import", async {
                            publishOperit1SnapshotImportProgress(Operit1SnapshotImportProgress {
                                stage: "parse".to_string(),
                                title: "解析快照".to_string(),
                                detail: "正在读取 Operit1 快照内容。".to_string(),
                                progress: 0.04,
                                active: true,
                            });
                            Ok(importer.importSnapshotSource(
                                source,
                                sections.unwrap_or_else(|| {
                                    [
                                        "model_config",
                                        "speech",
                                        "preferences",
                                        "files",
                                        "characters",
                                        "chats",
                                        "statistics",
                                    ]
                                    .map(str::to_string)
                                    .to_vec()
                                }),
                            ).await)
                        }).await;
                        let result = outcome.unwrap_or_else(|error| Err(error.to_string()));
                        let _ = resultSender.send(result);
                    })
                }),
            )
            .map_err(|error| format!("无法调度 Operit1 快照导入任务：{error}"))?;
        resultReceiver
            .await
            .map_err(|error| format!("Operit1 快照导入任务未返回结果：{error}"))?
    }

    /// Observes the latest Operit1 snapshot import progress state.
    #[allow(non_snake_case)]
    pub fn operit1SnapshotImportProgressFlow(
        &self,
    ) -> operit_store::PreferencesDataStore::StateFlow<Operit1SnapshotImportProgress> {
        observeOperit1SnapshotImportProgress()
    }

    /// Creates the portable Operit1 consumer over this runtime owner's storage hosts.
    fn operit1Importer(&self) -> Operit1SnapshotImportManager {
        Operit1SnapshotImportManager::new(
            RuntimeStorePaths::default(),
            self.storageHost.clone(),
            self.storageWriteHost.clone(),
            self.sqliteHost.clone(),
        )
    }
}
