#[path = "core/app.rs"]
mod app;
#[path = "input/commands.rs"]
mod commands;
#[path = "compose/mod.rs"]
mod compose;
#[path = "config/mod.rs"]
mod config;
#[path = "diff/mod.rs"]
pub(crate) mod diff;
#[path = "transcript/empty_state.rs"]
mod empty_state;
#[path = "core/focus.rs"]
mod focus;
#[path = "transcript/fold.rs"]
mod fold;
#[path = "transcript/helpers.rs"]
mod helpers;
#[path = "i18n.rs"]
mod i18n;
#[path = "input/input.rs"]
mod input;
#[path = "core/link_proxy_rs.rs"]
mod link_proxy_rs;
#[path = "core/network_control.rs"]
mod network_control;
#[path = "transcript/markdown.rs"]
mod markdown;
#[path = "core/outgoing_joins.rs"]
mod outgoing_joins;
#[path = "input/pending_queue.rs"]
mod pending_queue;
#[path = "core/peer_discovery.rs"]
mod peer_discovery;
#[path = "view/render.rs"]
mod render;
#[path = "view/scrollbar.rs"]
mod scrollbar;
#[path = "transcript/selection.rs"]
mod selection;
#[path = "view/theme.rs"]
mod theme;
#[path = "transcript/transcript.rs"]
mod transcript;
#[path = "transcript/typewriter.rs"]
mod typewriter;

use app::{
    FullUpdateDownloadState, OperitTui, StartupInstallPrompt, StartupInstallState,
    StartupUpdatePrompt, parse_peer_transport,
};
use i18n::TuiLanguage;
use link_proxy_rs::tui_core;
use network_control::TuiNetworkControl;
use operit_node_runtime::NodeServices::{DiscoveredPeer, PairingPrompt, PeerTransport};
use operit_node_runtime::RuntimeRemoteLinkService::{RuntimeRemoteLinkService, SpaceJoinRequest};
use operit_node_runtime::RuntimePeerService::RuntimePeerService;
use operit_core_application::CoreApplication;
use operit_util::AppLogger::AppLogger;
use operit_util::GithubReleaseUtil::{FullUpdateStatus, GithubReleaseUtil};
use std::fs;
use std::io::{self, Write};
use std::path::PathBuf;
use std::sync::{mpsc, Arc};

use crate::core_proxy::CliCoreBackend;
use crate::{parse_shell_args, ShellArgs};

#[derive(Clone, Debug, Default)]
struct TuiLinkStartupArgs {
    /// Transports requested by `--link-listen`; empty means "apply the saved
    /// listener config", which is what desktop startup does.
    listen: Vec<PeerTransport>,
    /// `--no-listen` keeps this session dial-out only without touching the
    /// saved listener config.
    noListen: bool,
    joinNodes: Vec<String>,
}

/// Returns the control-channel spelling for one peer transport.
fn transport_spelling(transport: &PeerTransport) -> &'static str {
    match transport {
        PeerTransport::Http => "http",
        PeerTransport::WebSocket => "ws",
        PeerTransport::Tcp => "tcp",
        PeerTransport::Serial => "serial",
        PeerTransport::Bluetooth => "bluetooth",
    }
}

