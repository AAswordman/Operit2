//! Node-owned ToolPkg controls. The panel is a local entry point. Remote
//! operations use the existing authenticated, cancellable device tool path.
use super::{ChatModelBindingService::ChatModelBindingService, MossScheduleService};
use crate::data::preferences::FunctionalConfigManager::{FunctionModelBinding, FunctionalConfigManager};
use crate::data::preferences::ModelConfigManager::ModelConfigManager;
use operit_model::{ApiKeyInfo::candidate_keys, ModelConfigData::{ApiProviderType, ProviderProfile}};
use operit_host_api::{RuntimeStorageHost, TimeUtils::currentTimeMillis};
use operit_plugin_sdk::javascript::{
    JsDeviceToolAction, JsDeviceToolCall, JsToolCallRequest, JsToolCallResultData,
};
use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgContainerRuntime;
use operit_store::{
    CoreNodeIdentityStore::CoreNodeIdentityStore,
    ExtensionStore::{ExtensionRecord, ExtensionStore},
    NetworkControlStore::{NetworkControlState, NetworkControlStore, NETWORK_DEVICES_VIEW_CAPABILITY},
    repository::ChatHistoryManager::MOSS_CHAT_ID,
};
use operit_tools::{
    runtime_support::{CoreNodeReferenceMatch, RuntimeCoreNodeRouteState, RuntimeCoreNodeStatus},
    tools::{
        AIToolHandler::AIToolHandler, ToolPermissionSystem::AiPermissionMode,
        DeviceTools::MOSS_NODE_SETTINGS_OPERATION as DEVICE_OPERATION,
        packTool::RuntimePackageManager::RuntimePackageManager,
    },
    ToolExecutionManager::{ToolEffect, ToolExecutionManager},
};
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::{collections::{BTreeMap, BTreeSet}, sync::Arc};

type Storage = Arc<dyn RuntimeStorageHost>;
type Registry = Arc<arc_swap::ArcSwap<RuntimePackageManager>>;
const MAX_COMMAND: usize = 2048;

fn safe_label(text: &str) -> bool {
    text.len() <= 256 && !text.chars().any(char::is_control)
        && !super::MossMemoryService::prompt_directive(text)
}

#[cfg(test)]
#[path = "MossNodeSettingsTests.rs"]
mod tests;

#[path = "MossCodexHistory.rs"]
mod codex;

#[derive(Debug, Clone, Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", rename_all_fields = "camelCase", deny_unknown_fields)]
enum Request {
    Inspect {
        node_id: String,
        #[serde(skip_serializing_if = "Option::is_none")]
        plugin: Option<String>,
    },
    SetPlugin {
        node_id: String,
        plugin: String,
        enabled: bool,
        #[serde(skip_serializing_if = "Option::is_none")]
        expected_revision: Option<String>,
    },
}

impl Request {
    fn parse(mut value: Value) -> Result<Self, String> {
        if value.to_string().len() > MAX_COMMAND
            || value.as_object_mut().and_then(|o| o.remove("kind")) != Some(json!("node_settings"))
        {
            return Err("Invalid node settings command.".into());
        }
        let request: Self = serde_json::from_value(value)
            .map_err(|_| "Expected inspect or set_plugin with a single nodeId and no policy fields.")?;
        let valid = |s: &str| !s.is_empty() && s.trim() == s && safe_label(s);
        if !valid(request.node()) || request.plugin().is_some_and(|s| !valid(s)) {
            return Err("Specify a single device and an exact plugin ID or display name.".into());
        }
        if let Self::SetPlugin { expected_revision: Some(revision), .. } = &request {
            if revision.len() != 64 || !revision.bytes().all(|byte| byte.is_ascii_hexdigit()) {
                return Err("Invalid plugin revision. Refresh this device.".into());
            }
        }
        Ok(request)
    }

    fn node(&self) -> &str {
        match self { Self::Inspect { node_id, .. } | Self::SetPlugin { node_id, .. } => node_id }
    }

    fn plugin(&self) -> Option<&str> {
        match self {
            Self::Inspect { plugin, .. } => plugin.as_deref(),
            Self::SetPlugin { plugin, .. } => Some(plugin),
        }
    }

    fn writes(&self) -> bool { matches!(self, Self::SetPlugin { .. }) }

    fn addressed(&self, id: &str) -> Result<Value, String> {
        let mut wire = serde_json::to_value(self).map_err(|e| e.to_string())?;
        wire["kind"] = json!("node_settings");
        wire["nodeId"] = json!(id);
        Ok(wire)
    }
}

