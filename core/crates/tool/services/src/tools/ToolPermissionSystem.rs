use std::collections::{BTreeMap, BTreeSet};
use std::future::Future;
use std::pin::Pin;
use std::sync::Arc;

use arc_swap::{ArcSwap, ArcSwapOption};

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

/// The three AI tool-call review toggles (key names match the Operit originals, default off).
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize, Default)]
#[allow(non_snake_case)]
pub struct ToolReviewSettings {
    pub insideWorkspace: bool,
    pub outsideWorkspace: bool,
    pub highRiskTools: bool,
}

type AsyncPermissionRequestFuture =
    Pin<Box<dyn Future<Output = PermissionRequestResult> + Send + 'static>>;
type AsyncPermissionRequester = Arc<
    dyn Fn(AITool, String, Option<String>) -> AsyncPermissionRequestFuture + Send + Sync + 'static,
>;
type OperationDescriptionGenerator = Arc<dyn Fn(&AITool) -> String + Send + Sync + 'static>;

/// Persists tool permission policy and mediates interactive permission checks.
#[derive(Clone)]
pub struct ToolPermissionSystem {
    dataStore: PreferencesDataStore,
    operationDescriptionRegistry: Arc<ArcSwap<BTreeMap<String, OperationDescriptionGenerator>>>,
    asyncPermissionRequester: Arc<ArcSwapOption<AsyncPermissionRequester>>,
    sessionApprovedTools: Arc<ArcSwap<BTreeSet<String>>>,
}

impl ToolPermissionSystem {
    /// Shares policy and session approvals only within the explicitly supplied storage owner.
    pub fn withStorage(storage: Arc<dyn operit_host_api::RuntimeStorageHost>) -> Self {
        type Systems = Vec<(std::sync::Weak<dyn operit_host_api::RuntimeStorageHost>, ToolPermissionSystem)>;
        static SYSTEMS: ArcSwapOption<Systems> = ArcSwapOption::const_empty();
        let owner = Arc::downgrade(&storage);
        let find = |systems: &Systems| systems.iter()
            .find(|(key, _)| std::sync::Weak::ptr_eq(key, &owner))
            .map(|(_, system)| system.clone());
        if let Some(system) = SYSTEMS.load().as_deref().and_then(&find) {
            return system;
        }
        let system = Self::newForOwner(storage);
        let previous = SYSTEMS.rcu(|current| {
            if current.as_deref().and_then(&find).is_some() { return current.clone(); }
            let mut systems = current.as_deref().cloned().unwrap_or_default();
            systems.push((owner.clone(), system.clone()));
            Some(Arc::new(systems))
        });
        previous.as_deref().and_then(find).unwrap_or(system)
    }

    /// Builds an owner-local policy without retaining its transaction store in the process registry.
    pub(super) fn newForOwner(storage: Arc<dyn operit_host_api::RuntimeStorageHost>) -> Self {
        Self {
            dataStore: PreferencesDataStore::newWithStorage(
                storage, operit_util::RuntimeStorageLayout::TOOL_PERMISSIONS_PREFERENCES_PATH,
            ),
            operationDescriptionRegistry: Arc::new(ArcSwap::default()),
            asyncPermissionRequester: Arc::new(ArcSwapOption::empty()),
            sessionApprovedTools: Arc::new(ArcSwap::default()),
        }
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
        let generator: OperationDescriptionGenerator = Arc::new(descriptionGenerator);
        self.operationDescriptionRegistry.rcu(|current| {
            let mut registry = (**current).clone();
            registry.insert(toolName.to_string(), generator.clone());
            registry
        });
    }

    /// Installs the asynchronous callback used when a tool requires user approval.
    #[allow(non_snake_case)]
    pub fn setAsyncPermissionRequester<F, TFuture>(&self, requester: F)
    where
        F: Fn(AITool, String, Option<String>) -> TFuture + Send + Sync + 'static,
        TFuture: Future<Output = PermissionRequestResult> + Send + 'static,
    {
        let callback: AsyncPermissionRequester = Arc::new(move |tool, description, chatId| {
            Box::pin(requester(tool, description, chatId))
        });
        self.asyncPermissionRequester.store(Some(Arc::new(callback)));
    }

