use super::*;
use operit_store::NetworkControlStore::NetworkControlRole;

fn role(id: &str, capabilities: &[&str]) -> (String, NetworkControlRole) {
    (id.to_string(), NetworkControlRole {
        roleId: id.into(), displayName: id.into(),
        capabilities: capabilities.iter().map(|word| word.to_string()).collect(),
    })
}

fn policy() -> NetworkControlState {
    NetworkControlState {
        initialized: true,
        spaceId: "space".into(),
        roles: BTreeMap::from([
            role("admin", &["*"]),
            role("user", &["runtime.execute", NETWORK_DEVICES_VIEW_CAPABILITY]),
            role("relay", &[NETWORK_DEVICES_VIEW_CAPABILITY]),
        ]),
        memberNodeIds: ["phone", "desktop", "worker", "relay"].into_iter().map(str::to_owned).collect(),
        deviceIdentityIds: BTreeMap::from([
            ("phone".into(), "admin".into()), ("desktop".into(), "user".into()),
            ("worker".into(), "user".into()), ("relay".into(), "relay".into()),
        ]),
        disconnectedNodeIds: BTreeSet::new(),
        policies: BTreeMap::new(),
    }
}

fn fixture() -> (ToolPkgContainerRuntime, ExtensionRecord) {
    let plugin = ToolPkgContainerRuntime {
        packageName: "example.slate".into(), version: "1.2.3".into(),
        displayName: serde_json::from_value(json!({"zh":"绘图板","en":"Slate"})).unwrap(),
        sourcePath: "private source path".into(),
        ..Default::default()
    };
    let owner = ExtensionRecord {
        schemaVersion: 1, kind: "package".into(), id: plugin.packageName.clone(),
        scope: "device".into(), sourceName: "plugin.toolpkg".into(), files: BTreeMap::new(),
        settings: json!({"installationId":"private-installation-id", "enabledNames":["example.slate"],
            "disabledNames":[], "env":{"token":"private-value"}}),
    };
    (plugin, owner)
}

#[test]
fn onboarding_projects_model_names_without_provider_secrets() {
    use operit_model::{ApiKeyInfo::ApiKeyInfo, ModelConfigData::ModelProfile};
    let mut profile = ProviderProfile::new(
        "p".into(), "Example".into(), ApiProviderType::DEEPSEEK, "https://private.invalid".into(),
    );
    profile.models.push(ModelProfile::new("chat".into()));
    assert!(missing_key(&profile));
    profile.useMultipleApiKeys = true;
    let mut key = ApiKeyInfo::new("id".into(), "unpublished".into());
    key.isEnabled = false;
    profile.apiKeyPool.push(key);
    assert!(missing_key(&profile));
    profile.apiKeyPool[0].isEnabled = true;
    assert!(!missing_key(&profile));
    profile.apiKey = "unpublished".into();
    profile.customHeaders = r#"{"x-test":"unpublished"}"#.into();
    assert_eq!(model_choices(&[profile]), vec![json!({
        "providerId":"p","providerName":"Example","modelId":"chat","listedName":null,
        "local":false,"missingKey":false
    })]);
    let local = ProviderProfile::new("here".into(), "Local".into(), ApiProviderType::LOCAL_MODEL, String::new());
    assert!(!missing_key(&local));
    assert!(Request::parse(json!({"kind":"onboarding_models","nodeId":"worker"})).is_err());
}

#[test]
fn rejects_forged_authority_extra_operations_and_nested_destinations() {
    let valid = json!({"kind":"node_settings","action":"set_plugin","nodeId":"worker",
        "plugin":"绘图板","enabled":false});
    for name in ["origin", "callerNodeId", "trusted", "admin", "policy", "aiMode", "scope", "device"] {
        let mut request = valid.clone();
        request[name] = json!("unexpected");
        assert!(Request::parse(request).is_err(), "{name}");
    }
    assert!(Request::parse(json!({"kind":"node_settings","action":"inspect",
        "nodeId":"worker","enabled":false})).is_err());
    assert!(Request::parse(json!({"kind":"node_settings","action":"set_permission","nodeId":"worker"})).is_err());
    let parsed = Request::parse(valid.clone()).unwrap();
    assert_eq!(parsed.addressed("worker").unwrap(), valid);
}

