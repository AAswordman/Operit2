use std::sync::Arc;

use operit_host_api::HostManager::HostManager;
use operit_host_native_filesystem::PosixFileSystemHost;
use operit_host_native_scheduler::{
    NativeHostJavaScriptRuntimeHost, NativeHostRuntimeTaskSchedulerHost,
};
use operit_host_native_storage::NativeRuntimeStorageHost;
use operit_runtime::core::application::OperitApplication::OperitApplication;
use operit_runtime::data::preferences::ApiPreferences::ApiPreferences;
use operit_runtime::data::preferences::PreferenceStorageManager::PreferenceStorageManager;
use operit_runtime::data::preferences::ThemeConfigManager::ThemeConfigManager;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use serde_json::{json, Value};

/// Gives the complete application and command futures a dedicated test stack.
#[tokio::test]
async fn settings_commands_share_gui_stores_and_reject_invalid_edits() {
    std::thread::Builder::new()
        .name("cli-settings-regression".into())
        .stack_size(32 * 1024 * 1024)
        .spawn(|| {
            tokio::runtime::Builder::new_current_thread()
                .enable_all()
                .build()
                .unwrap()
                .block_on(Box::pin(exercise_settings()));
        })
        .unwrap()
        .join()
        .unwrap();
}

/// Exercises settings through the public router, JSON finalizer, VFS and real preference owners.
async fn exercise_settings() {
    let root = std::env::temp_dir().join(format!(
        "operit-cli-settings-{}-{}",
        std::process::id(),
        std::time::SystemTime::now()
            .duration_since(std::time::UNIX_EPOCH)
            .unwrap()
            .as_nanos()
    ));
    std::fs::create_dir_all(root.join("runtime")).unwrap();
    std::fs::create_dir_all(root.join("workspaces/demo")).unwrap();
    let storage = Arc::new(NativeRuntimeStorageHost::new(
        root.join("runtime"),
        root.join("workspaces"),
    ));
    let mut hosts = HostManager::withFileSystemHost(Arc::new(PosixFileSystemHost::new()));
    hosts.runtimeStorageHost = Some(storage.clone());
    hosts.runtimeSqliteHost = Some(storage.clone());
    hosts.hostJavaScriptRuntimeHost = Some(Arc::new(NativeHostJavaScriptRuntimeHost::new()));
    hosts.hostRuntimeTaskSchedulerHost = Some(Arc::new(NativeHostRuntimeTaskSchedulerHost::new()));
    // Process-default registration is first-writer-wins, so this fixture claims the slot
    // explicitly before asserting through the ambient preference entries.
    operit_store::RuntimeStorageHost::setDefaultRuntimeStorageHost(storage.clone());
    operit_store::RuntimeStorageHost::setDefaultRuntimeSqliteHost(storage.clone());
    let mut app = OperitApplication::newWithContext(hosts);
    RuntimePackageManager::reloadRegistry(app.packageManager())
        .await
        .unwrap();

    for args in [
        vec!["terminal"],
        vec!["theme"],
        vec!["tts"],
        vec!["model"],
        vec!["prefs"],
        vec!["stt"],
        vec!["local-models"],
    ] {
        assert!(execute(&mut app, &args).await.unwrap()["usage"].is_array());
    }
    execute(&mut app, &["prefs", "tools", "off"]).await.unwrap();
    assert!(!ApiPreferences::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost())
        .enableToolsFlow()
        .first()
        .unwrap());
    execute(&mut app, &["prefs", "input", "long-paste", "off", "5000"])
        .await
        .unwrap();
    let store = PreferenceStorageManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost());
    let file = "user_preferences.preferences.json";
    assert_eq!(
        store
            .getPreference(file, "long_pasted_text_input_threshold")
            .unwrap(),
        Some(json!(5000))
    );
    assert!(
        execute(&mut app, &["prefs", "input", "long-paste", "on", "10"])
            .await
            .is_err()
    );
    assert_eq!(
        store
            .getPreference(file, "long_pasted_text_input_threshold")
            .unwrap(),
        Some(json!(5000))
    );
    execute(&mut app, &["prefs", "input", "enter-send", "off"])
        .await
        .unwrap();
    execute(&mut app, &["prefs", "input", "enter-send", "auto"])
        .await
        .unwrap();
    assert_eq!(
        store.getPreference(file, "enter_sends_message").unwrap(),
        None
    );
    assert!(execute(&mut app, &["prefs", "language", "invalid"])
        .await
        .is_err());
    execute(&mut app, &["prefs", "language", "zh-CN"])
        .await
        .unwrap();
    assert_eq!(
        execute(&mut app, &["prefs", "show"]).await.unwrap()["language"],
        "zh-CN"
    );
    exercise_usage_clear(&mut app).await;
    exercise_provider_creation(&mut app, &root).await;
    exercise_model_options(&mut app, &root).await;

    let mut snapshot: Value = serde_json::from_str(include_str!(
        "../../../../runtime/application/src/data/preferences/theme_snapshot_fixture.json"
    ))
    .unwrap();
    let snapshot_json = snapshot.to_string();
    std::fs::write(root.join("workspaces/demo/theme.json"), &snapshot_json).unwrap();
    let created = execute(
        &mut app,
        &[
            "theme",
            "create",
            "CLI theme",
            "@/operitapp/workspaces/demo/theme.json",
        ],
    )
    .await
    .unwrap();
    let id = created["id"].as_str().unwrap();
    execute(&mut app, &["theme", "apply", id]).await.unwrap();
    assert!(execute(&mut app, &["theme", "delete", id]).await.is_err());
    snapshot["themeMode"] = json!("dark");
    execute(
        &mut app,
        &["theme", "appearance-save", &snapshot.to_string()],
    )
    .await
    .unwrap();
    assert_eq!(
        ThemeConfigManager::new(storage)
            .getActive()
            .unwrap()
            .unwrap()
            .snapshot["themeMode"],
        "dark"
    );
    let before = execute(&mut app, &["theme", "active"]).await.unwrap();
    assert!(execute(
        &mut app,
        &["theme", "appearance-save", r#"{"themeMode":"invalid"}"#]
    )
    .await
    .is_err());
    assert_eq!(
        execute(&mut app, &["theme", "active"]).await.unwrap(),
        before
    );
    assert!(execute(
        &mut app,
        &[
            "theme",
            "appearance-patch",
            &snapshot.to_string(),
            r#"{"app_language":"en"}"#
        ]
    )
    .await
    .is_err());

    let tts = execute(
        &mut app,
        &[
            "tts",
            "config",
            "create",
            "CLI voice",
            "https://example.test",
            "test-secret",
            "tts-1",
            "alloy",
            "mp3",
            "1",
        ],
    )
    .await
    .unwrap();
    let voice_id = tts["id"].as_str().unwrap();
    let mut tts = tts.clone();
    tts["headers"] = json!([{"name": "X-Voice", "value": "example"}]);
    execute(&mut app, &["tts", "config", "save", &tts.to_string()])
        .await
        .unwrap();
    assert_eq!(
        execute(&mut app, &["tts", "config", "show", voice_id])
            .await
            .unwrap()["headers"],
        tts["headers"]
    );
    let mut human = crate::CoreCommandOutput::new();
    super::tts::run_tts_command(
        &app,
        &["config".into(), "show".into(), voice_id.into()],
        &mut human,
    ).await.unwrap();
    assert!(!human.stdout.contains("test-secret"));

    let stt = json!({"id":"", "name":"CLI recognition", "providerType":"OPENAI_COMPATIBLE", "endpoint":"https://example.test", "apiKey":"stt-key", "model":"whisper-1", "fileFieldName":"file", "modelFieldName":"model", "languageFieldName":"language", "responseTextJsonPath":"text", "headers":[{"name":"X-Source", "value":"cli"}], "createdAt":0, "updatedAt":0});
    let created = execute(
        &mut app,
        &["stt", "config", "create-json", &stt.to_string()],
    )
    .await
    .unwrap();
    let stt_id = created["id"].as_str().unwrap();
    let mut stt = stt;
    stt["id"] = json!(stt_id);
    stt["fileFieldName"] = json!("audio");
    execute(&mut app, &["stt", "config", "save", &stt.to_string()])
        .await
        .unwrap();
    assert_eq!(
        execute(&mut app, &["stt", "config", "show", stt_id])
            .await
            .unwrap()["fileFieldName"],
        "audio"
    );
    assert!(execute(&mut app, &["terminal", "profiles"]).await.is_err());
}