    /// Removes the active interactive permission requester.
    #[allow(non_snake_case)]
    pub fn clearAsyncPermissionRequester(&self) {
        self.asyncPermissionRequester.store(None);
    }

    /// Clears approvals that were granted for the current runtime session.
    #[allow(non_snake_case)]
    pub fn clearSessionApprovals(&self) {
        self.sessionApprovedTools.store(Arc::new(BTreeSet::new()));
    }

    /// Saves the global AI permission mode used to allow or block tool effects.
    #[allow(non_snake_case)]
    pub async fn saveAiPermissionMode(
        &self,
        mode: AiPermissionMode,
    ) -> Result<(), PreferencesDataStoreError> {
        self.dataStore.edit(|preferences| {
            preferences.set(&Self::AI_PERMISSION_MODE(), mode.name().to_string());
        }).await
    }

    /// Reads the global AI permission mode used to allow or block tool effects.
    #[allow(non_snake_case)]
    pub async fn getAiPermissionMode(&self) -> Result<AiPermissionMode, PreferencesDataStoreError> {
        let preferences = self.dataStore.data().await?;
        AiPermissionMode::fromString(preferences.getTyped::<String>(&Self::AI_PERMISSION_MODE())?.as_deref())
    }

    /// Returns the preference key for the inside-workspace review toggle.
    fn TOOL_REVIEW_INSIDE_WORKSPACE() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("tool_review_inside_workspace")
    }

    /// Returns the preference key for the outside-workspace review toggle.
    fn TOOL_REVIEW_OUTSIDE_WORKSPACE() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("tool_review_outside_workspace")
    }

    /// Returns the preference key for the high-risk tool review toggle.
    fn TOOL_REVIEW_HIGH_RISK_TOOLS() -> operit_store::PreferencesDataStore::PreferencesKey {
        stringPreferencesKey("tool_review_high_risk_tools")
    }

    /// Reads the three AI tool-call review toggles; absent keys default to off.
    #[allow(non_snake_case)]
    pub async fn getToolReviewSettings(&self) -> Result<ToolReviewSettings, PreferencesDataStoreError> {
        let preferences = self.dataStore.data().await?;
        Ok(ToolReviewSettings {
            insideWorkspace: preferences
                .getTyped::<bool>(&Self::TOOL_REVIEW_INSIDE_WORKSPACE())?
                .unwrap_or(false),
            outsideWorkspace: preferences
                .getTyped::<bool>(&Self::TOOL_REVIEW_OUTSIDE_WORKSPACE())?
                .unwrap_or(false),
            highRiskTools: preferences
                .getTyped::<bool>(&Self::TOOL_REVIEW_HIGH_RISK_TOOLS())?
                .unwrap_or(false),
        })
    }

    /// Persists all three AI tool-call review toggles together.
    #[allow(non_snake_case)]
    pub async fn saveToolReviewSettings(
        &self,
        settings: ToolReviewSettings,
    ) -> Result<(), PreferencesDataStoreError> {
        self.dataStore.edit(|preferences| {
            preferences.set(&Self::TOOL_REVIEW_INSIDE_WORKSPACE(), settings.insideWorkspace);
            preferences.set(&Self::TOOL_REVIEW_OUTSIDE_WORKSPACE(), settings.outsideWorkspace);
            preferences.set(&Self::TOOL_REVIEW_HIGH_RISK_TOOLS(), settings.highRiskTools);
        }).await
    }

    /// Requests user approval with an explicit review reason shown as the approval description.
    /// Review-driven confirmation is always a one-shot decision and never caches a session approval.
    #[allow(non_snake_case)]
    pub async fn checkApprovalWithDescriptionAsync(
        &self,
        tool: &AITool,
        chatId: Option<String>,
        description: String,
    ) -> Result<bool, PreferencesDataStoreError> {
        let requester = self.asyncPermissionRequester.load_full();
        let result = match requester {
            Some(callback) => callback(tool.clone(), description, chatId).await,
            None => PermissionRequestResult::ERROR("Tool approval requester is not installed.".into()),
        };
        match result {
            PermissionRequestResult::ALLOW | PermissionRequestResult::ALLOW_SESSION => Ok(true),
            PermissionRequestResult::DENY => Ok(false),
            PermissionRequestResult::ERROR(error) => Err(PreferencesDataStoreError::Message(
                format!("Tool approval failed: {error}"),
            )),
        }
    }

    /// Builds the description shown to the requester for a tool invocation.
    #[allow(non_snake_case)]
    pub fn getOperationDescription(&self, tool: &AITool) -> String {
        self.operationDescriptionRegistry
            .load()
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
        if self
            .sessionApprovedTools
            .load()
            .contains(&tool.name)
        {
            return Ok(true);
        }

        let description = self.getOperationDescription(tool);
        let requester = self
            .asyncPermissionRequester
            .load_full();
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
                self.sessionApprovedTools.rcu(|current| {
                    let mut approvals = (**current).clone();
                    approvals.insert(tool.name.clone());
                    approvals
                });
                Ok(true)
            }
        }
    }
}