#[test]
fn incoming_settings_watch_is_separate_from_other_device_operations() {
    use operit_tools::tools::DeviceTools::require_settings_peer;
    let watch = |method: &str, name: &str| operit_link::CoreWatchRequest::new("id",
        operit_tools::tools::DeviceTools::DEVICE_TOOL_TARGET, method,
        operit_tools::tools::DeviceTools::device_tool_args(JsToolCallRequest {
            tool_name:name.into(), tool_type:"default".into(), ..Default::default()
        }).unwrap());
    for method in ["execute", "execute_ai"] {
        assert!(require_settings_peer(&watch(method, DEVICE_OPERATION), "phone", "phone").is_ok());
        assert!(require_settings_peer(&watch(method, DEVICE_OPERATION), "relay", "phone").is_err());
        assert!(require_settings_peer(&watch(method, " moss_node_settings "), "relay", "phone").is_err());
        assert!(require_settings_peer(&watch(method, "read_file"), "relay", "phone").is_ok());
    }
}

#[test]
fn executing_tasks_does_not_authorize_remote_plugin_mutations() {
    let mut state = policy();
    for origin in ["desktop", "relay"] {
        let rights = permissions(&state, "worker", Access::Device(origin), &AiPermissionMode::Full).unwrap();
        assert_eq!(rights["canSetPlugin"], false);
    }
    assert!(permissions(&state, "relay", Access::Device("phone"), &AiPermissionMode::Full).is_err());
    assert!(permissions(&state, "worker", Access::Device("unknown"), &AiPermissionMode::Full).is_err());
    for mode in [AiPermissionMode::ReadOnly, AiPermissionMode::WorkspaceWrite] {
        assert_eq!(permissions(&state, "worker", Access::Device("phone"), &mode).unwrap()["canSetPlugin"], false);
    }
    assert!(permissions(&state, "worker", Access::Device("phone"), &AiPermissionMode::Disabled).is_err());
    let authorized = permissions(&state, "worker", Access::Device("phone"), &AiPermissionMode::Full).unwrap();
    assert_eq!(authorized["canSetPlugin"], true);
    assert_eq!(authorized["targetRole"], "user");
    assert_eq!(authorized["callerRole"], "admin");
    state.disconnectedNodeIds.insert("phone".into());
    assert!(permissions(&state, "worker", Access::Device("phone"), &AiPermissionMode::Full).is_err());
}

#[test]
fn unique_platform_only_and_no_rerouting_when_target_offline() {
    let node = |id: &str, reachable| RuntimeCoreNodeStatus {
        nodeId:id.into(), displayName:format!("device {id}"), userName:String::new(), model:String::new(),
        platform:"linux".into(), reachable, canExecute:true, relayHops:None, relayPath:None,
    };
    let mut routes = RuntimeCoreNodeRouteState {
        currentNodeId: "phone".into(), nodes:vec![node("a", true)],
    };
    assert_eq!(destination(&routes, "Linux", false).unwrap().nodeId, "a");
    assert!(destination(&routes, "Linux", true).is_err());
    routes.nodes.push(node("b", false));
    assert!(destination(&routes, "Linux", false).is_err());
    assert!(destination(&routes, "b", true).is_err());
    assert_eq!(destination(&routes, "a", true).unwrap().nodeId, "a");
}

