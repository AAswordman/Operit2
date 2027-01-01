use super::{
    network_control_ui::{network_device_id, network_device_label_by_id},
    selection::select_link_reference,
    LinkCommandContext,
};
use crate::CoreCommandOutput;
use operit_node_runtime::RuntimeRemoteLinkService::{RuntimeRemoteLinkService, SpaceJoinRequest};
use serde_json::{json, Value};
use std::{collections::BTreeMap, sync::Arc};

/// Executes Space commands with one structured result and explicit text output.
pub(super) async fn run(
    context: &LinkCommandContext,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let service = &context.service;
    let value = match args {
        [] => show(service, output)?,
        [command] if command == "show" => show(service, output)?,
        [command] if command == "topology" => {
            output.writeJson(json!(service.deviceSpaceTopology()?));
            return Ok(());
        }
        [command, name] if command == "rename" => {
            let space = service.renameDeviceSpace(name.clone()).await?;
            output.push_stdout_line(format!("Device space renamed to {}", space.spaceName));
            json!(space)
        }
        [command, name] if command == "device-name" => {
            let name = service.renameCurrentDevice(name.clone()).await?;
            output.push_stdout_line(format!("Device renamed to {name}"));
            json!({"deviceName": name})
        }
        [command, name] if command == "user-name" => {
            output.writeJson(json!(service.updateCurrentDeviceUserName(name.clone()).await?));
            return Ok(());
        }
        [command, device] if command == "status" => {
            let (id, label) = paired_device(service, device)?;
            let status = service.pairedDeviceStatus(id).await?;
            output.push_stdout_line(format!("{label}: {status:?}"));
            json!({"status": format!("{status:?}")})
        }
        [command, device] if matches!(command.as_str(), "disconnect" | "admit" | "remove") => {
            change_device(service, command, device, output).await?
        }
        [command, rest @ ..] if command == "join" && rest.len() <= 1 => {
            let peers = context
                .router
                .nodeServices()?
                .peers()
                .pairedPeers()
                .map_err(|error| error.to_string())?;
            let choices: Vec<_> = peers
                .iter()
                .map(|peer| (peer.nodeId.as_str(), peer.displayName.as_str()))
                .collect();
            let index =
                select_link_reference(&choices, rest.first().map(String::as_str), "paired device")?;
            let request = service
                .requestDeviceSpaceJoin(peers[index].nodeId.clone())
                .await?;
            write_join_request(&request, output);
            json!(request)
        }
        [command, direction] if command == "requests" => {
            let requests = match direction.as_str() {
                "incoming" => service.incomingDeviceSpaceJoins().await?,
                "outgoing" => service.outgoingDeviceSpaceJoins().await?,
                _ => return Err("usage: link space requests <incoming|outgoing>".into()),
            };
            if requests.is_empty() {
                output.push_stdout_line("No join requests");
            }
            for request in &requests {
                write_join_request(request, output);
            }
            json!(requests)
        }
        [command, rest @ ..]
            if matches!(command.as_str(), "refresh" | "cancel") && rest.len() <= 1 =>
        {
            let id = outgoing_request(service, rest.first().map(String::as_str)).await?;
            let request = if command == "refresh" {
                service.refreshDeviceSpaceJoin(id).await?
            } else {
                service.cancelDeviceSpaceJoin(id).await?
            };
            write_join_request(&request, output);
            json!(request)
        }
        [command, rest @ ..]
            if matches!(command.as_str(), "approve" | "reject") && rest.len() <= 2 =>
        {
            let (id, version) = approval_request(service, rest).await?;
            let request = service
                .decideDeviceSpaceJoin(id, version, command == "approve")
                .await?;
            write_join_request(&request, output);
            json!(request)
        }
        [command, node] if command == "preferences" => {
            let preferences = service.devicePreferences(node.clone())?;
            output.push_stdout_line(
                serde_json::to_string_pretty(&preferences).map_err(|error| error.to_string())?,
            );
            json!(preferences)
        }
        [command, node, key, value] if command == "preference-set" => {
            let value = serde_json::from_str(value)
                .map_err(|error| format!("Invalid preference JSON: {error}"))?;
            service.setDevicePreference(node.clone(), key.clone(), Some(value)).await?;
            output.push_stdout_line("Device preference updated");
            json!({"updated": true})
        }
        [command, node, key] if command == "preference-delete" => {
            service.setDevicePreference(node.clone(), key.clone(), None).await?;
            output.push_stdout_line("Device preference deleted");
            json!({"updated": true})
        }
        [command] if command == "sync" => {
            let synchronizer =
                operit_node_runtime::SpacePersistenceSyncService::SpacePersistenceSyncService::new(
                    Arc::new(context.runtime.clone()),
                    context.router.clone(),
                    operit_store::CoreSpaceStore::CoreSpaceStore::new(
                        context.runtime.runtimeStorageHost(),
                    ),
                );
            Box::pin(synchronizer.synchronizeOnce()).await?;
            output.push_stdout_line("Space synchronization completed");
            json!({"synchronized": true})
        }
        [command] if command == "leave" => {
            let space = service.leaveDeviceSpace().await?;
            output.push_stdout_line(format!(
                "Left device space; current space: {}",
                space.spaceName
            ));
            json!(space)
        }
        _ => return Err("Invalid space command. Use link help for arguments.".into()),
    };
    output.setJsonStdout(value);
    Ok(())
}