#[cfg(test)]
mod owner_tests {
    use super::*;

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
        assert!(Arc::ptr_eq(&firstSystem.asyncPermissionRequester, &firstAgain.asyncPermissionRequester));
        firstSystem.sessionApprovedTools.store(Arc::new(BTreeSet::from(["write_file".into()])));
        assert!(firstAgain.sessionApprovedTools.load().contains("write_file"));
        assert!(secondSystem.sessionApprovedTools.load().is_empty());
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

#[cfg(test)]
mod tool_review_settings_tests {
    use super::*;

    /// Review toggles persist as three independent keys with an all-off default.
    #[tokio::test]
    async fn review_toggles_persist_and_default_to_off() {
        let root = std::env::temp_dir().join(format!("operit-tool-review-{}", uuid::Uuid::new_v4()));
        let storage: Arc<dyn operit_host_api::RuntimeStorageHost> = Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")),
        );
        let system = ToolPermissionSystem::withStorage(storage);
        assert_eq!(
            system.getToolReviewSettings().await.unwrap(),
            ToolReviewSettings::default()
        );
        system.saveToolReviewSettings(ToolReviewSettings {
            insideWorkspace: true,
            outsideWorkspace: false,
            highRiskTools: true,
        }).await.unwrap();
        assert_eq!(
            system.getToolReviewSettings().await.unwrap(),
            ToolReviewSettings {
                insideWorkspace: true,
                outsideWorkspace: false,
                highRiskTools: true,
            }
        );
        drop(system);
        let _ = std::fs::remove_dir_all(root);
    }

    /// Review-driven approval surfaces the supplied review reason without caching session approval.
    #[tokio::test]
    async fn review_approval_uses_the_supplied_description() {
        let root = std::env::temp_dir().join(format!("operit-review-approval-{}", uuid::Uuid::new_v4()));
        let storage: Arc<dyn operit_host_api::RuntimeStorageHost> = Arc::new(
            operit_host_native_storage::NativeRuntimeStorageHost::new(root.join("runtime"), root.join("workspaces")),
        );
        let system = ToolPermissionSystem::withStorage(storage);
        let tool = AITool { name: "write_file".into(), parameters: Vec::new() };
        system.sessionApprovedTools.store(Arc::new(BTreeSet::from(["write_file".into()])));
        system.setAsyncPermissionRequester(|tool, description, _chat_id| async move {
            assert_eq!(description, "review reason");
            PermissionRequestResult::ALLOW
        });
        let approved = system
            .checkApprovalWithDescriptionAsync(&tool, None, "review reason".to_string())
            .await
            .unwrap();
        assert!(approved);
        drop(system);
        let _ = std::fs::remove_dir_all(root);
    }
}
