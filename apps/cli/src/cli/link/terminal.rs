//! Interactive pairing, QR rendering and session input for terminal users.
use super::diagnostics::link_probe_unix_millis;
use super::{
    execute_owned_link_command, print_shared_link_command, run_link_owner, shared_link_result,
    start_node_listener, LinkCommandContext,
};
use crate::{
    cli::{cli_json_mode, core_command_error_message, emit_cli_json},
    create_cli_core_application_without_space_sync,
};
use operit_command_core::link::{link_choices, select_link_choice};
use operit_link::{CoreCallRequest, CoreLinkClient, CoreLinkSharedClient, CoreWatchRequest};
use operit_node_runtime::NodeServices::{
    DiscoveredPeer, PairedPeer, PairingPrompt, PendingPairing,
};
use std::{
    io::{self, IsTerminal, Write},
    time::Duration,
};

/// Starts pairing from a terminal selection using the shared command layer.
async fn start_link_pair(
    application: &LinkCommandContext,
    selector: Option<&str>,
    interactive: bool,
) -> Result<PendingPairing, String> {
    let peers: Vec<DiscoveredPeer> =
        shared_link_result(application, vec!["pair-discover".into()]).await?;
    let choices: Vec<_> = peers.iter().map(|peer| peer.displayName.as_str()).collect();
    let input;
    let selector = if interactive && selector.is_none() && choices.len() > 1 {
        eprintln!("Devices:\n{}", link_choices(&choices));
        input = read_link_input("Device number or name: ").await?;
        Some(input.as_str())
    } else {
        selector
    };
    let index = select_link_choice(&choices, selector, "device")?;
    let peer = &peers[index];
    shared_link_result(
        application,
        vec![
            "pair-start".into(),
            peer.nodeId.clone(),
            peer.address.clone(),
        ],
    )
    .await
}

/// Reads on a blocking worker so the pairing handshake can keep serving network traffic.
async fn read_link_input(prompt: &str) -> Result<String, String> {
    eprint!("{prompt}");
    io::stderr().flush().map_err(|error| error.to_string())?;
    tokio::task::spawn_blocking(|| {
        let mut input = String::new();
        io::stdin()
            .read_line(&mut input)
            .map_err(|error| error.to_string())?;
        if input.trim().is_empty() {
            return Err("Pairing cancelled".into());
        }
        Ok(input.trim().to_owned())
    })
    .await
    .map_err(|error| error.to_string())?
}