/// Reports the current space without changing membership.
fn show(
    service: &RuntimeRemoteLinkService,
    output: &mut CoreCommandOutput,
) -> Result<Value, String> {
    let space = service.deviceSpace()?;
    output.push_stdout_line(format!("Device space: {}", space.spaceName));
    output.push_stdout_line(format!("Devices: {}", space.members.len()));
    Ok(json!(space))
}

/// Resolves paired strangers as well as members of the current topology.
fn paired_device(
    service: &RuntimeRemoteLinkService,
    device: &str,
) -> Result<(String, String), String> {
    if service.pairedDevicesSnapshot()?.contains_key(device) {
        return Ok((device.to_string(), device.to_string()));
    }
    let topology = service.deviceSpaceTopology()?;
    let id = network_device_id(&topology, device)?;
    let label = network_device_label_by_id(&topology, &id)?;
    Ok((id, label))
}

/// Applies the existing isolation or membership operation after resolving the exact device.
async fn change_device(
    service: &RuntimeRemoteLinkService,
    command: &str,
    device: &str,
    output: &mut CoreCommandOutput,
) -> Result<Value, String> {
    let topology = service.deviceSpaceTopology()?;
    let id = network_device_id(&topology, device)?;
    let label = network_device_label_by_id(&topology, &id)?;
    match command {
        "disconnect" => {
            service.disconnectDeviceSpaceNode(id).await?;
            output.push_stdout_line(format!("Disconnected device {label}; direct links and route transit stay blocked until `space admit`"));
            Ok(json!({"disconnected": true, "restricted": true}))
        }
        "admit" => {
            service.admitDeviceSpaceMember(id).await?;
            output.push_stdout_line(format!("Admitted device {label}; it may connect again"));
            Ok(json!({"admitted": true}))
        }
        "remove" => {
            service.removeDeviceSpaceMember(id).await?;
            output.push_stdout_line(format!(
                "Removed device {label} from the Space and forgot its pairing"
            ));
            Ok(json!({"removed": true}))
        }
        _ => Err("Unknown device operation".into()),
    }
}

/// Selects the latest submission for a target using an exact request ID, name or terminal index.
async fn outgoing_request(
    service: &RuntimeRemoteLinkService,
    selector: Option<&str>,
) -> Result<String, String> {
    let history = service.outgoingDeviceSpaceJoins().await?;
    let mut latest = BTreeMap::new();
    for request in &history {
        latest.insert(&request.targetDeviceId, request);
    }
    let mut requests: Vec<_> = latest.into_values().collect();
    requests.sort_by_key(|request| request.createdAt);
    let choices: Vec<_> = requests
        .iter()
        .map(|request| (request.requestId.as_str(), request.spaceName.as_str()))
        .collect();
    let index = select_link_reference(&choices, selector, "outgoing join request")?;
    Ok(requests[index].requestId.clone())
}

/// Preserves explicit approval versions and resolves interactive selections from the current inbox.
async fn approval_request(
    service: &RuntimeRemoteLinkService,
    args: &[String],
) -> Result<(String, u64), String> {
    if let [id, version] = args {
        return Ok((
            id.clone(),
            version.parse::<u64>().map_err(|error| error.to_string())?,
        ));
    }
    let requests = service.incomingDeviceSpaceJoins().await?;
    let requests: Vec<_> = requests
        .iter()
        .filter(|request| request.canApprove)
        .collect();
    let choices: Vec<_> = requests
        .iter()
        .map(|request| (request.requestId.as_str(), request.applicantName.as_str()))
        .collect();
    let index = select_link_reference(
        &choices,
        args.first().map(String::as_str),
        "join request awaiting your decision",
    )?;
    let request = requests[index];
    Ok((request.requestId.clone(), request.assignmentVersion))
}

/// Formats a join receipt without changing or interpreting its authoritative status.
fn write_join_request(request: &SpaceJoinRequest, output: &mut CoreCommandOutput) {
    let reviewer = request.reviewerName.as_deref().unwrap_or("not assigned");
    output.push_stdout_line(format!(
        "{}: {:?} · Space: {} · reviewer: {reviewer}",
        request.applicantName, request.status, request.spaceName
    ));
}
