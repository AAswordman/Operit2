use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use operit_plugin_sdk::toolpkg::ToolPkgHooks::ToolPkgAppLifecycleHookRegistration;
use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgContainerRuntime;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_util::ChainLogger::{self, PLUGIN_CHAIN};
use serde_json::Value;

use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;

/// One app lifecycle state per assembled application runtime, keyed by its tool handler.
struct AppLifecycleState {
    hooks: Mutex<Vec<ToolPkgAppLifecycleHookRegistration>>,
    replayEvents: Mutex<Vec<AppLifecycleReplayEvent>>,
}

static APP_LIFECYCLE_STATES: OnceLock<Mutex<HashMap<usize, Arc<AppLifecycleState>>>> =
    OnceLock::new();

#[derive(Clone, Debug)]
struct AppLifecycleReplayEvent {
    eventName: String,
    payload: Value,
}

/// Returns the state registered for this tool handler's runtime, creating it when absent.
#[allow(non_snake_case)]
fn stateForHandler(handler: &AIToolHandler) -> Arc<AppLifecycleState> {
    let states = APP_LIFECYCLE_STATES.get_or_init(|| Mutex::new(HashMap::new()));
    let key = handler.registryKey();
    let mut states = states.lock().expect("toolpkg app lifecycle states mutex poisoned");
    states.entry(key).or_insert_with(|| {
        Arc::new(AppLifecycleState {
            hooks: Mutex::new(Vec::new()),
            replayEvents: Mutex::new(Vec::new()),
        })
    }).clone()
}

pub struct ToolPkgAppLifecycleHookBridge;

impl ToolPkgAppLifecycleHookBridge {
    /// Registers app lifecycle hooks for one application runtime.
    #[allow(non_snake_case)]
    pub fn register(runtime: ToolPkgBridgeRuntime) {
        stateForHandler(&runtime.tool_handler());
    }

    /// Returns the state registered for this runtime.
    #[allow(non_snake_case)]
    fn stateFor(runtime: &ToolPkgBridgeRuntime) -> Arc<AppLifecycleState> {
        stateForHandler(&runtime.tool_handler())
    }

    /// Synchronizes app lifecycle hooks and replays application events to newly added hooks.
    #[allow(non_snake_case)]
    pub fn syncAndReplayToolPkgRegistrations(
        runtime: &ToolPkgBridgeRuntime,
        activeContainers: &[ToolPkgContainerRuntime],
    ) {
        let state = Self::stateFor(runtime);
        let previousHooks = state
            .hooks
            .lock()
            .expect("toolpkg app lifecycle hook mutex poisoned")
            .clone();
        let nextHooks = activeContainers
            .iter()
            .flat_map(|container| {
                container
                    .appLifecycleHooks
                    .iter()
                    .map(|hook| ToolPkgAppLifecycleHookRegistration {
                        containerPackageName: container.packageName.clone(),
                        hookId: hook.id.clone(),
                        event: hook.event.clone(),
                        functionName: hook.function.clone(),
                        functionSource: hook.functionSource.clone(),
                    })
            })
            .collect::<Vec<_>>();
        *state
            .hooks
            .lock()
            .expect("toolpkg app lifecycle hook mutex poisoned") = nextHooks.clone();

        let hooksToReplay = nextHooks
            .into_iter()
            .filter(|hook| {
                !previousHooks
                    .iter()
                    .any(|previous| sameLifecycleHook(previous, hook))
            })
            .collect::<Vec<_>>();
        if hooksToReplay.is_empty() {
            return;
        }
        let replayEvents = state
            .replayEvents
            .lock()
            .expect("toolpkg app lifecycle replay mutex poisoned")
            .clone();
        for replayEvent in replayEvents {
            for hook in hooksToReplay
                .iter()
                .filter(|hook| hook.event == replayEvent.eventName)
            {
                runAppLifecycleHook(
                    runtime,
                    hook,
                    &replayEvent.eventName,
                    replayEvent.payload.clone(),
                );
            }
        }
    }

    /// Dispatches an app lifecycle event to matching ToolPkg hooks.
    #[allow(non_snake_case)]
    pub fn dispatchEvent(runtime: &ToolPkgBridgeRuntime, eventName: &str, eventPayload: Value) {
        let state = Self::stateFor(runtime);
        if !rememberReplayableEvent(&state, eventName, eventPayload.clone()) {
            return;
        }
        let activeHooks = state
            .hooks
            .lock()
            .expect("toolpkg app lifecycle hook mutex poisoned")
            .clone();
        let matchingHooks = activeHooks
            .into_iter()
            .filter(|hook| hook.event == eventName)
            .collect::<Vec<_>>();
        if matchingHooks.is_empty() {
            return;
        }
        for hook in matchingHooks {
            runAppLifecycleHook(runtime, &hook, eventName, eventPayload.clone());
        }
    }
}

