use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, OnceLock};

use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_TOOL_PERMISSION;
use operit_plugin_sdk::toolpkg::ToolPkgParser::{ToolPkgContainerRuntime, ToolPkgFunctionHookRuntime};
use operit_util::AppLogger::AppLogger;

use super::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;
use crate::services::RuntimeHostInteractionService::pendingToolPermissions;

type Hooks = Vec<(String, ToolPkgFunctionHookRuntime)>;
struct Presenter {
    runtime: ToolPkgBridgeRuntime,
    hooks: Mutex<Hooks>,
    queue: OnceLock<Result<tokio::sync::mpsc::UnboundedSender<()>, String>>,
}
static PRESENTERS: OnceLock<Mutex<BTreeMap<String, Arc<Presenter>>>> = OnceLock::new();

/// Publishes approval snapshots only to the presenters owned by their Core runtime.
pub struct ToolPkgToolPermissionBridge;

impl ToolPkgToolPermissionBridge {
    /// Captures the presenter runtime without replacing any other identity's registration.
    pub fn register(runtime: ToolPkgBridgeRuntime) {
        PRESENTERS.get_or_init(Default::default).lock().expect("Permission presenters poisoned")
            .insert(runtime.host_manager().ownerInteractionScope, Arc::new(Presenter { runtime, hooks: Mutex::new(Vec::new()), queue: OnceLock::new() }));
    }

    /// Replaces one runtime's presenters and replays only its own pending requests.
    pub fn sync(runtime: &ToolPkgBridgeRuntime, active: &[ToolPkgContainerRuntime]) {
        let scope = runtime.host_manager().ownerInteractionScope;
        let presenter = PRESENTERS.get_or_init(Default::default).lock().expect("Permission presenters poisoned").get(&scope).cloned().expect("Permission presenter must be registered");
        *presenter.hooks.lock().expect("Permission hooks poisoned") = active.iter()
            .flat_map(|container| container.toolPermissionHooks.iter().map(move |hook| (container.packageName.clone(), hook.clone()))).collect();
        Self::notify(&scope);
    }

    /// Serializes one owner's snapshots independently of awaited execution-policy hooks.
    pub fn notify(scope: &str) {
        let Some(presenter) = PRESENTERS.get_or_init(Default::default).lock().expect("Permission presenters poisoned").get(scope).cloned() else { return; };
        let queue = presenter.queue.get_or_init(|| {
            let (sender, mut receiver) = tokio::sync::mpsc::unbounded_channel::<()>();
            let owner = presenter.clone();
            let scope = scope.to_string();
            presenter.runtime.host_manager().hostRuntimeTaskSchedulerHost.ok_or("Permission presenter requires a scheduler")?
                .scheduleHostRuntimeAsyncTask("operit-tool-permissions", Box::new(move || Box::pin(async move {
                    while receiver.recv().await.is_some() {
                        let hooks = owner.hooks.lock().expect("Permission hooks poisoned").clone();
                        let manager = owner.runtime.package_manager();
                        for (package, hook) in hooks {
                            if let Err(error) = manager.runToolPkgMainHook(
                                &package, &hook.function, TOOLPKG_EVENT_TOOL_PERMISSION, Some("requests_changed"), Some(&hook.id),
                                hook.functionSource.as_deref(), serde_json::json!({"requests": pendingToolPermissions(&scope)}), None, None, None,
                            ).await {
                                AppLogger::e("ToolPkgToolPermissionBridge", &format!("{package}/{}: {error}", hook.id));
                            }
                        }
                    }
                }))).map_err(|error| error.to_string())?;
            Ok(sender)
        });
        let result = match queue {
            Ok(sender) => sender.send(()).map_err(|error| error.to_string()),
            Err(error) => Err(error.clone()),
        };
        if let Err(error) = result { AppLogger::e("ToolPkgToolPermissionBridge", &format!("Unable to enqueue permission notification: {error}")); }
    }
}
