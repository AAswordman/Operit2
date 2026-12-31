use super::*;
use operit_host_api::{HostRuntimeAsyncTask, HostRuntimeTask, HostRuntimeTurnFuture};
use operit_model::ChatEntity::ChatEntity;
use operit_model::FunctionType::FunctionType;
use operit_model::ModelConfigData::{ApiProviderType, ModelProfile, ProviderProfile};
use operit_runtime::data::preferences::FunctionalConfigManager::FunctionalConfigManager;
use operit_runtime::data::preferences::ModelConfigManager::ModelConfigManager;
use operit_store::db::AppDatabase::AppDatabase;
use operit_store::RuntimeStorePaths::RuntimeStorePaths;

/// Pauses the real configuration boundary while all unrelated Host work remains available.
struct CompactionScheduler {
    native: NativeHostRuntimeTaskSchedulerHost,
    configurations: Mutex<Vec<HostRuntimeAsyncTask>>,
    configurationQueued: tokio::sync::Notify,
}

impl HostRuntimeTaskSchedulerHost for CompactionScheduler {
    /// Uses the Host clock for all task timing.
    fn monotonicTimeMillis(&self) -> HostResult<u64> { self.native.monotonicTimeMillis() }
    /// Retains the native notification scheduler.
    fn scheduleHostRuntimeTask(&self, name: &str, task: HostRuntimeTask) -> HostResult<()> {
        self.native.scheduleHostRuntimeTask(name, task)
    }
    /// Holds configuration resolution at a deterministic pending point.
    fn scheduleHostRuntimeAsyncTask(&self, name: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        if name == "resolve-chat-configuration" {
            self.configurations.lock().unwrap().push(task);
            self.configurationQueued.notify_one();
            Ok(())
        } else {
            self.native.scheduleHostRuntimeAsyncTask(name, task)
        }
    }
    /// Retains the native cooperative scheduler.
    fn scheduleHostRuntimeCooperativeAsyncTask(&self, name: &str, task: HostRuntimeAsyncTask) -> HostResult<()> {
        self.native.scheduleHostRuntimeCooperativeAsyncTask(name, task)
    }
    /// Retains native delayed notifications.
    fn scheduleDelayedHostRuntimeTask(&self, name: &str, delay: u64, task: HostRuntimeTask) -> HostResult<()> {
        self.native.scheduleDelayedHostRuntimeTask(name, delay, task)
    }
    /// Uses the Host delay boundary without introducing a test timer.
    fn waitForHostRuntimeDelay(&self, delay: u64) -> HostRuntimeTurnFuture {
        self.native.waitForHostRuntimeDelay(delay)
    }
}

/// Storage may yield, but the operation must finish independently of the held configuration.
async fn withoutConfiguration<T>(future: impl std::future::Future<Output = T>) -> T {
    tokio::time::timeout(std::time::Duration::from_secs(10), future).await
        .expect("operation stalled while chat configuration was held")
}

