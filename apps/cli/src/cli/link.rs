use super::{cli_json_mode, emit_cli_json};
use crate::{create_cli_core_application, create_cli_core_application_configured};
use operit_providers::chat::EnhancedAIService::EnhancedAIService;
use operit_runtime::core::chat::ChatRuntimeSlot::ChatRuntimeSlot;
use std::{
    io::{self, Write},
    sync::Arc,
    time::Duration,
};

mod diagnostics;
mod terminal;
use diagnostics::{execute_link_edge_call_command, execute_link_stream_probe_command};
use terminal::{run_link_pair, run_link_qr, run_link_qr_inner, run_link_session_inner};

/// Borrows a live Core's handles without owning or shutting down its lifecycle.
#[derive(Clone)]
pub(crate) struct LinkCommandContext {
    client: Arc<operit_proxy_local::LocalCoreProxy>,
    router: operit_node_runtime::CoreNodeRouter::CoreNodeRouter,
    service: operit_node_runtime::RuntimeRemoteLinkService::RuntimeRemoteLinkService,
}

impl LinkCommandContext {
    /// Shares the exact service, router and preferences owned by this application.
    pub(crate) fn new(application: &operit_core_application::CoreApplication) -> Self {
        Self {
            client: application.localClient(),
            router: application.nodeRouter(),
            service: application.accessServices(),
        }
    }
}

/// Executes one command with explicit output owned by this invocation.
pub(crate) async fn execute_owned_link_command(
    context: &LinkCommandContext,
    args: &[String],
    json: bool,
) -> Result<String, String> {
    match args.first().map(String::as_str) {
        Some("edge-call" | "stream-probe") => {
            let mut output = operit_command_core::CoreCommandOutput::new();
            output.setJsonMode(json);
            if args[0] == "edge-call" {
                execute_link_edge_call_command(context, &args[1..], &mut output).await?;
            } else {
                Box::pin(execute_link_stream_probe_command(
                    context,
                    &args[1..],
                    &mut output,
                ))
                .await?;
            }
            output.finalizeJson()?;
            Ok(output.stdout)
        }
        _ => {
            let shared = operit_command_core::link::LinkCommandContext::new(
                context.service.clone(),
                context.client.coreNodeLocalRuntime(),
                context.router.clone(),
            );
            operit_command_core::link::run_link_command(&shared, args, json).await
        }
    }
}

/// Routes management to the identity owner before opening any local storage.
pub(crate) async fn run_link_command(args: &[String]) -> Result<(), String> {
    if args.is_empty() || args == ["help"] {
        print_link_usage();
        return Ok(());
    }
    match args.first().map(String::as_str) {
        Some("pair") => return Box::pin(run_link_pair(&args[1..])).await,
        Some("qr") => return Box::pin(run_link_qr(&args[1..])).await,
        Some("listen") => return Box::pin(run_link_owner("listen", &args[1..])).await,
        Some("session") => return Box::pin(run_link_session(&args[1..])).await,
        _ => {}
    }
    if let Some(result) = crate::gateway::owner_link_command(args, cli_json_mode()).await {
        ::std::print!("{}", result?);
        return Ok(());
    }
    let _owner = crate::gateway::OwnerGuard::acquire("cli")?;
    let application = Box::pin(create_cli_core_application("client")).await?;
    let result = Box::pin(execute_owned_link_command(
        &LinkCommandContext::new(&application),
        args,
        cli_json_mode(),
    ))
    .await;
    application.shutdown().await;
    ::std::print!("{}", result?);
    Ok(())
}

/// Runs one terminal management action through the shared command handler.
async fn print_shared_link_command(
    context: &LinkCommandContext,
    args: &[String],
) -> Result<(), String> {
    let result = execute_owned_link_command(context, args, cli_json_mode()).await?;
    println!("{}", result.trim_end());
    Ok(())
}

/// Decodes a shared command result for terminal-only interaction and rendering.
async fn shared_link_result<T: serde::de::DeserializeOwned>(
    context: &LinkCommandContext,
    args: Vec<String>,
) -> Result<T, String> {
    let output = execute_owned_link_command(context, &args, true).await?;
    serde_json::from_str(&output).map_err(|error| error.to_string())
}

