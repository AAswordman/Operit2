use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::{Arc, Mutex, OnceLock};

use operit_host_api::HostRuntimeTaskSchedulerHost;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;
use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::TOOLPKG_EVENT_INPUT_MENU_TOGGLE;
use operit_plugin_sdk::toolpkg::ToolPkgHooks::{
    decodeToolPkgHookResult, ToolPkgInputMenuToggleHookRegistration,
};
use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgContainerRuntime;
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;
use operit_util::AppLogger::AppLogger;

/// One input-menu state per assembled application runtime, keyed by its tool handler.
struct InputMenuState {
    runtime: ToolPkgBridgeRuntime,
    hooks: Mutex<Vec<ToolPkgInputMenuToggleHookRegistration>>,
    specsCache: Mutex<Vec<InputMenuSpec>>,
    hasLoadedOnce: AtomicBool,
    hookRegistryVersion: AtomicI64,
    lastHookRegistryVersion: AtomicI64,
    lastParamsCacheKey: Mutex<Option<String>>,
    refreshFlag: AtomicBool,
}

static INPUT_MENU_STATES: OnceLock<Mutex<HashMap<usize, Arc<InputMenuState>>>> = OnceLock::new();
const TAG: &str = "ToolPkgInputMenuToggleBridge";

/// Returns the input-menu state registered for this tool handler's runtime.
#[allow(non_snake_case)]
fn stateFor(handler: &AIToolHandler) -> Option<Arc<InputMenuState>> {
    let states = INPUT_MENU_STATES.get_or_init(|| Mutex::new(HashMap::new()));
    let key = handler.registryKey();
    states.lock().expect("toolpkg input menu states mutex poisoned").get(&key).cloned()
}

/// Clears cached definitions and bumps the registry version after hooks or settings change.
#[allow(non_snake_case)]
fn invalidateState(state: &InputMenuState) {
    state
        .specsCache
        .lock()
        .expect("toolpkg input menu specs mutex poisoned")
        .clear();
    state.hasLoadedOnce.store(false, Ordering::SeqCst);
    *state
        .lastParamsCacheKey
        .lock()
        .expect("toolpkg input menu params cache mutex poisoned") = None;
    state.hookRegistryVersion.fetch_add(1, Ordering::SeqCst);
    InputMenuTogglePluginRegistry::notifyChanged();
}

pub const INPUT_MENU_SLOT_THINKING: &str = "thinking";
pub const INPUT_MENU_SLOT_MEMORY: &str = "memory";
pub const INPUT_MENU_SLOT_MODEL: &str = "model";
pub const INPUT_MENU_SLOT_TOOLS: &str = "tools";
pub const INPUT_MENU_SLOT_GENERAL: &str = "general";
pub const INPUT_MENU_SLOT_DEFAULT: &str = "default";

#[derive(Clone)]
pub struct InputMenuToggleHookParams {
    pub chatId: Option<String>,
    pub featureStates: BTreeMap<String, bool>,
    pub onToggleFeature: Arc<dyn Fn(String) + Send + Sync>,
    pub runtime: Option<String>,
}

#[derive(Clone)]
pub struct InputMenuToggleDefinition {
    pub id: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub isChecked: bool,
    pub isEnabled: bool,
    pub slot: Option<String>,
    pub onToggle: Arc<dyn Fn() + Send + Sync>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct InputMenuToggleDefinitionSnapshot {
    pub id: String,
    pub title: Option<String>,
    pub description: Option<String>,
    pub icon: Option<String>,
    pub isChecked: bool,
    pub isEnabled: bool,
    pub slot: Option<String>,
}

pub trait InputMenuTogglePlugin: Send + Sync {
    fn id(&self) -> &str;

