// Included only in AIToolHandler's native pipeline tests. Load real example
// sources into the isolated registry; use no developer profile or network.
#[cfg(test)]
mod moss_toolpkg_acceptance {
    use super::*;
    use crate::tools::defaultTool::standard::{
        StandardChatManagerTool::{
            ChatManagerToolExecutor, ChatManagerToolOperation, StandardChatManagerTool,
        },
        StandardStorageTools::StorageToolExecutor,
    };
    use std::io::{Cursor, Write};

    pub(super) fn reader(request: RuntimeChatCallRequest) -> Result<String, String> {
        if request.turns.len() != 2 || request.enableThinking || !request.recordTokenUsage {
            return Err("Expected a single tool-free reading request.".into());
        }
        let input =
            serde_json::from_str::<Value>(&request.turns[1].content).map_err(|e| e.to_string())?;
        if input != json!({"excerpt":"雾散了。守灯人把船票折好。"}) {
            return Err("Unexpected reader input".into());
        }
        Ok(json!({"anchor":"守灯人","claim":"他在等潮水。","question":"谁会来？"}).to_string())
    }

    macro_rules! archive {
        ($folder:literal, &[$($file:literal,)*],) => {
            archive(&[$(($file, include_bytes!(concat!(env!("CARGO_MANIFEST_DIR"),
                "/../../../../plugins/packages/", $folder, "/", $file)).as_slice())),*])
        };
    }

    fn archive(files: &[(&str, &[u8])]) -> BundledAssetSource {
        let mut zip = zip::ZipWriter::new(Cursor::new(Vec::new()));
        for (file, bytes) in files {
            zip.start_file(*file, zip::write::SimpleFileOptions::default())
                .unwrap();
            zip.write_all(bytes).unwrap();
        }
        BundledAssetSource::Embedded(Box::leak(
            zip.finish().unwrap().into_inner().into_boxed_slice(),
        ))
    }

    async fn invoke(
        handler: &mut AIToolHandler,
        name: &str,
        chat: &str,
        params: Value,
    ) -> ToolResult {
        let turn = ToolRuntimeContext {
            callerName: None,
            callerChatId: Some(chat.into()),
            callerParticipantId: None,
            workspacePath: None,
            workspaceFolders: Vec::new(),
            extensionOwner: "moss-test-owner".into(),
            executionData: Default::default(),
        };
        let request = ToolCall {
            name: name.into(),
            parameters: params.as_object().unwrap().clone().into_iter().collect(),
        };
        let work = ToolExecutionManager::scopeToolRuntimeContext(
            turn,
            handler.executeToolInvocation(&request, ToolExecutionPolicy::Ai),
        );
        let mut results = hostTimeout(30_000, work).await.unwrap().unwrap();
        assert_eq!(results.len(), 1);
        results.remove(0)
    }

    fn success(r: ToolResult) -> Value {
        assert!(r.success, "{} {:?}", r.toolName, r.error);
        let text = r.result.toString();
        serde_json::from_str(&text)
            .unwrap_or_else(|e| panic!("Invalid {} output: {text} {e}", r.toolName))
    }

