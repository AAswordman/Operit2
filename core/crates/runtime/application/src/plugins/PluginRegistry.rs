use std::collections::{BTreeSet, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;
use operit_util::ChainLogger::{self, PLUGIN_CHAIN};

/// Runtime plugin contract for registering feature modules.
pub trait OperitPlugin: Send + Sync {
    /// Returns the stable plugin id.
    fn id(&self) -> &str;
    /// Registers plugin-owned runtime components.
    fn register(&self);
}

/// One plugin registry per assembled application runtime, keyed by its tool handler.
struct PluginRegistryState {
    plugins: Mutex<Vec<Arc<dyn OperitPlugin>>>,
    installedIds: Mutex<BTreeSet<String>>,
    builtinsInitialized: Mutex<bool>,
}

static PLUGIN_REGISTRY_STATES: OnceLock<Mutex<HashMap<usize, Arc<PluginRegistryState>>>> =
    OnceLock::new();

/// Returns the registry state for this runtime's tool handler, creating it when absent.
#[allow(non_snake_case)]
fn stateForHandler(handler: &operit_tools::tools::AIToolHandler::AIToolHandler) -> Arc<PluginRegistryState> {
    let states = PLUGIN_REGISTRY_STATES.get_or_init(|| Mutex::new(HashMap::new()));
    let key = handler.registryKey();
    let mut states = states.lock().expect("plugin registry states mutex poisoned");
    states.entry(key).or_insert_with(|| {
        Arc::new(PluginRegistryState {
            plugins: Mutex::new(Vec::new()),
            installedIds: Mutex::new(BTreeSet::new()),
            builtinsInitialized: Mutex::new(false),
        })
    }).clone()
}

/// Per-runtime registry for built-in runtime plugins.
pub struct PluginRegistry;

impl PluginRegistry {
    /// Returns the registry state for this runtime.
    #[allow(non_snake_case)]
    fn stateFor(runtime: &ToolPkgBridgeRuntime) -> Arc<PluginRegistryState> {
        stateForHandler(&runtime.tool_handler())
    }

    /// Registers or replaces a plugin by id within one runtime's registry.
    pub fn register(runtime: &ToolPkgBridgeRuntime, plugin: Arc<dyn OperitPlugin>) {
        let state = Self::stateFor(runtime);
        let pluginId = plugin.id().to_string();
        let mut guard = state.plugins.lock().expect("plugin registry mutex poisoned");
        guard.retain(|registered| registered.id() != plugin.id());
        guard.push(plugin);
        ChainLogger::verbose_with_level(
            PLUGIN_CHAIN,
            "plugin.registry.register",
            &[("pluginId", pluginId)],
            operit_util::AppLogger::VERBOSE_LEVEL_4,
        );
    }

    #[allow(non_snake_case)]
    /// Registers and installs all built-in plugins exactly once per runtime.
    pub fn initializeBuiltins(toolpkg_runtime: ToolPkgBridgeRuntime) {
        let state = Self::stateFor(&toolpkg_runtime);
        {
            let mut guard = state
                .builtinsInitialized
                .lock()
                .expect("plugin registry initialized mutex poisoned");
            if *guard {
                return;
            }
            *guard = true;
        }

        Self::register(&toolpkg_runtime, Arc::new(
            crate::plugins::toolbox::ToolboxPlugin::ToolboxPlugin,
        ));
        Self::register(&toolpkg_runtime, Arc::new(
            crate::plugins::toolpkg::ToolPkgCommonBridgePlugin::ToolPkgCommonBridgePlugin::new(
                toolpkg_runtime.clone(),
            ),
        ));
        Self::installAll(&toolpkg_runtime);
    }

    #[allow(non_snake_case)]
    /// Installs all registered plugins that have not yet been installed in this runtime.
    pub fn installAll(toolpkg_runtime: &ToolPkgBridgeRuntime) {
        let state = Self::stateFor(toolpkg_runtime);
        let plugins = state
            .plugins
            .lock()
            .expect("plugin registry mutex poisoned")
            .clone();
        ChainLogger::verbose_with_level(
            PLUGIN_CHAIN,
            "plugin.registry.install.scan",
            &[("pluginCount", plugins.len().to_string())],
            operit_util::AppLogger::VERBOSE_LEVEL_4,
        );
        for plugin in plugins {
            let mut installed = state
                .installedIds
                .lock()
                .expect("plugin registry installed ids mutex poisoned");
            if installed.insert(plugin.id().to_string()) {
                let pluginId = plugin.id().to_string();
                drop(installed);
                ChainLogger::verbose_with_level(
                    PLUGIN_CHAIN,
                    "plugin.registry.install.start",
                    &[("pluginId", pluginId.clone())],
                    operit_util::AppLogger::VERBOSE_LEVEL_4,
                );
                plugin.register();
                ChainLogger::verbose_with_level(
                    PLUGIN_CHAIN,
                    "plugin.registry.install.done",
                    &[("pluginId", pluginId)],
                    operit_util::AppLogger::VERBOSE_LEVEL_4,
                );
            }
        }
    }
}
