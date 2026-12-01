use std::process::ExitCode;

/// Runs the independently distributed CLI using its statically linked runtime.
fn main() -> ExitCode {
    ExitCode::from(operit_cli::run_process())
}