/// Runs the local TUI directly against the local Core after completing setup.
pub(crate) async fn run_tui_command(args: &[String]) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--help" || arg == "-h") {
        println!("{}", tui_usage_text());
        return Ok(());
    }
    let (shell_args, link_args) = parse_tui_startup_args(args)?;
    // The generated client layer schedules its pumps through the default
    // scheduler static; attached mode has no HostManager, so install the
    // native scheduler directly (the same host the transport fixture uses).
    operit_host_api::HostManager::setDefaultHostRuntimeTaskSchedulerHost(Arc::new(
        operit_host_native_scheduler::NativeHostRuntimeTaskSchedulerHost::new(),
    ));
    // cli/tui 与 core 彻底分离：TUI 是 identity gateway 的客户端。gateway 未
    // 运行时先自动拉起（继承监听与 join 参数）；退出只断开附着，从不停止它。
    let mut gateway_args: Vec<String> = Vec::new();
    if link_args.noListen {
        gateway_args.push("--no-listen".to_string());
    } else if !link_args.listen.is_empty() {
        gateway_args.push("--link-listen".to_string());
        gateway_args.push(
            link_args
                .listen
                .iter()
                .map(transport_spelling)
                .collect::<Vec<_>>()
                .join(","),
        );
    }
    for nodeId in &link_args.joinNodes {
        gateway_args.push("--link-join".to_string());
        gateway_args.push(nodeId.clone());
    }
    crate::gateway::ensure_started(&gateway_args).await?;
    let Some(client) = crate::gateway::GatewayCoreLinkClient::attach().await else {
        return Err("gateway did not become ready; run 'operit2 gateway status'".to_string());
    };
    let gateway_pid = crate::gateway::GatewayCoreLinkClient::attached_owner_pid()
        .await
        .map(|pid| pid.to_string())
        .unwrap_or_else(|| "?".to_string());
    println!("core: attached to gateway (pid {gateway_pid})");
    let language = TuiLanguage::from_environment();
    let (toast_sender, toast_receiver) = mpsc::channel::<String>();
    let (network_event_sender, network_event_receiver) = mpsc::channel::<NetworkUiEvent>();
    let mut core = tui_core(CliCoreBackend::Remote(client.clone()), None);
    let existing_chat_id = if let Some(chat_id) = &shell_args.chatId { Some(chat_id.clone()) }
        else if shell_args.resume {
            let chats = core.chat_runtime_holder_main().chatHistoriesFlowSnapshot().await.map_err(|error| error.to_string())?;
            Some(chats.into_iter().max_by_key(|chat| chat.updatedAt.parse::<i64>().unwrap_or(0))
                .ok_or_else(|| "no previous chat to resume".to_string())?.id)
        } else { None };
    let command = match existing_chat_id {
        Some(chat_id) => vec!["chat".to_string(), "switch".to_string(), chat_id, "--json".to_string()],
        None => shell_args.new_chat_command_args(),
    };
    let output = core.runCoreCommand(&command).await.map_err(|error| error.to_string())?;
    let result: serde_json::Value = serde_json::from_str(&output.stdout).map_err(|error| error.to_string())?;
    let initial_chat_id = result.get("chatId").and_then(serde_json::Value::as_str)
        .ok_or_else(|| "chat initialization did not return a chatId".to_string())?.to_string();
    let startup_install_prompt = build_startup_install_prompt()?;
    // 应用内更新走本地宿主网络栈；附着模式显式跳过（更新仍由本地进程负责，
    // 停止 gateway 后执行 `operit2 cli update`）。
    let startup_update_prompt = if shell_args.updateCurrentVersion.is_some() {
        println!("update prompt skipped in gateway-attached mode");
        None
    } else {
        None
    };
    let startup_workspace_prompt_path = if shell_args.chatId.is_none() && !shell_args.resume {
        Some(
            std::env::current_dir()
                .map_err(|error| error.to_string())?
                .to_string_lossy()
                .replace('\\', "/"),
        )
    } else {
        None
    };
    let network_control = TuiNetworkControl::new(client);
    let mut tui = OperitTui::new(
        core,
        network_control,
        shell_args,
        initial_chat_id,
        language,
        startup_install_prompt,
        startup_update_prompt,
        startup_workspace_prompt_path,
        toast_receiver,
        network_event_receiver,
        network_event_sender.clone(),
    )
    .await?;
    // Attached mode crosses the gateway control channel, so no in-process
    // monitors or LocalSet are needed here; the terminal loop runs directly.
    // The network hub still fetches on demand through the remote surface;
    // live peer-change push events are not part of the attached slice yet.
    // Attached clients return !Send proxy futures; keep the terminal loop on
    // a LocalSet so in-flight spawns (e.g. peer discovery) stay on one thread.
    let result = tokio::task::LocalSet::new()
        .run_until(async move {
            let result = tui.run().await;
            drop(tui);
            result
        })
        .await;
    // Exiting the TUI never stops the gateway; it keeps serving the identity.
    result
}

/// Structured network events the watcher pushes to the TUI event loop.
pub(crate) enum NetworkUiEvent {
    /// A background refresh reached a terminal join status. Applying this
    /// event must not perform another remote call on the terminal loop.
    OutgoingJoinSettled(SpaceJoinRequest),
    /// Snapshots fetched in the background after peer changes or a settled join.
    Snapshot {
        prompts: Vec<PairingPrompt>,
        requests: Option<Vec<SpaceJoinRequest>>,
    },
    /// A background LAN scan finished; the candidate list opens on the loop.
    DiscoveryFinished(Result<Vec<DiscoveredPeer>, String>),
}

/// Fetches change-triggered snapshots off the terminal loop. Peer futures are
/// not Send, so this watcher shares the local executor with the join monitor.
fn spawn_network_ui_events(
    peers: Arc<dyn RuntimePeerService>,
    network: RuntimeRemoteLinkService,
    events: mpsc::Sender<NetworkUiEvent>,
) -> tokio::task::JoinHandle<()> {
    tokio::task::spawn_local(async move {
        let mut changes = peers.subscribePeerChanges();
        loop {
            match changes.recv().await {
                Ok(()) => {}
                // A lagged receiver recovers on the next recv; only a stopped
                // peer service ends the watcher.
                Err(tokio::sync::broadcast::error::RecvError::Lagged(_)) => {}
                Err(tokio::sync::broadcast::error::RecvError::Closed) => break,
            }
            if events
                .send(outgoing_joins::network_snapshot(&network).await)
                .is_err()
            {
                break;
            }
        }
    })
}

