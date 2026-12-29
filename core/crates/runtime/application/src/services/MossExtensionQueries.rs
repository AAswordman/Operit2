//! Discovery is parallel and carries no user input. Dispatch exactly once to
//! the selected binding, rechecking the two identities at each boundary.
use super::*;
use futures_util::stream::{self, StreamExt};

const DENIED: &str = "无法验证扩展请求，请检查设备连接并刷新。";
const OUTSIDE: &str = "设备已断开或不在当前 Space 中。";
const RESTRICTED: &str = "设备的 Space 角色不允许执行此操作。";
const MISSING: &str = "此设备未启用或未绑定对应 MCP 服务。请在部署设备的扩展页设置。";

fn member(storage: &Storage, local: &str, peer: &str) -> Result<(), String> {
    if local == peer {
        return Ok(());
    }
    NetworkControlStore::withLocalNodeId(storage.clone(), local.into()).withCurrentState(|s| {
        if !s.initialized
            || [local, peer].iter().any(|node| {
                !s.memberNodeIds.contains(*node) || s.disconnectedNodeIds.contains(*node)
            })
        {
            return Err(OUTSIDE.to_owned());
        }
        // These are Space roles, never a second pair of per-device MOSS grants.
        if !s.nodeHasCapability(local, "runtime.execute", None)?
            || !s.nodeHasCapability(peer, "runtime.execute", None)?
        {
            return Err(RESTRICTED.to_owned());
        }
        Ok(())
    })?
}

pub(super) fn verify(handler: &AIToolHandler, local: &str, peer: &str) -> Result<Storage, String> {
    let storage = host(handler)?;
    let state = routes(handler, &storage, local)?;
    let node = state.nodes.iter().find(|n| n.nodeId == peer).ok_or(OUTSIDE)?;
    if !node.reachable {
        return Err("设备离线。".into());
    }
    if local != peer && !node.canExecute {
        return Err(RESTRICTED.into());
    }
    member(&storage, local, peer)?;
    Ok(storage)
}

fn binding<'a>(data: &'a Settings, id: &str) -> Result<&'a Binding, String> {
    libraries::binding(data, id)
        .filter(|binding| binding.enabled)
        .ok_or_else(|| MISSING.into())
}

#[derive(Serialize, Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Wire {
    kind: String,
    node_id: String,
    id: String,
    request: String,
    op: Op,
}
#[derive(Serialize, Deserialize)]
#[serde(tag = "action", rename_all = "snake_case", deny_unknown_fields)]
enum Op {
    Probe,
    Run { input: String, revision: String },
}

/// A parameter named "kind" on an ordinary tool cannot opt out of task routing.
pub(crate) fn is_extension_request(
    request: &operit_plugin_sdk::javascript::JsToolCallRequest,
    target: &str,
) -> bool {
    request.tool_type == "default"
        && request.tool_name == operit_tools::tools::DeviceTools::MOSS_NODE_SETTINGS_OPERATION
        && request.parameters.len() == 1
        && request.parameters.get("command").is_some_and(|command| {
            command["kind"] == "extension_query" && command["nodeId"] == target
        })
}

fn combined_revision(scope: &str, tool_revision: &str) -> String {
    use sha2::{Digest, Sha256};
    format!(
        "{:x}",
        Sha256::digest(format!("{scope}\0{tool_revision}"))
    )
}

