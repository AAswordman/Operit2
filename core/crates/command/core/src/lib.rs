#![allow(non_snake_case)]

mod commands;
pub mod link;
mod output;
pub mod progress;

pub use output::CoreCommandOutput;

/// Runs a core command against an already initialized application.
pub async fn run_core_command(
    application: &mut operit_runtime::core::application::OperitApplication::OperitApplication,
    args: &[String],
) -> Result<CoreCommandOutput, String> {
    let (jsonMode, mut commandArgs) = parse_command_arguments(args);
    let directory = if commandArgs.first().map(String::as_str) == Some("--cwd") {
        let value = commandArgs.get(1).ok_or("--cwd requires a VFS directory")?;
        let value = application
            .hostManager
            .vfs()?
            .resolveResourcePath(None, value)?;
        commandArgs.drain(..2);
        Some(value)
    } else {
        None
    };
    let mut output = CoreCommandOutput::new();
    output.setJsonMode(jsonMode);
    if let Some(directory) = directory {
        use operit_tools::ToolExecutionManager::{
            ToolExecutionManager, ToolRuntimeContext,
        };
        let mut context =
            ToolExecutionManager::currentToolRuntimeContext().unwrap_or(ToolRuntimeContext {
                callerName: None,
                callerChatId: None,
                callerParticipantId: None,
                workspacePath: None,
                workspaceFolders: Vec::new(),

                extensionOwner: "core:cli".into(),
                executionData: serde_json::Map::new(),
            });
        context.workspacePath = Some(directory.clone());
        context.workspaceFolders = vec![directory];
        ToolExecutionManager::scopeToolRuntimeContext(
            context,
            commands::run_core_command(application, &commandArgs, &mut output),
        )
        .await?;
    } else {
        commands::run_core_command(application, &commandArgs, &mut output).await?;
    }
    output.finalizeJson()?;
    Ok(output)
}

/// Removes output-format flags only before the literal argument separator.
fn parse_command_arguments(args: &[String]) -> (bool, Vec<String>) {
    let mut jsonMode = false;
    let mut literal = false;
    let mut commandArgs = Vec::new();
    for arg in args {
        if arg == "--" {
            literal = true;
        }
        if !literal && arg == "--json" {
            jsonMode = true;
        } else {
            commandArgs.push(arg.clone());
        }
    }
    (jsonMode, commandArgs)
}

#[cfg(test)]
mod argument_tests {
    use super::parse_command_arguments;

    /// Preserves a message consisting of a global option after the separator.
    #[test]
    fn literal_json_flag_is_message_text() {
        let args = ["chat", "send", "--json", "--chat", "id", "--", "--json"]
            .map(str::to_string);
        let (json_mode, command) = parse_command_arguments(&args);
        assert!(json_mode);
        assert_eq!(command, ["chat", "send", "--chat", "id", "--", "--json"]);
    }
}