fn destination<'a>(
    routes: &'a RuntimeCoreNodeRouteState, reference: &str, exact: bool,
) -> Result<&'a RuntimeCoreNodeStatus, String> {
    // Do not silently choose a different device if one of two matches is offline.
    let matches = if exact {
        routes.nodes.iter().filter(|node| node.nodeId == reference).collect::<Vec<_>>()
    } else {
        let mut nodes = match routes.resolveNodeReference(reference) {
            CoreNodeReferenceMatch::Resolved(node) => vec![node],
            CoreNodeReferenceMatch::Ambiguous(nodes) => nodes,
            CoreNodeReferenceMatch::Unknown => vec![],
        };
        if !nodes.iter().any(|node| node.nodeId == reference) {
            for node in &routes.nodes {
                if node.platform.eq_ignore_ascii_case(reference)
                    && !nodes.iter().any(|other| other.nodeId == node.nodeId)
                {
                    nodes.push(node);
                }
            }
        }
        nodes
    };
    match matches.as_slice() {
        [] => Err("Unknown device. Choose a member of this Space.".into()),
        [node] if !node.reachable => Err(format!("Device {} is offline. No settings were sent.", node.nodeId)),
        [node] if !node.canExecute => Err(format!("Device {} lacks runtime.execute.", node.nodeId)),
        [node] => Ok(*node),
        _ => Err("Several devices match. Specify the full node ID.".into()),
    }
}

/// Only a native call site can construct this distinction. In particular the
/// wire format has no user, UI, trusted, role, permission or origin field.
#[derive(Clone, Copy)]
enum Access<'a> {
    Panel,
    Device(&'a str),
}

fn permissions(
    state: &NetworkControlState, target: &str, access: Access<'_>, mode: &AiPermissionMode,
) -> Result<Value, String> {
    let caller = match access { Access::Panel => target, Access::Device(origin) => origin };
    for id in [caller, target] {
        if !state.memberNodeIds.contains(id) || state.disconnectedNodeIds.contains(id) {
            return Err("Device is not an active member of this Space.".into());
        }
    }
    if !state.nodeHasCapability(target, "runtime.execute", None)? {
        return Err("The target does not have runtime.execute permission.".into());
    }
    let remote = caller != target;
    let view = state.nodeHasCapability(caller, NETWORK_DEVICES_VIEW_CAPABILITY, Some(target))?;
    let admin = state.nodeHasCapability(caller, "*", Some(target))?;
    if remote && !view { return Err("The caller cannot view devices in this Space.".into()); }
    if matches!(access, Access::Device(_)) && !mode.allowsEffect(ToolEffect::READ) {
        return Err("AI tool access is disabled on this device.".into());
    }
    let write = match access {
        Access::Panel => true,
        Access::Device(_) => *mode == AiPermissionMode::Full && (!remote || admin),
    };
    Ok(json!({
        "callerNodeId":caller, "remote":remote, "canSetPlugin":write,
        "callerRole":state.deviceIdentityIds.get(caller), "targetRole":state.deviceIdentityIds.get(target),
        "aiMode":mode.name(), "runtimeExecute":true,
        "canViewDevices":state.nodeHasCapability(target, NETWORK_DEVICES_VIEW_CAPABILITY, None)?,
        "storageProvide":state.nodeHasCapability(target, "storage.provide", None)?,
        "networkRelay":state.nodeHasCapability(target, "network.relay", None)?,
    }))
}

fn storage(handler: &AIToolHandler) -> Result<Storage, String> {
    handler.getContext().runtimeStorageHost.ok_or_else(|| "Node settings storage is unavailable.".into())
}

fn authorize(handler: &AIToolHandler, target: &str, access: Access<'_>) -> Result<Value, String> {
    let host = storage(handler)?;
    if CoreNodeIdentityStore::new(host.clone()).identity()?.nodeId != target {
        return Err("Settings reached a different device. Refresh the device list.".into());
    }
    let mode = handler.getToolPermissionSystem().getAiPermissionMode().map_err(|e| e.to_string())?;
    NetworkControlStore::new(host)?.withCurrentState(|state| permissions(state, target, access, &mode))?
}