async fn local(handler: &AIToolHandler, origin: &str, wire: &Wire) -> Result<Value, String> {
    let storage = verify(handler, &wire.node_id, origin)?;
    let data = read(storage.as_ref())?;
    let spec = libraries::spec(&wire.id)?;
    let selected = binding(&data, &wire.id)?;
    let lease = libraries::stamp(&data, &wire.id)?;
    if selected.server.is_empty() {
        return Err(MISSING.into());
    }
    let revision =
        tools::prepare_bound(handler, &selected.server, spec.provider, spec.method).await?;
    let storage = verify(handler, &wire.node_id, origin)?;
    libraries::unchanged(&read(storage.as_ref())?, &wire.id, lease)?;
    let stamp = combined_revision(lease, &revision);
    let mut response = json!({"kind":"extension_query","nodeId":wire.node_id,"caller":origin,
        "id":wire.id,"request":wire.request,"revision":stamp,"method":spec.method});
    if let Op::Run {
        input,
        revision: expected,
    } = &wire.op
    {
        if &stamp != expected {
            return Err(CHANGED.into());
        }
        let args = spec.arguments(input)?;
        let output = tools::invoke(
            handler,
            origin,
            spec.provider,
            &selected.server,
            &revision,
            spec.method,
            args,
        )
        .await?;
        let storage = verify(handler, &wire.node_id, origin)?;
        libraries::unchanged(&read(storage.as_ref())?, &wire.id, lease)?;
        let value = match output {
            Value::String(text) => text,
            other => other.to_string(),
        };
        if value.trim().is_empty() {
            return Err("扩展未返回内容。".into());
        }
        response["text"] = json!(value.chars().take(8192).collect::<String>());
        if value.chars().nth(8192).is_some() {
            response["text"] = json!(format!("{}… [已截断]", response["text"].as_str().unwrap()));
        }
    }
    Ok(response)
}

pub(crate) async fn receive(
    handler: &AIToolHandler,
    origin: &str,
    raw: Value,
) -> Result<Value, String> {
    if raw.to_string().len() > 4096 {
        return Err(DENIED.into());
    }
    let wire: Wire = serde_json::from_value(raw).map_err(|_| DENIED)?;
    if wire.kind != "extension_query"
        || origin == wire.node_id
        || origin.is_empty()
        || uuid::Uuid::parse_str(&wire.request).is_err()
    {
        return Err(DENIED.into());
    }
    local(handler, origin, &wire).await
}

fn valid_reply(reply: &Value, wire: &Wire, caller: &str, spec: &Connector) -> bool {
    reply["kind"] == "extension_query"
        && reply["request"] == wire.request
        && reply["caller"] == caller
        && reply["nodeId"] == wire.node_id
        && reply["id"] == wire.id
        && reply["method"] == spec.method
        && reply["revision"]
            .as_str()
            .is_some_and(|s| s.len() == 64 && s.bytes().all(|b| b.is_ascii_hexdigit()))
        && match &wire.op {
            Op::Probe => reply.get("text").is_none(),
            Op::Run { revision, .. } => {
                reply["revision"] == *revision
                    && reply["text"]
                        .as_str()
                        .is_some_and(|s| !s.is_empty() && s.len() <= 33000)
            }
        }
}

async fn send(
    handler: &AIToolHandler,
    caller: &str,
    node: &str,
    id: &str,
    spec: &Connector,
    op: Op,
) -> Result<Value, String> {
    let wire = Wire {
        kind: "extension_query".into(),
        id: id.into(),
        request: uuid::Uuid::new_v4().to_string(),
        node_id: node.into(),
        op,
    };
    let reply = if node == caller {
        local(handler, caller, &wire).await?
    } else {
        verify(handler, caller, node)?;
        let value = serde_json::to_value(&wire).map_err(|e| e.to_string())?;
        let reply = MossNodeSettings::send_command(handler, node, value).await?;
        verify(handler, caller, node)?;
        reply
    };
    if !valid_reply(&reply, &wire, caller, spec) {
        return Err(CHANGED.into());
    }
    Ok(reply)
}

fn candidates<'a>(
    state: &'a RuntimeCoreNodeRouteState,
    target: &str,
) -> Vec<&'a RuntimeCoreNodeStatus> {
    let mut nodes = state
        .nodes
        .iter()
        .filter(|node| {
            (node.canExecute || node.nodeId == state.currentNodeId)
                && (target == "auto" || node.nodeId == target)
        })
        .collect::<Vec<_>>();
    nodes.sort_by_key(|node| {
        (
            node.nodeId != state.currentNodeId,
            node.relayHops.unwrap_or(0),
            node.nodeId.as_str(),
        )
    });
    nodes
}

