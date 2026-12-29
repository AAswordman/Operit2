mod approval;
mod catalog;
mod chat;
mod delegated;
mod extension;
mod host;
mod local_models;
mod log;
mod perf;
mod market;
mod mcp;
mod model;
mod model_options;
mod moss;
mod package;
mod plugin;
mod prefs;
mod skill;
mod storage;
mod stt;
mod sync;
mod terminal;
mod theme;
mod tool;
mod tts;
mod update;
mod usage;
mod util;
mod workspace;
#[cfg(test)]
mod package_tests;
#[cfg(test)]
mod settings_tests;
#[cfg(test)]
mod workspace_tests;

use crate::output::CoreCommandOutput;
use operit_runtime::core::application::OperitApplication::OperitApplication;

use catalog::{BuiltinRoot, RootCommandOwner, BUILTIN_ROOTS};
use delegated::ReadyCommandRegistry;

/// Resolves one root owner from a ready directory before executing its selected handler once.
pub async fn run_core_command(
    application: &mut OperitApplication,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    // Keep diagnostics callable even while a plugin is still loading or stalled.
    if args.first().map(String::as_str) == Some(BuiltinRoot::Perf.name()) {
        return perf::run(&application.hostManager, &args[1..], output).await;
    }
    let registry = ReadyCommandRegistry::load(&application.toolHandler).await?;
    if args.is_empty() {
        return print_core_usage(&registry, output);
    }

    match registry.resolve(&args[0])? {
        RootCommandOwner::Plugin(selected) => registry.execute(&selected, &args[1..], None, output).await,
        RootCommandOwner::Core(root) => {
            run_core_owned_command(application, &registry, root, &args[1..], output).await
        }
    }
}

/// Dispatches only inherent Core handlers and their original extension scope aliases.
async fn run_core_owned_command(
    application: &mut OperitApplication,
    registry: &ReadyCommandRegistry,
    root: BuiltinRoot,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    if args.first().map(String::as_str) == Some("scope") {
        if let Some(kind) = root.scope_alias_kind() {
            return extension::run_scope_command(application, kind, &args[1..], output).await;
        }
    }

    match root {
        BuiltinRoot::Link => {
            let result = application.toolHandler.runtimeSupport()
                .executeCoreLinkCommand(args.to_vec(), output.isJsonMode()).await?;
            if output.isJsonMode() {
                output.setJsonStdout(serde_json::from_str(&result).map_err(|error| format!("Invalid network command JSON: {error}"))?);
            } else {
                output.push_stdout(result);
            }
            Ok(())
        }
        BuiltinRoot::Terminal => terminal::run_terminal_command(application, args, output).await,
        BuiltinRoot::Theme => theme::run_theme_command(application, args, output),
        BuiltinRoot::Extension if args.first().is_some_and(|arg| arg == "moss") =>
            moss::run(application, &args[1..], output).await,
        BuiltinRoot::Extension => extension::run_extension_command(application, args, output).await,
        BuiltinRoot::Tool => tool::run_tool_command(application, args, output).await,
        BuiltinRoot::Package => package::run_package_command(application, args, output).await,
        BuiltinRoot::Plugin => {
            plugin::run_plugin_command(application, registry, args, output).await
        }
        BuiltinRoot::Skill => skill::run_skill_command(application, args, output),
        BuiltinRoot::Mcp => mcp::run_mcp_command(application, args, output).await,
        BuiltinRoot::Market => market::run_market_command(application, args, output).await,
        BuiltinRoot::Host => host::run_host_command(application, args, output),
        BuiltinRoot::Log => log::run_log_command(args, output).await,
        BuiltinRoot::Perf => perf::run(&application.hostManager, args, output).await,
        BuiltinRoot::LocalModels => {
            local_models::run_local_models_command(application, args, output).await
        }
        BuiltinRoot::Prefs => {
            prefs::run_prefs_command(application.hostManager.clone(), args, output)
        }
        BuiltinRoot::Approval => {
            approval::run_approval_command(application.hostManager.clone(), args, output)
        }
        BuiltinRoot::Model => {
            model::run_model_command(application, args, output).await
        }
        BuiltinRoot::Chat => chat::run_chat_command(application, args, output).await,
        BuiltinRoot::Workspace => workspace::run_workspace_command(application, args, output).await,
        BuiltinRoot::Storage => storage::run_storage_command(application, args, output),
        BuiltinRoot::Stt => stt::run_stt_command(application, args, output).await,
        BuiltinRoot::Tts => tts::run_tts_command(application, args, output).await,
        BuiltinRoot::Sync => sync::run_sync_command(application, args, output).await,
        BuiltinRoot::Update => update::run_update_command(&application.hostManager, args, output).await,
        BuiltinRoot::Usage => usage::run_usage_command(application, args, output),
    }
}

