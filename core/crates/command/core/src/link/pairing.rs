use super::{
    selection::{select_link_choice, select_link_reference},
    LinkCommandContext,
};
use crate::CoreCommandOutput;
use operit_node_runtime::{
    NodeServices::PendingPairing, RuntimeRemoteLinkService::RuntimeRemoteLinkService,
};
use serde_json::json;

/// Executes pairing transactions and endpoint edits against the current Core.
pub(super) async fn run(
    context: &LinkCommandContext,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let service = &context.service;
    let value = match args {
        [command] if command == "code" => json!({
            "connectionCode": service.peerConnectionCode().await.map_err(|error| error.to_string())?
        }),
        [command, code] if command == "inspect" => json!(service
            .inspectPeerConnectionCode(code.clone())
            .map_err(|error| error.to_string())?),
        [command] if command == "pair-discover" => json!(service.discoverPeers(2000).await?),
        [command, rest @ ..] if command == "pair-start" => json!(start(service, rest).await?),
        [command, code] if command == "pair-code" => json!(service
            .startPairingFromCode(code.clone())
            .await
            .map_err(|error| error.to_string())?),
        [command, id, code] if command == "pair-finish" => json!(service
            .finishPairing(id.clone(), code.clone())
            .await
            .map_err(|error| error.to_string())?),
        [command, id] if command == "pair-cancel" => {
            service
                .cancelPairing(id.clone())
                .await
                .map_err(|error| error.to_string())?;
            json!({"cancelled": true})
        }
        [command, node] if command == "connect" => {
            context
                .router
                .nodeServices()?
                .peers()
                .connectPeer(node)
                .await
                .map_err(|error| error.to_string())?;
            json!({"connected": true, "nodeId": node})
        }
        [command, node, address] if command == "endpoint-set" => {
            service
                .updatePairedDeviceEndpoint(node.clone(), address.clone(), None)
                .await
                .map_err(|error| error.to_string())?;
            json!({"updated": true, "nodeId": node})
        }
        [command, ..] if matches!(command.as_str(), "peers" | "prompts" | "unpair") => {
            return list_or_remove(
                context.router.nodeServices()?.peers().as_ref(),
                args,
                output,
            )
            .await
        }
        _ => return Err("Invalid pairing command. Use link help for arguments.".into()),
    };
    output.writeJson(value);
    Ok(())
}

/// Starts a transaction from explicit coordinates or one discovered device selection.
async fn start(
    service: &RuntimeRemoteLinkService,
    args: &[String],
) -> Result<PendingPairing, String> {
    let (node, address) = match args {
        [node, address] => (node.clone(), address.clone()),
        [] | [_] => {
            let peers = service.discoverPeers(2000).await?;
            let choices: Vec<_> = peers.iter().map(|peer| peer.displayName.as_str()).collect();
            let index = select_link_choice(&choices, args.first().map(String::as_str), "device")?;
            (peers[index].nodeId.clone(), peers[index].address.clone())
        }
        _ => return Err("usage: link pair-start [device-name | node-id address]".into()),
    };
    service
        .startPairing(node, address, None)
        .await
        .map_err(|error| error.to_string())
}

/// Lists typed peer records or revokes the selected pairing without parsing its serialized output.
async fn list_or_remove(
    service: &dyn operit_node_runtime::RuntimePeerService::RuntimePeerService,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let value = match args {
        [command] if command == "peers" => {
            let peers = service.pairedPeers().map_err(|error| error.to_string())?;
            if peers.is_empty() {
                output.push_stdout_line("No devices");
            }
            for (index, peer) in peers.iter().enumerate() {
                output.push_stdout_line(format!("{}. {}", index + 1, peer.displayName));
            }
            json!(peers)
        }
        [command] if command == "prompts" => {
            let prompts = service
                .pairingPrompts()
                .map_err(|error| error.to_string())?;
            if prompts.is_empty() {
                output.push_stdout_line("No devices");
            }
            for (index, prompt) in prompts.iter().enumerate() {
                output.push_stdout_line(format!(
                    "{}. {} · code: {}",
                    index + 1,
                    prompt.displayName,
                    prompt.confirmationCode
                ));
            }
            json!(prompts)
        }
        [command, rest @ ..] if command == "unpair" && rest.len() <= 1 => {
            let peers = service.pairedPeers().map_err(|error| error.to_string())?;
            let choices: Vec<_> = peers
                .iter()
                .map(|peer| (peer.nodeId.as_str(), peer.displayName.as_str()))
                .collect();
            let index =
                select_link_reference(&choices, rest.first().map(String::as_str), "paired device")?;
            let peer = &peers[index];
            service
                .removePairedPeer(&peer.nodeId)
                .await
                .map_err(|error| error.to_string())?;
            output.push_stdout_line(format!("Removed {}", peer.displayName));
            json!({"removed": peer.displayName})
        }
        _ => return Err("usage: link peers | prompts | unpair [device]".into()),
    };
    output.setJsonStdout(value);
    Ok(())
}

/// Runs discovery on the active Host with an explicit, bounded scan duration.
pub(super) async fn discover(
    service: &RuntimeRemoteLinkService,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let timeout = match args {
        [] => 2000,
        [flag, value] if flag == "--timeout-ms" => {
            value.parse::<u64>().map_err(|error| error.to_string())?
        }
        _ => return Err("usage: link discover [--timeout-ms <ms>]".into()),
    };
    let peers = service.discoverPeers(timeout).await?;
    for peer in &peers {
        output.push_stdout_line(format!(
            "{} — {} ({})",
            peer.displayName, peer.address, peer.nodeId
        ));
    }
    output.setJsonStdout(json!({"peers": peers}));
    Ok(())
}
