use crate::plugins::PluginSnapshot::PluginSnapshot;
use std::collections::{BTreeMap, HashMap};
use std::sync::atomic::{AtomicBool, AtomicI64, Ordering};
use std::sync::Arc;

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
    hooks: PluginSnapshot<Vec<ToolPkgInputMenuToggleHookRegistration>>,
    specsCache: PluginSnapshot<Vec<InputMenuSpec>>,
    hasLoadedOnce: AtomicBool,
    hookRegistryVersion: AtomicI64,
    lastHookRegistryVersion: AtomicI64,
    lastParamsCacheKey: PluginSnapshot<Option<String>>,
    refreshFlag: AtomicBool,
}

static INPUT_MENU_STATES: PluginSnapshot<HashMap<usize, Arc<InputMenuState>>> = PluginSnapshot::empty();
const TAG: &str = "ToolPkgInputMenuToggleBridge";

/// Returns the input-menu state registered for this tool handler's runtime.
#[allow(non_snake_case)]
fn stateFor(handler: &AIToolHandler) -> Option<Arc<InputMenuState>> {
    let states = &INPUT_MENU_STATES;
    let key = handler.registryKey();
    states.load().get(&key).cloned()
}

/// Clears cached definitions and bumps the registry version after hooks or settings change.
#[allow(non_snake_case)]
fn invalidateState(state: &InputMenuState) {
    state.specsCache.replace(Vec::new());
    state.hasLoadedOnce.store(false, Ordering::SeqCst);
    state.lastParamsCacheKey.replace(None);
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

static INPUT_MENU_PLUGINS: PluginSnapshot<Vec<Arc<dyn InputMenuTogglePlugin>>> = PluginSnapshot::empty();
static INPUT_MENU_CHANGE_VERSION: AtomicI64 = AtomicI64::new(0);

pub struct InputMenuTogglePluginRegistry;

impl InputMenuTogglePluginRegistry {
    pub fn register(plugin: Arc<dyn InputMenuTogglePlugin>) {
        let id = plugin.id().to_string();
        Self::registerWithId(&id, plugin);
    }

    /// Registers a plugin under an explicit identity, replacing any prior registration with it.
    pub fn registerWithId(pluginId: &str, plugin: Arc<dyn InputMenuTogglePlugin>) {
        INPUT_MENU_PLUGINS.update(|plugins| {
            plugins.retain(|registered| registered.id() != pluginId);
            plugins.push(plugin.clone());
        });
        Self::notifyChanged();
    }

    pub fn unregister(pluginId: &str) {
        let changed = INPUT_MENU_PLUGINS.update(|plugins| {
            let before = plugins.len();
            plugins.retain(|plugin| plugin.id() != pluginId);
            plugins.len() != before
        });
        if changed {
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
        let plugins = INPUT_MENU_PLUGINS.load();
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
            hooks: PluginSnapshot::new(Vec::new()),
            specsCache: PluginSnapshot::new(Vec::new()),
            hasLoadedOnce: AtomicBool::new(false),
            hookRegistryVersion: AtomicI64::new(0),
            lastHookRegistryVersion: AtomicI64::new(-1),
            lastParamsCacheKey: PluginSnapshot::new(None),
            refreshFlag: AtomicBool::new(false),
            runtime: runtime.clone(),
        });
        let key = runtime.tool_handler().registryKey();
        INPUT_MENU_STATES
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
        let changed = state.hooks.update(|stored| {
            if *stored == hooks {
                return false;
            }
            stored.clone_from(&hooks);
            true
        });
        if !changed {
            return;
        }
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
            .specsCache.load().as_ref().clone();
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
            .lastParamsCacheKey.load();
        lastParamsCacheKey.as_deref() != Some(paramsCacheKey.as_str())
    };
    if shouldRefreshForParams {
        state.specsCache.replace(Vec::new());
        state.hasLoadedOnce.store(false, Ordering::SeqCst);
    }

    let cachedSpecs = state
        .specsCache.load().as_ref().clone();
    if shouldRefreshForParams
        || !state.hasLoadedOnce.load(Ordering::SeqCst)
        || state.lastHookRegistryVersion.load(Ordering::SeqCst) != registryVersion
    {
        triggerRefresh(state.clone(), params, registryVersion, &paramsCacheKey, false);
        if cachedSpecs.is_empty() {
            return vec![createLoadingToggle()];
        }
    } else if cachedSpecs.iter().any(|spec| spec.refreshOnRead) {
        triggerRefresh(state.clone(), params, registryVersion, &paramsCacheKey, true);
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
    liveOnly: bool,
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
            let cached = state.specsCache.load();
            let resolved = loadSpecs(&taskRuntime, &paramsForRefresh, liveOnly.then_some(cached.as_slice())).await;
            let changed = *cached != resolved;
            if changed {
                state.specsCache.replace(resolved);
            }
            state.hasLoadedOnce.store(true, Ordering::SeqCst);
            state.lastHookRegistryVersion.store(registryVersion, Ordering::SeqCst);
            state.lastParamsCacheKey.replace(Some(paramsCacheKeyForRefresh));
            state.refreshFlag.store(false, Ordering::SeqCst);
            if changed || !liveOnly {
                InputMenuTogglePluginRegistry::notifyChanged();
            }
        })
    });
}

#[allow(non_snake_case)]
async fn loadSpecs(
    runtime: &ToolPkgBridgeRuntime,
    params: &InputMenuToggleHookParams,
    cached: Option<&[InputMenuSpec]>,
) -> Vec<InputMenuSpec> {
    let Some(state) = stateFor(&runtime.tool_handler()) else {
        return Vec::new();
    };
    let registeredHooks = state
        .hooks.load().as_ref().clone();
    let mut resolved = Vec::new();
    let manager = runtime.package_manager();
    for hook in registeredHooks {
        if let Some(specs) = cached {
            let owned = specs.iter().filter(|spec| spec.containerPackageName == hook.containerPackageName && spec.pluginId == hook.pluginId);
            if !owned.clone().any(|spec| spec.refreshOnRead) {
                resolved.extend(owned.cloned());
                continue;
            }
        }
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
    refreshOnRead: bool,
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
            refreshOnRead: object.get("refreshOnRead") == Some(&Value::Bool(true)),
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
                    // A concurrent live read must not consume the refresh for a committed toggle.
                    let registryVersion = state.hookRegistryVersion.fetch_add(1, Ordering::SeqCst) + 1;
                    let paramsCacheKey = buildCacheKey(params);
                    triggerRefresh(state, params, registryVersion, &paramsCacheKey, false);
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