/// Local-only panel dispatcher. The owner provides its own identity and the
/// requested device is independently pinned in the command.
pub(super) async fn handle(
    handler: &AIToolHandler, local: &str, command: Value,
) -> Result<Value, String> {
    if operit_link::coreForceLocal() || ToolExecutionManager::currentToolInvocationContext().is_some() {
        return Err("Open device settings from the local Moss panel.".into());
    }
    if command["kind"] == "extensions" {
        return super::MossExtensions::panel(handler, local, command).await;
    }
    if command["kind"] == "codex_history" {
        super::MossExtensions::modules(storage(handler)?.as_ref())?.check_codex()?;
        return codex::panel(handler, local, command).await;
    }
    if command["kind"] == "delivery_preview" {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Preview { kind: String, node_id: String, timestamp: i64, artifact_id: String, version: String }
        let request: Preview = serde_json::from_value(command).map_err(|e| e.to_string())?;
        if request.kind != "delivery_preview" || request.node_id != local || request.timestamp <= 0 {
            return Err("Reopen results on the current device.".into());
        }
        // The client supplies an occurrence, never an arbitrary filesystem path.
        let history = handler.runtimeSupport().chatHistoryManager()?;
        let page = history.mossArtifactPage(request.timestamp.checked_add(1), 1).map_err(|e| e.to_string())?;
        let item = page.iter().find(|(at, _)| *at == request.timestamp)
            .and_then(|(_, items)| items.as_array())
            .and_then(|items| items.iter().find(|it| it["artifactId"] == request.artifact_id
                && it["version"] == request.version))
            .ok_or("This delivery has changed.")?;
        return super::MossArtifacts::cover(handler.getContext(), local, item).await;
    }
    if command["kind"] == "deliveries" {
        #[derive(Deserialize)]
        #[serde(deny_unknown_fields, rename_all = "camelCase")]
        struct Page { kind: String, node_id: String, before: Option<i64> }
        let page: Page = serde_json::from_value(command).map_err(|e| e.to_string())?;
        if page.kind != "deliveries" || page.node_id != local
            || CoreNodeIdentityStore::new(storage(handler)?).identity()?.nodeId != local {
            return Err("Reopen results on the current device.".into());
        }
        let history = handler.runtimeSupport().chatHistoryManager()?;
        let mut rows = history.mossArtifactPage(page.before, 17).map_err(|e| e.to_string())?;
        let more = rows.len() > 16;
        rows.truncate(16);
        let deliveries = rows.into_iter().map(|(at, items)| json!({
            "timestamp": at, "items": items,
        })).collect::<Vec<_>>();
        return Ok(json!({"nodeId": local, "deliveries": deliveries, "more": more}));
    }
    if command == json!({"kind":"onboarding_models","nodeId":local}) {
        let host = storage(handler)?;
        if CoreNodeIdentityStore::new(host.clone()).identity()?.nodeId != local {
            return Err("Reopen MOSS on the current device.".into());
        }
        return onboarding_models(handler, host, local);
    }
    if command["kind"] == "deployment" {
        let host = storage(handler)?;
        let routes = handler.runtimeSupport().coreNodeRouteState()?;
        if CoreNodeIdentityStore::new(host.clone()).identity()?.nodeId != local {
            return Err("Reopen MOSS on the current device.".into());
        }
        return super::MossDeployment::panel(host.as_ref(), local, &routes, command);
    }
    let request = Request::parse(command)?;
    if matches!(request, Request::SetPlugin { expected_revision: None, .. }) {
        return Err("Refresh the plugin before changing it.".into());
    }
    let routes = handler.runtimeSupport().coreNodeRouteState()?;
    if routes.currentNodeId != local || CoreNodeIdentityStore::new(storage(handler)?).identity()?.nodeId != local {
        return Err("The settings panel must run on the local node.".into());
    }
    let node = destination(&routes, request.node(), true)?;
    if node.nodeId == local {
        execute(handler, node, Access::Panel, request).await
    } else {
        dispatch(handler, &routes, node, request).await
    }
}

/// Foreground model entry. The tool executor also checks ToolEffect, chat
/// ownership and the foreground policy. No scheduling or CLI invocation.
pub(super) async fn tool(handler: &AIToolHandler, command: Value) -> Result<Value, String> {
    if !ToolExecutionManager::currentToolInvocationContext().is_some_and(|ctx| {
        ctx.isAiCall() && ctx.turnSnapshot().and_then(|turn| turn.callerChatId.as_deref()) == Some(MOSS_CHAT_ID)
    }) {
        return Err("Node settings require an authorized foreground tool invocation.".into());
    }
    let request = Request::parse(command)?;
    let routes = handler.runtimeSupport().moss_routes()?;
    let node = destination(&routes, request.node(), false)?;
    let mode = handler.getToolPermissionSystem().getAiPermissionMode().map_err(|e| e.to_string())?;
    if !mode.allowsEffect(ToolEffect::READ) || (request.writes() && mode != AiPermissionMode::Full) {
        return Err("The initiating device's AI permissions do not allow this settings operation.".into());
    }
    dispatch(handler, &routes, node, request).await
}