    #[allow(non_snake_case)]
    fn createToggles(&self, params: &InputMenuToggleHookParams) -> Vec<InputMenuToggleDefinition>;
}

static INPUT_MENU_PLUGINS: OnceLock<Mutex<Vec<Arc<dyn InputMenuTogglePlugin>>>> = OnceLock::new();
static INPUT_MENU_CHANGE_VERSION: AtomicI64 = AtomicI64::new(0);

pub struct InputMenuTogglePluginRegistry;

impl InputMenuTogglePluginRegistry {
    pub fn register(plugin: Arc<dyn InputMenuTogglePlugin>) {
        let id = plugin.id().to_string();
        Self::registerWithId(&id, plugin);
    }

    /// Registers a plugin under an explicit identity, replacing any prior registration with it.
    pub fn registerWithId(pluginId: &str, plugin: Arc<dyn InputMenuTogglePlugin>) {
        Self::unregister(pluginId);
        INPUT_MENU_PLUGINS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .expect("input menu plugin mutex poisoned")
            .push(plugin);
        Self::notifyChanged();
    }

    pub fn unregister(pluginId: &str) {
        let mut plugins = INPUT_MENU_PLUGINS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .expect("input menu plugin mutex poisoned");
        let before = plugins.len();
        plugins.retain(|plugin| plugin.id() != pluginId);
        if plugins.len() != before {
            Self::notifyChanged();
        }
    }

    #[allow(non_snake_case)]
    pub fn notifyChanged() {
        INPUT_MENU_CHANGE_VERSION.fetch_add(1, Ordering::SeqCst);
    }

    #[allow(non_snake_case)]
    /// Reports the current input-menu toggle registry change counter.
    pub fn changeVersion() -> i64 {
        INPUT_MENU_CHANGE_VERSION.load(Ordering::SeqCst)
    }

    #[allow(non_snake_case)]
    pub fn createToggles(params: &InputMenuToggleHookParams) -> Vec<InputMenuToggleDefinition> {
        let plugins = INPUT_MENU_PLUGINS
            .get_or_init(|| Mutex::new(Vec::new()))
            .lock()
            .expect("input menu plugin mutex poisoned")
            .clone();
        plugins
            .iter()
            .flat_map(|plugin| plugin.createToggles(params))
            .collect()
    }
}

pub struct ToolPkgInputMenuToggleBridge {
    runtime: ToolPkgBridgeRuntime,
}

impl ToolPkgInputMenuToggleBridge {
    /// Creates an input menu bridge for one application runtime.
    pub fn new(runtime: ToolPkgBridgeRuntime) -> Self {
        Self { runtime }
    }

    /// Registers input menu hooks for one application runtime.
    pub fn register(runtime: ToolPkgBridgeRuntime) {
        let state = Arc::new(InputMenuState {
            hooks: Mutex::new(Vec::new()),
            specsCache: Mutex::new(Vec::new()),
            hasLoadedOnce: AtomicBool::new(false),
            hookRegistryVersion: AtomicI64::new(0),
            lastHookRegistryVersion: AtomicI64::new(-1),
            lastParamsCacheKey: Mutex::new(None),
            refreshFlag: AtomicBool::new(false),
            runtime: runtime.clone(),
        });
        let key = runtime.tool_handler().registryKey();
        INPUT_MENU_STATES
            .get_or_init(|| Mutex::new(HashMap::new()))
            .lock()
            .expect("toolpkg input menu states mutex poisoned")
            .insert(key, state.clone());
        InputMenuTogglePluginRegistry::registerWithId(
            &format!("builtin.toolpkg.input-menu-toggle-bridge:{key}"),
            Arc::new(BridgePlugin {
                state,
                id: format!("builtin.toolpkg.input-menu-toggle-bridge:{key}"),
            }),
        );
    }

    /// Synchronizes this bridge from the committed active package catalog.
    #[allow(non_snake_case)]
    pub fn syncToolPkgRegistrations(handler: &AIToolHandler, activeContainers: &[ToolPkgContainerRuntime]) {
        let Some(state) = stateFor(handler) else { return; };
        let hooks = activeContainers
            .iter()
            .flat_map(|container| {
                container.inputMenuTogglePlugins.iter().map(|hook| {
                    ToolPkgInputMenuToggleHookRegistration {
                        containerPackageName: container.packageName.clone(),
                        pluginId: hook.id.clone(),
                        functionName: hook.function.clone(),
                        functionSource: hook.functionSource.clone(),
                    }
                })
            })
            .collect::<Vec<_>>();
        let mut stored = state
            .hooks
            .lock()
            .expect("toolpkg input menu hook mutex poisoned");
        if *stored == hooks {
            return;
        }
        *stored = hooks;
        drop(stored);
        invalidateState(&state);
    }

