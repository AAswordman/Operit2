//! Read-only inspection. This never starts a service, requests a permission,
//! or copies a server definition, plugin source, history or credentials.
use super::*;
use operit_tools::runtime_support::{MOSS_EXTENSION_TOOL_NAME, MOSS_MEMORY_TOOL_NAME};

fn connector(
    spec: &Connector,
    setting: Option<&Binding>,
    state: &RuntimeCoreNodeRouteState,
    configured: Option<bool>,
    registered: bool,
    write: bool,
) -> Value {
    let enabled = setting.is_some_and(|b| b.enabled);
    let target = setting.map_or("auto", |b| b.target.as_str());
    let local = state.currentNodeId.as_str();
    let selected = state
        .nodes
        .iter()
        .filter(|n| target == "auto" || n.nodeId == target)
        .collect::<Vec<_>>();
    let candidates = selected
        .iter()
        .filter(|n| n.nodeId == local || n.canExecute)
        .collect::<Vec<_>>();
    let reachable = candidates.iter().filter(|n| n.reachable).count();
    let remote = candidates.iter().any(|n| n.nodeId != local && n.reachable);
    let has_server = setting.is_some_and(|b| !b.server.is_empty());
    let reason = if setting.is_none() {
        "unbound"
    } else if !enabled {
        "disabled"
    } else if !registered {
        "tool_not_registered"
    } else if !write {
        "permission_denied"
    } else if selected.is_empty() {
        "target_not_in_space"
    } else if candidates.is_empty() {
        "execution_denied"
    } else if reachable == 0 {
        "offline"
    } else if !remote && !has_server {
        "unbound"
    } else if !remote && configured.is_none() {
        "server_missing"
    } else if !remote && configured == Some(false) {
        "server_disabled_or_incomplete"
    } else {
        "unverified"
    };
    json!({
        "kind":"connector","id":spec.id,"operation":spec.method,"argument":spec.argument,
        "scope":"identity_on_this_device","reason":reason,
        "local":{"bound":has_server,"installed":has_server.then_some(configured.is_some()),
            "enabledAndConfigured":configured},
        "target":{"mode":if target=="auto" {"auto"}else if target==local {"local"}else{"pinned"},
            "selected":selected.len(),"permitted":candidates.len(),"online":reachable,
            "remoteBinding":if remote{"unverified"}else{"not_in_scope"}},
        "mossEnabled":enabled,"registered":registered,
        "foreground":{"catalogEligible":enabled && registered && write,
            "canInvoke":if reason=="unverified"{None}else{Some(false)},
            "requires":["foreground","supported_model","allowed_tool_list","live_spec","current_permission"],
            "requiredEffect":"WRITE","querySent":false},
        "background":false,"ordinaryChat":"separate_permissions","probe":"not_run",
        "localPanel":"explicit_probe_or_query","result":"not_queried",
        "data":"Only this operation's input goes to one verified target per query."
    })
}