pub(super) async fn dispatch(
    handler: &AIToolHandler,
    caller: &str,
    id: &str,
    input: Option<String>,
    expected: &str,
) -> Result<Value, String> {
    let storage = host(handler)?;
    let data = read(storage.as_ref())?;
    if data.revision != expected {
        return Err(CHANGED.into());
    }
    if id.starts_with("group:") {
        return libraries::group(handler,caller,id,input,&data).await;
    }
    single(handler, caller, id, input, &data, None).await
}

pub(super) async fn single(
    handler:&AIToolHandler, caller:&str, id:&str, input:Option<String>, data:&Settings, group:Option<&str>
)->Result<Value,String>{
    let storage=host(handler)?;
    let spec=libraries::spec(id)?;
    let lease=libraries::stamp(data,id)?;
    let current=||->Result<(),String>{
        let live=read(storage.as_ref())?;
        libraries::unchanged(&live,id,lease)?;
        if let Some(name)=group{
            if !live.libraries.same_group(&data.libraries,name){return Err(CHANGED.into())}
        }
        Ok(())
    };
    current()?;
    if let Some(text) = input.as_deref() {
        spec.arguments(text)?;
    }
    let target = &binding(data, id)?.target;
    let state = routes(handler, &storage, caller)?;
    let nodes = candidates(&state, target);
    if nodes.is_empty() {
        let known = state.nodes.iter().any(|node| node.nodeId == target.as_str());
        return Err(if known { RESTRICTED } else { OUTSIDE }.into());
    }
    // Probe only identities and operation availability. A slow peer must not
    // block a ready one. The first available owner receives the input once.
    let mut probes = stream::iter(nodes.into_iter().cloned().map(|node| async move {
        let result = if node.reachable {
            send(handler, caller, &node.nodeId, id, spec, Op::Probe).await
        } else {
            Err("设备离线。".into())
        };
        (node, result)
    }))
    .buffer_unordered(4);
    let mut statuses = Vec::new();
    let mut selected = None;
    while let Some((node, result)) = probes.next().await {
        if input.is_some() {
            if let Ok(probe) = &result {
                selected = Some((node, probe["revision"].as_str().ok_or(CHANGED)?.to_owned()));
                break;
            }
        }
        statuses.push(json!({"nodeId":node.nodeId,"name":node.displayName,
            "available":result.is_ok(),"error":result.err()}));
    }
    drop(probes);
    current()?;
    statuses.sort_by(|a, b| a["nodeId"].as_str().cmp(&b["nodeId"].as_str()));
    let Some(input) = input else {
        return Ok(json!({"id":id,"devices":statuses}));
    };
    let Some((node, revision)) = selected else {
        let reason = statuses
            .iter()
            .filter_map(|row| row["error"].as_str())
            .take(3)
            .collect::<Vec<_>>()
            .join(" ");
        return Err(format!("没有可用的扩展设备。{reason}"));
    };
    let reply = send(
        handler,
        caller,
        &node.nodeId,
        id,
        spec,
        Op::Run { input, revision },
    )
    .await?;
    current()?;
    Ok(
        json!({"id":id,"method":spec.method,"nodeId":node.nodeId,"name":node.displayName,"text":reply["text"],"revision":reply["revision"]}),
    )
}

pub(crate) async fn query(
    handler: &AIToolHandler,
    id: &str,
    input: String,
) -> Result<Value, String> {
    if !ToolExecutionManager::currentToolInvocationContext().is_some_and(|ctx| {
        ctx.isAiCall()
            && ctx.turnSnapshot().and_then(|t| t.callerChatId.as_deref()) == Some(MOSS_CHAT_ID)
    }) || !handler
        .getToolPermissionSystem()
        .getAiPermissionMode()
        .map_err(|e| e.to_string())?
        .allowsEffect(ToolEffect::WRITE)
    {
        return Err("请从已授权的 MOSS 主对话查询扩展。".into());
    }
    let storage = host(handler)?;
    let local = CoreNodeIdentityStore::new(storage.clone())
        .identity()?
        .nodeId;
    let revision = read(storage.as_ref())?.revision;
    dispatch(handler, &local, id, Some(input), &revision).await
}