    /// Invalidates input-menu toggle definitions after input hooks mutate plugin-owned state.
    #[allow(non_snake_case)]
    pub fn invalidateToggleDefinitions(handler: &AIToolHandler) {
        let Some(state) = stateFor(handler) else { return; };
        invalidateState(&state);
    }

    #[allow(non_snake_case)]
    pub fn createToggleDefinitions(
        &self,
        chatId: Option<String>,
        featureStates: BTreeMap<String, bool>,
        runtime: Option<String>,
    ) -> Vec<InputMenuToggleDefinitionSnapshot> {
        let params = InputMenuToggleHookParams {
            chatId,
            featureStates,
            onToggleFeature: Arc::new(|_| {}),
            runtime,
        };
        let definitions = match stateFor(&self.runtime.tool_handler()) {
            Some(state) => createTogglesForState(&state, &params),
            None => Vec::new(),
        };
        definitions
            .into_iter()
            .map(|definition| InputMenuToggleDefinitionSnapshot {
                id: definition.id,
                title: definition.title,
                description: definition.description,
                icon: definition.icon,
                isChecked: definition.isChecked,
                isEnabled: definition.isEnabled,
                slot: definition.slot,
            })
            .collect()
    }

    #[allow(non_snake_case)]
    /// Builds input-menu toggle definitions for Flutter from active tool package hooks.
    pub fn createToggleDefinitionsForFlutter(
        &self,
        chatId: Option<String>,
        featureStates: BTreeMap<String, bool>,
        runtime: Option<String>,
    ) -> Vec<InputMenuToggleDefinitionSnapshot> {
        self.createToggleDefinitions(chatId, featureStates, runtime)
    }

    #[allow(non_snake_case)]
    pub fn triggerToggle(
        &self,
        toggleId: &str,
        chatId: Option<String>,
        runtime: Option<String>,
    ) -> bool {
        let normalizedToggleId = toggleId.trim();
        if normalizedToggleId.is_empty() {
            return false;
        }
        let Some(state) = stateFor(&self.runtime.tool_handler()) else {
            return false;
        };
        let params = InputMenuToggleHookParams {
            chatId,
            featureStates: BTreeMap::new(),
            onToggleFeature: Arc::new(|_| {}),
            runtime,
        };
        let specs = state
            .specsCache
            .lock()
            .expect("toolpkg input menu specs mutex poisoned")
            .clone();
        let Some(spec) = specs.into_iter().find(|spec| spec.id == normalizedToggleId) else {
            return false;
        };
        runInputMenuToggleHook(&state.runtime, &spec, &params);
        true
    }

    #[allow(non_snake_case)]
    /// Runs a Flutter-requested input-menu toggle hook by toggle identifier.
    pub fn triggerToggleForFlutter(
        &self,
        toggleId: String,
        chatId: Option<String>,
        runtime: Option<String>,
    ) -> bool {
        self.triggerToggle(&toggleId, chatId, runtime)
    }

    #[allow(non_snake_case)]
    /// Reports the input-menu toggle change counter for Flutter watchers.
    pub fn changeVersion(&self) -> i64 {
        InputMenuTogglePluginRegistry::changeVersion()
    }
}

struct BridgePlugin {
    state: Arc<InputMenuState>,
    id: String,
}

impl InputMenuTogglePlugin for BridgePlugin {
    fn id(&self) -> &str {
        &self.id
    }

