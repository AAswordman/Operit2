// The core command executor's async block exceeds the default 128-step trait
// resolution depth when compiled in release mode.
#![recursion_limit = "256"]

use std::env;
use std::process::ExitCode;

use error::CliError;
use futures_util::FutureExt;
use operit_util::AppLogger::AppLogger;

mod bootstrap;
mod browser_callback;
mod chat_runtime;
mod cli;
mod client_paths;
mod core_proxy;
mod command_output;
mod gateway;
mod error;
mod host;
mod mdns;
mod rescue;
#[cfg(all(test, unix))]
mod gateway_bench;
#[cfg(test)]
mod profile_migration_acceptance_tests;
mod tui;

pub(crate) use bootstrap::{
    create_cli_core_application, create_cli_core_application_configured,
    create_cli_core_application_configured_with_toast_host,
    create_cli_core_application_without_space_sync,
};
pub(crate) use chat_runtime::{
    parse_shell_args, ChatSendArgs, ShellArgs,
};

/// Runs the application with a heap-owned root command state machine.
#[tokio::main]
async fn main() -> ExitCode {
    error::install_panic_hook();
    let json_requested = std::env::args().any(|arg| arg == "--json");
    match std::panic::AssertUnwindSafe(Box::pin(run())).catch_unwind().await {
        Ok(Ok(())) => ExitCode::SUCCESS,
        Ok(Err(error)) => {
            if json_requested {
                println!("{}", serde_json::json!({ "error": error.to_string() }));
            } else {
                eprintln!("{error}");
            }
            ExitCode::FAILURE
        }
        Err(_) => {
            error::wait_for_panic_screen();
            ExitCode::FAILURE
        }
    }
}

/// Dispatches root commands without embedding their runtime state in this frame.
async fn run() -> Result<(), CliError> {
    AppLogger::set_enable_console_logging(false);
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() {
        return Box::pin(tui::run_tui_command(&[])).await.map_err(map_tui_error);
    }

    match args[0].as_str() {
        "rescue" => rescue::run(&args[1..]).map_err(CliError::user),
        "help" | "-h" | "--help" => {
            cli::print_root_usage();
            Ok(())
        }
        "cli" => Box::pin(cli::run_cli_root(&args[1..])).await.map_err(CliError::user),
        "gateway" => Box::pin(gateway::run(&args[1..])).await.map_err(CliError::user),
        "daemon" => {
            Box::pin(gateway::run_deprecated(&args[1..]))
                .await
                .map_err(CliError::user)
        }
        "tui" => Box::pin(tui::run_tui_command(&args[1..])).await.map_err(map_tui_error),
        "install" | "uninstall" => Box::pin(cli::run_cli_root(&args)).await.map_err(CliError::user),
        value if value.starts_with('-') => {
            Box::pin(tui::run_tui_command(&args)).await.map_err(map_tui_error)
        }
        _ => {
            cli::print_root_usage();
            Ok(())
        }
    }
}

/// Classifies TUI startup failures: argument errors surface as user errors,
/// everything else keeps the internal diagnostics (location and backtrace).
fn map_tui_error(error: String) -> CliError {
    if error.starts_with("usage:") {
        CliError::user(error)
    } else {
        CliError::internal(error)
    }
}
