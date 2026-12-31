use super::LinkCommandContext;
use crate::CoreCommandOutput;
use operit_node_runtime::{
    NodeServices::PeerTransport,
    PeerStateStore::{PeerHostConfig, PeerHostPortMode},
    RuntimeRemoteLinkService::RuntimeRemoteLinkService,
};

/// Stops the current Core's listeners while preserving its identity and pairing records.
pub(super) async fn stop(
    context: &LinkCommandContext,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    context.service.stopListening().await?;
    output.writeJson(serde_json::json!({"stopped": true}));
    Ok(())
}

/// Reads or applies listener preferences through the existing Host-backed peer service.
pub(super) async fn configure(
    context: &LinkCommandContext,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    match args {
        [command] if command == "show" => {
            output.writeJson(serde_json::json!(context.service.localHostConfig()?))
        }
        [command, value] if command == "set" => {
            let config: PeerHostConfig =
                serde_json::from_str(value).map_err(|error| error.to_string())?;
            output.writeJson(serde_json::json!(apply(&context.service, config).await?));
        }
        _ => return Err("usage: link host show | set <PeerHostConfig JSON>".into()),
    }
    Ok(())
}

/// Applies explicit listener options without owning a terminal or process lifetime.
pub(super) async fn start(
    context: &LinkCommandContext,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let mut config = context
        .service
        .localHostConfig()?
        .ok_or("Node listener preferences are not initialized")?;
    let mut transports = Vec::new();
    let mut arguments = args.iter();
    while let Some(argument) = arguments.next() {
        match argument.as_str() {
            "--bind" => {
                config.bindAddress = arguments.next().ok_or("Missing value for --bind")?.clone();
            }
            "--no-discovery" => config.discoveryEnabled = false,
            "--fixed-port" => config.portMode = PeerHostPortMode::Fixed,
            "--automatic-port" => config.portMode = PeerHostPortMode::Automatic,
            value => {
                for mode in value.split(',') {
                    let transport = parse_transport(mode)?;
                    if !transports.contains(&transport) {
                        transports.push(transport);
                    }
                }
            }
        }
    }
    if !transports.is_empty() {
        config.transports = transports;
    }
    if config.transports.is_empty() {
        return Err("Choose at least one listener transport".into());
    }
    config.updatedAt = operit_host_api::TimeUtils::currentTimeMillis();
    let config = apply(&context.service, config).await?;
    output.writeJson(serde_json::json!({
        "listening": true,
        "nodeId": context.router.localNodeId(),
        "bindAddress": config.bindAddress,
        "transports": config.transports,
    }));
    Ok(())
}

/// Applies one complete configuration and returns the actual Host-selected listener address.
async fn apply(
    service: &RuntimeRemoteLinkService,
    config: PeerHostConfig,
) -> Result<PeerHostConfig, String> {
    service.saveLocalHostConfig(config.clone()).await?;
    if config.transports.is_empty() {
        service.stopListening().await?;
    } else {
        service.startListening(config.transports).await?;
    }
    service
        .localHostConfig()?
        .ok_or("Listener config missing after update".into())
}

/// Converts one public transport name without guessing unsupported modes.
fn parse_transport(value: &str) -> Result<PeerTransport, String> {
    match value {
        "http" => Ok(PeerTransport::Http),
        "ws" => Ok(PeerTransport::WebSocket),
        "tcp" => Ok(PeerTransport::Tcp),
        "serial" => Ok(PeerTransport::Serial),
        "bluetooth" => Ok(PeerTransport::Bluetooth),
        _ => Err(format!("Unknown transport: {value}")),
    }
}