pub(super) fn explain(
    handler: &AIToolHandler,
    storage: &Storage,
    state: &RuntimeCoreNodeRouteState,
    id: &str,
) -> Result<Value, String> {
    let settings = read(storage.as_ref())?;
    let mut explanation = if let Some(name) = id.strip_prefix("toolpkg:") {
        MossNodeSettings::explain_package(handler, name, &settings.visual)?
    } else if let Some(module) = settings.modules.list().into_iter().find(|v| v["id"] == id) {
        let enabled = module["enabled"] == true;
        let mut value = json!({"kind":"native","id":id,"installed":true,"enabled":enabled,
            "scope":"identity_on_this_device","description":module["description"],
            "reason":if enabled{"enabled"}else{"disabled"},
            "ordinaryChat":"separate_sharing_rules"});
        match id {
            "native_memory" | "projects" => {
                let master = super::super::MossMemoryService::learning_enabled(storage.clone())?;
                let source = if id == "projects" {
                    "projects"
                } else {
                    "personal"
                };
                value["learning"] = settings.modules.learning_summary(master)[source].clone();
                value["storedNotesPreserved"] = json!(true);
            }
            "episodes" | "interests" => {
                value["background"] = json!(false);
                value["ordinaryChat"] = json!(false);
                value["promptContext"] = json!(enabled);
                value["foregroundToolRegistered"] = json!(handler
                    .getAllToolNames()
                    .iter()
                    .any(|n| n == MOSS_MEMORY_TOOL_NAME));
                if id == "interests" {
                    value["initiative"] = json!(enabled && settings.modules.initiative);
                    value["externalNotifications"] = json!(false);
                    value["localCollection"] = json!(true);
                    value["localCleanupWhenDisabled"] = json!(["list", "read", "cancel", "forget"]);
                }
            }
            "initiative" | "time_anchor" => {
                value["externalNotifications"] = json!(false);
            }
            _ => {}
        }
        value
    } else if id.starts_with("group:") {
        settings.libraries.explain_group(id)?
    } else {
        let spec = libraries::spec(id)?;
        let binding = libraries::binding(&settings, id);
        let configured = match binding {
            Some(b) if !b.server.is_empty() => tools::configured(handler, &b.server)?,
            _ => None,
        };
        let registered = handler
            .getAllToolNames()
            .iter()
            .any(|n| n == MOSS_EXTENSION_TOOL_NAME);
        let mode = handler.getToolPermissionSystem().getAiPermissionMode().map_err(|e|e.to_string())?;
        let mut info = connector(spec, binding, state, configured, registered, mode.allowsEffect(ToolEffect::WRITE));
        info["foreground"]["permissionMode"] = json!(mode.name());
        info["foreground"]["nonFileApprovalRequired"] = json!(mode == operit_tools::tools::ToolPermissionSystem::AiPermissionMode::WorkspaceWrite);
        info["id"] = json!(id);
        info
    };
    if read(storage.as_ref())?.revision != settings.revision {
        return Err(CHANGED.into());
    }
    explanation["nodeId"] = json!(state.currentNodeId);
    explanation["revision"] = json!(settings.revision);
    Ok(explanation)
}

#[cfg(test)]
mod tests {
    use super::*;
    #[test]
    fn connector_explanations_distinguish_offline_unbound_permissions_and_unchecked_service() {
        let spec = catalog::get("coread").unwrap();
        let mut b = Binding {
            server: "private-alias".into(),
            enabled: false,
            target: "desk".into(),
        };
        let mut state = RuntimeCoreNodeRouteState {
            currentNodeId: "desk".into(),
            nodes: vec![RuntimeCoreNodeStatus {
                nodeId: "desk".into(),
                displayName: "private".into(),
                platform: "windows".into(),
                userName: String::new(),
                model: String::new(),
                reachable: true,
                canExecute: true,
                relayHops: None,
                relayPath: None,
            }],
        };
        assert_eq!(
            connector(spec, None, &state, None, true, true)["reason"],
            "unbound"
        );
        assert_eq!(
            connector(spec, Some(&b), &state, Some(true), true, true)["reason"],
            "disabled"
        );
        b.enabled = true;
        assert_eq!(
            connector(spec, Some(&b), &state, None, true, true)["reason"],
            "server_missing"
        );
        assert_eq!(
            connector(spec, Some(&b), &state, Some(true), true, false)["reason"],
            "permission_denied"
        );
        let checked = connector(spec, Some(&b), &state, Some(true), true, true);
        assert_eq!(checked["reason"], "unverified");
        assert!(checked["foreground"]["canInvoke"].is_null());
        assert_eq!(checked["background"], false);
        assert!(!checked.to_string().contains("private"));
        b.target = "retired".into();
        assert_eq!(connector(spec, Some(&b), &state, None, true, true)["reason"], "target_not_in_space");
        b.target = "desk".into();
        state.nodes[0].reachable = false;
        assert_eq!(
            connector(spec, Some(&b), &state, Some(true), true, true)["reason"],
            "offline"
        );
    }
}