/// Exercises local usage reset, rollback, scope isolation, and subsequent recording through the CLI.
async fn exercise_usage_clear(app: &mut OperitApplication) {
    use operit_model::FunctionType::FunctionType;
    use operit_store::db::AppDatabase::AppDatabase;
    use operit_store::repository::UsageStatisticsStore::{
        UsageRequestSource, UsageStatisticsStore,
    };
    use operit_store::sqliteParams;
    use operit_store::CoreNodeIdentityStore::CoreNodeIdentityStore;

    let local_node = CoreNodeIdentityStore::new(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost()).initialize().unwrap().nodeId;
    let db = AppDatabase::getDatabaseWithStorage(operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost(), operit_store::RuntimeStorePaths::RuntimeStorePaths::default()).unwrap();
    let store = UsageStatisticsStore::new(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost());
    for (id, origin) in [
        ("clear-local", local_node.as_str()),
        ("clear-legacy", ""),
        ("clear-peer", "peer-node"),
    ] {
        db.store().execute(
            "INSERT INTO usage_request_records (id, createdAtMs, providerModel, provider, modelName, functionType, source, chatId, inputTokens, outputTokens, cachedInputTokens, originNodeId) VALUES (?1, 10, 'OPENAI:test', 'OPENAI', 'test', 'CHAT', 'CHAT_RESPONSE', 'clear-chat', 100, 20, 40, ?2)",
            sqliteParams![id, origin],
        ).unwrap();
    }
    // Imported rows without timestamps must be cleared along with live local usage.
    store
        .recordTokenUsage(
            Some("clear-import".into()),
            None,
            "clear-config".into(),
            "OPENAI".into(),
            "test".into(),
            1,
            Some(60),
            Some(40),
            Some(0),
            Some(100),
            Some(20),
        )
        .unwrap();
    store.upsertTokenStatsModel(serde_json::from_value(json!({
        "configId": "clear-config", "provider": "OPENAI", "model": "test", "currency": "USD",
    })).unwrap()).unwrap();
    let requests_before = store.getAllRequestRecords().unwrap();
    let ledger_before = store.getAllTokenUsageRecords().unwrap();
    let pricing_before = store.getAllTokenStatsModels().unwrap();
    let watermark_before = db
        .store()
        .queryRows("SELECT * FROM usage_reset_watermark", sqliteParams![])
        .unwrap();
    assert_eq!(requests_before.len(), 3);
    assert_eq!(ledger_before.len(), 1);
    assert!(execute(app, &["usage", "clear", "--chat", "clear-chat"])
        .await
        .is_err());
    assert_eq!(store.getAllRequestRecords().unwrap(), requests_before);
    assert_eq!(store.getAllTokenUsageRecords().unwrap(), ledger_before);

    db.store().executeBatch(
        "CREATE TRIGGER reject_usage_clear BEFORE DELETE ON token_usage_records BEGIN SELECT RAISE(ABORT, 'injected clear failure'); END;",
    ).unwrap();
    assert!(execute(app, &["usage", "clear"])
        .await
        .unwrap_err()
        .contains("injected clear failure"));
    assert_eq!(store.getAllRequestRecords().unwrap(), requests_before);
    assert_eq!(store.getAllTokenUsageRecords().unwrap(), ledger_before);
    db.store()
        .executeBatch("DROP TRIGGER reject_usage_clear;")
        .unwrap();

    let result = execute(app, &["usage", "clear"]).await.unwrap();
    assert_eq!(
        result,
        json!({
            "clearedTokenUsageRecords": true, "clearedRequestRecords": true, "scope": "LOCAL_ONLY",
        })
    );
    assert!(store.getAllTokenUsageRecords().unwrap().is_empty());
    let remaining = store.getAllRequestRecords().unwrap();
    assert_eq!(remaining.len(), 1);
    assert_eq!(remaining[0].id, "clear-peer");
    assert_eq!(store.getAllTokenStatsModels().unwrap(), pricing_before);
    assert_eq!(
        db.store()
            .queryRows("SELECT * FROM usage_reset_watermark", sqliteParams![])
            .unwrap(),
        watermark_before
    );
    assert_eq!(
        execute(app, &["usage", "records"]).await.unwrap(),
        json!([])
    );
    assert_eq!(
        execute(app, &["usage", "summary"]).await.unwrap()["requests"],
        0
    );
    let scoped = execute(app, &["usage", "records", "--chat", "clear-chat"])
        .await
        .unwrap();
    assert_eq!(scoped.as_array().unwrap().len(), 1);
    assert_eq!(scoped[0]["id"], "clear-peer");

    store
        .recordProviderModelRequest(
            "clear-config".into(),
            "OPENAI:test".into(),
            FunctionType::CHAT,
            UsageRequestSource::CHAT_RESPONSE,
            Some("after-clear".into()),
            50,
            10,
            0,
        )
        .unwrap();
    assert_eq!(
        execute(app, &["usage", "summary"]).await.unwrap()["requests"],
        1
    );
    assert_eq!(
        execute(app, &["usage", "summary", "--chat", "after-clear"])
            .await
            .unwrap()["requests"],
        1
    );
    assert_eq!(execute(app, &["usage", "clear"]).await.unwrap(), result);
    assert_eq!(execute(app, &["usage", "clear"]).await.unwrap(), result);
    assert!(store.getAllTokenUsageRecords().unwrap().is_empty());
    assert_eq!(store.getAllRequestRecords().unwrap(), remaining);
}