/// Owns one identity for the whole listener lifetime and publishes its management endpoint.
async fn run_link_owner(mode: &str, args: &[String]) -> Result<(), String> {
    let mut owner = crate::gateway::OwnerGuard::acquire(mode)?;
    let deviceName = if mode == "session" {
        "session"
    } else {
        "server"
    };
    let application = Box::pin(create_cli_core_application_configured(
        deviceName,
        configure_link_core,
    ))
    .await?;
    let result = async {
        owner.refresh_log_path()?;
        let server = crate::gateway::ControlServer::bind(&mut owner, &application)?;
        let shutdown = server.shutdown_token();
        let mut stopped = shutdown.subscribe();
        let context = LinkCommandContext::new(&application);
        tokio::task::LocalSet::new().run_until(async {
            let mut serverTask = server.spawn_local();
            let command = async {
                match mode {
                    "listen" => Box::pin(run_node_listen(&context, args)).await,
                    "session" => Box::pin(run_link_session_inner(&context, args)).await,
                    "qr" => Box::pin(run_link_qr_inner(&context, args)).await,
                    _ => Err("Unknown listener owner mode".into()),
                }
            };
            let result = tokio::select! {
                biased;
                _ = stopped.wait_for(|value| *value) => Ok(()),
                result = command => result,
                result = crate::host::daemon::termination_signal() => result.map_err(|error| error.to_string()),
                result = &mut serverTask => Err(format!("Link control server stopped: {result:?}")),
            };
            shutdown.send_replace(true);
            if !serverTask.is_finished() { let _ = tokio::time::timeout(Duration::from_secs(5), serverTask).await; }
            result
        }).await
    }.await;
    application.shutdown().await;
    result
}

/// Starts the shared listener and extracts the CLI-only lifetime option.
async fn start_node_listener(
    application: &LinkCommandContext,
    args: &[String],
) -> Result<Option<u64>, String> {
    let mut command = vec!["listen".to_string()];
    let mut duration = None;
    let mut args = args.iter();
    while let Some(arg) = args.next() {
        if arg == "--duration-ms" {
            let value = args.next().ok_or("Missing value for --duration-ms")?;
            duration = Some(value.parse::<u64>().map_err(|error| error.to_string())?);
        } else {
            command.push(arg.clone());
        }
    }
    print_shared_link_command(application, &command).await?;
    io::stdout().flush().map_err(|error| error.to_string())?;
    Ok(duration)
}

/// Keeps the identity's listener active until its explicit stop condition.
async fn run_node_listen(application: &LinkCommandContext, args: &[String]) -> Result<(), String> {
    let duration = start_node_listener(application, args).await?;
    // 本机验证码通过普通管理命令 `link prompts` 查看，不放入匿名协议响应。
    match duration {
        Some(ms) => application
            .client
            .hostManager()
            .hostRuntimeTaskSchedulerHost
            .as_ref()
            .ok_or("Host task scheduler missing")?
            .waitForHostRuntimeDelay(ms)
            .await
            .map_err(|e| e.to_string())?,
        None => tokio::signal::ctrl_c().await.map_err(|e| e.to_string())?,
    }
    application.service.stopListening().await?;
    Ok(())
}

/// One live Core application for interactive network management. No per-command
/// restart, hidden approval, or private test storage path/protocol.
async fn run_link_session(args: &[String]) -> Result<(), String> {
    if args.iter().any(|arg| arg == "--duration-ms") {
        return Err("link session does not accept --duration-ms; use quit or Ctrl-C".into());
    }
    Box::pin(run_link_owner("session", args)).await
}

/// Configures the local client before the CLI Link server shares it through the Core tree.
fn configure_link_core(core: &mut operit_proxy_local::LocalCoreProxy) -> Result<(), String> {
    {
        let application = core.localApplicationMut();
        let enhanced_ai_service = EnhancedAIService::new(
            application.toolHandler.clone(),
            application.providerRuntimeContext.clone(),
        );
        let mut holder = application
            .chatRuntimeHolder
            .try_lock()
            .map_err(|_| "Chat runtime holder is busy".to_string())?;
        holder.getCore(ChatRuntimeSlot::MAIN).enhancedAiService = Some(enhanced_ai_service);
    }
    // Link server tool calls share the gateway's chat-scoped approval flow.
    crate::gateway::install_chat_permission_requester(core);
    Ok(())
}