    #[tokio::test]
    async fn moss_plugins_execute_in_authenticated_javascript_with_real_owned_storage() {
        let assets = Box::leak(
            vec![
                RuntimePluginAsset {
                    name: "moss_jiwen_fixture.toolpkg",
                    sha256: "",
                    source: archive!(
                        "external/moss_jiwen",
                        &[
                            "manifest.json",
                            "main.js",
                            "tools.js",
                            "vendor/LICENSE",
                            "vendor/jiwen.js",
                        ],
                    ),
                },
                RuntimePluginAsset {
                    name: "moss_margins_fixture.toolpkg",
                    sha256: "",
                    source: archive!(
                        "external/moss_margins",
                        &[
                            "manifest.json",
                            "main.js",
                            "tools.js",
                            "reading.js",
                            "store.js",
                            "workshop.js",
                        ],
                    ),
                },
                RuntimePluginAsset {
                    name: "moss_methods_fixture.toolpkg",
                    sha256: "",
                    source: archive!(
                        "examples/moss_methods",
                        &["manifest.json", "main.js", "tools.js", "methods.js",],
                    ),
                },
            ]
            .into_boxed_slice(),
        );
        operit_host_api::HostManager::setDefaultHostJavaScriptRuntimeHost(Arc::new(
            operit_host_native_scheduler::NativeHostJavaScriptRuntimeHost::new(),
        ));
        let mut fixture = PipelineFixture::with_package_assets(Some(assets));
        let handler = &mut fixture.handler;
        handler.authenticatedExtensionOwner = None;
        handler.editState(|state| state.context.systemOperationHost = Some(Arc::new(LanguageHost)));
        let host = handler.getContext();
        operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(
            host.runtimeStorageHost.unwrap(),
        );
        operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(
            host.runtimeSqliteHost.unwrap(),
        );
        handler
            .getToolPermissionSystem()
            .saveAiPermissionMode(AiPermissionMode::Full)
            .unwrap();
        handler.registerBuiltinTool(
            BuiltinToolName::MossUserTimes,
            RegisteredToolExecutor::Shared(Arc::new(
                crate::tools::ToolRegistration::moss_inputs::UserTimes,
            )),
            ToolRegistrationVisibility::INTERNAL,
        );
        handler.registerBuiltinTool(
            BuiltinToolName::StorageRequest,
            RegisteredToolExecutor::Shared(Arc::new(StorageToolExecutor)),
            ToolRegistrationVisibility::INTERNAL,
        );
        for (id, operation) in [
            (
                BuiltinToolName::GetChatMessages,
                ChatManagerToolOperation::GetChatMessages,
            ),
            (
                BuiltinToolName::CallChatModel,
                ChatManagerToolOperation::CallChatModel,
            ),
        ] {
            handler.registerBuiltinTool(
                id,
                RegisteredToolExecutor::Asynchronous(Box::new(ChatManagerToolExecutor {
                    tools: StandardChatManagerTool::new(handler.runtimeSupport()),
                    operation,
                })),
                ToolRegistrationVisibility::PUBLIC,
            );
        }
        let packages = handler.getOrCreatePackageManager();
        load_registry(&packages).await;
        {
            let registry = packages.load();
            assert!(
                registry.getToolPkgLoadIssues().is_empty(),
                "{:?}",
                registry.getToolPkgLoadIssues()
            );
        }
        for id in [
            "com.operit.moss_jiwen",
            "com.operit.moss_margins",
            "com.operit.moss_methods",
        ] {
            let enable = crate::tools::packTool::RuntimePackageManager::RuntimePackageManager::edit(
                &packages, |registry| registry.enablePackage(id),
            ).await;
            let msg = enable.await;
            assert!(packages.load().isPackageEnabled(id), "{id} {msg}");
        }
        for (name, tools) in [
            ("moss_jiwen", vec!["reunion"]),
            ("moss_margins", vec!["reading", "echo", "workshop"]),
            ("moss_methods", vec!["notebook", "compare", "resolve"]),
        ] {
            for tool in tools {
                handler.registerAsyncTool(
                    format!("{name}:{tool}"),
                    Box::new(crate::tools::PackageToolExecutor::PackageToolExecutor::new(
                        name.into(),
                        packages.clone(),
                    )),
                );
            }
        }
        let time = "moss_jiwen:reunion";
        assert!(!invoke(handler, time, "ordinary", json!({})).await.success);
        let gap = success(invoke(handler, time, "moss-main", json!({})).await);
        assert_eq!(gap["gapMs"], 48_000_000, "{gap}");
        let read = "moss_margins:reading";
        let open = json!({"action":"seal","id":"north","edition":"v1","title":"北灯","position":"第一章","excerpt":"雾散了。守灯人把船票折好。"});
        let sealed = success(
            invoke(
                handler,
                read,
                "moss-main",
                json!({"command":open.to_string()}),
            )
            .await,
        );
        assert_eq!(sealed["sealed"], true, "{sealed}");
        assert!(!sealed.to_string().contains("潮水"));
        let note = json!({"action":"respond","id":"north","version":sealed["version"],"thought":"他在等一个人。"});
        let pair = success(
            invoke(
                handler,
                read,
                "moss-main",
                json!({"command":note.to_string()}),
            )
            .await,
        );
        assert_eq!(pair["modelReading"]["claim"], "他在等潮水。");
        assert_eq!(pair["submittedReaderView"]["thought"], "他在等一个人。");
        let new_game = json!({"action":"open","id":"north"});
        let game = success(
            invoke(
                handler,
                "moss_margins:workshop",
                "moss-main",
                json!({"command":new_game.to_string()}),
            )
            .await,
        );
        assert_eq!(game["domain"], "fiction");
        assert_eq!(game["shop"]["turns"], 0);

        let book = "moss_methods:notebook";
        let setup = json!({"action":"create","id":"weekly","title":"周报",
            "methods":[{"id":"甲","label":"快速"},{"id":"乙","label":"标出处"}],
            "criteria":["source"]});
        let mut v = success(
            invoke(
                handler,
                book,
                "moss-main",
                json!({"command":setup.to_string()}),
            )
            .await,
        );
        for (method, observed) in [("甲", false), ("乙", true)] {
            let sample = json!({"action":"record","id":"weekly","version":v["version"],
                "method":method,"source":"第一周周报","sample":"W1","delivered":true,"observed":{"source":observed}});
            v = success(
                invoke(
                    handler,
                    book,
                    "moss-main",
                    json!({"command":sample.to_string()}),
                )
                .await,
            );
            assert_eq!(v["choice"], Value::Null);
        }
        let compare = json!({"id":"weekly","left":"甲","right":"乙","samples":["W1","W2"],"criteria":["source"]});
        let scores = success(
            invoke(
                handler,
                "moss_methods:compare",
                "moss-main",
                json!({"command":compare.to_string()}),
            )
            .await,
        );
        assert_eq!(scores["stats"]["paired"], 1);
        assert_eq!(scores["stats"]["rightWins"], 1);
        assert_eq!(scores["saved"], false);

        // Ownership is carried by the native handler, never tool parameters.
        let mut bound = handler.clone();
        bound.authenticatedExtensionOwner = Some("com.operit.moss_jiwen".into());
        let context = ToolInvocationContext::capture(bound);
        assert!(
            crate::tools::ToolRegistration::moss_inputs::history_access(&context, "moss-main")
                .is_err()
        );
        assert!(
            crate::tools::ToolRegistration::moss_inputs::history_access(&context, "other").is_ok()
        );
    }
}