/// One terminal flow from device selection to six-digit confirmation.
pub(super) async fn run_link_pair(args: &[String]) -> Result<(), String> {
    if args.len() > 1 {
        return Err("usage: operit2 cli link pair [device-name|connection-code]".into());
    }
    if cli_json_mode() || !io::stdin().is_terminal() {
        return Err("link pair needs an interactive terminal; scripts can use link session with pair and confirm".into());
    }
    let operation = if args.is_empty() {
        "pair-discover"
    } else if args[0].trim().starts_with("operit://") {
        "pair-code"
    } else {
        "pair-start"
    };
    let mut command = vec![operation.to_string()];
    command.extend_from_slice(args);
    if let Some(result) = crate::gateway::owner_link_command(&command, true).await {
        let mut output = result?;
        if operation == "pair-code" {
            let peer: PairedPeer =
                serde_json::from_str(&output).map_err(|error| error.to_string())?;
            println!(
                "Paired with {}. Use link space join to request membership.",
                peer.displayName
            );
            return Ok(());
        }
        if operation == "pair-discover" {
            let peers: Vec<DiscoveredPeer> =
                serde_json::from_str(&output).map_err(|error| error.to_string())?;
            let choices: Vec<_> = peers.iter().map(|peer| peer.displayName.as_str()).collect();
            if choices.is_empty() {
                return Err("No devices discovered".into());
            }
            let selection = if choices.len() > 1 {
                eprintln!("{}", link_choices(&choices));
                Some(read_link_input("Device number or name: ").await?)
            } else {
                None
            };
            let index = select_link_choice(&choices, selection.as_deref(), "device")?;
            let command = vec![
                "pair-start".into(),
                peers[index].nodeId.clone(),
                peers[index].address.clone(),
            ];
            output = crate::gateway::owner_link_command(&command, true)
                .await
                .ok_or("The pairing owner stopped")??;
        }
        let pending: PendingPairing =
            serde_json::from_str(&output).map_err(|error| error.to_string())?;
        eprintln!(
            "Pairing with {}. Read the six-digit code on the receiving device.",
            pending.displayName
        );
        let confirmation = async {
            let code = read_link_input("Pairing code (empty to cancel): ").await?;
            let command = vec!["pair-finish".into(), pending.pairingId.clone(), code];
            let output = crate::gateway::owner_link_command(&command, true)
                .await
                .ok_or("The pairing owner stopped")??;
            let peer: PairedPeer =
                serde_json::from_str(&output).map_err(|error| error.to_string())?;
            println!(
                "Paired with {}. Use link space join to request membership.",
                peer.displayName
            );
            Ok(())
        }
        .await;
        if confirmation.is_err() {
            let _ = crate::gateway::owner_link_command(
                &["pair-cancel".into(), pending.pairingId],
                true,
            )
            .await;
        }
        return confirmation;
    }
    let _owner = crate::gateway::OwnerGuard::acquire("cli")?;
    let application = create_cli_core_application_without_space_sync("client").await?;
    let result = async {
        let context = LinkCommandContext::new(&application);
        if let Some(code) = args
            .first()
            .filter(|value| value.trim().starts_with("operit://"))
        {
            let peer: PairedPeer =
                shared_link_result(&context, vec!["pair-code".into(), code.clone()]).await?;
            println!(
                "Paired with {}. Use link space join to request membership.",
                peer.displayName
            );
            return Ok(());
        }
        let pending = start_link_pair(
            &LinkCommandContext::new(&application),
            args.first().map(String::as_str),
            true,
        )
        .await?;
        eprintln!(
            "Pairing with {}. Read the six-digit code on the receiving device (CLI: link prompts).",
            pending.displayName
        );
        let confirmation = async {
            let code = read_link_input("Pairing code (empty to cancel): ").await?;
            shared_link_result::<PairedPeer>(
                &context,
                vec!["pair-finish".into(), pending.pairingId.clone(), code],
            )
            .await
        }
        .await;
        match confirmation {
            Ok(peer) => {
                println!("Paired with {}", peer.displayName);
                println!(
                    "To request Space membership: operit2 cli link space join \"{}\"",
                    peer.displayName
                );
                Ok(())
            }
            Err(error) => {
                let _ = execute_owned_link_command(
                    &context,
                    &["pair-cancel".into(), pending.pairingId.clone()],
                    true,
                )
                .await;
                Err(error)
            }
        }
    }
    .await;
    application.shutdown().await;
    result
}

/// Reuses the current owner, or keeps an explicitly created listener alive until Ctrl-C.
pub(super) async fn run_link_qr(args: &[String]) -> Result<(), String> {
    if let Some(code) = crate::gateway::owner_peer_connection_code().await {
        if !args.is_empty() {
            return Err("A Core is already running. Use 'link qr' without listener options to display its live code.".into());
        }
        return print_connection_qr(&code?);
    }
    Box::pin(run_link_owner("qr", args)).await
}

