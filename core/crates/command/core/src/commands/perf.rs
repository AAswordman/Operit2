use crate::output::CoreCommandOutput;
use operit_host_api::HostManager::HostManager;

pub(super) const USAGE: &str =
    "operit2 cli perf <start [deep]|status|mark|snapshot|dump|stop|export|clear>";

/// Shares the profiler with Flutter, the CLI and authorized Link controllers.
pub(super) async fn run(
    host: &HostManager,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let (action, deep) = match args {
        [] => {
            output.push_stdout_line(USAGE);
            output.setJsonStdout(serde_json::json!({"usage": USAGE}));
            return Ok(());
        }
        [action] => (action.as_str(), false),
        [action, mode] if action == "start" && mode == "deep" => ("start", true),
        _ => return Err(USAGE.to_owned()),
    };
    let scheduler = host
        .hostRuntimeTaskSchedulerHost
        .clone()
        .ok_or("Runtime scheduler unavailable")?;
    let storage = host
        .runtimeStorageHost
        .clone()
        .ok_or("Runtime storage unavailable")?;
    let report = operit_util::performance::command(scheduler, storage, action, deep).await?;
    output.writeJson(report);
    Ok(())
}
