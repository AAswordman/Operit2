// The core command executor's async block exceeds the default 128-step trait
// resolution depth when compiled in release mode.
#![recursion_limit = "256"]

use std::env;

use error::CliError;
use futures_util::FutureExt;
use operit_util::AppLogger::AppLogger;

mod a2a;
mod acp;
mod bootstrap;
mod browser_callback;
mod chat_runtime;
mod cli;
mod client_paths;
mod command_output;
mod core_proxy;
pub mod device_catalog;
mod error;
mod gateway;
mod gateway_acceptor;
#[cfg(all(test, unix))]
mod gateway_bench;
mod host;
mod mdns;
#[cfg(test)]
mod profile_migration_acceptance_tests;
mod rescue;
mod state_flow;
mod tui;

pub(crate) use bootstrap::{
    create_cli_core_application, create_cli_core_application_configured,
    create_cli_core_application_configured_with_toast_host,
    create_cli_core_application_without_space_sync,
};
pub(crate) use chat_runtime::{parse_shell_args, ChatSendArgs, ShellArgs};

static DESKTOP_APP_ROOT: std::sync::OnceLock<std::path::PathBuf> = std::sync::OnceLock::new();

/// Runs CLI commands inside the desktop runtime library without starting Flutter.
pub fn run_desktop_process(app_root: std::path::PathBuf) -> i32 {
    if DESKTOP_APP_ROOT.set(app_root).is_err() {
        eprintln!("Desktop CLI entry point may only run once per process");
        return 1;
    }
    i32::from(run_process())
}

/// Returns the installed App distribution used by the desktop command launcher.
pub(crate) fn desktop_app_root() -> Option<&'static std::path::Path> {
    DESKTOP_APP_ROOT.get().map(std::path::PathBuf::as_path)
}

/// Runs the application with a heap-owned root command state machine.
#[tokio::main]
pub async fn run_process() -> u8 {
    error::install_panic_hook();
    let json_requested = std::env::args().any(|arg| arg == "--json");
    match std::panic::AssertUnwindSafe(Box::pin(run()))
        .catch_unwind()
        .await
    {
        Ok(Ok(())) => 0,
        Ok(Err(error)) => {
            if json_requested {
                println!("{}", serde_json::json!({ "error": error.to_string() }));
            } else {
                eprintln!("{error}");
            }
            1
        }
        Err(_) => {
            error::wait_for_panic_screen();
            1
        }
    }
}

/// Dispatches root commands without embedding their runtime state in this frame.
async fn run() -> Result<(), CliError> {
    AppLogger::set_enable_console_logging(false);
    let args = env::args().skip(1).collect::<Vec<_>>();
    if args.is_empty() {
        return Box::pin(tui::run_tui_command(&[]))
            .await
            .map_err(map_tui_error);
    }

    match args[0].as_str() {
        "a2a" => Box::pin(a2a::run(&args[1..]))
            .await
            .map_err(CliError::user),
        "acp" => Box::pin(acp::run(&args[1..]))
            .await
            .map_err(CliError::user),
        "rescue" => rescue::run(&args[1..]).map_err(CliError::user),
        "help" | "-h" | "--help" => {
            cli::print_root_usage();
            Ok(())
        }
        "cli" => Box::pin(cli::run_cli_root(&args[1..]))
            .await
            .map_err(CliError::user),
        "gateway" => Box::pin(gateway::run(&args[1..]))
            .await
            .map_err(CliError::user),
        "daemon" => Box::pin(gateway::run_deprecated(&args[1..]))
            .await
            .map_err(CliError::user),
        "tui" => Box::pin(tui::run_tui_command(&args[1..]))
            .await
            .map_err(map_tui_error),
        "install" | "uninstall" => Box::pin(cli::run_cli_root(&args))
            .await
            .map_err(CliError::user),
        value if value.starts_with('-') => Box::pin(tui::run_tui_command(&args))
            .await
            .map_err(map_tui_error),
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