async fn dispatch(
    handler: &AIToolHandler, routes: &RuntimeCoreNodeRouteState, node: &RuntimeCoreNodeStatus,
    request: Request,
) -> Result<Value, String> {
    let local = &routes.currentNodeId;
    let target = &node.nodeId;
    let host = storage(handler)?;
    if CoreNodeIdentityStore::new(host.clone()).identity()?.nodeId != *local {
        return Err("The current device changed. Refresh settings.".into());
    }
    if target != local {
        if node.relayHops.is_some() {
            return Err("Device settings require a directly authenticated connection to the target.".into());
        }
        let policy = NetworkControlStore::new(host)?;
        if !policy.nodeHasCapability(local, NETWORK_DEVICES_VIEW_CAPABILITY, Some(target))?
            || (request.writes() && !policy.nodeHasCapability(local, "*", Some(target))?)
        {
            return Err("The initiating device lacks permission to manage this remote plugin.".into());
        }
    }
    let value = send_command(handler, target, request.addressed(target)?).await?;
    verify_receipt(&value, target, local, &request)?;
    Ok(value)
}

pub(super) async fn send_command(handler: &AIToolHandler, target: &str, command: Value) -> Result<Value, String> {
    let timeout_ms = if command["kind"] == "codex_history" { 60_000 } else { 30_000 };
    let reply = handler.runtimeSupport().executeDeviceTool(JsToolCallRequest {
        tool_type: "default".into(), tool_name: DEVICE_OPERATION.into(),
        parameters: BTreeMap::from([("command".into(), command)]),
        device: Some(JsDeviceToolCall {
            node_id: target.to_owned(), invocation_id: uuid::Uuid::new_v4().to_string(),
            action: JsDeviceToolAction::Execute, timeout_ms,
        }),
    }).await;
    if !reply.success {
        let reason = reply.error.as_deref().filter(|text| safe_label(text))
            .ok_or("Unverified device settings error. Refresh the target device.")?;
        return Err(format!("Device {target}: {}. Check the current setting before retrying.",
            reason));
    }
    let JsToolCallResultData::Value(value) = reply.data else {
        return Err("Invalid node settings response.".into());
    };
    Ok(value)
}

/// Destination only. The origin must come from DeviceToolService::open.
/// Never dispatch a nested device request from here.
pub(super) async fn receive(
    handler: &AIToolHandler, origin: &str, command: Value,
) -> Result<Value, String> {
    if command["kind"] == "extension_query" {
        return super::MossExtensions::receive(handler, origin, command).await;
    }
    if command["kind"] == "codex_history" {
        super::MossExtensions::modules(storage(handler)?.as_ref())?.check_codex()?;
        return codex::receive(handler, origin, command).await;
    }
    let request = Request::parse(command)?;
    let routes = handler.runtimeSupport().coreNodeRouteState()?;
    if request.node() != routes.currentNodeId {
        return Err("Nested device settings routes are forbidden.".into());
    }
    let node = destination(&routes, request.node(), true)?;
    execute(handler, node, Access::Device(origin), request).await
}

#[derive(Clone, Debug, Serialize, Deserialize)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Plugin {
    id: String,
    names: BTreeMap<String, String>,
    version: String,
    scope: String,
    configured: bool,
    enabled: bool,
    revision: String,
    #[serde(skip)]
    installation: String,
    blocked: Option<String>,
}

impl Plugin {
    fn matches(&self, reference: &str) -> bool {
        self.id == reference || self.names.values().any(|name| name.eq_ignore_ascii_case(reference))
    }

    fn satisfied(&self, enabled: bool) -> bool {
        self.configured == enabled && self.enabled == enabled
    }

    fn valid_receipt(&self) -> bool {
        !self.id.is_empty() && safe_label(&self.id) && safe_label(&self.version)
            && matches!(self.scope.as_str(), "device" | "space")
            && self.revision.len() == 64 && self.revision.bytes().all(|b| b.is_ascii_hexdigit())
            && self.names.iter().all(|(key, label)| safe_label(key) && safe_label(label))
            && self.blocked.as_deref().is_none_or(safe_label)
    }
}

fn select<'a>(plugins: &'a [Plugin], reference: &str) -> Result<&'a Plugin, String> {
    let mut candidates = plugins.iter().filter(|p| p.matches(reference));
    let plugin = candidates.next().ok_or("No installed ToolPkg matches this ID or display name on the target.")?;
    if candidates.next().is_some() {
        return Err("More than one installed plugin matches. Specify the exact ToolPkg ID.".into());
    }
    Ok(plugin)
}

