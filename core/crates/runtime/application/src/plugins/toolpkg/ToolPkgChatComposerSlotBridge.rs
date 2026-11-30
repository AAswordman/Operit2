use std::collections::HashMap;
use std::sync::{Arc, Mutex, OnceLock};

use operit_plugin_sdk::toolpkg::ToolPkgPackageModels::ToolPkgChatComposerSlot;
use operit_plugin_sdk::toolpkg::ToolPkgParser::ToolPkgContainerRuntime;
use operit_tools::tools::AIToolHandler::AIToolHandler;

use crate::plugins::toolpkg::ToolPkgHookBridgeSupport::ToolPkgBridgeRuntime;

/// One composer-slot state per assembled application runtime, keyed by its tool handler.
struct ChatComposerSlotState {
    slots: Mutex<Vec<ToolPkgChatComposerSlot>>,
}

static CHAT_COMPOSER_SLOT_STATES: OnceLock<Mutex<HashMap<usize, Arc<ChatComposerSlotState>>>> =
    OnceLock::new();

/// Exposes the host-composed chat composer extensions to every chat surface.
pub struct ToolPkgChatComposerSlotBridge {
    runtime: ToolPkgBridgeRuntime,
}

impl ToolPkgChatComposerSlotBridge {
    /// Creates a composer-slot bridge for one application runtime.
    pub fn new(runtime: ToolPkgBridgeRuntime) -> Self {
        Self { runtime }
    }

    /// Rebuilds the host-owned slot composition from enabled ToolPkg containers.
    #[allow(non_snake_case)]
    pub fn register(runtime: ToolPkgBridgeRuntime) {
        let state = Arc::new(ChatComposerSlotState {
            slots: Mutex::new(Vec::new()),
        });
        let states = CHAT_COMPOSER_SLOT_STATES.get_or_init(|| Mutex::new(HashMap::new()));
        let key = runtime.tool_handler().registryKey();
        states.lock().expect("toolpkg chat composer states mutex poisoned").insert(key, state);
    }

    /// Returns the state registered for this tool handler's runtime.
    #[allow(non_snake_case)]
    fn stateFor(&self) -> Option<Arc<ChatComposerSlotState>> {
        let states = CHAT_COMPOSER_SLOT_STATES.get_or_init(|| Mutex::new(HashMap::new()));
        let key = self.runtime.tool_handler().registryKey();
        states.lock().expect("toolpkg chat composer states mutex poisoned").get(&key).cloned()
    }

    /// Synchronizes this bridge from the committed active package catalog.
    #[allow(non_snake_case)]
    pub fn syncToolPkgRegistrations(handler: &AIToolHandler, active_containers: &[ToolPkgContainerRuntime]) {
        let states = CHAT_COMPOSER_SLOT_STATES.get_or_init(|| Mutex::new(HashMap::new()));
        let key = handler.registryKey();
        let Some(state) = states.lock().expect("toolpkg chat composer states mutex poisoned").get(&key).cloned() else {
            return;
        };
        let mut contributions = active_containers
            .iter()
            .flat_map(|container| {
                container
                    .chatComposerSlots
                    .iter()
                    .map(move |contribution| ToolPkgChatComposerSlot {
                        containerRuntime: container.clone(),
                        containerPackageName: container.packageName.clone(),
                        contributionId: contribution.id.clone(),
                        slot: contribution.slot.clone(),
                        screen: contribution.screen.clone(),
                        screenExport: contribution.screenExport.clone(),
                        order: contribution.order,
                        keepAlive: contribution.keepAlive,
                    })
            })
            .collect::<Vec<_>>();
        contributions.sort_by(|left, right| {
            left.order
                .cmp(&right.order)
                .then_with(|| left.containerPackageName.cmp(&right.containerPackageName))
                .then_with(|| left.contributionId.cmp(&right.contributionId))
        });
        *state
            .slots
            .lock()
            .expect("toolpkg chat composer slot mutex poisoned") = contributions;
    }

    /// Returns the host-composed contributions registered for one named slot.
    #[allow(non_snake_case)]
    pub fn createSlotDefinitions(&self, slot: String) -> Vec<ToolPkgChatComposerSlot> {
        let normalized_slot = slot.trim().to_ascii_lowercase();
        let Some(state) = self.stateFor() else { return Vec::new(); };
        let definitions = state
            .slots
            .lock()
            .expect("toolpkg chat composer slot mutex poisoned")
            .iter()
            .filter(|contribution| contribution.slot == normalized_slot)
            .cloned()
            .collect();
        definitions
    }
}