/// Displays pairing prompts while the same listener serves local management commands.
pub(super) async fn run_link_qr_inner(
    application: &LinkCommandContext,
    args: &[String],
) -> Result<(), String> {
    let mut listenerArgs = args.to_vec();
    if listenerArgs
        .first()
        .map_or(true, |arg| arg.starts_with("--"))
    {
        listenerArgs.insert(0, "http".into());
    }
    let duration = start_node_listener(application, &listenerArgs).await?;
    print_connection_qr(
        &application
            .service
            .peerConnectionCode()
            .await
            .map_err(|error| error.to_string())?,
    )?;
    if !cli_json_mode() {
        eprintln!("Keep this command running while connecting. Press Ctrl-C to stop.");
        eprintln!("The pairing code will appear here when the other device connects.");
    }
    let deadline = async {
        if let Some(ms) = duration {
            tokio::time::sleep(Duration::from_millis(ms)).await;
        } else {
            std::future::pending::<()>().await;
        }
    };
    tokio::pin!(deadline);
    let mut tick = tokio::time::interval(Duration::from_millis(500));
    let mut shown = std::collections::BTreeSet::new();
    loop {
        tokio::select! {
            signal = tokio::signal::ctrl_c() => { signal.map_err(|error| error.to_string())?; break; }
            _ = &mut deadline => break,
            _ = tick.tick() => {
                for prompt in shared_link_result::<Vec<PairingPrompt>>(application, vec!["prompts".into()]).await? {
                    if shown.insert(prompt.pairingId.clone()) {
                        if cli_json_mode() { emit_cli_json(serde_json::json!({"pairingPrompt": prompt})); }
                        else { println!("Pairing: {} ({})   {}", prompt.displayName, prompt.peerNodeId, prompt.confirmationCode); }
                    }
                }
            }
        }
    }
    Ok(())
}

/// Renders the live connection code in the terminal or structured output.
fn print_connection_qr(code: &str) -> Result<(), String> {
    let info = operit_node_runtime::PeerConnectionCode::decode(code, "")
        .map_err(|error| error.to_string())?
        .info;
    if cli_json_mode() {
        emit_cli_json(serde_json::json!({"connectionCode": code, "device": info}));
        return Ok(());
    }
    let rendered = render_connection_qr(code)?;
    println!("{} ({})", info.displayName, info.nodeId);
    if let Ok((width, _)) = crossterm::terminal::size() {
        let needed =
            qrcode::QrCode::with_error_correction_level(code.as_bytes(), qrcode::EcLevel::L)
                .map_err(|error| error.to_string())?
                .width()
                + 8;
        if usize::from(width) < needed {
            eprintln!("Widen the terminal to at least {needed} columns to scan this QR code.");
        }
    }
    print!("{rendered}");
    println!("{code}");
    println!("Scan with Operit → Add device → Scan code → Confirm join. Valid for 5 minutes; administrators approve automatically.");
    io::stdout().flush().map_err(|error| error.to_string())
}

/// Two modules per terminal row. Explicit black/white colors and a four-module quiet zone
/// keep the QR readable in both light and dark terminals.
fn render_connection_qr(code: &str) -> Result<String, String> {
    use qrcode::{types::Color, EcLevel, QrCode};
    let qr = QrCode::with_error_correction_level(code.as_bytes(), EcLevel::L)
        .map_err(|error| error.to_string())?;
    let side = qr.width() + 8;
    let dark = |x: usize, y: usize| {
        x >= 4 && y >= 4 && x < side - 4 && y < side - 4 && qr[(x - 4, y - 4)] == Color::Dark
    };
    let mut output = String::new();
    for y in (0..side).step_by(2) {
        output.push_str("\x1b[30;107m");
        for x in 0..side {
            output.push(match (dark(x, y), dark(x, y + 1)) {
                (false, false) => ' ',
                (true, true) => '█',
                (true, false) => '▀',
                (false, true) => '▄',
            });
        }
        output.push_str("\x1b[0m\n");
    }
    Ok(output)
}

/// Parses terminal input as a command line or an explicit JSON argument array.
pub(super) fn parse_session_command(line: &str) -> Result<Vec<String>, String> {
    if line.trim_start().starts_with('[') {
        serde_json::from_str(line)
            .map_err(|e| format!("Expected a JSON array of command arguments: {e}"))
    } else {
        Ok(line.split_whitespace().map(str::to_owned).collect())
    }
}