/// These are the only catalog fields passed to the UI or model. Plugin code,
/// environment, configuration, hooks, registration errors and paths stay local.
fn project(
    plugin: &ToolPkgContainerRuntime, owner: &ExtensionRecord, default_enabled: bool,
    requested: bool, effective: bool, required: bool,
) -> Result<Plugin, String> {
    let id = &plugin.packageName;
    if owner.kind != "package" || owner.id != *id || !matches!(owner.scope.as_str(), "device" | "space") {
        return Err("The installed plugin owner changed. Refresh this device.".into());
    }
    let includes = |key: &str| -> Result<bool, String> {
        let names = owner.settings[key].as_array().ok_or("Invalid package activation state.")?;
        Ok(names.iter().any(|name| name.as_str() == Some(id.as_str())))
    };
    let configured = includes("enabledNames")? || (default_enabled && !includes("disabledNames")?);
    let installation = owner.settings["installationId"].as_str()
        .filter(|value| !value.is_empty()).ok_or("Missing plugin installation identity.")?;
    let blocked = if owner.scope != "device" {
        Some("space_owned")
    } else if configured != requested {
        Some("registry_changing")
    } else if !plugin.toolPermissionHooks.is_empty() {
        Some("permission_hook")
    } else if configured && required {
        Some("required_by_active_plugin")
    } else if !configured && !plugin.suspends.is_empty() {
        Some("would_suspend_plugins")
    } else if !configured && !plugin.dependencyIssues.is_empty() {
        Some("unavailable_dependencies")
    } else {
        None
    };
    let fields = json!([id, owner.scope, installation, plugin.version, configured, requested, effective, blocked]);
    let revision = format!("{:x}", Sha256::digest(fields.to_string().as_bytes()));
    Ok(Plugin {
        id: id.clone(),
        names: plugin.displayName.values.iter()
            .filter(|(language, name)| language.len() <= 32 && safe_label(language)
                && !name.is_empty() && safe_label(name))
            .map(|(language, name)| (language.clone(), name.clone())).collect(),
        version: plugin.version.clone(), scope: owner.scope.clone(),
        configured, enabled: effective, revision, installation: installation.into(),
        blocked: blocked.map(str::to_owned),
    })
}

fn catalog(manager: &RuntimePackageManager) -> Result<Vec<Plugin>, String> {
    manager.packageRegistryReadiness().require_ready()
        .map_err(|_| "The target's plugin registry is not ready.")?;
    let owners = ExtensionStore::new(manager.storageHost()).activeRecords("package")
        .map_err(|_| "Cannot read plugin ownership on the target.")?
        .into_iter().map(|owner| (owner.id.clone(), owner)).collect::<BTreeMap<_, _>>();
    let enabled = manager.getEnabledToolPkgContainerRuntimes();
    let active = enabled.iter().map(|p| p.packageName.as_str()).collect::<BTreeSet<_>>();
    let dependencies = enabled.iter().flat_map(|p| p.requires.iter().map(|item| item.id.trim()))
        .collect::<BTreeSet<_>>();
    let requested = manager.getEnabledPackageNames().into_iter().collect::<BTreeSet<_>>();
    let mut items = Vec::new();
    for plugin in manager.getToolPkgContainerRuntimes() {
        let id = &plugin.packageName;
        let owner = owners.get(id).ok_or("No installed owner for a registered ToolPkg. Refresh the catalog.")?;
        let package = manager.getPackageTools(id).ok_or("Plugin registration is incomplete.")?;
        items.push(project(
            &plugin, owner, package.is_built_in && package.enabled_by_default,
            requested.contains(id), active.contains(id.as_str()), dependencies.contains(id.as_str()),
        )?);
    }
    items.sort_by(|a, b| a.id.cmp(&b.id));
    Ok(items)
}

/// Local impact summary. Keep paths, entrypoints, arguments, stored settings,
/// and hook payloads out of the response. An installed package can expose
/// several distinct capabilities, each with a separate decision at use time.
pub(super) fn explain_package(handler: &AIToolHandler, id: &str, visual: &str) -> Result<Value, String> {
    if id.is_empty() || !safe_label(id) { return Err("请提供准确的 ToolPkg ID。".into()); }
    let registry = handler.getOrCreatePackageManager();
    let manager = registry.load();
    let plugins = catalog(&manager)?;
    let Some(info) = plugins.iter().find(|p| p.id == id) else {
        return Ok(json!({"kind":"toolpkg","id":id,"installed":false,"reason":"not_installed"}));
    };
    let runtime = manager.getToolPkgContainerRuntimes().into_iter()
        .find(|p| p.packageName == id).ok_or("插件状态已更改，请重新查看。")?;
    let selected_view = visual.strip_prefix("toolpkg:")
        .and_then(|value| serde_json::from_str::<[String; 2]>(value).ok())
        .is_some_and(|values| values[0] == id);
    Ok(json!({
        "kind":"toolpkg","id":id,"installed":true,"version":info.version,"scope":info.scope,
        "configured":info.configured,"enabled":info.enabled,"activationBlock":info.blocked,
        "reason":if info.enabled {"enabled"} else {"disabled"},
        "chatPayloadHooksInMoss":false,
        "mossInputScope":if runtime.manifestExtensions.get("moss_inputs")==Some(&json!(["user_times"])) {
            "user_times"
        } else if runtime.manifestExtensions.get("moss_inputs")==Some(&json!([])) {
            "none"
        } else if runtime.manifestExtensions.contains_key("moss_inputs") {
            "unsupported"
        } else { "undeclared" },
        "mossTranscriptRestricted":runtime.manifestExtensions.contains_key("moss_inputs"),
        "globalToolLifecycle":info.enabled && !runtime.toolLifecycleHooks.is_empty(),
        "globalPermissionHooks":info.enabled && !runtime.toolPermissionHooks.is_empty(),
        "customModelProvider":info.enabled && !runtime.aiProviders.is_empty(),
        "selectedMemoryView":selected_view,
        "toolPackages":runtime.subpackages.len(),
        "independentToolAccess":"checked_at_invocation",
        "mossConnectorPermissionGrantedByInstallation":false,
        "background":"separate_policy"
    }))
}

