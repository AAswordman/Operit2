use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::{Arc, Mutex};

use serde::{Deserialize, Serialize};

use operit_store::PreferencesDataStore::{
    stringPreferencesKey, PreferencesDataStore, PreferencesDataStoreError,
};

use operit_tools::ToolExecutionManager::{AITool, ToolEffect};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AiPermissionMode {
    Disabled,
    ReadOnly,
    WorkspaceWrite,
    Full,
}

impl AiPermissionMode {
    pub fn fromString(value: Option<&str>) -> Result<Self, PreferencesDataStoreError> {
        match value {
            None => Ok(Self::WorkspaceWrite),
            Some("Disabled") | Some("DISABLED") => Ok(Self::Disabled),
            Some("ReadOnly") | Some("READ_ONLY") => Ok(Self::ReadOnly),
            Some("WorkspaceWrite") | Some("WORKSPACE_WRITE") => Ok(Self::WorkspaceWrite),
            Some("Full") | Some("FULL") => Ok(Self::Full),
            Some(value) => Err(PreferencesDataStoreError::Message(format!(
                "unknown AI permission mode: {value}"
            ))),
        }
    }

    pub fn name(&self) -> &'static str {
        match self {
            Self::Disabled => "Disabled",
            Self::ReadOnly => "ReadOnly",
            Self::WorkspaceWrite => "WorkspaceWrite",
            Self::Full => "Full",
        }
    }

    pub fn allowsEffect(&self, effect: ToolEffect) -> bool {
        match (self, effect) {
            (Self::Disabled, _) => false,
            (Self::ReadOnly, ToolEffect::READ) => true,
            (Self::ReadOnly, ToolEffect::WRITE) => false,
            (Self::WorkspaceWrite | Self::Full, _) => true,
        }
    }
}

/// Result returned by an interactive permission requester.
#[derive(Clone, Debug, PartialEq, Eq)]
pub enum PermissionRequestResult {
    /// Allow only the current tool request.
    ALLOW,
    /// Deny the current tool request.
    DENY,
    /// Allow matching tool requests until this runtime session ends.
    ALLOW_SESSION,
    /// Report a failed approval request without claiming that the user denied it.
    ERROR(String),
}

type AsyncPermissionRequestFuture =
    Pin<Box<dyn Future<Output = PermissionRequestResult> + Send + 'static>>;
type AsyncPermissionRequester = Arc<
    dyn Fn(AITool, String, Option<String>) -> AsyncPermissionRequestFuture + Send + Sync + 'static,
>;
type OperationDescriptionGenerator = Arc<dyn Fn(&AITool) -> String + Send + Sync + 'static>;

/// The runtime's live handlers own their permission session. A global
/// registry must never keep a finished identity's approvals or journal alive.
#[derive(Clone)]
pub struct ToolPermissionSystem {
    state: Arc<PermissionSession>,
}

struct PermissionSession {
    data_store: PreferencesDataStore,
    descriptions: Mutex<BTreeMap<String, OperationDescriptionGenerator>>,
    requester: Mutex<Option<AsyncPermissionRequester>>,
    approved: Mutex<BTreeSet<String>>,
}

impl ToolPermissionSystem {
    /// Device placement is resolved before permission checks. A session
    /// approval on one host cannot silently follow that tool to another one.
    fn approval_key(tool: &AITool) -> String {
        if crate::moss_execution::terminal_tool(&tool.name) {
            let field = |name: &str| tool.parameters.iter().find(|p| p.name == name)
                .map(|p| p.value.as_str());
            let handle_owner = field("session_id").and_then(|s| s.strip_prefix("terminal://"))
                .and_then(|s| s.split_once('/')).map(|(owner, _)| owner);
            if let Some(node) = handle_owner.or_else(|| field("node_id")) {
                return serde_json::json!(["terminal",tool.name,node,field("moss_profile_revision"),
                    field("type"),field("profile_id")]).to_string();
            }
        }
        tool.name.clone()
    }
    /// Share callbacks and session grants only with other live handles
    /// belonging to this exact storage owner.
    pub fn withStorage(storage: Arc<dyn operit_host_api::RuntimeStorageHost>) -> Self {
        type Systems = Vec<(std::sync::Weak<dyn operit_host_api::RuntimeStorageHost>, std::sync::Weak<PermissionSession>)>;
        static SYSTEMS: std::sync::OnceLock<Mutex<Systems>> = std::sync::OnceLock::new();
        let owner = Arc::downgrade(&storage);
        let mut systems = SYSTEMS.get_or_init(Default::default).lock().expect("Permission systems poisoned");
        systems.retain(|(_, state)| state.strong_count() != 0);
        if let Some(state) = systems.iter()
            .find(|(key, _)| key.ptr_eq(&owner))
            .and_then(|(_, state)| state.upgrade())
        {
            return Self { state };
        }
        let state = Arc::new(PermissionSession {
            data_store: PreferencesDataStore::newWithStorage(
                storage, operit_util::RuntimeStorageLayout::TOOL_PERMISSIONS_PREFERENCES_PATH,
            ),
            descriptions: Mutex::new(BTreeMap::new()),
            requester: Mutex::new(None),
            approved: Mutex::new(BTreeSet::new()),
        });
        systems.push((owner, Arc::downgrade(&state)));
        Self { state }
    }

