//! Remote calls and stream diagnostics owned by the CLI frontend.
use super::LinkCommandContext;
use crate::cli::network_control_ui::network_device_id;
use operit_command_core::CoreCommandOutput;
use operit_link::{
    CoreEvent, CoreEventKind, CoreEventStream, CoreLinkSharedClient, CoreStreamDescriptor,
    CoreValue, CoreWatchRequest, CORE_STREAM_TARGET,
};
use operit_model::ChatMessage::ChatMessage;
use operit_store::CoreNodeBindingStore::CoreNodeBindingStore;
use operit_util::MarkdownRenderStream::MarkdownStreamEvent;
use std::{
    collections::BTreeMap,
    time::{Duration, SystemTime, UNIX_EPOCH},
};
use tokio::time::timeout;

/// Calls an authenticated remote device and records its structured result.
pub(super) async fn execute_link_edge_call_command(
    coreApplication: &LinkCommandContext,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    const USAGE: &str =
        "usage: operit2 cli link edge-call <device> <edge-target> <method> [json-args]";
    if !(3..=4).contains(&args.len())
        || !args[1].starts_with("edge.")
        || args[1] == "edge.plugins"
        || args[1].chars().any(char::is_whitespace)
        || args[2].is_empty()
        || args[2].chars().any(char::is_whitespace)
    {
        return Err(USAGE.into());
    }
    let device = &args[0];
    let topology = coreApplication.service.deviceSpaceTopology()?;
    let deviceId = network_device_id(&topology, device)?;
    // Restored credentials are not yet an authenticated online route. Give the
    // runtime's existing availability worker time to establish it; do not bypass
    // routing/Space policy or depend on the business persistence sync worker.
    let router = coreApplication.router.clone();
    tokio::time::timeout(Duration::from_secs(8), async {
        let peers = coreApplication.router.nodeServices()?.peers();
        let mut changes = peers.subscribePeerChanges();
        loop {
            if router.nodeIsReachable(&deviceId)? {
                return Ok::<_, String>(());
            }
            changes.recv().await.map_err(|error| error.to_string())?;
        }
    })
    .await
    .map_err(|_| format!("Device did not become reachable: {deviceId}"))??;
    let client = operit_node_runtime::NodeClient::NodeClient::new(router, deviceId);
    let value: serde_json::Value =
        serde_json::from_str(args.get(3).map(String::as_str).unwrap_or("{}"))
            .map_err(|error| error.to_string())?;
    let request = operit_link::CoreCallRequest::new(
        operit_link::nextCoreRouteRequestId("edgeCall"),
        &args[1],
        &args[2],
        operit_link::toCoreValue(value).map_err(|error| error.to_string())?,
    );
    let response = operit_link::CoreLinkSharedClient::call(&client, request).await;
    let json: serde_json::Value =
        operit_link::fromCoreValue(response.result.map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    if output.isJsonMode() {
        output.setJsonStdout(json);
    } else {
        output.push_stdout_line(format!(
            "{}",
            serde_json::to_string_pretty(&json).map_err(|error| error.to_string())?
        ));
    }
    Ok(())
}

/// Probes streams on the owner's existing bindings and authenticated channels.
pub(super) async fn execute_link_stream_probe_command(
    coreApplication: &LinkCommandContext,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let json_mode = output.isJsonMode();
    let name = args
        .get(0)
        .ok_or_else(|| "usage: operit2 cli link stream-probe <node-id>".to_string())?;
    let peerNodeId = name.clone();
    let service = &coreApplication.service;
    let space = service.joinPairedDeviceSpace(name.clone()).await?;
    if !json_mode {
        output.push_stdout_line(format!(
            "Probe joined space {name} on {} ({} members)",
            peerNodeId,
            space.members.len()
        ));
    }

    let chatId = format!("route-probe-{}", link_probe_unix_millis());
    CoreNodeBindingStore::new(
        coreApplication
            .client
            .coreNodeLocalRuntime()
            .runtimeStorageHost(),
    )
    .await?
    .create(&chatId, &peerNodeId)
    .await?;
    if !json_mode {
        output.push_stdout_line(format!(
            "Probe binding created for chat {chatId} -> {}",
            peerNodeId
        ));
    }

    let target =
        operit_proxy_local::LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain")
            .ok_or_else(|| "generated object id missing: chatRuntimeHolderMain".to_string())?;
    let flowArgs = CoreValue::Map(BTreeMap::from([
        ("chatId".to_string(), CoreValue::String(chatId.clone())),
        (
            "streamText".to_string(),
            CoreValue::String("rslink-route-probe".to_string()),
        ),
    ]));
    let mut flowStream = coreApplication
        .client
        .watch(CoreWatchRequest::new(
            format!("route-probe-flow-{chatId}"),
            target,
            "routeProbeChatMessagesFlow",
            flowArgs,
        ))
        .await
        .map_err(|error| error.to_string())?;
    let flowEvent = recv_link_probe_event(&mut flowStream, "route probe flow").await?;
    let messages: Vec<ChatMessage> =
        operit_link::fromCoreValue(flowEvent.value.clone()).map_err(|error| error.to_string())?;
    let contentStreamCount = messages
        .iter()
        .filter(|message| message.contentStream.is_some())
        .count();
    if !json_mode {
        output.push_stdout_line(format!(
            "Probe flow event {:?}: {} messages, {} content streams",
            flowEvent.kind,
            messages.len(),
            contentStreamCount
        ));
    }
    if messages.is_empty() || contentStreamCount == 0 {
        return Err("probe flow did not expose a ChatMessage.contentStream".to_string());
    }

    let descriptor = find_core_stream_descriptor(&flowEvent.value)
        .ok_or_else(|| "probe flow did not contain a $coreStream descriptor".to_string())?;
    if !json_mode {
        output.push_stdout_line(format!(
            "Probe stream descriptor {} -> {}.{}",
            descriptor.streamId, descriptor.target, descriptor.propertyName
        ));
    }
    if descriptor.target != CORE_STREAM_TARGET || descriptor.propertyName != "openCoreStream" {
        return Err("probe stream descriptor does not target the Core stream pool".to_string());
    }

    let mut embeddedStream = coreApplication
        .client
        .watch(CoreWatchRequest::new(
            format!("route-probe-embedded-{chatId}"),
            CORE_STREAM_TARGET,
            "openCoreStream",
            descriptor.args.clone(),
        ))
        .await
        .map_err(|error| error.to_string())?;
    let mut changedCount = 0usize;
    let mut completedCount = 0usize;
    let mut chunkText = String::new();
    loop {
        let event =
            recv_link_probe_event(&mut embeddedStream, "route probe embedded stream").await?;
        let markdown: MarkdownStreamEvent =
            operit_link::fromCoreValue(event.value.clone()).map_err(|error| error.to_string())?;
        if !json_mode {
            output.push_stdout_line(format!(
                "Probe stream event {:?}: {} {}",
                event.kind,
                markdown.eventType,
                markdown.value.clone().unwrap_or_default()
            ));
        }
        match event.kind {
            CoreEventKind::Changed => {
                changedCount += 1;
                if markdown.eventType == "chunk" {
                    if let Some(value) = markdown.value {
                        chunkText.push_str(&value);
                    }
                }
            }
            CoreEventKind::Completed => {
                completedCount += 1;
                break;
            }
            CoreEventKind::Snapshot | CoreEventKind::Delta => {}
        }
    }
    if changedCount == 0 || completedCount != 1 {
        return Err(format!(
            "probe embedded stream events invalid: changed={} completed={}",
            changedCount, completedCount
        ));
    }
    if chunkText != "rslink-route-probe / chunk-one / chunk-two" {
        return Err(format!("probe embedded stream chunks invalid: {chunkText}"));
    }
    if json_mode {
        output.setJsonStdout(serde_json::json!({
            "ok": true,
            "space": name,
            "remoteNode": peerNodeId,
            "chatId": chatId,
            "messages": messages.len(),
            "contentStreams": contentStreamCount,
            "changed": changedCount,
            "completed": completedCount,
            "text": chunkText,
        }));
    } else {
        output.push_stdout_line(format!("Probe succeeded: {changedCount} changes, {completedCount} completion, text: {chunkText}"));
    }
    Ok(())
}

/// Requires the next probe event within the bounded diagnostic timeout.
async fn recv_link_probe_event(
    stream: &mut CoreEventStream,
    label: &str,
) -> Result<CoreEvent, String> {
    match timeout(Duration::from_secs(3), stream.recv()).await {
        Ok(Some(event)) => Ok(event),
        Ok(None) => Err(format!("{label} closed before producing an event")),
        Err(_) => Err(format!("{label} did not produce an event in time")),
    }
}

/// Returns the current Unix epoch in milliseconds for unique probe keys.
pub(super) fn link_probe_unix_millis() -> i64 {
    SystemTime::now()
        .duration_since(UNIX_EPOCH)
        .expect("system time must be after UNIX_EPOCH")
        .as_millis() as i64
}

/// Finds the first embedded Core stream descriptor in a structured Link value.
fn find_core_stream_descriptor(value: &CoreValue) -> Option<CoreStreamDescriptor> {
    match value {
        CoreValue::List(values) => values.iter().find_map(find_core_stream_descriptor),
        CoreValue::Map(values) => {
            if let Some(CoreValue::Map(descriptor)) = values.get("$coreStream") {
                return operit_link::fromCoreValue(CoreValue::Map(descriptor.clone())).ok();
            }
            values.values().find_map(find_core_stream_descriptor)
        }
        _ => None,
    }
}