/// Presets use catalog defaults; only custom protocols accept arbitrary endpoints.
async fn exercise_provider_creation(app: &mut OperitApplication, root: &std::path::Path) {
    let file = "@/operitapp/workspaces/demo/provider-key";
    std::fs::write(root.join("workspaces/demo/provider-key"), "fixture-token\n").unwrap();
    let preset = execute(app, &["model", "provider-preset", "OPENAI_RESPONSES", file])
        .await
        .unwrap();
    assert_eq!(preset["name"], "OpenAI Responses");
    assert_eq!(preset["providerTypeId"], "OPENAI_RESPONSES");
    assert_eq!(preset["endpoint"], "https://api.openai.com/v1/responses");
    assert!(!preset.to_string().contains("fixture-token"));
    let id = preset["providerId"].as_str().unwrap();
    let saved = execute(app, &["model", "provider-show", id]).await.unwrap();
    assert_eq!(saved["apiKeyLength"], "fixture-token".len());
    let relay = execute(app, &["model", "provider-preset", "OPENROUTER", file, "Relay"])
        .await
        .unwrap();
    assert_eq!(relay["name"], "Relay");
    assert_eq!(relay["endpoint"], "https://openrouter.ai/api/v1/chat/completions");

    let url = "https://gateway.example.test/v1";
    for (protocol, expected) in [
        ("openai-completions", "OPENAI_GENERIC"),
        ("openai-responses", "OPENAI_RESPONSES_GENERIC"),
        ("anthropic-messages", "ANTHROPIC_GENERIC"),
        ("google-generative-ai", "GEMINI_GENERIC"),
    ] {
        let custom = execute(app, &["model", "provider-custom", protocol, protocol, url, file])
            .await
            .unwrap();
        assert_eq!(custom["providerTypeId"], expected);
        assert_eq!(custom["endpoint"], url);
        assert!(!custom.to_string().contains("fixture-token"));
    }
    for invalid in [
        vec!["model", "provider-preset", "OPENAI_GENERIC", file],
        vec!["model", "provider-preset", "OPENAI_CODEX", file],
        vec!["model", "provider-preset", "OPENAI", "  "],
        vec!["model", "provider-custom", "Gateway", "unsupported", url],
        vec!["model", "provider-custom", "Gateway", "openai-responses", ""],
    ] {
        assert!(execute(app, &invalid).await.is_err());
    }
}

