use std::collections::{BTreeMap, HashMap};
use std::sync::{Arc, Mutex, OnceLock};

use operit_plugin_sdk::toolpkg::ToolPkgHooks::ToolPkgAiProviderRegistration;
use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgContainerRuntime;
use operit_tools::tools::AIToolHandler::AIToolHandler;

use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;

/// One AI provider registry per assembled application runtime, keyed by its tool handler.
struct AiProviderState {
    providersById: Mutex<BTreeMap<String, ToolPkgAiProviderRegistration>>,
}

static AI_PROVIDER_STATES: OnceLock<Mutex<HashMap<usize, Arc<AiProviderState>>>> = OnceLock::new();

pub struct ToolPkgAiProviderRegistry;

impl ToolPkgAiProviderRegistry {
    /// Registers an empty provider catalog for one application runtime.
    pub fn register(runtime: ToolPkgBridgeRuntime) {
        let state = Arc::new(AiProviderState {
            providersById: Mutex::new(BTreeMap::new()),
        });
        let states = AI_PROVIDER_STATES.get_or_init(|| Mutex::new(HashMap::new()));
        let key = runtime.tool_handler().registryKey();
        states.lock().expect("toolpkg ai provider states mutex poisoned").insert(key, state);
    }

    /// Returns the state registered for this tool handler's runtime.
    #[allow(non_snake_case)]
    fn stateFor(handler: &AIToolHandler) -> Option<Arc<AiProviderState>> {
        let states = AI_PROVIDER_STATES.get_or_init(|| Mutex::new(HashMap::new()));
        let key = handler.registryKey();
        states.lock().expect("toolpkg ai provider states mutex poisoned").get(&key).cloned()
    }

    /// Returns a registered ToolPkg AI provider by identifier.
    pub fn get(handler: &AIToolHandler, providerId: &str) -> Option<ToolPkgAiProviderRegistration> {
        Self::stateFor(handler)?
            .providersById
            .lock()
            .expect("toolpkg ai provider registry mutex poisoned")
            .get(&providerId.trim().to_ascii_lowercase())
            .cloned()
    }

    /// Lists all registered ToolPkg AI providers.
    pub fn list(handler: &AIToolHandler) -> Vec<ToolPkgAiProviderRegistration> {
        let Some(state) = Self::stateFor(handler) else { return Vec::new(); };
        let mut providers = state
            .providersById
            .lock()
            .expect("toolpkg ai provider registry mutex poisoned")
            .values()
            .cloned()
            .collect::<Vec<_>>();
        providers.sort_by(|left, right| left.providerId.cmp(&right.providerId));
        providers
    }

    /// Synchronizes this bridge from the committed active package catalog.
    #[allow(non_snake_case)]
    pub fn syncToolPkgRegistrations(handler: &AIToolHandler, activeContainers: &[ToolPkgContainerRuntime]) {
        let Some(state) = Self::stateFor(handler) else { return; };
        let providers = activeContainers
            .iter()
            .flat_map(|runtime| {
                runtime
                    .aiProviders
                    .iter()
                    .map(|provider| ToolPkgAiProviderRegistration {
                        containerPackageName: runtime.packageName.clone(),
                        providerId: provider.id.clone(),
                        displayName: provider.displayName.clone(),
                        description: provider.description.clone(),
                        listModelsFunctionName: provider.listModelsHandler.function.clone(),
                        listModelsFunctionSource: provider.listModelsHandler.functionSource.clone(),
                        sendMessageFunctionName: provider.sendMessageHandler.function.clone(),
                        sendMessageFunctionSource: provider
                            .sendMessageHandler
                            .functionSource
                            .clone(),
                        testConnectionFunctionName: provider.testConnectionHandler.function.clone(),
                        testConnectionFunctionSource: provider
                            .testConnectionHandler
                            .functionSource
                            .clone(),
                        calculateInputTokensFunctionName: provider
                            .calculateInputTokensHandler
                            .function
                            .clone(),
                        calculateInputTokensFunctionSource: provider
                            .calculateInputTokensHandler
                            .functionSource
                            .clone(),
                    })
            })
            .map(|registration| {
                (
                    registration.providerId.trim().to_ascii_lowercase(),
                    registration,
                )
            })
            .collect::<BTreeMap<_, _>>();
        *state
            .providersById
            .lock()
            .expect("toolpkg ai provider registry mutex poisoned") = providers;
    }
}