/// Read persisted bindings directly from the existing configuration owner.
/// Opening the initializing binding flow here could create a default provider.
fn model_bindings(handler: &AIToolHandler) -> Result<Value, String> {
    let owner = FunctionalConfigManager::preferenceStore(
        storage(handler)?, operit_util::RuntimeStorageLayout::FUNCTIONAL_CONFIGS_PREFERENCES_PATH,
    );
    let prefs = owner.data().map_err(|_| "Cannot read model bindings on this device.")?;
    let bindings = prefs.getTyped::<BTreeMap<String, FunctionModelBinding>>(
        &FunctionalConfigManager::FUNCTION_MODEL_BINDING(),
    ).map_err(|_| "Invalid function bindings on this device.")?;
    let history = handler.runtimeSupport().chatHistoryManager()?;
    let moss = if history.chatExists(MOSS_CHAT_ID.into()).map_err(|_| "Cannot read the Moss conversation.")? {
        ChatModelBindingService::read(&history, MOSS_CHAT_ID).map_err(|_| "Cannot read the Moss model selection.")?
    } else {
        None
    };
    let project = |entry: &FunctionModelBinding| json!({
        "providerId":entry.providerId, "modelId":entry.modelId, "followsChat":entry.followsChat,
    });
    let binding = |key: &str| bindings.as_ref().and_then(|map| map.get(key)).map(project);
    Ok(json!({"chat":binding("CHAT"), "memory":binding("MEMORY"), "moss":moss.as_ref().map(project)}))
}

// Profile secrets, endpoint URLs, headers and auth state stay on this node.
// Check for missing credentials only where the provider requires a key.
// Account, plugin and local providers manage their own authentication.
fn missing_key(provider: &ProviderProfile) -> bool {
    use operit_model::ModelConfigData::ApiProviderType::*;
    if matches!(provider.providerType, LOCAL_MODEL | LOCAL_GATEWAY | LMSTUDIO | OLLAMA
        | OPENAI_LOCAL | OPENAI_CODEX | NOUS_PORTAL | OTHER | OPENAI_GENERIC
        | OPENAI_RESPONSES_GENERIC | GEMINI_GENERIC | ANTHROPIC_GENERIC)
        || ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId)
        || !matches!(provider.customHeaders.trim(), "" | "{}" | "[]") {
        return false;
    }
    if provider.useMultipleApiKeys {
        candidate_keys(&provider.apiKeyPool).is_empty()
    } else {
        provider.apiKey.trim().is_empty()
    }
}

fn onboarding_models(handler: &AIToolHandler, host: Storage, local: &str) -> Result<Value, String> {
    let bindings = model_bindings(handler)?;
    let providers = ModelConfigManager::withStorage(host).getProviderProfiles()
        .map_err(|_| "Could not read local model profiles.")?;
    Ok(json!({
        "nodeId":local, "models":model_choices(&providers),
        "default":bindings["chat"], "override":bindings["moss"]
    }))
}

fn model_choices(providers: &[ProviderProfile]) -> Vec<Value> {
    let mut choices = Vec::new();
    for provider in providers {
        let missing = missing_key(provider);
        for model in &provider.models {
            choices.push(json!({
                "providerId":provider.id, "providerName":provider.name, "modelId":model.id,
                "listedName":model.listed.as_ref().and_then(|listed| listed.name.as_deref()),
                "local":provider.providerType == ApiProviderType::LOCAL_MODEL, "missingKey":missing,
            }));
        }
    }
    choices
}