/// Discovers registered plugin roots and their metadata from the invocation's exact ready catalog.
fn print_core_usage(
    registry: &ReadyCommandRegistry,
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    let commands = registry.plugin_commands()?;
    let builtin_names = BUILTIN_ROOTS
        .iter()
        .map(|(name, _)| *name)
        .collect::<Vec<_>>();
    let root_names = builtin_names
        .iter()
        .copied()
        .chain(commands.iter().map(|command| command.name.as_str()))
        .collect::<Vec<_>>();
    let mut lines = vec![
        "Global option: --json  Emit machine-readable JSON.".to_string(),
        format!("operit2 <{}>", root_names.join("|")),
        "Plugin root commands are discovered from enabled ToolPkg registrations.".to_string(),
    ];
    lines.extend([
        "operit2 link <discover|code|inspect|pair-start|pair-code|pair-finish|pair-cancel|connect|endpoint-set|peers|prompts|unpair|host|listen|stop|space|doctor|control>",
        "operit2 extension <list [kind] [--scope scope]|show <kind> <id>|move <kind> <id> <device|space> --yes>",
        "operit2 extension moss <inspect|devices|select|configure|probe|query>",
        "operit2 <plugin|package|skill|mcp> scope <id> [device|space --yes]",
        "operit2 tool <list|show|exec>",
        "operit2 package <help|dir|list|more|load|show|import|enable|disable|use|exec>",
        "operit2 plugin <help|list|commands|exec|more|load|show|import|enable|disable>",
        "operit2 skill <dir|list|more|load|show|create|import-zip|delete|visible|errors>",
        "operit2 mcp <dir|list|show|import|export|remove|enable|disable|start|kill|tools|config|config-set|local-set|install-github|install-zip|meta|meta-set|describe>",
        "operit2 market <rank|list|search|show|comments|comment|like|notifications|my|publish|install|download>",
        "operit2 host <show>",
        "operit2 log <show|package|path|clear>",
        perf::USAGE,
        "operit2 local-models <paths|catalog|show|installed|installed-show|install|verify|delete|engine-delete|file-engines|file-import|test|unload>",
        "operit2 stt <provider-list|provider-model-list|config|transcribe|transcribe-config>",
        "operit2 tts <provider-list|voices|voice-add|voice-custom|config|synthesize>",
        "operit2 prefs <show|stream|media-history|mcp-timeout|pre-hook-timeout|tools|preference-description|feature|tool-visible|language|input>",
        "operit2 terminal <info|support|profiles|save|add|update|default|delete|distributions|install|installs|cancel|sessions|open|input|screen|close>",
        "operit2 theme <list|show|active|create|update|rename|delete|apply|appearance|appearance-save|appearance-patch|custom>",
        "operit2 approval <status|read-only|workspace-write|full>",
        "operit2 plugin commands  Show registered plugin command usage and descriptions.",
        "operit2 plugin exec <registered-command> [args...]  Explicitly invoke a registered plugin command.",
        "operit2 model <codex-login|provider-type-list|provider-list|provider-show|provider-create|provider-set-key|provider-set-endpoint|provider-model-available-list|provider-model-add|provider-model-create|list|show|use|params|parameters|context-show|context-set|summary-show|summary-set|thinking|function-list|function-show|function-set|function-reset|function-follow-chat|spec-reset|profile-save|provider-save|provider-delete|delete|providers-export|providers-import|test|provider-test-key|codex-status|codex-logout>",
        "operit2 chat <new|list|show|current|switch|delete|delete-message|clear|rollback|branch|branches|lock|pin|stats|send>",
        "operit2 workspace <create|show|list|mount|unmount|primary|bind|unbind|delete|summary|delete-unbound|chats|commands|run|exec|resolve-path|open-path>",
        "operit2 storage <paths|migrate>",
        "operit2 sync <reset-transactions>",
        "operit2 update <run|check|target>",
        "operit2 usage <summary|records|models|clear>",
    ].into_iter().map(str::to_string));
    for command in &commands {
        lines.push(format!(
            "{}  {} ({})",
            command.usage, command.description, command.containerPackageName
        ));
    }
    for line in &lines {
        output.push_stdout_line(line);
    }
    output.setJsonStdout(serde_json::json!({
        "usage": lines,
        "builtinCommands": builtin_names,
        "registeredCommands": commands,
    }));
    Ok(())
}