/// Chat operations release Holder before configuration waits and preserve per-chat execution ownership.
#[tokio::test(flavor = "multi_thread", worker_threads = 2)]
async fn chat_operations_keep_chat_and_model_reads_available() {
    let _guard = SHARED_CONCURRENCY_TEST_LOCK.lock().await;
    // Keep the fixture off the stack while polling the nested chat routes.
    tokio::task::LocalSet::new().run_until(Box::pin(async {
        let storage = register_test_runtime_roots().await;
        let scheduler = Arc::new(CompactionScheduler {
            native: NativeHostRuntimeTaskSchedulerHost::new(),
            configurations: Mutex::new(Vec::new()),
            configurationQueued: tokio::sync::Notify::new(),
        });
        let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
        hosts.runtimeStorageHost = Some(storage.clone());
        hosts.runtimeSqliteHost = Some(storage.clone());
        hosts.hostSecretStore = Some(Arc::new(TestSecretStore::default()));
        hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
        hosts.hostRuntimeTaskSchedulerHost = Some(scheduler.clone());
        let proxy = LocalCoreProxy::new(OperitApplication::newWithContext(hosts).await);
        let holder = proxy.chatRuntimeHolder();
        let space = operit_node_runtime::SpaceRuntime::SpaceRuntime::new(holder.clone());
        let models = ModelConfigManager::withStorage(storage.clone());
        let mut provider = ProviderProfile::new(
            "compact-provider".into(), "Compact test".into(), ApiProviderType::OPENAI_GENERIC, "https://summary.invalid/v1/chat/completions".into(),
        );
        provider.apiKey = "fixture".into();
        let mut model = ModelProfile::new("compact-model".into());
        model.custom = true;
        provider.models = vec![model];
        models.importAllProvidersFromBackupContent(&serde_json::to_string(&vec![provider]).unwrap()).await.unwrap();
        FunctionalConfigManager::withStorage(storage.clone()).setModelForFunction(
            FunctionType::CHAT, "compact-provider".into(), "compact-model".into(),
        ).await.unwrap();
        let database = AppDatabase::getDatabaseWithStorage(storage.clone(), RuntimeStorePaths::default()).await.unwrap();

        for (method, throughSpace, interrupt) in [
            ("compactChat", false, false), ("compactChat", false, true),
            ("compactChat", true, false), ("compactChat", true, true),
            ("insertSummary", false, false), ("insertSummary", false, true),
            ("resume", false, false), ("resume", true, false),
            ("chatConfigurationForParticipant", false, false),
            ("chatConfigurationForParticipant", true, false),
        ] {
            let chatId = format!("{method}-{throughSpace}-{interrupt}");
            database.chatDao().insertChat(ChatEntity::new(chatId.clone(), chatId.clone(), 1)).await.unwrap();
            holder.lock().await.getCore(operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot::MAIN)
                .chatHistoryDelegate.addMessageToChat(
                    ChatMessage::new_with_markdown("user".into(), "Summarize this".into()),
                    Some(chatId.clone()),
                ).await;
            let target = if throughSpace { operit_link::CORE_INTERNAL_TARGET } else {
                LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain").unwrap()
            };
            let args = toCoreValue(json!({"chatId": chatId})).unwrap();
            let requestArgs = if method == "insertSummary" {
                let mut runtime = holder.lock().await;
                let core = runtime.getCore(operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot::MAIN);
                core.chatHistoryDelegate.currentChatIdFlow.set_value(Some(chatId.clone()));
                let message = ChatMessage::new_with_markdown("ai".into(), "Summary anchor".into());
                core.chatHistoryDelegate.addMessageToChat(message.clone(), Some(chatId.clone())).await;
                toCoreValue(json!({"message": message})).unwrap()
            } else if method == "chatConfigurationForParticipant" {
                toCoreValue(json!({"chatId": chatId, "participantId": "model:chat"})).unwrap()
            } else {
                args.clone()
            };
            let request = CoreCallRequest::new("compact", target, method, requestArgs);
            let mut pending = Box::pin(async {
                if throughSpace { space.call(request).await } else {
                    CoreLinkSharedClient::call(&proxy, request).await
                }
            });
            tokio::select! {
                response = &mut pending => panic!("{method} ended before configuration: {response:?}"),
                _ = withoutConfiguration(scheduler.configurationQueued.notified()) => {}
            }
            assert_eq!(scheduler.configurations.lock().unwrap().len(), 1);
            assert!(holder.try_lock().is_ok(), "configuration must not retain Holder");
            if matches!(method, "compactChat" | "insertSummary") {
                assert!(database.store().beginChatExecution(&chatId).await.is_err(), "only the target chat stays reserved");
            }

            let read = CoreCallRequest::new("compact-model", target, "chatModelBinding", args.clone());
            let response = withoutConfiguration(async {
                if throughSpace { space.call(read).await } else {
                    CoreLinkSharedClient::call(&proxy, read).await
                }
            }).await;
            assert!(response.result.is_ok(), "model reads must remain available: {response:?}");
            for property in ["chatMessagesFlow", "chatStateFlow"] {
                let read = CoreWatchRequest::new(property, target, property, args.clone());
                withoutConfiguration(async {
                    if throughSpace { space.watchSnapshot(read).await } else {
                        CoreLinkSharedClient::watchSnapshot(&proxy, read).await
                    }
                }).await.unwrap();
            }
            if method == "insertSummary" && interrupt {
                // Cancel while configuration is still pending, before any provider can reply.
                let cancel = CoreCallRequest::new("stop-summary", target, "cancelMessage", args.clone());
                withoutConfiguration(CoreLinkSharedClient::call(&proxy, cancel)).await.result.unwrap();
                let response = withoutConfiguration(pending).await;
                assert!(!fromCoreValue::<bool>(response.result.unwrap()).unwrap());
                let mut runtime = holder.lock().await;
                let core = runtime.getCore(operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot::MAIN);
                assert!(matches!(
                    core.currentChatInputProcessingState(),
                    operit_model::InputProcessingState::InputProcessingState::Idle,
                ));
                assert!(core.chatHistoryDelegate.getRuntimeChatHistory(chatId.clone()).await.iter()
                    .all(|message| message.sender != "summary"));
                scheduler.configurations.lock().unwrap().clear();
            } else if interrupt {
                drop(pending);
                scheduler.configurations.lock().unwrap().clear();
            } else {
                scheduler.configurations.lock().unwrap().clear();
                let response = withoutConfiguration(pending).await;
                if method == "insertSummary" {
                    assert_eq!(fromCoreValue::<bool>(response.result.unwrap()).unwrap(), false,
                        "insertion must retain its boolean failure contract");
                } else {
                    assert!(response.result.is_err(), "configuration failure must reach the caller");
                }
            }
            database.store().beginChatExecution(&chatId).await.expect("failure and dropped requests must release execution").release().unwrap();
        }
    })).await;
}