/// Reads terminal commands while the existing Core continues serving peer traffic.
pub(super) async fn run_link_session_inner(
    application: &LinkCommandContext,
    args: &[String],
) -> Result<(), String> {
    start_node_listener(application, args).await?;
    if !cli_json_mode() {
        println!("Commands: qr/pair/confirm/pair-cancel/prompts/peers/unpair, space ..., control ..., core ..., quit");
        println!("For arguments containing spaces, enter a JSON array, e.g. [\"space\",\"rename\",\"My Space\"]");
    }
    let (sender, mut receiver) = tokio::sync::mpsc::channel(16);
    // stdin must not block the executor that owns live peer sessions and sync.
    std::thread::spawn(move || {
        use std::io::BufRead;
        for line in io::stdin().lock().lines() {
            let failed = line.is_err();
            if sender
                .blocking_send(line.map_err(|e| e.to_string()))
                .is_err()
                || failed
            {
                break;
            }
        }
    });
    let mut pendingPairing = None;
    loop {
        let line = tokio::select! {
            line = receiver.recv() => match line { Some(line) => line?, None => break },
            signal = tokio::signal::ctrl_c() => { signal.map_err(|e| e.to_string())?; break; }
        };
        let result = match parse_session_command(&line) {
            Ok(command) if command.is_empty() => continue,
            Ok(command) if command.as_slice() == ["quit"] || command.as_slice() == ["exit"] => {
                break
            }
            Ok(command) => {
                Box::pin(execute_link_session_command(
                    application,
                    &command,
                    &mut pendingPairing,
                ))
                .await
            }
            Err(error) => Err(error),
        };
        if let Err(error) = result {
            if cli_json_mode() {
                emit_cli_json(serde_json::json!({"error": error}));
            } else {
                eprintln!("{error}");
            }
        }
        io::stdout().flush().map_err(|e| e.to_string())?;
    }
    if let Some(pending) = pendingPairing {
        execute_owned_link_command(
            application,
            &["pair-cancel".into(), pending.pairingId],
            true,
        )
        .await?;
    }
    application.service.stopListening().await?;
    if cli_json_mode() {
        emit_cli_json(serde_json::json!({"stopped": true}));
    }
    Ok(())
}

/// Adapts terminal interactions to the shared command protocol.
async fn execute_link_session_command(
    context: &LinkCommandContext,
    args: &[String],
    pending_pairing: &mut Option<PendingPairing>,
) -> Result<(), String> {
    match args {
        [command] if command == "qr" => {
            let code = context
                .service
                .peerConnectionCode()
                .await
                .map_err(|error| error.to_string())?;
            print_connection_qr(&code)
        }
        [command, code] if command == "pair" && code.trim().starts_with("operit://") => {
            let peer: PairedPeer =
                shared_link_result(context, vec!["pair-code".into(), code.clone()]).await?;
            print_paired_peer(&peer);
            Ok(())
        }
        [command, selector @ ..] if command == "pair" && selector.len() <= 1 => {
            if pending_pairing.is_some() {
                return Err(
                    "A pairing is waiting. Use confirm <six-digit-code> or pair-cancel first."
                        .into(),
                );
            }
            let pending =
                start_link_pair(context, selector.first().map(String::as_str), false).await?;
            if cli_json_mode() {
                emit_cli_json(serde_json::json!({
                    "deviceName": pending.displayName, "awaitingConfirmation": true,
                }));
            } else {
                println!("Pairing with {}. Read the receiving device's code, then enter: confirm <six-digit-code>", pending.displayName);
            }
            *pending_pairing = Some(pending);
            Ok(())
        }
        [command, code] if command == "confirm" => {
            let pending = pending_pairing
                .as_ref()
                .ok_or("No pairing waiting. Use pair first.")?;
            let peer: PairedPeer = shared_link_result(
                context,
                vec![
                    "pair-finish".into(),
                    pending.pairingId.clone(),
                    code.clone(),
                ],
            )
            .await?;
            *pending_pairing = None;
            print_paired_peer(&peer);
            Ok(())
        }
        [command] if command == "pair-cancel" => {
            let pending = pending_pairing.as_ref().ok_or("No pairing waiting")?;
            execute_owned_link_command(
                context,
                &["pair-cancel".into(), pending.pairingId.clone()],
                true,
            )
            .await?;
            *pending_pairing = None;
            if cli_json_mode() {
                emit_cli_json(serde_json::json!({"cancelled": true}));
            } else {
                println!("Pairing cancelled");
            }
            Ok(())
        }
        [command, chat] if command == "chat-watch" => watch_chat(context, chat).await,
        [command, call @ ..] if command == "call" && call.len() == 3 => {
            execute_link_local_call_command(context, call).await
        }
        [command, core_args @ ..] if command == "core" && !core_args.is_empty() => {
            run_core_command(context, core_args).await
        }
        // Bounded network commands use the shared parser and output implementation.
        _ => print_shared_link_command(context, args).await,
    }
}