    /// Returns the preferences key used for the global tool permission setting.
    #[allow(non_snake_case)]
    fn AI_PERMISSION_MODE() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("ai_permission_mode")
    }

    /// Registers a human-readable operation description generator for a tool.
    #[allow(non_snake_case)]
    pub fn registerOperationDescription<F>(&self, toolName: &str, descriptionGenerator: F)
    where
        F: Fn(&AITool) -> String + Send + Sync + 'static,
    {
        self.state.descriptions
            .lock()
            .expect("tool permission registry mutex poisoned")
            .insert(toolName.to_string(), Arc::new(descriptionGenerator));
    }

    /// Installs the asynchronous callback used when a tool requires user approval.
    #[allow(non_snake_case)]
    pub fn setAsyncPermissionRequester<F, TFuture>(&self, requester: F)
    where
        F: Fn(AITool, String, Option<String>) -> TFuture + Send + Sync + 'static,
        TFuture: Future<Output = PermissionRequestResult> + Send + 'static,
    {
        *self.state.requester
            .lock()
            .expect("tool async permission requester mutex poisoned") =
            Some(Arc::new(move |tool, description, chatId| {
                Box::pin(requester(tool, description, chatId))
            }));
    }

    /// Removes the active interactive permission requester.
    #[allow(non_snake_case)]
    pub fn clearAsyncPermissionRequester(&self) {
        *self.state.requester
            .lock()
            .expect("tool async permission requester mutex poisoned") = None;
    }

    /// Clears approvals that were granted for the current runtime session.
    #[allow(non_snake_case)]
    pub fn clearSessionApprovals(&self) {
        self.state.approved
            .lock()
            .expect("tool permission session approvals mutex poisoned")
            .clear();
    }

    /// Saves the global AI permission mode used to allow or block tool effects.
    #[allow(non_snake_case)]
    pub fn saveAiPermissionMode(
        &self,
        mode: AiPermissionMode,
    ) -> Result<(), PreferencesDataStoreError> {
        self.state.data_store.edit(|preferences| {
            preferences.set(&Self::AI_PERMISSION_MODE(), mode.name().to_string());
        })
    }

    /// Reads the global AI permission mode used to allow or block tool effects.
    #[allow(non_snake_case)]
    pub fn getAiPermissionMode(&self) -> Result<AiPermissionMode, PreferencesDataStoreError> {
        let preferences = self.state.data_store.data()?;
        AiPermissionMode::fromString(preferences.getTyped::<String>(&Self::AI_PERMISSION_MODE())?.as_deref())
    }

    /// Builds the description shown to the requester for a tool invocation.
    #[allow(non_snake_case)]
    pub fn getOperationDescription(&self, tool: &AITool) -> String {
        self.state.descriptions
            .lock()
            .expect("tool permission registry mutex poisoned")
            .get(&tool.name)
            .map(|generator| generator(tool))
            .unwrap_or_else(|| format!("Tool operation: {}", tool.name))
    }

    /// Asynchronously requests approval for a tool invocation that can escape the sandbox boundary.
    #[allow(non_snake_case)]
    pub async fn checkSandboxEscapeApprovalAsync(
        &self,
        tool: &AITool,
        chatId: Option<String>,
    ) -> Result<bool, PreferencesDataStoreError> {
        self.requestPermissionAsync(tool, chatId).await
    }

    /// Refreshes permission request state exposed to front-end observers.
    #[allow(non_snake_case)]
    pub fn refreshPermissionRequestState(&self) -> bool {
        false
    }

    /// Awaits one registered approval callback and applies its result to session state.
    #[allow(non_snake_case)]
    async fn requestPermissionAsync(
        &self,
        tool: &AITool,
        chatId: Option<String>,
    ) -> Result<bool, PreferencesDataStoreError> {
        if self.state.approved
            .lock()
            .expect("tool permission session approvals mutex poisoned")
            .contains(&Self::approval_key(tool))
        {
            return Ok(true);
        }

        let description = self.getOperationDescription(tool);
        let requester = self.state.requester
            .lock()
            .expect("tool async permission requester mutex poisoned")
            .clone();
        let result = match requester {
            Some(callback) => callback(tool.clone(), description, chatId).await,
            None => PermissionRequestResult::ERROR("Tool approval requester is not installed.".into()),
        };

        self.applyPermissionResult(tool, result)
    }

    /// Applies an approval decision to the current tool request and session state.
    #[allow(non_snake_case)]
    fn applyPermissionResult(
        &self,
        tool: &AITool,
        result: PermissionRequestResult,
    ) -> Result<bool, PreferencesDataStoreError> {
        match result {
            PermissionRequestResult::ALLOW => Ok(true),
            PermissionRequestResult::DENY => Ok(false),
            PermissionRequestResult::ERROR(error) => Err(PreferencesDataStoreError::Message(
                format!("Tool approval failed: {error}"),
            )),
            PermissionRequestResult::ALLOW_SESSION => {
                self.state.approved
                    .lock()
                    .expect("tool permission session approvals mutex poisoned")
                    .insert(Self::approval_key(tool));
                Ok(true)
            }
        }
    }
}