fn should_change(
    before: &Plugin, enabled: bool, expected: Option<&str>, allowed: bool,
) -> Result<bool, String> {
    if !allowed { return Err("Changing a remote plugin requires an administrator and Full AI access on the target.".into()); }
    if before.blocked.as_deref() == Some("registry_changing") {
        return Err("The registry and persisted setting disagree. Refresh the device.".into());
    }
    // Repeating a verified assignment is a read, even when the original UI
    // revision has already been consumed by a successful first submission.
    if before.satisfied(enabled) { return Ok(false); }
    if expected.is_some_and(|revision| revision != before.revision) {
        return Err("Plugin version or state changed. Refresh before applying this edit.".into());
    }
    if before.scope != "device" {
        return Err("A Space-owned plugin cannot be changed for just this device.".into());
    }
    if let Some(reason) = &before.blocked {
        return Err(format!("Plugin change blocked on this device ({reason})."));
    }
    if before.configured == enabled {
        return Err("The requested setting is saved but not effective. Inspect the plugin's dependencies.".into());
    }
    Ok(true)
}

fn verified_change(before: &Plugin, after: &Plugin, enabled: bool) -> Result<(), String> {
    if before.id != after.id || before.version != after.version || before.scope != after.scope
        || before.installation != after.installation
        || after.blocked.as_deref() == Some("registry_changing") || !after.satisfied(enabled)
    {
        return Err(format!(
            "Plugin read-back failed for {} (requested {enabled}, stored {}, effective {}). Refresh this device.",
            before.id, after.configured, after.enabled,
        ));
    }
    Ok(())
}

// Serialize the complete inspect/mutate/read-back sequence. Never retain a
// synchronous registry guard while waiting for the plugin to register.
static CHANGES: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

async fn assign(
    registry: Registry, reference: &str, enabled: bool, expected: Option<&str>, allowed: bool,
) -> Result<(Plugin, Plugin, bool), String> {
    let (before, pending) = RuntimePackageManager::edit(&registry, |manager| -> Result<_, String> {
        let before = select(&catalog(&manager)?, reference)?.clone();
        if expected.is_some() && reference != before.id {
            return Err("Select the exact plugin ID shown in this device's settings.".into());
        }
        if !should_change(&before, enabled, expected, allowed)? {
            return Ok((before, None));
        }
        let pending = if enabled {
            Some(manager.enableToolPkgContainer(&before.id))
        } else {
            let _ = manager.disableToolPkgContainer(&before.id);
            None
        };
        Ok((before, Some(pending)))
    }).await?;
    let Some(pending) = pending else { return Ok((before.clone(), before, false)); };
    // Text from the package manager is diagnostic output, never proof.
    if let Some(completion) = pending { let _ = completion.await; }
    let after = {
        let manager = registry.load();
        let item = catalog(&manager)?.into_iter().find(|p| p.id == before.id)
            .ok_or("The plugin is no longer registered. The change could not be verified.")?;
        if manager.isPackageEnabled(&before.id) != item.enabled {
            return Err("The active plugin projection changed during verification.".into());
        }
        item
    };
    verified_change(&before, &after, enabled)?;
    Ok((before, after, true))
}

async fn execute(
    handler: &AIToolHandler, node: &RuntimeCoreNodeStatus, access: Access<'_>, request: Request,
) -> Result<Value, String> {
    let _guard = CHANGES.lock().await;
    let permissions = authorize(handler, &node.nodeId, access)?;
    if request.writes() && permissions["canSetPlugin"] != true {
        return Err("The target requires Full AI access and an authorized plugin manager.".into());
    }
    let registry = handler.getOrCreatePackageManager();
    let mut result = json!({
        "kind":"node_settings", "nodeId":node.nodeId, "name":node.displayName,
        "platform":node.platform, "permissions":permissions,
    });
    match request {
        Request::Inspect { plugin, .. } => {
            let items = catalog(&*registry.load())?;
            result["action"] = json!("inspect");
            result["plugins"] = match plugin {
                Some(reference) => json!([select(&items, &reference)?]),
                None => json!(items),
            };
            result["capabilities"] = MossScheduleService::capabilities(&handler.getContext());
            result["models"] = model_bindings(handler)?;
        }
        Request::SetPlugin { plugin, enabled, expected_revision, .. } => {
            let (before, after, changed) = assign(
                registry, &plugin, enabled, expected_revision.as_deref(), permissions["canSetPlugin"] == true,
            ).await?;
            result["action"] = json!("set_plugin");
            result["plugin"] = json!(after);
            result["before"] = json!(before.enabled);
            result["beforeConfigured"] = json!(before.configured);
            result["after"] = json!(after.enabled);
            result["changed"] = json!(changed);
            result["verified"] = json!(true);
            result["status"] = json!(if changed { "updated" } else { "already_set" });
            operit_util::AppLogger::AppLogger::i("MossNodeSettings", &format!(
                "plugin.assignment caller={} target={} id={} version={} scope={} before={} after={} changed={changed}",
                permissions["callerNodeId"], node.nodeId, after.id, after.version, after.scope,
                before.enabled, after.enabled,
            ));
        }
    }
    result["observedAt"] = json!(currentTimeMillis());
    Ok(result)
}