/// Prints a successful terminal pairing in the selected frontend format.
fn print_paired_peer(peer: &PairedPeer) {
    if cli_json_mode() {
        emit_cli_json(serde_json::json!(peer));
    } else {
        println!("Paired with {}", peer.displayName);
    }
}

/// Reads the initial chat snapshots and route from the existing application.
async fn watch_chat(context: &LinkCommandContext, chat: &str) -> Result<(), String> {
    let target =
        operit_proxy_local::LocalCoreProxy::generatedTargetForSchema("chatRuntimeHolderMain")
            .ok_or("Chat schema missing")?;
    let mut snapshots = serde_json::Map::new();
    for property in ["chatMessagesFlow", "chatStateFlow"] {
        let event = tokio::time::timeout(Duration::from_secs(10), async {
            let mut stream = context
                .client
                .watch(CoreWatchRequest::new(
                    format!("session-{property}-{}", link_probe_unix_millis()),
                    target,
                    property,
                    operit_link::toCoreValue(serde_json::json!({"chatId": chat}))
                        .map_err(|error| error.to_string())?,
                ))
                .await
                .map_err(|error| error.to_string())?;
            stream
                .recv()
                .await
                .ok_or_else(|| "Chat watch ended before snapshot".to_string())
        })
        .await
        .map_err(|_| format!("Chat watch timed out: {property}"))??;
        let value: serde_json::Value =
            operit_link::fromCoreValue(event.value).map_err(|error| error.to_string())?;
        snapshots.insert(property.into(), value);
    }
    snapshots.insert(
        "route".into(),
        serde_json::to_value(context.router.bindingRouteStatus(chat.to_string())?)
            .map_err(|error| error.to_string())?,
    );
    emit_cli_json(serde_json::Value::Object(snapshots));
    Ok(())
}

/// Executes an application command without creating another Core.
async fn run_core_command(context: &LinkCommandContext, args: &[String]) -> Result<(), String> {
    let mut proxy = operit_proxy_local::GeneratedCoreProxy::new(
        crate::core_proxy::SharedLocalCore(context.client.clone()),
    );
    let mut args = args.to_vec();
    if cli_json_mode() {
        args.push("--json".into());
    }
    let output = proxy
        .runCoreCommand(&args)
        .await
        .map_err(core_command_error_message)?;
    if !output.stdout.is_empty() {
        println!("{}", output.stdout);
    }
    if !output.stderr.is_empty() {
        eprint!("{}", output.stderr);
    }
    Ok(())
}

/// Calls one generated local Core schema through the same routed client used by interactive commands.
async fn execute_link_local_call_command(
    application: &LinkCommandContext,
    args: &[String],
) -> Result<(), String> {
    let target = operit_proxy_local::LocalCoreProxy::generatedTargetForSchema(&args[0])
        .ok_or_else(|| format!("Unknown Core schema: {}", args[0]))?;
    let arguments: serde_json::Value =
        serde_json::from_str(&args[2]).map_err(|error| error.to_string())?;
    // Dispatch generated calls on the same Host worker as the "core"
    // command. A foreground submission must not run on the carrier stack.
    let response = crate::core_proxy::SharedLocalCore(application.client.clone())
        .call(CoreCallRequest::new(
            operit_link::nextCoreRouteRequestId("cliCall"),
            target,
            &args[1],
            operit_link::toCoreValue(arguments).map_err(|error| error.to_string())?,
        ))
        .await;
    let value: serde_json::Value =
        operit_link::fromCoreValue(response.result.map_err(|error| error.to_string())?)
            .map_err(|error| error.to_string())?;
    emit_cli_json(value);
    Ok(())
}