#[cfg(test)]
mod owner_tests {
    use super::*;

    #[test]
    fn session_approval_cannot_follow_a_placed_terminal_to_another_device() {
        let key = |node: &str, revision: &str| ToolPermissionSystem::approval_key(&AITool {
            name: "execute_in_terminal_session".into(),
            parameters: vec![
                crate::ToolExecutionManager::ToolParameter {name:"node_id".into(),value:node.into()},
                crate::ToolExecutionManager::ToolParameter {name:"moss_profile_revision".into(),value:revision.into()},
            ],
        });
        assert_ne!(key("phone","1"),key("desk","1"));
        assert_ne!(key("desk","1"),key("desk","2"));
        assert_eq!(key("desk","1"),key("desk","1"));
    }

    #[test]
    fn permission_session_releases_its_journal_and_forgets_grants_on_last_drop() {
        let root = std::env::temp_dir().join(format!("operit-permission-session-{}", uuid::Uuid::new_v4()));
        let host: Arc<dyn operit_host_api::RuntimeStorageHost> = Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")),
        );
        let handle = ToolPermissionSystem::withStorage(host.clone());
        handle.saveAiPermissionMode(AiPermissionMode::ReadOnly).unwrap();
        handle.state.approved.lock().unwrap().insert("write_file".into());
        let session = Arc::downgrade(&handle.state);
        let other = ToolPermissionSystem::withStorage(host.clone());
        drop(handle);
        assert!(other.state.approved.lock().unwrap().contains("write_file"));
        drop(other);
        assert!(session.upgrade().is_none());
        let reopened = ToolPermissionSystem::withStorage(host);
        assert!(reopened.state.approved.lock().unwrap().is_empty());
        assert_eq!(reopened.getAiPermissionMode().unwrap(), AiPermissionMode::ReadOnly);
        drop(reopened);
        std::fs::remove_dir_all(root).unwrap();
    }

    /// Reuses the owning runtime's callbacks and session grants without sharing another identity's state.
    #[test]
    fn permission_handles_share_only_with_their_storage_owner() {
        let root = std::env::temp_dir().join(format!("operit-permission-owners-{}", uuid::Uuid::new_v4()));
        let first: Arc<dyn operit_host_api::RuntimeStorageHost> = Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("first"), root.join("first-workspaces")),
        );
        let second: Arc<dyn operit_host_api::RuntimeStorageHost> = Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("second"), root.join("second-workspaces")),
        );
        let firstSystem = ToolPermissionSystem::withStorage(first.clone());
        let firstAgain = ToolPermissionSystem::withStorage(first);
        let secondSystem = ToolPermissionSystem::withStorage(second);
        assert!(Arc::ptr_eq(&firstSystem.state, &firstAgain.state));
        firstSystem.state.approved.lock().unwrap().insert("write_file".into());
        assert!(firstAgain.state.approved.lock().unwrap().contains("write_file"));
        assert!(secondSystem.state.approved.lock().unwrap().is_empty());
    }
}

#[cfg(test)]
mod permission_mode_tests {
    use super::AiPermissionMode;
    use operit_tools::ToolExecutionManager::ToolEffect;

    #[test]
    fn disabled_mode_has_a_stable_value_and_rejects_every_effect() {
        assert_eq!(AiPermissionMode::fromString(Some("Disabled")).unwrap(), AiPermissionMode::Disabled);
        assert_eq!(AiPermissionMode::Disabled.name(), "Disabled");
        assert_eq!(serde_json::to_string(&AiPermissionMode::Disabled).unwrap(), "\"Disabled\"");
        assert!(!AiPermissionMode::Disabled.allowsEffect(ToolEffect::READ));
        assert!(!AiPermissionMode::Disabled.allowsEffect(ToolEffect::WRITE));
    }
}