// The same reply feeds both the panel and the foreground model. Do not
// forward arbitrary peer fields, nested configuration or protocol markup.
fn only_fields(value: &Value, fields: &[&str]) -> bool {
    value.as_object().is_some_and(|map| map.keys().all(|k| fields.contains(&k.as_str())))
}

fn verify_receipt(value: &Value, target: &str, caller: &str, request: &Request) -> Result<(), String> {
    let invalid = "Unverified device settings reply. Refresh the target device.";
    let rights = &value["permissions"];
    if value["kind"] != "node_settings" || value["nodeId"] != target
        || !value["name"].as_str().is_some_and(safe_label)
        || !value["platform"].as_str().is_some_and(safe_label)
        || value["observedAt"].as_i64().is_none()
        || !only_fields(rights, &["callerNodeId", "remote", "canSetPlugin", "callerRole", "targetRole",
            "aiMode", "runtimeExecute", "canViewDevices", "storageProvide", "networkRelay"])
        || rights["callerNodeId"] != caller || rights["remote"] != (caller != target)
        || rights["runtimeExecute"] != true
        || !["callerRole", "targetRole", "aiMode"].iter().all(|&k| rights[k].as_str().is_some_and(safe_label))
        || !["canSetPlugin", "canViewDevices", "storageProvide", "networkRelay"].iter().all(|&k| rights[k].is_boolean())
        || (rights["canSetPlugin"] == true && rights["aiMode"] != "Full")
    {
        return Err(invalid.into());
    }
    match request {
        Request::Inspect { plugin, .. } => {
            let rows = value["plugins"].as_array().ok_or(invalid)?;
            if value["action"] != "inspect" || !only_fields(value, &["kind", "nodeId", "name", "platform",
                "permissions", "action", "observedAt", "plugins", "capabilities", "models"])
                || !only_fields(&value["capabilities"], &["browser", "files", "terminal", "ui"])
                || !["browser", "files", "terminal", "ui"].iter().all(|&k| value["capabilities"][k].is_boolean())
                || !only_fields(&value["models"], &["chat", "memory", "moss"])
            {
                return Err(invalid.into());
            }
            for function in ["chat", "memory", "moss"] {
                let binding = value["models"].get(function).ok_or(invalid)?;
                if !binding.is_null() && (!only_fields(binding, &["providerId", "modelId", "followsChat"])
                    || !binding["followsChat"].is_boolean()
                    || !["providerId", "modelId"].iter().all(|&k| binding[k].as_str().is_some_and(safe_label)))
                {
                    return Err(invalid.into());
                }
            }
            if plugin.is_some() && rows.len() != 1 { return Err(invalid.into()); }
            let mut ids = BTreeSet::new();
            for row in rows {
                let item = Plugin::deserialize(row).map_err(|_| invalid)?;
                if !item.valid_receipt()
                    || plugin.as_ref().is_some_and(|name| !item.matches(name))
                    || !ids.insert(item.id)
                {
                    return Err(invalid.into());
                }
            }
        }
        Request::SetPlugin { plugin, enabled, expected_revision, .. } => {
            let item = Plugin::deserialize(&value["plugin"]).map_err(|_| invalid)?;
            let changed = value["changed"].as_bool().ok_or(invalid)?;
            if value["action"] != "set_plugin" || !item.valid_receipt() || !item.matches(plugin)
                || (expected_revision.is_some() && &item.id != plugin) || !item.satisfied(*enabled)
                || !only_fields(value, &["kind", "nodeId", "name", "platform", "permissions", "action",
                    "observedAt", "plugin", "before", "beforeConfigured", "after", "verified", "changed", "status"])
                || value["after"] != *enabled || value["verified"] != true
                || value["permissions"]["canSetPlugin"] != true
                || value["before"].as_bool().is_none() || value["beforeConfigured"].as_bool().is_none()
                || changed != (value["beforeConfigured"] != *enabled)
                || (!changed && value["before"] != *enabled)
                || value["status"] != (if changed { "updated" } else { "already_set" })
                || (changed && item.scope != "device")
            {
                return Err(invalid.into());
            }
        }
    }
    Ok(())
}
