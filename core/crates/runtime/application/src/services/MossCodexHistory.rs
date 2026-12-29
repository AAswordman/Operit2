//! Account-scoped history and desktop windows for explicitly paired Space devices.
use super::{send_command, storage, AIToolHandler, CoreNodeIdentityStore, NetworkControlStore, ToolExecutionManager};
use operit_host_api::{HostRuntimeTaskSchedulerHost, ManagedRuntimeHost, ManagedRuntimeProcess, ManagedRuntimeProgram, RuntimeProcessRequest, RuntimeStorageHost};
use serde::Deserialize;
use serde_json::{json, Value};
use sha2::{Digest, Sha256};
use std::sync::Arc;
use crate::services::RuntimeDeviceSurfaceService::agent_surface;
use tokio::sync::oneshot;

const INVALID: &str = "Invalid Codex history request.";
const PROTOCOL: &str = "Codex history requires a compatible Codex CLI (0.178 or later).";
const DENIED: &str = "Codex requires a currently paired device with access to this Operit Space.";
const CHANGED: &str = "Codex account or device changed. Refresh history.";
const UNAVAILABLE: &str = "Cannot start Codex. Check the CLI installation and PATH on the source computer.";
const SIGN_IN: &str = "Sign in with ChatGPT in Codex CLI on the source computer.";
const TIMEOUT: &str = "Codex history took too long. Refresh to retry.";
const LARGE: &str = "Codex history page too large to display safely.";
const KIND: &str = "codex_history";
const WINDOW_ENDED: &str = "Codex desktop access ended.";

#[derive(Deserialize)]
#[serde(deny_unknown_fields, rename_all = "camelCase")]
struct Query {
    kind: String,
    node_id: String,
    action: String,
    account: Option<String>,
    thread: Option<String>,
    cursor: Option<String>,
    #[serde(default)]
    archived: bool,
}

impl Query {
    fn parse(raw: &Value) -> Result<Self, String> {
        if raw.to_string().len() > 8192 { return Err(INVALID.into()); }
        let q: Self = serde_json::from_value(raw.clone()).map_err(|_| INVALID)?;
        let valid = |s: &str| !s.is_empty() && !s.chars().any(char::is_control);
        if q.kind != KIND || !valid(&q.node_id)
            || q.cursor.as_deref().is_some_and(|s| !valid(s) || s.len() > 4096)
            || q.thread.as_ref().is_some_and(|s| uuid::Uuid::parse_str(s).is_err())
            || q.account.as_ref().is_some_and(|s| s.len() != 64 || !s.bytes().all(|c| c.is_ascii_hexdigit()))
        { return Err(INVALID.into()); }
        match q.action.as_str() {
            "list" if q.thread.is_none() && (q.cursor.is_none() || q.account.is_some()) => (),
            "turns" if q.thread.is_some() && q.account.is_some() => (),
            "desktop" if !q.archived && q.cursor.is_none()
                && q.thread.is_some() && q.account.is_some() => (),
            _ => return Err(INVALID.into()),
        }
        Ok(q)
    }
}

static READER: tokio::sync::Mutex<()> = tokio::sync::Mutex::const_new(());

fn now(clock: &dyn HostRuntimeTaskSchedulerHost) -> Result<u64, String> {
    clock.monotonicTimeMillis().map_err(|_| TIMEOUT.into())
}

fn check_node(host: &Arc<dyn RuntimeStorageHost>, local: &str, peer: Option<&str>) -> Result<(), String> {
    if CoreNodeIdentityStore::new(host.clone()).identity()?.nodeId != local {
        return Err(CHANGED.into());
    }
    if let Some(peer) = peer {
        if peer == local {
            return Err(DENIED.into());
        }
        NetworkControlStore::withLocalNodeId(host.clone(), local.to_owned()).withCurrentState(|s| {
            check_members(s, local, peer)
        })??;
    }
    Ok(())
}

fn check_members(s: &operit_store::NetworkControlStore::NetworkControlState, local: &str, peer: &str) -> Result<(), String> {
    if !s.initialized || [local, peer].iter().any(|id|
        !s.memberNodeIds.contains(*id) || s.disconnectedNodeIds.contains(*id)
    ) || !s.nodeHasCapability(peer, "runtime.execute", Some(local))?
        || !s.nodeHasCapability(local, "runtime.execute", Some(peer))?
    { return Err(DENIED.into()); }
    Ok(())
}

pub(super) async fn panel(handler: &AIToolHandler, local: &str, raw: Value) -> Result<Value, String> {
    let q = Query::parse(&raw)?;
    if q.node_id == local { return execute(handler, local, None, q).await; }
    let host = storage(handler)?;
    check_node(&host, local, Some(&q.node_id))?;
    let support = handler.runtimeSupport();
    let session = support.pairedDeviceSession(&q.node_id)?;
    let result = send_command(handler, &q.node_id, raw).await?;
    check_node(&host, local, Some(&q.node_id))?;
    if support.pairedDeviceSession(&q.node_id)? != session { return Err(DENIED.into()); }
    if result["kind"] != KIND || result["nodeId"] != q.node_id || result["caller"] != local
        || result["action"] != q.action || result["archived"] != q.archived
        || result["thread"].as_str() != q.thread.as_deref()
        || q.account.as_ref().is_some_and(|a| result["account"].as_str() != Some(a.as_str()))
        || result.to_string().len() > 1024 * 1024
    { return Err(CHANGED.into()); }
    Ok(result)
}