/// Checks single-option edits, inheritance, VFS input and rejected writes through the public router.
async fn exercise_model_options(app: &mut OperitApplication, root: &std::path::Path) {
    let created = execute(
        app,
        &[
            "model",
            "provider-create",
            "CLI switches",
            "OPENAI",
            "https://example.test/v1",
        ],
    )
    .await
    .unwrap();
    assert_eq!(created["providerTypeId"], "OPENAI_GENERIC");
    let provider = created["providerId"].as_str().unwrap();
    // These synthetic IDs are custom models, not entries from an HTTP discovery response.
    execute(
        app,
        &[
            "model",
            "provider-model-create",
            provider,
            "cli-settings-model",
        ],
    )
    .await
    .unwrap();
    let model = "cli-settings-model";
    let configured = execute(app, &["model", "provider-show", provider]).await.unwrap();
    assert_eq!(configured["models"][0]["id"], model);
    assert_eq!(configured["models"][0]["custom"], true);
    execute(
        app,
        &["model", "provider-set-key", provider, "preserved-secret"],
    )
    .await
    .unwrap();

    for (field, key) in [
        ("tool-call", "toolCall"),
        ("direct-image", "directImage"),
        ("direct-audio", "directAudio"),
        ("direct-video", "directVideo"),
    ] {
        for enabled in ["true", "false"] {
            let result = execute(
                app,
                &["model", "capabilities-set", provider, model, field, enabled],
            )
            .await
            .unwrap();
            assert_eq!(result["capabilities"][key], enabled == "true");
            assert_eq!(result["overrides"][key], enabled == "true");
            assert_eq!(
                execute(app, &["model", "show", provider, model])
                    .await
                    .unwrap()["capabilities"][key],
                enabled == "true"
            );
        }
    }
    let capabilities = execute(app, &["model", "capabilities-show", provider, model])
        .await
        .unwrap();
    for (field, key) in [
        ("tool-call", "toolCall"),
        ("direct-image", "directImage"),
        ("direct-audio", "directAudio"),
        ("direct-video", "directVideo"),
    ] {
        let result = execute(
            app,
            &["model", "capabilities-set", provider, model, field, "auto"],
        )
        .await
        .unwrap();
        assert!(result["overrides"][key].is_null());
    }
    for (field, key) in [
        ("structured-tools", "supportsStructuredTools"),
        ("claude-1h-prompt-cache", "anthropicPromptCachePolicy"),
    ] {
        for enabled in ["true", "false", "auto"] {
            let result = execute(
                app,
                &["model", "request-set", provider, model, field, enabled],
            )
            .await
            .unwrap();
            if enabled == "auto" {
                assert!(result["overrides"][key].is_null());
            } else {
                let expected = if key == "anthropicPromptCachePolicy" {
                    json!(if enabled == "true" { "OneHour" } else { "FiveMinutes" })
                } else { json!(enabled == "true") };
                assert_eq!(result["request"][key], expected);
            }
        }
    }
    assert!(execute(app, &["model", "request-show", provider, model])
        .await
        .unwrap()["request"]
        .is_object());
    let original = execute(app, &["model", "profile-show", provider, model])
        .await
        .unwrap();
    for args in [
        vec!["model", "capabilities-set", provider, model, "typo", "true"],
        vec![
            "model",
            "capabilities-set",
            provider,
            model,
            "tool-call",
            "enabled",
        ],
        vec!["model", "request-set", provider, model, "tool-call", "true"],
        vec!["model", "profile-set", provider, model, "id", "\"other\""],
        vec![
            "model",
            "profile-set",
            provider,
            model,
            "local-runtime",
            "{}",
        ],
        vec![
            "model",
            "capabilities-set",
            provider,
            model,
            "tool-call",
            "true",
            "extra",
        ],
    ] {
        assert!(execute(app, &args).await.is_err());
    }
    assert_eq!(
        execute(app, &["model", "profile-show", provider, model])
            .await
            .unwrap(),
        original
    );
    assert!(execute(
        app,
        &[
            "model",
            "capabilities-set",
            provider,
            "missing",
            "tool-call",
            "true"
        ]
    )
    .await
    .is_err());

    let tools = json!([{"toolType":"WebSearch", "displayName":"Search", "enabled":false,
        "requestFormat":"OpenAiWebSearch", "exclusivity":"CanMixWithExternalTools", "config":{"searchContextSize":"low"}}]);
    execute(
        app,
        &[
            "model",
            "profile-set",
            provider,
            model,
            "builtin-tools",
            &tools.to_string(),
        ],
    )
    .await
    .unwrap();
    let enabled = execute(
        app,
        &[
            "model",
            "builtin-tool-set",
            provider,
            model,
            "WebSearch",
            "true",
        ],
    )
    .await
    .unwrap();
    assert_eq!(enabled["builtinTools"][0]["enabled"], true);
    assert_eq!(enabled["builtinTools"][0]["config"], tools[0]["config"]);
    assert_eq!(
        execute(app, &["model", "builtin-tools-show", provider, model])
            .await
            .unwrap()["builtinTools"],
        enabled["builtinTools"]
    );
    assert!(execute(
        app,
        &[
            "model",
            "builtin-tool-set",
            provider,
            model,
            "CodeExecution",
            "true"
        ]
    )
    .await
    .is_err());

    let parameters = json!([{"id":"temperature", "name":"Temperature", "apiName":"temperature", "description":"", "defaultValue":0.7,
        "currentValue":0.7, "isEnabled":true, "valueType":"FLOAT", "minValue":0, "maxValue":2, "category":"GENERATION", "isCustom":false}]);
    execute(
        app,
        &[
            "model",
            "profile-set",
            provider,
            model,
            "parameters",
            &parameters.to_string(),
        ],
    )
    .await
    .unwrap();
    execute(
        app,
        &[
            "model",
            "param-set",
            provider,
            model,
            "temperature",
            "false",
        ],
    )
    .await
    .unwrap();
    let parameters = execute(app, &["model", "params", provider, model])
        .await
        .unwrap();
    assert_eq!(parameters[0]["isEnabled"], false);
    assert_eq!(parameters[0]["currentValue"], 0.7);
    std::fs::write(root.join("workspaces/demo/parameter.json"), "0.3").unwrap();
    execute(
        app,
        &[
            "model",
            "param-set",
            provider,
            model,
            "temperature",
            "true",
            "@/operitapp/workspaces/demo/parameter.json",
        ],
    )
    .await
    .unwrap();
    let parameters = execute(app, &["model", "params", provider, model])
        .await
        .unwrap();
    assert_eq!(parameters[0]["currentValue"], 0.3);
    assert_eq!(parameters[0]["isEnabled"], true);
    assert!(execute(
        app,
        &[
            "model",
            "param-set",
            provider,
            model,
            "temperature",
            "false",
            "invalid-json"
        ]
    )
    .await
    .is_err());
    assert!(execute(
        app,
        &["model", "param-set", provider, model, "missing", "false"]
    )
    .await
    .is_err());
    assert_eq!(
        execute(app, &["model", "params", provider, model])
            .await
            .unwrap(),
        parameters
    );

    let mut runtime = original["localRuntime"].clone();
    runtime["llamaThreadCount"] = json!(7);
    std::fs::write(
        root.join("workspaces/demo/runtime.json"),
        runtime.to_string(),
    )
    .unwrap();
    execute(
        app,
        &[
            "model",
            "profile-set",
            provider,
            model,
            "local-runtime",
            "@/operitapp/workspaces/demo/runtime.json",
        ],
    )
    .await
    .unwrap();
    let profile = execute(app, &["model", "profile-show", provider, model])
        .await
        .unwrap();
    assert_eq!(profile["localRuntime"], runtime);
    assert_eq!(profile["summary"], original["summary"]);
    assert_eq!(
        profile["capabilitiesOverride"],
        original["capabilitiesOverride"]
    );
    let pricing = json!({"billingMode":"TOKEN", "inputPricePerMillion":1, "cachedInputPricePerMillion":null,
        "cacheWritePricePerMillion":null, "outputPricePerMillion":2, "pricePerRequest":0, "currency":"USD"});
    execute(
        app,
        &[
            "model",
            "profile-set",
            provider,
            model,
            "pricing",
            &pricing.to_string(),
        ],
    )
    .await
    .unwrap();
    assert_eq!(
        execute(app, &["model", "show", provider, model])
            .await
            .unwrap()["pricing"]["inputPricePerMillion"],
        1.0
    );
    let prices = execute(app, &["usage", "models"]).await.unwrap();
    let configured = prices
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| {
            entry["source"] == "CONFIGURED_MODEL"
                && entry["configId"] == provider
                && entry["model"] == model
        })
        .unwrap();
    assert_eq!(configured["pricingConfigured"], true);
    assert_eq!(configured["inputPricePerMillion"], 1.0);
    assert_eq!(configured["outputPricePerMillion"], 2.0);
    assert_eq!(configured["currency"], "USD");
    let mut updated_pricing = pricing.clone();
    updated_pricing["inputPricePerMillion"] = json!(7.0);
    execute(
        app,
        &[
            "model",
            "profile-set",
            provider,
            model,
            "pricing",
            &updated_pricing.to_string(),
        ],
    )
    .await
    .unwrap();
    let prices = execute(app, &["usage", "models"]).await.unwrap();
    let configured = prices
        .as_array()
        .unwrap()
        .iter()
        .find(|entry| {
            entry["source"] == "CONFIGURED_MODEL"
                && entry["configId"] == provider
                && entry["model"] == model
        })
        .unwrap();
    assert_eq!(configured["inputPricePerMillion"], 7.0);
    let resolved =
        operit_runtime::data::preferences::ModelConfigManager::ModelConfigManager::withStorage(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost())
            .getResolvedModelConfig(provider, model)
            .unwrap();
    let rate = resolved.pricing.as_ref().unwrap();
    let cost = operit_model::ProviderQuota::calculate_model_cost(rate, 1_000_000, 0, 0, 1_000_000);
    operit_store::repository::UsageStatisticsStore::UsageStatisticsStore::new(operit_store::RuntimeStorageHost::defaultRuntimeStorageHost(), operit_store::RuntimeStorageHost::defaultRuntimeSqliteHost())
        .recordProviderModelRequestDetailed(
            serde_json::from_value(json!({
                "providerModel": resolved.providerModelLabel(), "providerId": provider,
                "functionType": "CHAT", "source": "CHAT_RESPONSE", "chatId": "cli-pricing-regression",
                "inputTokens": 1_000_000, "outputTokens": 1_000_000,
                "reportedUsage": {
                    "uncachedInputTokens": 1_000_000, "cachedInputTokens": 0,
                    "totalInputTokens": 1_000_000, "outputTokens": 1_000_000,
                    "reasoningIncludedInOutput": true,
                },
                "estimatedCost": cost, "currency": operit_model::ProviderQuota::pricing_currency_code(&rate.currency),
            }))
            .unwrap(),
        )
        .unwrap();
    let summary = execute(
        app,
        &["usage", "summary", "--chat", "cli-pricing-regression"],
    )
    .await
    .unwrap();
    assert_eq!(summary["requestCosts"]["requests"], 1);
    assert_eq!(summary["requestCosts"]["pricedRequests"], 1);
    assert_eq!(summary["requestCosts"]["totalsByCurrency"]["USD"], 9.0);
    assert_eq!(summary["totalInputTokens"], 1_000_000);
    let global = execute(app, &["usage", "summary"]).await.unwrap();
    assert_eq!(global["requestCosts"]["totalsByCurrency"]["USD"], 9.0);
    execute(
        app,
        &["model", "profile-set", provider, model, "pricing", "null"],
    )
    .await
    .unwrap();
    assert!(execute(app, &["model", "profile-show", provider, model])
        .await
        .unwrap()["pricingOverride"]
        .is_null());
    assert_eq!(
        execute(
            app,
            &["usage", "summary", "--chat", "cli-pricing-regression"]
        )
        .await
        .unwrap()["requestCosts"],
        summary["requestCosts"]
    );

    for (field, value) in [
        ("name", "CLI renamed"),
        ("request-limit", "12"),
        ("max-concurrent", "3"),
        ("multiple-api-keys", "true"),
        ("custom-headers", r#"{"X-Source":"cli"}"#),
    ] {
        execute(app, &["model", "provider-set", provider, field, value])
            .await
            .unwrap();
    }
    let saved = execute(app, &["model", "provider-show", provider])
        .await
        .unwrap();
    assert_eq!(saved["requestLimitPerMinute"], 12);
    assert_eq!(saved["maxConcurrentRequests"], 3);
    assert_eq!(saved["useMultipleApiKeys"], true);
    assert_eq!(saved["name"], "CLI renamed");
    assert_eq!(saved["apiKeyLength"], "preserved-secret".len());
    assert!(!saved.to_string().contains("preserved-secret"));
    assert_eq!(
        saved["models"][0],
        execute(app, &["model", "profile-show", provider, model])
            .await
            .unwrap()
    );
    for (field, value) in [
        ("request-limit", "-1"),
        ("max-concurrent", "no"),
        ("multiple-api-keys", "no"),
        ("custom-headers", r#"{"bad":123}"#),
        ("models", "[]"),
    ] {
        assert!(
            execute(app, &["model", "provider-set", provider, field, value])
                .await
                .is_err()
        );
    }
    assert_eq!(
        execute(app, &["model", "provider-show", provider])
            .await
            .unwrap(),
        saved
    );
    assert!(capabilities["capabilities"].is_object());
    exercise_model_query_targets(app, provider, model).await;
}

/// Checks global selection changes, explicit targets, argument validation and missing bound models.
async fn exercise_model_query_targets(app: &mut OperitApplication, provider: &str, model: &str) {
    let other = "cli-query-other-model";
    execute(app, &["model", "provider-model-create", provider, other])
        .await
        .unwrap();
    execute(
        app,
        &["model", "profile-set", provider, other, "parameters", "[]"],
    )
    .await
    .unwrap();
    execute(
        app,
        &[
            "model", "profile-set", provider, other, "context",
            r#"{"maxContextTokens":12345}"#,
        ],
    )
    .await
    .unwrap();
    execute(
        app,
        &["model", "summary-set", provider, other, "false", "60"],
    )
    .await
    .unwrap();
    let queries = ["show", "params", "context-show", "summary-show"];
    for selected in [model, other] {
        execute(app, &["model", "use", provider, selected])
            .await
            .unwrap();
        for query in queries {
            let expected = execute(app, &["model", query, provider, selected])
                .await
                .unwrap();
            assert_eq!(
                execute(app, &["model", query]).await.unwrap(),
                expected,
                "model {query} must follow the current global selection"
            );
            let explicit = execute(app, &["model", query, provider, model])
                .await
                .unwrap();
            if selected == other {
                assert_ne!(expected, explicit, "query fixtures must distinguish models");
            }
            let implicitArgs = ["model".to_string(), query.to_string()];
            let explicitArgs = [
                "model".to_string(), query.to_string(),
                provider.to_string(), selected.to_string(),
            ];
            assert_eq!(
                crate::run_core_command(app, &implicitArgs).await.unwrap().stdout,
                crate::run_core_command(app, &explicitArgs).await.unwrap().stdout,
                "plain text and JSON commands must resolve the same model"
            );
            for invalid in [
                vec!["model", query, provider],
                vec!["model", query, provider, selected, "extra"],
            ] {
                assert_eq!(
                    execute(app, &invalid).await.unwrap_err(),
                    format!("usage: operit2 model {query} [<provider-id> <model-id>]")
                );
            }
            assert_eq!(
                execute(app, &["model", query, provider, "missing-model"])
                    .await
                    .unwrap_err(),
                format!("model not found: {provider}:missing-model")
            );
        }
    }
    execute(app, &["model", "delete", provider, other])
        .await
        .unwrap();
    for query in queries {
        assert_eq!(
            execute(app, &["model", query]).await.unwrap_err(),
            format!("model not found: {provider}:{other}")
        );
        assert!(execute(app, &["model", query, provider, model]).await.is_ok());
    }
    assert_eq!(
        execute(app, &["model", "function-show", "CHAT"])
            .await
            .unwrap()["modelId"],
        other
    );
}

/// Invokes the shared command router and requires an explicit machine-readable result.
async fn execute(app: &mut OperitApplication, args: &[&str]) -> Result<Value, String> {
    let args = std::iter::once("--json")
        .chain(args.iter().copied())
        .map(str::to_string)
        .collect::<Vec<_>>();
    let output = crate::run_core_command(app, &args).await?;
    serde_json::from_str(&output.stdout).map_err(|error| error.to_string())
}