/// Stores application-level lifecycle events that newly registered hooks should receive.
#[allow(non_snake_case)]
fn rememberReplayableEvent(
    state: &AppLifecycleState,
    eventName: &str,
    eventPayload: Value,
) -> bool {
    let mut events = state
        .replayEvents
        .lock()
        .expect("toolpkg app lifecycle replay mutex poisoned");
    updateReplayEvents(&mut events, eventName, eventPayload)
}

/// Replays creation followed by the current UI state, never an obsolete foreground.
#[allow(non_snake_case)]
fn updateReplayEvents(
    events: &mut Vec<AppLifecycleReplayEvent>,
    eventName: &str,
    payload: Value,
) -> bool {
    let isVisibility = |name: &str| {
        matches!(
            name,
            "application_on_foreground" | "application_on_background"
        )
    };
    if eventName == "application_on_terminate" {
        events.clear();
    } else if eventName == "application_on_create" {
        events.clear();
        events.push(AppLifecycleReplayEvent {
            eventName: eventName.to_string(),
            payload,
        });
    } else if isVisibility(eventName) {
        if events.iter().any(|event| event.eventName == eventName) {
            return false;
        }
        events.retain(|event| !isVisibility(&event.eventName));
        events.push(AppLifecycleReplayEvent {
            eventName: eventName.to_string(),
            payload,
        });
    }
    true
}

#[cfg(test)]
mod tests {
    use super::*;

    #[test]
    fn activation_replays_creation_and_only_current_visibility() {
        let mut events = Vec::new();
        for name in [
            "application_on_create",
            "application_on_foreground",
            "application_on_background",
        ] {
            assert!(updateReplayEvents(&mut events, name, Value::Null));
        }
        assert_eq!(
            events
                .iter()
                .map(|event| event.eventName.as_str())
                .collect::<Vec<_>>(),
            vec!["application_on_create", "application_on_background"]
        );
        assert!(!updateReplayEvents(
            &mut events,
            "application_on_background",
            Value::Null
        ));
        assert!(updateReplayEvents(
            &mut events,
            "application_on_foreground",
            Value::Null
        ));
        assert_eq!(
            events.last().unwrap().eventName,
            "application_on_foreground"
        );
        updateReplayEvents(&mut events, "application_on_terminate", Value::Null);
        assert!(events.is_empty());
        updateReplayEvents(&mut events, "application_on_create", Value::Null);
        assert_eq!(events.len(), 1);
    }
}

/// Invokes one app lifecycle hook and records plugin execution status.
#[allow(non_snake_case)]
fn runAppLifecycleHook(
    runtime: &ToolPkgBridgeRuntime,
    hook: &ToolPkgAppLifecycleHookRegistration,
    eventName: &str,
    eventPayload: Value,
) {
    let runtime = runtime.to_owned();
    let hook = hook.to_owned();
    let eventName = eventName.to_owned();
    super::ToolPkgHookBridgeSupport::scheduleToolPkgNotification(
        "operit-toolpkg-notification",
        move || {
            Box::pin(async move {
                let runtime = &runtime;
                let hook = &hook;
                let eventName = &eventName;
                let manager = runtime.package_manager();
                ChainLogger::verbose_with_level(
                    PLUGIN_CHAIN,
                    "plugin.toolpkg.app_lifecycle.run.start",
                    &[
                        ("event", eventName.to_string()),
                        ("package", hook.containerPackageName.clone()),
                        ("hookId", hook.hookId.clone()),
                        ("function", hook.functionName.clone()),
                    ],
                    operit_util::AppLogger::VERBOSE_LEVEL_3,
                );
                match manager
                    .runToolPkgMainHook(
                        &hook.containerPackageName,
                        &hook.functionName,
                        eventName,
                        Some(eventName),
                        Some(&hook.hookId),
                        hook.functionSource.as_deref(),
                        eventPayload,
                        None,
                        None,
                        None,
                    )
                    .await
                {
                    Ok(_) => ChainLogger::verbose_with_level(
                        PLUGIN_CHAIN,
                        "plugin.toolpkg.app_lifecycle.run.done",
                        &[
                            ("event", eventName.to_string()),
                            ("package", hook.containerPackageName.clone()),
                            ("hookId", hook.hookId.clone()),
                        ],
                        operit_util::AppLogger::VERBOSE_LEVEL_3,
                    ),
                    Err(error) => ChainLogger::error(
                        PLUGIN_CHAIN,
                        "plugin.toolpkg.app_lifecycle.run.error",
                        &[
                            ("event", eventName.to_string()),
                            ("package", hook.containerPackageName.clone()),
                            ("hookId", hook.hookId.clone()),
                            ("function", hook.functionName.clone()),
                            ("error", error),
                        ],
                    ),
                }
            })
        },
    );
}

/// Compares two app lifecycle hook registrations by their stable dispatch identity.
#[allow(non_snake_case)]
fn sameLifecycleHook(
    left: &ToolPkgAppLifecycleHookRegistration,
    right: &ToolPkgAppLifecycleHookRegistration,
) -> bool {
    left.containerPackageName == right.containerPackageName
        && left.hookId == right.hookId
        && left.event == right.event
        && left.functionName == right.functionName
        && left.functionSource == right.functionSource
}