/// Creates the toast host that feeds the active TUI event loop.
fn tui_toast_host(sender: mpsc::Sender<String>) -> Arc<dyn operit_host_api::ToastHost> {
    Arc::new(move |message: &str| {
        sender.send(message.to_string()).map_err(|error| {
            operit_host_api::HostError::new(format!("TUI toast delivery failed: {error}"))
        })
    })
}

/// Returns the TUI startup usage text, shared by `tui --help` and argument
/// parsing errors.
fn tui_usage_text() -> &'static str {
    "usage: operit2 tui [--link-listen <http|ws|tcp|serial|bluetooth>[,<transport>...]] [--no-listen] [--link-join <node-id>] [--chat <chat-id>] [--resume] [--source <chat-id>] [--input <json-object>] [--update-current-version <version>]"
}

/// Splits TUI Link startup arguments from normal shell startup arguments.
fn parse_tui_startup_args(args: &[String]) -> Result<(ShellArgs, TuiLinkStartupArgs), String> {
    let usage = tui_usage_text();
    let mut shell_arg_tokens = Vec::new();
    let mut link_args = TuiLinkStartupArgs::default();
    let mut index = 0;
    while index < args.len() {
        match args[index].as_str() {
            "--link-listen" => {
                index += 1;
                let value = args.get(index).ok_or_else(|| usage.to_string())?;
                // A comma-separated list matches the `link listen` spelling, so
                // one flag can replace the whole exposed transport set.
                for spelling in value.split(',') {
                    let transport =
                        parse_peer_transport(spelling.trim()).map_err(|_| usage.to_string())?;
                    if !link_args.listen.contains(&transport) {
                        link_args.listen.push(transport);
                    }
                }
            }
            "--no-listen" => link_args.noListen = true,
            "--link-join" => {
                index += 1;
                link_args
                    .joinNodes
                    .push(args.get(index).ok_or_else(|| usage.to_string())?.clone());
            }
            value => shell_arg_tokens.push(value.to_string()),
        }
        index += 1;
    }
    if link_args.noListen && !link_args.listen.is_empty() {
        return Err(usage.to_string());
    }
    let shell_args = parse_shell_args(&shell_arg_tokens).map_err(|_| usage.to_string())?;
    Ok((shell_args, link_args))
}

/// Starts inbound listeners the way desktop startup does: the saved listener
/// config applies on every launch, and `--link-listen` replaces it before
/// starting. Only the explicit flag can fail the launch; automatic startup
/// degrades to a status warning so a busy port or a second instance never
/// blocks the terminal. `--no-listen` keeps the session dial-out only.
async fn start_tui_listeners(
    core_application: &CoreApplication,
    link_args: &TuiLinkStartupArgs,
    toast_sender: &mpsc::Sender<String>,
) -> Result<(), String> {
    if link_args.noListen {
        return Ok(());
    }
    let services = core_application.accessServices();
    let explicit = !link_args.listen.is_empty();
    let transports = if explicit {
        let mut config = services.localHostConfig()?.ok_or("Node listener preferences are not initialized")?;
        config.transports = link_args.listen.clone();
        config.updatedAt = operit_host_api::TimeUtils::currentTimeMillis();
        services.saveLocalHostConfig(config)?;
        link_args.listen.clone()
    } else {
        let Some(config) = services.localHostConfig()? else {
            return Ok(());
        };
        let capabilities = services.listenerCapabilities()?;
        saved_listener_transports(&config.transports, &capabilities.transports)
    };
    if transports.is_empty() && services.localHostConfig()?.is_none_or(|config| config.discovery.is_none()) && services.relayServer()?.is_empty() {
        return Ok(());
    }
    match services.startListening(transports).await {
        Ok(()) => Ok(()),
        Err(error) if explicit => Err(error),
        Err(error) => {
            AppLogger::w(
                "TuiListener",
                &format!("automatic listener start failed: {error}"),
            );
            let _ = toast_sender.send(format!("listener start failed: {error}"));
            Ok(())
        }
    }
}

/// Keeps saved transports this Host can actually open, in saved order and
/// without duplicates; unsupported spellings are dropped like desktop startup.
fn saved_listener_transports(
    saved: &[PeerTransport],
    supported: &[PeerTransport],
) -> Vec<PeerTransport> {
    let mut transports = Vec::new();
    for transport in saved {
        if supported.contains(transport) && !transports.contains(transport) {
            transports.push(*transport);
        }
    }
    transports
}

