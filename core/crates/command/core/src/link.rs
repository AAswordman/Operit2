//! Network management shared by application tools, command streams and the CLI.
use crate::CoreCommandOutput;
use operit_node_runtime::{
    CoreNodeRouter::{CoreNodeLocalRuntime, CoreNodeRouter},
    RuntimeRemoteLinkService::RuntimeRemoteLinkService,
};
use operit_tools::runtime_support::CoreLinkCommandHandler;
use std::sync::Arc;

mod control;
mod doctor;
mod listener;
mod pairing;
mod selection;
mod space;

pub use selection::{link_choices, select_link_choice};
pub mod network_control_ui;

/// Borrows the current Core's live network services without owning its lifecycle.
#[derive(Clone)]
pub struct LinkCommandContext {
    service: RuntimeRemoteLinkService,
    runtime: CoreNodeLocalRuntime,
    router: CoreNodeRouter,
}

impl LinkCommandContext {
    /// Captures handles from the single composed Core instance.
    pub fn new(
        service: RuntimeRemoteLinkService,
        runtime: CoreNodeLocalRuntime,
        router: CoreNodeRouter,
    ) -> Self {
        Self {
            service,
            runtime,
            router,
        }
    }

    /// Binds commands without making the runtime callback retain its owning Core.
    pub fn handler(self: &Arc<Self>) -> CoreLinkCommandHandler {
        let owner = Arc::downgrade(self);
        Arc::new(move |args, json| {
            let owner = owner.clone();
            Box::pin(async move {
                let context = owner
                    .upgrade()
                    .ok_or("Core network services have stopped")?;
                run_link_command(&context, &args, json).await
            })
        })
    }
}

/// Executes bounded commands on the existing Core; process ownership belongs to the frontend.
pub async fn run_link_command(
    context: &LinkCommandContext,
    args: &[String],
    json: bool,
) -> Result<String, String> {
    let mut output = CoreCommandOutput::new();
    output.setJsonMode(json);
    dispatch(context, args, &mut output).await?;
    output.finalizeJson()?;
    Ok(output.stdout)
}

/// Routes each command family to its implementation with explicit output ownership.
async fn dispatch(
    context: &LinkCommandContext,
    args: &[String],
    output: &mut CoreCommandOutput,
) -> Result<(), String> {
    match args.first().map(String::as_str) {
        None | Some("help") => {
            for line in USAGE {
                output.push_stdout_line(line);
            }
            output.setJsonStdout(serde_json::json!({"usage": USAGE}));
            Ok(())
        }
        Some("space") => Box::pin(space::run(context, &args[1..], output)).await,
        Some("control") => Box::pin(control::run(&context.service, &args[1..], output)).await,
        Some("doctor") => doctor::run(&context.service, &args[1..], output).await,
        Some("host") => listener::configure(context, &args[1..], output).await,
        Some("listen") => listener::start(context, &args[1..], output).await,
        Some("stop") if args.len() == 1 => listener::stop(context, output).await,
        Some("discover") => pairing::discover(&context.service, &args[1..], output).await,
        Some(
            "pair-start" | "pair-finish" | "pair-code" | "pair-discover" | "pair-cancel" | "code"
            | "inspect" | "connect" | "endpoint-set" | "peers" | "prompts" | "unpair",
        ) => pairing::run(context, args, output).await,
        _ => Err(format!("Unknown link command. {}", USAGE.join("\n"))),
    }
}

const USAGE: &[&str] = &[
    "link discover [--timeout-ms <ms>]",
    "link code | inspect <connection-code>",
    "link pair-start [device-name | node-id address]",
    "link pair-code <connection-code> | pair-finish <pairing-id> <confirmation-code>",
    "link pair-cancel <pairing-id> | connect <node-id>",
    "link endpoint-set <node-id> <address>",
    "link peers | prompts | unpair [device]",
    "link host show | set <config-json>",
    "link listen [transports] [--bind <address>] [--fixed-port | --automatic-port] | stop",
    "link space <show|topology|device-name <name>|rename <space-name>|join|requests|approve|reject|refresh|cancel|sync|leave>",
    "link control <show|bootstrap|audit|identity|device|policy>",
    "link doctor [--repair]",
];