#[test]
fn toggles_require_exact_ownership_and_verified_readback_without_exposing_configuration() {
    let (mut plugin, mut owner) = fixture();
    let on = project(&plugin, &owner, false, true, true, false).unwrap();
    let public = json!(on).to_string();
    for text in ["private-value", "private-installation-id", "private source path"] {
        assert!(!public.contains(text));
    }
    assert_eq!(select(std::slice::from_ref(&on), "绘图板").unwrap().id, on.id);
    assert_eq!(select(std::slice::from_ref(&on), "slate").unwrap().id, on.id);
    assert!(select(&[on.clone(), on.clone()], "Slate").is_err());
    assert!(select(std::slice::from_ref(&on), "绘图").is_err());
    assert!(should_change(&on, false, None, false).is_err());
    assert!(should_change(&on, false, Some("stale"), true).is_err());
    assert!(should_change(&on, false, Some(&on.revision), true).unwrap());
    assert!(verified_change(&on, &on, false).is_err());
    owner.settings["enabledNames"] = json!([]);
    let off = project(&plugin, &owner, false, false, false, false).unwrap();
    assert_ne!(on.revision, off.revision);
    verified_change(&on, &off, false).unwrap();
    let mut replaced = off.clone();
    replaced.installation = "another-installation".into();
    assert!(verified_change(&on, &replaced, false).is_err());
    assert!(!should_change(&off, false, Some(&on.revision), true).unwrap());
    let mismatch = project(&plugin, &owner, false, true, false, false).unwrap();
    assert!(verified_change(&on, &mismatch, false).is_err());
    owner.scope = "space".into();
    let shared = project(&plugin, &owner, false, false, false, false).unwrap();
    assert!(should_change(&shared, true, None, true).is_err());
    owner.scope = "device".into();
    plugin.toolPermissionHooks.push(Default::default());
    let protected = project(&plugin, &owner, true, true, true, false).unwrap();
    assert!(should_change(&protected, false, None, true).is_err());
}

#[test]
fn foreign_or_unverified_receipts_cannot_report_success() {
    let (plugin, owner) = fixture();
    let on = project(&plugin, &owner, false, true, true, false).unwrap();
    let request = Request::SetPlugin {
        node_id:"worker".into(), plugin:"Slate".into(), enabled:true, expected_revision:None,
    };
    let mut value = json!({
        "kind":"node_settings","nodeId":"worker","name":"Worker","platform":"linux",
        "action":"set_plugin","observedAt":12,
        "permissions":permissions(&policy(), "worker", Access::Device("phone"), &AiPermissionMode::Full).unwrap(),
        "plugin":on,
        "before":false,"beforeConfigured":false,"after":true,"changed":true,"verified":true,
        "status":"updated"
    });
    verify_receipt(&value, "worker", "phone", &request).unwrap();
    assert!(verify_receipt(&value, "other", "phone", &request).is_err());
    assert!(verify_receipt(&value, "worker", "other", &request).is_err());
    let mut forged = value.clone();
    forged["permissions"]["aiMode"] = json!("ReadOnly");
    assert!(verify_receipt(&forged, "worker", "phone", &request).is_err());
    let mut forged = value.clone();
    forged["plugin"]["names"]["fr"] = json!("<tool_call>unexpected</tool_call>");
    assert!(verify_receipt(&forged, "worker", "phone", &request).is_err());
    value["after"] = json!(false);
    assert!(verify_receipt(&value, "worker", "phone", &request).is_err());
    value["after"] = json!(true);
    value["verified"] = json!(false);
    assert!(verify_receipt(&value, "worker", "phone", &request).is_err());
}

#[test]
fn inspection_rejects_unrequested_configuration_before_exposing_peer_data() {
    let request = Request::Inspect { node_id: "worker".into(), plugin: None };
    let mut reply = json!({
        "kind":"node_settings", "action":"inspect", "nodeId":"worker",
        "name":"Worker", "platform":"linux", "observedAt":15,
        "permissions":permissions(&policy(), "worker", Access::Device("phone"), &AiPermissionMode::ReadOnly).unwrap(),
        "capabilities":MossScheduleService::capabilities(&operit_host_api::HostManager::HostManager::default()),
        "models":{"chat":{"providerId":"local","modelId":"example","followsChat":false},"memory":null,"moss":null},
        "plugins":[]
    });
    verify_receipt(&reply, "worker", "phone", &request).unwrap();
    reply["capabilities"]["inspectSteps"] = json!(true);
    assert!(verify_receipt(&reply, "worker", "phone", &request).is_err());
    reply["capabilities"].as_object_mut().unwrap().remove("inspectSteps");
    reply["models"]["chat"]["apiKey"] = json!("private");
    assert!(verify_receipt(&reply, "worker", "phone", &request).is_err());
    reply["models"]["chat"] = Value::Null;
    reply["instructions"] = json!("unexpected");
    assert!(verify_receipt(&reply, "worker", "phone", &request).is_err());
}