/// Joins configured paired device spaces inside the TUI Core process.
async fn join_tui_paired_nodes(
    core_application: &CoreApplication,
    link_args: &TuiLinkStartupArgs,
) -> Result<(), String> {
    let service = core_application.accessServices();
    for nodeId in &link_args.joinNodes {
        let space = service.joinPairedDeviceSpace(nodeId.clone()).await?;
        println!(
            "tui link joined node={} space={} members={}",
            nodeId,
            space.spaceName,
            space.members.len()
        );
    }
    Ok(())
}

fn build_startup_install_prompt() -> Result<Option<StartupInstallPrompt>, String> {
    if crate::cli::cli_is_installed()? {
        return Ok(None);
    }
    if startup_install_prompt_declined()? {
        return Ok(None);
    }
    Ok(Some(StartupInstallPrompt {
        install_selected: true,
        state: StartupInstallState::Ready,
        progress_rx: None,
    }))
}

fn startup_install_prompt_declined_path() -> PathBuf {
    crate::client_paths::client_root_dir().join("startup_install_prompt_declined")
}

fn startup_install_prompt_declined() -> Result<bool, String> {
    match fs::metadata(startup_install_prompt_declined_path()) {
        Ok(metadata) => Ok(metadata.is_file()),
        Err(error) if error.kind() == io::ErrorKind::NotFound => Ok(false),
        Err(error) => Err(error.to_string()),
    }
}

pub(crate) fn mark_startup_install_prompt_declined() -> Result<(), String> {
    let path = startup_install_prompt_declined_path();
    let parent = path
        .parent()
        .ok_or_else(|| format!("invalid path: {}", path.display()))?;
    fs::create_dir_all(parent).map_err(|error| error.to_string())?;
    fs::write(path, b"declined\n").map_err(|error| error.to_string())
}

async fn build_startup_update_prompt(
    current_version_override: Option<&str>,
) -> Result<Option<StartupUpdatePrompt>, String> {
    let target = crate::cli::host_ops::cli_update_target()?;
    let current_version = current_version_override.unwrap_or(env!("CARGO_PKG_VERSION"));
    let status = match GithubReleaseUtil::checkForFullUpdate(current_version, target).await {
        Ok(status) => status,
        Err(_) => return Ok(None),
    };
    match status {
        FullUpdateStatus::Available(release_info) => Ok(Some(StartupUpdatePrompt {
            release_info: Some(release_info),
            download_selected: true,
            download_state: FullUpdateDownloadState::Ready,
            progress_rx: None,
        })),
        FullUpdateStatus::UpToDate => Ok(None),
    }
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn link_listen_takes_a_comma_separated_transport_list() {
        let (shell_args, link_args) = parse_tui_startup_args(&[
            "--link-listen".to_string(),
            "http, ws".to_string(),
            "--resume".to_string(),
        ])
        .expect("comma-separated transports must parse");
        assert_eq!(
            link_args.listen,
            vec![PeerTransport::Http, PeerTransport::WebSocket]
        );
        assert!(!link_args.noListen);
        assert!(link_args.joinNodes.is_empty());
        assert!(shell_args.resume);
    }

    #[test]
    fn link_listen_without_a_value_and_unknown_transports_are_usage_errors() {
        assert_eq!(
            parse_tui_startup_args(&["--link-listen".to_string()]).unwrap_err(),
            tui_usage_text()
        );
        assert_eq!(
            parse_tui_startup_args(&["--link-listen".to_string(), "carrier-pigeon".to_string()])
                .unwrap_err(),
            tui_usage_text()
        );
    }

    #[test]
    fn no_listen_conflicts_with_an_explicit_transport() {
        let (_, link_args) = parse_tui_startup_args(&["--no-listen".to_string()])
            .expect("--no-listen alone must parse");
        assert!(link_args.listen.is_empty());
        assert!(link_args.noListen);
        assert_eq!(
            parse_tui_startup_args(&[
                "--link-listen".to_string(),
                "tcp".to_string(),
                "--no-listen".to_string(),
            ])
            .unwrap_err(),
            tui_usage_text()
        );
    }

    #[test]
    fn saved_transports_keep_saved_order_and_drop_unsupported() {
        let saved = [
            PeerTransport::Tcp,
            PeerTransport::Bluetooth,
            PeerTransport::Http,
            PeerTransport::Tcp,
        ];
        let supported = [
            PeerTransport::Http,
            PeerTransport::WebSocket,
            PeerTransport::Tcp,
        ];
        assert_eq!(
            saved_listener_transports(&saved, &supported),
            vec![PeerTransport::Tcp, PeerTransport::Http]
        );
        assert!(saved_listener_transports(&[], &supported).is_empty());
    }
}