pub(super) async fn receive(handler: &AIToolHandler, origin: &str, raw: Value) -> Result<Value, String> {
    let q = Query::parse(&raw)?;
    if !ToolExecutionManager::currentToolInvocationContext().is_some_and(|ctx| !ctx.isAiCall()) {
        return Err(DENIED.into());
    }
    let local = CoreNodeIdentityStore::new(storage(handler)?).identity()?.nodeId;
    execute(handler, &local, Some(origin), q).await
}

async fn execute(handler: &AIToolHandler, local: &str, origin: Option<&str>, q: Query) -> Result<Value, String> {
    if q.node_id != local { return Err(CHANGED.into()); }
    let host = storage(handler)?;
    check_node(&host, local, origin)?;
    let support = handler.runtimeSupport();
    let pairing = origin.map(|peer| support.pairedDeviceSession(peer)).transpose()?;
    let mut reply = json!({"kind":KIND, "action":q.action, "nodeId":local,
        "caller":origin.unwrap_or(local), "archived":q.archived, "thread":q.thread});
    let desktop = q.action == "desktop";
    let thread = q.thread.clone();
    let context = handler.getContext();
    let scheduler = context.hostRuntimeTaskSchedulerHost.ok_or(UNAVAILABLE)?;
    let runtime = context.managedRuntimeHost.ok_or(UNAVAILABLE)?;
    let clock = scheduler.clone();
    let lock = READER.try_lock().map_err(|_| "Codex history is busy. Retry shortly.")?;
    let (tx, rx) = oneshot::channel();
    scheduler.scheduleHostRuntimeTask("moss-codex-history", Box::new(move || {
        let _guard = lock;
        if !tx.is_closed() {
            let _ = tx.send(read(runtime.as_ref(), clock, &q).and_then(|(account, page)| {
                let window = if desktop {
                    Some(runtime.codex_desktop().map_err(|e| e.message)?)
                } else {
                    None
                };
                Ok((account, page, window))
            }));
        }
    })).map_err(|_| UNAVAILABLE)?;
    let (account, page, window) = rx.await.map_err(|_| UNAVAILABLE)??;
    let check_access = {
        let owner = local.to_owned();
        let peer = origin.map(str::to_owned);
        move || -> Result<(), String> {
            check_node(&host, &owner, peer.as_deref())?;
            if let (Some(peer), Some(session)) = (&peer, &pairing) {
                if &support.pairedDeviceSession(peer)? != session { return Err(DENIED.into()); }
            }
            Ok(())
        }
    };
    check_access()?;
    if desktop {
        let window = window.ok_or(WINDOW_ENDED)?;
        let thread = thread.ok_or(INVALID)?;
        let check_access = Arc::new(check_access);
        let open_access = check_access.clone();
        let (tx, rx) = oneshot::channel();
        scheduler.scheduleHostRuntimeTask("moss-codex-open", Box::new(move || {
            if tx.is_closed() { return; }
            let result = (|| -> Result<_, String> {
                open_access()?;
                window.open_thread(&thread).map_err(|e| e.message)?;
                Ok(window)
            })();
            let _ = tx.send(result);
        })).map_err(|_| UNAVAILABLE)?;
        let window = rx.await.map_err(|_| UNAVAILABLE)??;
        check_access()?;
        if let Some(peer) = origin {
            let source = context.uiAutomationHost.ok_or(WINDOW_ENDED)?;
            let key = agent_surface::bind(window, &source, scheduler, peer.to_owned(), move || {
                check_access().is_ok()
            })?;
            reply["surface"] = json!(key);
        }
        reply["account"] = json!(account);
        reply["opened"] = json!(true);
    } else {
        reply["account"] = json!(account);
        reply["page"] = page;
    }
    Ok(reply)
}

#[path = "MossCodexReader.rs"]
mod reader;
use reader::read;

#[test]
fn window_control_does_not_accept_caller_supplied_scope() {
    let command = json!({"kind":KIND, "action":"grant_desktop", "nodeId":"source", "peer":"reader"});
    assert!(Query::parse(&command).is_err());
    let mut open = json!({"kind":KIND, "action":"desktop", "nodeId":"source",
        "account":"a".repeat(64), "thread": uuid::Uuid::new_v4().to_string()});
    assert!(Query::parse(&open).is_ok());
    for field in ["peer", "windowId", "uri", "cursor", "method"] {
        let mut bad = open.clone();
        bad[field] = json!("unexpected");
        assert!(Query::parse(&bad).is_err());
    }
    open["archived"] = json!(true);
    assert!(Query::parse(&open).is_err());
}