#[cfg(test)]
mod tests {
    use super::*;
    fn node(id: &str, permission: bool, hops: Option<u32>) -> RuntimeCoreNodeStatus {
        RuntimeCoreNodeStatus {
            nodeId: id.into(),
            displayName: "same".into(),
            platform: "linux".into(),
            userName: String::new(),
            model: String::new(),
            reachable: true,
            canExecute: permission,
            relayHops: hops,
            relayPath: None,
        }
    }

    #[test]
    fn only_an_addressed_connector_uses_the_space_directory() {
        use operit_tools::tools::DeviceTools::MOSS_NODE_SETTINGS_OPERATION;
        let mut request = operit_plugin_sdk::javascript::JsToolCallRequest {
            tool_type: "default".into(),
            tool_name: MOSS_NODE_SETTINGS_OPERATION.into(),
            parameters: BTreeMap::from([("command".into(), json!({
                "kind":"extension_query", "nodeId":"server", "id":"open-watch-cinema",
                "request":uuid::Uuid::new_v4().to_string(), "op":{"action":"probe"}
            }))]),
            device: None,
        };
        assert!(is_extension_request(&request, "server"));
        assert!(!is_extension_request(&request, "other"));
        request.tool_name = "read_file".into();
        assert!(!is_extension_request(&request, "server"));
        request.tool_name = MOSS_NODE_SETTINGS_OPERATION.into();
        request.parameters.get_mut("command").unwrap()["kind"] = json!("codex_history");
        assert!(!is_extension_request(&request, "server"));
    }

    #[test]
    fn discovery_uses_node_id_and_never_reassigns_a_pin() {
        let mut state = RuntimeCoreNodeRouteState {
            currentNodeId: "phone".into(),
            nodes: vec![
                node("nas", true, Some(2)),
                node("blocked", false, None),
                node("office", true, None),
                node("phone", true, None),
            ],
        };
        let ids = |s: &RuntimeCoreNodeRouteState, target: &str| {
            candidates(s, target)
                .into_iter()
                .map(|n| n.nodeId.clone())
                .collect::<Vec<_>>()
        };
        assert_eq!(ids(&state, "auto"), vec!["phone", "office", "nas"]);
        state.nodes[0].reachable = false;
        assert_eq!(ids(&state, "nas"), vec!["nas"]);
        assert!(ids(&state, "same").is_empty());
        assert!(ids(&state, "blocked").is_empty());
        assert!(ids(&state, "removed").is_empty());
    }

    #[test]
    fn metadata_probes_never_contain_search_text_or_server_configuration() {
        let wire = Wire {
            kind: "extension_query".into(),
            node_id: "desktop".into(),
            id: "coread".into(),
            request: uuid::Uuid::new_v4().to_string(),
            op: Op::Probe,
        };
        let mut request = serde_json::to_value(&wire).unwrap();
        assert_eq!(request["op"], json!({"action":"probe"}));
        request["server"] = json!("other");
        assert!(serde_json::from_value::<Wire>(request).is_err());
        let spec = catalog::get("coread").unwrap();
        let receipt = json!({"kind":"extension_query","nodeId":"desktop","caller":"phone","id":"coread",
            "method":"list_books","revision":"1".repeat(64),"request":wire.request});
        assert!(valid_reply(&receipt, &wire, "phone", spec));
        for key in [
            "request", "caller", "id", "method", "nodeId", "revision", "kind", "text",
        ] {
            let mut wrong = receipt.clone();
            wrong[key] = json!("unrelated");
            assert!(!valid_reply(&wrong, &wire, "phone", spec));
        }
    }
}
