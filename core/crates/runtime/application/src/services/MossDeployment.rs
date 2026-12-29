//! Per-identity outbound MOSS selection. Never changes Space membership,
//! target permissions, synchronization or the existing schedule binding.
use operit_host_api::RuntimeStorageHost;
use operit_tools::runtime_support::RuntimeCoreNodeRouteState;
use serde::{Deserialize, Serialize};
use serde_json::{json, Value};
use std::{collections::BTreeSet, sync::Mutex};

const PATH: &str = "runtime/moss/deployment.json";
static EDIT: Mutex<()> = Mutex::new(());

#[derive(Serialize, Deserialize, PartialEq, Eq, Debug)]
#[serde(rename_all = "camelCase", deny_unknown_fields)]
struct Selection {
    local_node_id: String,
    revision: String,
    peers: BTreeSet<String>,
}

#[derive(Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Command {
    Inspect,
    Save {
        #[serde(rename = "expectedRevision")]
        expected_revision: String,
        peers: Vec<String>,
    },
}

fn read(host: &dyn RuntimeStorageHost, local: &str) -> Result<Selection, String> {
    if !host.exists(PATH).map_err(|e| e.to_string())? {
        return Ok(Selection {
            local_node_id: local.into(),
            revision: "initial".into(),
            peers: BTreeSet::new(),
        });
    }
    let data = host.readBytes(PATH).map_err(|e| e.to_string())?;
    let selection: Selection = serde_json::from_slice(&data).map_err(|e| e.to_string())?;
    if selection.local_node_id != local || selection.revision.is_empty()
        || selection.revision == "initial" || selection.peers.contains(local) {
        return Err("MOSS device selection does not match this device.".into());
    }
    Ok(selection)
}

/// Caller context is authenticated by the native tool runtime, never by model arguments.
pub(super) fn in_turn() -> bool {
    operit_tools::ToolExecutionManager::ToolExecutionManager::currentToolRuntimeContext()
        .is_some_and(|turn| turn.callerChatId.as_deref()
            == Some(operit_store::repository::ChatHistoryManager::MOSS_CHAT_ID))
}

pub(super) fn restrict(
    host: &dyn RuntimeStorageHost, mut routes: RuntimeCoreNodeRouteState,
) -> Result<RuntimeCoreNodeRouteState, String> {
    let selection = read(host, &routes.currentNodeId)?;
    routes.nodes.retain(|node| node.nodeId == selection.local_node_id
        || (node.canExecute && selection.peers.contains(&node.nodeId)));
    Ok(routes)
}

/// Only the existing, authenticated local node-settings panel can call this.
pub(super) fn panel(
    host: &dyn RuntimeStorageHost, local: &str, routes: &RuntimeCoreNodeRouteState,
    mut command: Value,
) -> Result<Value, String> {
    if command["nodeId"] != local || routes.currentNodeId != local
        || !routes.nodes.iter().any(|node| node.nodeId == local) {
        return Err("MOSS device changed. Refresh the device list.".into());
    }
    let fields = command.as_object_mut().ok_or("Invalid MOSS deployment command.")?;
    fields.remove("nodeId");
    fields.remove("kind");
    let action: Command = serde_json::from_value(command).map_err(|e| e.to_string())?;
    let _edit = EDIT.lock().map_err(|e| e.to_string())?;
    let mut selection = read(host, local)?;
    if let Command::Save { expected_revision, peers } = action {
        if selection.revision != expected_revision {
            return Err("MOSS deployment changed. Refresh before saving.".into());
        }
        let mut checked = BTreeSet::new();
        for id in peers {
            if id == local || !routes.nodes.iter().any(|n| n.nodeId == id && n.canExecute)
                || !checked.insert(id) {
                return Err("Device membership or execution access changed. Refresh before saving.".into());
            }
        }
        if selection.revision == "initial" || selection.peers != checked {
            selection.revision = uuid::Uuid::new_v4().to_string();
            selection.peers = checked;
            let bytes = serde_json::to_vec(&selection).map_err(|e| e.to_string())?;
            host.writeBytesAtomically(PATH, &bytes).map_err(|e| e.to_string())?;
            if read(host, local)? != selection {
                return Err("Could not verify MOSS device selection.".into());
            }
        }
    }
    let devices: Vec<_> = routes.nodes.iter().filter(|node| node.nodeId != local).map(|node| {
        json!({
            "nodeId": node.nodeId, "name": node.displayName, "platform": node.platform,
            "online": node.reachable, "canExecute": node.canExecute,
            "selected": node.canExecute && selection.peers.contains(&node.nodeId)
        })
    }).collect();
    Ok(json!({
        "kind": "deployment", "nodeId": local, "revision": selection.revision,
        "configured": selection.revision != "initial", "devices": devices
    }))
}