/// Prints Link command usage in the selected output format.
pub(crate) fn print_link_usage() {
    if cli_json_mode() {
        emit_cli_json(
            serde_json::json!({ "usage": "operit2 cli link <discover|qr|pair|unpair|peers|prompts|listen|session|space|doctor|control|stream-probe|edge-call>" }),
        );
        return;
    }
    println!("operit2 cli link pair [device-name|connection-code]  # discover, choose device, enter six-digit code");
    println!("operit2 cli link discover [--timeout-ms <ms>]");
    println!("operit2 cli link code | inspect <connection-code>");
    println!("operit2 cli link pair-start <node-id> <address> | pair-code <connection-code>");
    println!("operit2 cli link pair-finish <pairing-id> <code> | pair-cancel <pairing-id>");
    println!("operit2 cli link connect <node-id>  # wait for the existing pairing's authenticated channel");
    println!("operit2 cli link endpoint-set <node-id> <address>  # save a domain or changed IP without pairing again");
    println!("operit2 cli link host show | set <PeerHostConfig JSON> | stop");
    println!("operit2 cli link qr [http|ws|tcp] [--bind <host:port>] [--no-discovery]  # terminal QR; reuses gateway/TUI when running");
    println!("  In a live link session: qr | pair [device-name|connection-code] | confirm <six-digit-code> | pair-cancel");
    println!("operit2 cli link doctor [--repair]  # shared-Space health diagnosis and repair");
    println!("operit2 cli link unpair [device-name|number] | peers | prompts");
    println!("operit2 cli link listen <http|ws|tcp|serial|bluetooth> [--automatic-port|--fixed-port] [--bind <host:port>]");
    println!("operit2 cli link space <show|topology|status <device-name>|rename <name>|join [device-name|number]|disconnect <device-name>|admit <device-name>|remove <device-name>|leave>");
    println!("operit2 cli link space device-name <name>  # rename this device");
    println!("operit2 cli link space user-name <name>  # publish the current device's user name");
    println!("operit2 cli link space requests <incoming|outgoing> | refresh [space-name|number] | cancel [space-name|number]");
    println!("operit2 cli link space approve|reject [device-name|number] | sync  # a single pending request is selected automatically");
    println!("operit2 cli link space preferences <node-id> | preference-set <node-id> <key> <JSON> | preference-delete <node-id> <key>");
    println!("operit2 cli link session <http|ws|tcp> [--automatic-port|--fixed-port] [--bind <host:port>] [--no-discovery]  # live interactive management");
    println!("operit2 cli link control <show|bootstrap|audit|identity|device|policy>");
    println!("  identity list|define <name> <all|audit|relay|storage|execute|view|manage-identities|assign-identity|approve|join>...|set <device-name> <identity-name>|clear <device-name>");
    println!("  device list|admit <device-name>|remove <device-name>|disconnect <device-name>");
    println!("operit2 cli link stream-probe <node-id>");
    println!("operit2 cli link edge-call <device> <edge-target> <method> [json-args]");
}

#[cfg(test)]
mod session_command_tests {
    use super::terminal::parse_session_command;
    use super::*;
    use operit_command_core::link::select_link_choice;

    /// Link routing must not embed every control request's Core state machine on the thread stack.
    #[test]
    fn listener_command_future_has_a_bounded_stack_frame() {
        let args = vec!["listen".to_string(), "tcp".to_string()];
        let command = run_link_command(&args);
        let size = std::mem::size_of_val(&command);
        eprintln!(
            "Link command: {size}; owner: {}; Core startup: {}; root: {}; main: {}",
            std::mem::size_of_val(&run_link_owner("listen", &args)),
            std::mem::size_of_val(&create_cli_core_application_configured(
                "server",
                configure_link_core
            )),
            std::mem::size_of_val(&super::super::run_cli_root(&args)),
            std::mem::size_of_val(&crate::run())
        );
        assert!(
            size < 16 * 1024,
            "Link command future occupies {size} stack bytes"
        );
        assert!(
            std::mem::size_of_val(&crate::run()) < 1024,
            "Root dispatch must not embed every subcommand state machine"
        );
    }

    #[test]
    fn single_candidate_needs_no_selector_but_multiple_candidates_do() {
        assert_eq!(select_link_choice(&["Phone"], None, "device").unwrap(), 0);
        let error = select_link_choice(&["Phone", "Server"], None, "device").unwrap_err();
        assert!(error.contains("1. Phone") && error.contains("2. Server"));
        assert!(select_link_choice(&[], None, "device").is_err());
    }

    #[test]
    fn duplicate_and_numeric_names_cannot_silently_select_another_device() {
        assert!(select_link_choice(&["Phone", "Phone"], Some("Phone"), "device").is_err());
        assert_eq!(
            select_link_choice(&["Phone", "Phone"], Some("2"), "device").unwrap(),
            1
        );
        assert_eq!(
            select_link_choice(&["Server", "1"], Some("1"), "device").unwrap(),
            1
        );
        for selector in ["0", "3", "unknown", "-1"] {
            assert!(select_link_choice(&["Phone", "Server"], Some(selector), "device").is_err());
        }
    }

    #[test]
    fn accepts_simple_commands_and_json_arguments_with_spaces() {
        assert_eq!(
            parse_session_command("space requests incoming").unwrap(),
            vec!["space", "requests", "incoming"]
        );
        assert_eq!(
            parse_session_command(r#"["space", "rename", "My Space"]"#).unwrap(),
            vec!["space", "rename", "My Space"]
        );
        assert!(parse_session_command("  ").unwrap().is_empty());
    }

    #[test]
    fn invalid_json_or_non_string_arguments_are_rejected() {
        assert!(parse_session_command("[broken").is_err());
        assert!(parse_session_command(r#"["space", 1]"#).is_err());
    }
}