    #[allow(non_snake_case)]
    fn createToggles(&self, params: &InputMenuToggleHookParams) -> Vec<InputMenuToggleDefinition> {
        createTogglesForState(&self.state, params)
    }
}

/// Builds toggle definitions from one runtime's cached specs, refreshing them when stale.
#[allow(non_snake_case)]
fn createTogglesForState(
    state: &Arc<InputMenuState>,
    params: &InputMenuToggleHookParams,
) -> Vec<InputMenuToggleDefinition> {
    let registryVersion = state.hookRegistryVersion.load(Ordering::SeqCst);
    let paramsCacheKey = buildCacheKey(params);
    let shouldRefreshForParams = {
        let lastParamsCacheKey = state
            .lastParamsCacheKey
            .lock()
            .expect("toolpkg input menu params cache mutex poisoned");
        lastParamsCacheKey.as_deref() != Some(paramsCacheKey.as_str())
    };
    if shouldRefreshForParams {
        state
            .specsCache
            .lock()
            .expect("toolpkg input menu specs mutex poisoned")
            .clear();
        state.hasLoadedOnce.store(false, Ordering::SeqCst);
    }

    let cachedSpecs = state
        .specsCache
        .lock()
        .expect("toolpkg input menu specs mutex poisoned")
        .clone();
    if shouldRefreshForParams
        || !state.hasLoadedOnce.load(Ordering::SeqCst)
        || state.lastHookRegistryVersion.load(Ordering::SeqCst) != registryVersion
    {
        triggerRefresh(state.clone(), params, registryVersion, &paramsCacheKey);
        if cachedSpecs.is_empty() {
            return vec![createLoadingToggle()];
        }
    }
    buildToggleDefinitions(&state.runtime, &cachedSpecs, params)
}

#[allow(non_snake_case)]
fn normalizeInputMenuSlot(slot: Option<&str>) -> String {
    match slot.map(str::trim).unwrap_or_default() {
        INPUT_MENU_SLOT_THINKING => INPUT_MENU_SLOT_THINKING.to_string(),
        INPUT_MENU_SLOT_MEMORY => INPUT_MENU_SLOT_MEMORY.to_string(),
        INPUT_MENU_SLOT_MODEL => INPUT_MENU_SLOT_MODEL.to_string(),
        INPUT_MENU_SLOT_TOOLS => INPUT_MENU_SLOT_TOOLS.to_string(),
        INPUT_MENU_SLOT_GENERAL => INPUT_MENU_SLOT_GENERAL.to_string(),
        INPUT_MENU_SLOT_DEFAULT => INPUT_MENU_SLOT_DEFAULT.to_string(),
        _ => INPUT_MENU_SLOT_DEFAULT.to_string(),
    }
}

#[allow(non_snake_case)]
fn buildCacheKey(params: &InputMenuToggleHookParams) -> String {
    format!(
        "{}|{}",
        params.runtime.clone().unwrap_or_default(),
        params.chatId.clone().unwrap_or_default()
    )
}

#[allow(non_snake_case)]
fn buildToggleDefinitions(
    runtime: &ToolPkgBridgeRuntime,
    specs: &[InputMenuSpec],
    params: &InputMenuToggleHookParams,
) -> Vec<InputMenuToggleDefinition> {
    if specs.is_empty() {
        return Vec::new();
    }
    specs
        .iter()
        .map(|spec| {
            let resolvedChecked = params
                .featureStates
                .get(&spec.id)
                .copied()
                .unwrap_or(spec.isChecked);
            let specForToggle = spec.clone();
            let paramsForToggle = params.clone();
            let runtimeForToggle = runtime.clone();
            InputMenuToggleDefinition {
                id: spec.id.clone(),
                title: Some(spec.title.clone()),
                description: Some(spec.description.clone()),
                icon: spec.icon.clone(),
                isChecked: resolvedChecked,
                isEnabled: true,
                slot: spec.slot.clone(),
                onToggle: Arc::new(move || {
                    if paramsForToggle
                        .featureStates
                        .contains_key(&specForToggle.id)
                    {
                        (paramsForToggle.onToggleFeature)(specForToggle.id.clone());
                        return;
                    }
                    runInputMenuToggleHook(&runtimeForToggle, &specForToggle, &paramsForToggle);
                }),
            }
        })
        .collect()
}

#[allow(non_snake_case)]
fn createLoadingToggle() -> InputMenuToggleDefinition {
    InputMenuToggleDefinition {
        id: "toolpkg_input_menu_loading".to_string(),
        title: Some("loading".to_string()),
        description: Some("loading".to_string()),
        icon: None,
        isChecked: false,
        isEnabled: false,
        slot: None,
        onToggle: Arc::new(|| {}),
    }
}

#[allow(non_snake_case)]
fn triggerRefresh(
    state: Arc<InputMenuState>,
    params: &InputMenuToggleHookParams,
    registryVersion: i64,
    paramsCacheKey: &str,
) {
    if !state
        .refreshFlag
        .compare_exchange(false, true, Ordering::SeqCst, Ordering::SeqCst)
        .is_ok()
    {
        return;
    }
    let paramsForRefresh = params.clone();
    let paramsCacheKeyForRefresh = paramsCacheKey.to_string();
    let taskRuntime = state.runtime.clone();
    let schedulerRuntime = taskRuntime.clone();
    launchTask(&schedulerRuntime, "operit-toolpkg-input-refresh", move || {
        Box::pin(async move {
            let resolved = loadSpecs(&taskRuntime, &paramsForRefresh).await;
            *state
                .specsCache
                .lock()
                .expect("toolpkg input menu specs mutex poisoned") = resolved;
            state.hasLoadedOnce.store(true, Ordering::SeqCst);
            state.lastHookRegistryVersion.store(registryVersion, Ordering::SeqCst);
            *state
                .lastParamsCacheKey
                .lock()
                .expect("toolpkg input menu params cache mutex poisoned") =
                Some(paramsCacheKeyForRefresh);
            state.refreshFlag.store(false, Ordering::SeqCst);
            InputMenuTogglePluginRegistry::notifyChanged();
        })
    });
}

#[allow(non_snake_case)]
async fn loadSpecs(
    runtime: &ToolPkgBridgeRuntime,
    params: &InputMenuToggleHookParams,
) -> Vec<InputMenuSpec> {
    let Some(state) = stateFor(&runtime.tool_handler()) else {
        return Vec::new();
    };
    let registeredHooks = state
        .hooks
        .lock()
        .expect("toolpkg input menu hook mutex poisoned")
        .clone();
    let mut resolved = Vec::new();
    let manager = runtime.package_manager();
    for hook in registeredHooks {
        let result = manager
            .runToolPkgMainHook(
                &hook.containerPackageName,
                &hook.functionName,
                TOOLPKG_EVENT_INPUT_MENU_TOGGLE,
                None,
                Some(&hook.pluginId),
                hook.functionSource.as_deref(),
                serde_json::json!({
                    "action": "create",
                    "chatId": params.chatId,
                    "runtime": params.runtime,
                }),
                None,
                None,
                None,
            )
            .await;
        let value = match result {
            Ok(output) => decodeToolPkgHookResult(output),
            Err(error) => {
                AppLogger::e(
                    TAG,
                    &format!(
                        "ToolPkg input menu hook failed: {}:{} {}",
                        hook.containerPackageName, hook.pluginId, error
                    ),
                );
                None
            }
        };
        let definitions = parseInputMenuDefinitions(
            value.as_ref(),
            &hook.containerPackageName,
            &hook.functionName,
            &hook.pluginId,
            hook.functionSource.as_deref(),
        );
        resolved.extend(definitions);
    }
    resolved
}

#[derive(Clone, Debug, PartialEq, Eq)]
struct InputMenuSpec {
    containerPackageName: String,
    functionName: String,
    pluginId: String,
    functionSource: Option<String>,
    id: String,
    title: String,
    description: String,
    icon: Option<String>,
    isChecked: bool,
    slot: Option<String>,
}

#[allow(non_snake_case)]
fn parseInputMenuDefinitions(
    decoded: Option<&Value>,
    containerPackageName: &str,
    functionName: &str,
    pluginId: &str,
    functionSource: Option<&str>,
) -> Vec<InputMenuSpec> {
    let Some(array) = inputMenuDefinitionArray(decoded) else {
        return Vec::new();
    };
    let mut specs = Vec::new();
    for item in array {
        let Value::Object(object) = item else {
            continue;
        };
        let id = object
            .get("id")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let title = object
            .get("title")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        if id.is_empty() || title.is_empty() {
            continue;
        }
        let description = object
            .get("description")
            .and_then(Value::as_str)
            .unwrap_or_default()
            .trim()
            .to_string();
        let icon = object
            .get("icon")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        let slot = object
            .get("slot")
            .and_then(Value::as_str)
            .map(str::trim)
            .filter(|value| !value.is_empty())
            .map(ToString::to_string);
        specs.push(InputMenuSpec {
            containerPackageName: containerPackageName.to_string(),
            functionName: functionName.to_string(),
            pluginId: pluginId.to_string(),
            functionSource: functionSource.map(ToString::to_string),
            id,
            title,
            description,
            icon,
            isChecked: object
                .get("isChecked")
                .and_then(Value::as_bool)
                .unwrap_or(false),
            slot: slot.map(|value| normalizeInputMenuSlot(Some(&value))),
        });
    }
    specs
}

#[allow(non_snake_case)]
fn inputMenuDefinitionArray(decoded: Option<&Value>) -> Option<Vec<Value>> {
    match decoded? {
        Value::Array(array) => Some(array.clone()),
        Value::Object(object) => object.get("toggles").and_then(Value::as_array).cloned(),
        _ => None,
    }
}

#[allow(non_snake_case)]
fn runInputMenuToggleHook(
    runtime: &ToolPkgBridgeRuntime,
    spec: &InputMenuSpec,
    params: &InputMenuToggleHookParams,
) {
    let runtime = runtime.to_owned();
    let spec = spec.to_owned();
    let params = params.to_owned();
    super::ToolPkgHookBridgeSupport::scheduleToolPkgNotification(
        "operit-toolpkg-notification",
        move || {
            Box::pin(async move {
                let runtime = &runtime;
                let spec = &spec;
                let params = &params;
                let manager = runtime.package_manager();
                if let Err(error) = manager
                    .runToolPkgMainHook(
                        &spec.containerPackageName,
                        &spec.functionName,
                        TOOLPKG_EVENT_INPUT_MENU_TOGGLE,
                        None,
                        Some(&spec.pluginId),
                        spec.functionSource.as_deref(),
                        serde_json::json!({
                            "action": "toggle",
                            "toggleId": spec.id,
                            "chatId": params.chatId,
                            "runtime": params.runtime,
                        }),
                        None,
                        None,
                        None,
                    )
                    .await
                {
                    AppLogger::e(
                        TAG,
                        &format!(
                            "ToolPkg input menu toggle hook failed: {}:{} {}",
                            spec.containerPackageName, spec.pluginId, error
                        ),
                    );
                }
                // Read definitions only after the plugin has persisted its new checked state.
                if let Some(state) = stateFor(&runtime.tool_handler()) {
                    let registryVersion = state.hookRegistryVersion.load(Ordering::SeqCst);
                    let paramsCacheKey = buildCacheKey(params);
                    triggerRefresh(state, params, registryVersion, &paramsCacheKey);
                }
            })
        },
    );
}

#[allow(non_snake_case)]
fn launchTask<F>(runtime: &ToolPkgBridgeRuntime, taskName: &str, task: F)
where
    F: FnOnce() -> operit_plugin_sdk::javascript::JsExecutionFuture<()> + Send + 'static,
{
    runtime
        .host_manager()
        .hostRuntimeTaskSchedulerHost
        .as_ref()
        .expect("HostRuntimeTaskSchedulerHost is required for ToolPkg input menu tasks")
        .scheduleHostRuntimeAsyncTask(taskName, Box::new(task))
        .expect("host runtime task scheduler must schedule ToolPkg input menu task");
}
