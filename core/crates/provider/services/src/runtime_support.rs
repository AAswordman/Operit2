use std::future::Future;
use std::path::PathBuf;
use std::pin::Pin;
use std::sync::Arc;

use serde::{Deserialize, Serialize};
use serde_json::Value;

/// Contains only JSON object properties in provider configuration requests and snapshots.
pub type JsonObject = serde_json::Map<String, Value>;

use operit_model::FunctionType::FunctionType;
use operit_model::ModelConfigData::{ModelCapabilities, ProviderProfile, ResolvedModelConfig};
use operit_model::PromptFunctionType::PromptFunctionType;

/// Future returned by provider runtime continuation boundaries.
pub type ProviderRuntimeSupportFuture<'a, T> = Pin<Box<dyn Future<Output = T> + Send + 'a>>;

/// Describes the model binding selected for one runtime function.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ProviderFunctionModelBinding {
    pub providerId: String,
    pub modelId: String,
}

/// Describes a ToolPkg-backed AI provider registration.
pub type ProviderToolPkgAiProviderRegistration =
    operit_plugin_sdk::toolpkg::ToolPkgHooks::ToolPkgAiProviderRegistration;

/// The account facts Core keeps for a signed-in ToolPkg provider profile.
#[derive(Debug, Clone, PartialEq, Serialize, Deserialize)]
pub struct ProviderToolPkgAuthContext {
    /// The auth method the profile signed in through.
    pub authMethodId: String,
    pub accountLabel: Option<String>,
    /// The opaque object the plugin stored at sign-in (`pluginData`).
    pub pluginData: Option<Value>,
}

/// Captures a timestamp for provider request timing logs.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderMessageTiming {
    pub startedAtMs: u64,
}

/// Describes a package surfaced in provider prompt composition.
#[derive(Clone, Debug, PartialEq, Eq)]
pub struct ProviderPackageInfo {
    pub name: String,
    pub description: String,
}

/// Distinguishes presentation-only resolution from an authenticated model, speech or tool execution.
#[derive(Clone, Copy, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(rename_all = "lowercase")]
pub enum ChatConfigurationPurpose {
    /// Resolves conversation presentation without selecting a model execution profile.
    Display,
    /// Resolves an authenticated participant and snapshot for an actual execution.
    Execution,
}

/// Requests one plugin-resolved chat configuration using opaque context and participant keys.
#[derive(Clone, Debug, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ChatConfigurationRequest {
    /// Must be present on the wire; presentation never selects an execution participant implicitly.
    pub purpose: ChatConfigurationPurpose,
    pub chatId: Option<String>,
    /// Contains this configuration owner's conversation extension, read from the canonical record.
    pub chatExtension: Option<JsonObject>,
    pub participantId: Option<String>,
    pub promptFunctionType: PromptFunctionType,
    pub defaultModelBinding: ProviderFunctionModelBinding,
    pub defaultTtsConfigId: String,
}

impl ChatConfigurationRequest {
    /// Rejects cross-purpose calls before reading records or invoking a registered API handler.
    pub fn requirePurpose(&self, purpose: ChatConfigurationPurpose) -> Result<(), String> {
        if self.purpose != purpose {
            return Err(format!("Chat configuration purpose mismatch: expected {purpose:?}, received {:?}", self.purpose));
        }
        if purpose == ChatConfigurationPurpose::Display
            && self.participantId.is_some() {
            return Err("Display configuration cannot request an execution participant".to_string());
        }
        Ok(())
    }
}

/// Describes the plugin's generic conversation identity without selecting an execution profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ChatDisplayIdentity {
    pub title: String,
    pub avatarUri: Option<String>,
}

/// Describes one participant in the exact presentation order explicitly returned by the plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ChatDisplayParticipant {
    pub id: String,
    pub name: String,
    pub avatarUri: Option<String>,
}

/// Describes one explicit initial assistant message; a display response never requires an execution snapshot.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ChatInitialMessage {
    pub content: String,
    pub displayName: String,
    pub participantId: Option<String>,
}

/// Contains only display data and explicit ordered initialization messages, never an executable profile.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ChatConfigurationDisplayResult {
    pub contextKey: Option<String>,
    pub identity: Option<ChatDisplayIdentity>,
    pub participants: Vec<ChatDisplayParticipant>,
    pub initialMessages: Vec<ChatInitialMessage>,
    /// Identifies the catalog owner authenticated by the host, not a field accepted from plugin JSON.
    #[serde(skip)]
    pub extensionOwner: String,
}

impl ChatConfigurationDisplayResult {
    /// Validates presentation data independently of model, speech, tool bindings and execution snapshot requirements.
    pub fn validate(&self) -> Result<(), String> {
        if self.extensionOwner.trim().is_empty() {
            return Err("Display configuration extensionOwner is not authenticated".to_string());
        }
        match (&self.contextKey, &self.identity) {
            (None,None) => {
                if !self.participants.is_empty() || !self.initialMessages.is_empty() {
                    return Err("Unbound display configuration cannot declare participants or initial messages".to_string());
                }
            }
            (Some(key),Some(identity)) => {
                if key.trim().is_empty() || identity.title.trim().is_empty() {
                    return Err("Display configuration identity or contextKey is empty".to_string());
                }
            }
            _ => return Err("Display contextKey and identity must be bound together or explicitly null".to_string()),
        }
        let mut ids=std::collections::BTreeSet::new();
        for participant in &self.participants {
            if participant.id.trim().is_empty() || participant.name.trim().is_empty() {
                return Err("Display participant identity is empty".to_string());
            }
            if !ids.insert(&participant.id) {
                return Err(format!("Duplicate display participant: {}",participant.id));
            }
        }
        for message in &self.initialMessages {
            if let Some(id) = &message.participantId {
                if !ids.contains(id) {
                    return Err(format!("Initial message author is not a display participant: {id}"));
                }
            }
        }
        Ok(())
    }
}

/// Carries resource access already resolved by the owning plugin.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ChatResourceRoute {
    pub key: String,
    pub readable: bool,
    pub writable: bool,
}

/// Describes explicit tool source policy without referring to a stored domain entity.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ChatToolAccess {
    pub enabled: bool,
    pub allowedBuiltinTools: Vec<String>,
    pub allowedPackages: Vec<String>,
    pub allowedSkills: Vec<String>,
    pub allowedMcpServers: Vec<String>,
}

/// Supplies one complete execution identity, prompt and native configuration binding.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ChatParticipantProfile {
    pub id: String,
    pub name: String,
    pub avatarUri: Option<String>,
    pub introPrompt: String,
    pub userPreferencesText: String,
    pub openingStatement: String,
    pub modelBinding: ProviderFunctionModelBinding,
    pub ttsConfigId: String,
    pub toolAccess: ChatToolAccess,
    pub resources: Vec<ChatResourceRoute>,
}

/// Declares generic history ownership independently from the plugin's domain entities.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ChatHistoryPolicy {
    pub isolateParticipants: bool,
    pub labelUserMessages: bool,
}

/// Returns one execution participant and its plugin-owned conversation context.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
#[serde(deny_unknown_fields)]
pub struct ChatConfigurationResult {
    pub contextKey: String,
    pub historyPolicy: ChatHistoryPolicy,
    pub profile: ChatParticipantProfile,
    pub participants: Vec<ChatParticipantProfile>,
    /// Contains owner-isolated data for the current execution only; never persisted on messages.
    pub executionData: JsonObject,
    /// Identifies the actual registered owner injected by Rust after authenticated dispatch.
    #[serde(skip)]
    pub extensionOwner: String,
}

impl ChatConfigurationResult {
    /// Rejects malformed plugin descriptors before any model, speech or tool execution begins.
    pub fn validate(&self) -> Result<(), String> {
        if self.contextKey.trim().is_empty() {
            return Err("Chat configuration contextKey is empty".to_string());
        }
        if self.extensionOwner.trim().is_empty() {
            return Err("Chat configuration extensionOwner is not authenticated".to_string());
        }
        if self.participants.is_empty() {
            return Err("Chat configuration participants are empty".to_string());
        }
        if self.executionData.is_empty() {
            return Err("Chat execution data is empty".to_string());
        }
        let mut ids = std::collections::BTreeSet::new();
        for participant in &self.participants {
            if participant.id.trim().is_empty() || participant.name.trim().is_empty() {
                return Err("Chat participant identity is empty".to_string());
            }
            if !ids.insert(&participant.id) {
                return Err(format!("Duplicate chat participant: {}", participant.id));
            }
            if participant.modelBinding.providerId.trim().is_empty()
                || participant.modelBinding.modelId.trim().is_empty()
                || participant.ttsConfigId.trim().is_empty()
            {
                return Err(format!(
                    "Chat participant configuration is empty: {}",
                    participant.id
                ));
            }
            let mut routes = std::collections::BTreeSet::new();
            for route in &participant.resources {
                if route.key.trim().is_empty() || !routes.insert(&route.key) {
                    return Err(format!("Invalid chat resource route: {}", route.key));
                }
            }
        }
        if !self
            .participants
            .iter()
            .any(|participant| participant == &self.profile)
        {
            return Err("Selected chat profile is not an exact registered participant".to_string());
        }
        Ok(())
    }
}

/// Runs a batch of independent fields on a local inference worker.
pub type ProviderPrivacyDetector = Box<dyn Fn(Vec<String>, tokio::sync::SemaphorePermit<'static>) -> ProviderRuntimeSupportFuture<
    'static, Result<Vec<operit_host_api::LocalPrivacyDetection>, String>
> + Send + Sync>;

pub use crate::chat::llmprovider::PrivacyCache;

/// Describes one placeholder without exposing its original value to storage.
pub struct PrivacyPreview {
    pub label: String,
    pub preview: String,
    pub token: String,
    pub count: u32,
}

/// Records input size and local processing time without retaining any original text.
#[derive(Default)]
pub struct PrivacyActivity {
    pub input_tokens: u64,
    pub elapsed_micros: Option<u64>,
    pub total: u32,
    pub items: Vec<PrivacyPreview>,
}

/// Couples the current installation with its runtime cache and send-only activity sink.
pub struct ProviderPrivacySession {
    pub cache: Arc<PrivacyCache>,
    pub revision: String,
    pub detect: ProviderPrivacyDetector,
    pub elapsed_micros: Box<dyn FnOnce() -> Option<u64> + Send>,
    pub record: Box<dyn FnOnce(PrivacyActivity) -> ProviderRuntimeSupportFuture<'static, ()> + Send>,
}

/// Supplies runtime-owned data and plugin operations to provider code.
pub trait ProviderRuntimeSupport: Send + Sync {
    /// Captures the device's privacy preference at request time, including for cached providers.
    fn privacyDetector(&self) -> Result<Option<ProviderPrivacySession>, String> {
        Ok(None)
    }

    /// Persists request accounting through the runtime that owns the request.
    fn recordProviderModelRequest(&self, _capture: operit_store::repository::UsageStatisticsStore::UsageRequestCapture) -> ProviderRuntimeSupportFuture<'_, Result<operit_store::repository::UsageStatisticsStore::UsageRequestRecord, String>> {
        Box::pin(async move {
            Err("Usage accounting is unavailable in this runtime".into())
        })
    }

    /// Executes a local model on the device selected by its inference Binding.
    fn generateLocalLlm(&self, _bindingKey: String, _modelBinding: String, _request: Value, _settings: Value, _onToken: Option<Box<dyn Fn(bool, &str) + Send>>)
        -> Pin<Box<dyn Future<Output = Result<Value, String>> + Send + '_>> {
        Box::pin(async { Err("Local LLM runtime support is unavailable".to_string()) })
    }



    /// Records provider/model token usage.
    fn updateTokensForProviderModel<'a>(
        &'a self,
        providerModel: &'a str,
        inputTokens: i64,
        outputTokens: i64,
        cachedInputTokens: i64,
    ) -> ProviderRuntimeSupportFuture<'a, Result<(), String>>;

    /// Returns whether profile-document descriptions are excluded from prompt composition.
    fn disableUserPreferenceDescription(&self) -> Result<bool, String>;

    /// Returns the application's explicit current speech configuration binding.
    fn defaultTtsConfigId(&self) -> Result<String, String>;

    /// Invokes the unique enabled chat configuration API through authenticated host dispatch.
    fn resolveChatConfiguration(
        &self,
        request: ChatConfigurationRequest,
    ) -> Pin<Box<dyn Future<Output = Result<ChatConfigurationResult, String>> + Send + '_>>;

    /// Returns deployed skill package descriptions for provider prompt composition.
    fn aiVisibleSkillPackages(&self) -> ProviderRuntimeSupportFuture<'_, Result<Vec<ProviderPackageInfo>, String>>;

    /// Returns the model binding for a function.
    fn modelBindingForFunction(
        &self,
        functionType: FunctionType,
    ) -> ProviderRuntimeSupportFuture<'_, Result<ProviderFunctionModelBinding, String>>;

    /// Resolves a chat's independent model for the requested function.
    fn modelBindingForChat<'a>(
        &'a self,
        chatId: Option<&'a str>,
        functionType: FunctionType,
    ) -> ProviderRuntimeSupportFuture<'a, Result<ProviderFunctionModelBinding, String>>;

    /// Returns the resolved model config for a provider/model pair.
    fn resolvedModelConfig<'a>(
        &'a self,
        providerId: &'a str,
        modelId: &'a str,
    ) -> ProviderRuntimeSupportFuture<'a, Result<ResolvedModelConfig, String>>;

    /// Reports optional function capabilities without requiring that auxiliary model for a chat request.
    fn modelCapabilitiesForFunction(
        &self,
        functionType: FunctionType,
    ) -> ProviderRuntimeSupportFuture<'_, Result<Option<ModelCapabilities>, String>>;

    /// Returns the saved ChatGPT Codex session.
    fn loadCodexTokens(
        &self,
    ) -> Result<crate::chat::llmprovider::CodexOAuth::CodexOAuthTokens, String> {
        Err("Codex authorization is required".to_string())
    }

    /// Persists a refreshed ChatGPT Codex session.
    fn saveCodexTokens(
        &self,
        _tokens: crate::chat::llmprovider::CodexOAuth::CodexOAuthTokens,
    ) -> ProviderRuntimeSupportFuture<'_, Result<(), String>> {
        Box::pin(async move {
            Err("Codex authorization cannot be saved".to_string())
        })
    }

    /// Returns the provider profile for a provider id.
    fn providerProfile<'a>(
        &'a self,
        providerId: &'a str,
    ) -> ProviderRuntimeSupportFuture<'a, Result<ProviderProfile, String>>;

    /// Atomically acquires the provider's preferred usable credential at request time.
    fn reserveProviderApiKey<'a>(&'a self, providerId: &'a str) -> ProviderRuntimeSupportFuture<'a, Result<String, String>>;

    /// Records a structured outcome for the credential used by an actual HTTP attempt.
    fn reportProviderApiKey<'a>(&'a self, providerId: &'a str, key: &'a str, startedAt: i64,
        outcome: crate::chat::llmprovider::ApiKeyProvider::ApiKeyOutcome) -> ProviderRuntimeSupportFuture<'a, Result<(), String>>;

    /// Resolves the Core-owned ToolPkg credential at request time.
    ///
    /// `None` selects the existing API-key getter, `Some("")` selects a declared
    /// keyless method, and a non-empty value is the provider's access token.
    fn toolPkgProviderCredential(
        &self,
        providerTypeId: &str,
        providerId: &str,
        endpoint: &str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<String>, String>> + Send + '_>>;

    /// Resolves the signed-in facts a ToolPkg provider hook receives beside the token.
    fn toolPkgProviderAuthContext(
        &self,
        providerTypeId: &str,
        providerId: &str,
        endpoint: &str,
    ) -> Pin<Box<dyn Future<Output = Result<Option<ProviderToolPkgAuthContext>, String>> + Send + '_>>;

    /// Returns whether a tool package AI provider is registered.
    fn hasToolPkgAiProvider(&self, providerId: &str) -> bool;

    /// Returns a tool package AI provider registration.
    fn toolPkgAiProvider(&self, providerId: &str) -> Option<ProviderToolPkgAiProviderRegistration>;

    /// Invokes a tool package AI provider function.
    fn runToolPkgAiProviderHook(
        &self,
        containerPackageName: &str,
        functionName: &str,
        functionSource: Option<&str>,
        event: &str,
        tag: Option<String>,
        sourceKey: Option<String>,
        eventPayload: Value,
        runtimeContextKey: Option<String>,
        executionKind: Option<String>,
        onIntermediateResult: Option<Arc<dyn Fn(String) + Send + Sync>>,
    ) -> std::pin::Pin<Box<dyn std::future::Future<Output = Result<Option<String>, String>> + Send>>;

    /// Decodes a tool package hook result.
    fn decodeToolPkgHookResult(&self, raw: Option<String>) -> Option<Value>;

    /// Returns a provider timing snapshot.
    fn messageTimingNow(&self) -> ProviderMessageTiming;

    /// Writes a provider timing log entry.
    fn logMessageTiming(
        &self,
        stage: &str,
        startTimeMs: ProviderMessageTiming,
        details: Option<String>,
    );
}

/// Carries one runtime-specific provider support implementation.
#[derive(Clone)]
pub struct ProviderRuntimeContext {
    support: Arc<dyn ProviderRuntimeSupport>,
    prompt_hooks: Arc<crate::chat::hooks::PromptHookRegistry::PromptHookRegistry>,
    summary_hooks: Arc<crate::chat::hooks::SummaryHookRegistry::SummaryHookRegistry>,
}

impl ProviderRuntimeContext {
    /// Creates a provider context from a caller-owned support implementation.
    ///
    /// The context owns private prompt and summary hook registries; every runtime assembled
    /// with this context dispatches only the bridges registered into them.
    pub fn new(support: Arc<dyn ProviderRuntimeSupport>) -> Self {
        Self {
            support,
            prompt_hooks: Arc::new(
                crate::chat::hooks::PromptHookRegistry::PromptHookRegistry::new(),
            ),
            summary_hooks: Arc::new(
                crate::chat::hooks::SummaryHookRegistry::SummaryHookRegistry::new(),
            ),
        }
    }

    /// Returns the runtime support implementation for this context.
    pub fn support(&self) -> &dyn ProviderRuntimeSupport {
        self.support.as_ref()
    }

    /// Clones the shared runtime support implementation.
    pub fn shared_support(&self) -> Arc<dyn ProviderRuntimeSupport> {
        self.support.clone()
    }

    /// Returns this runtime's prompt hook registry.
    pub fn prompt_hooks(
        &self,
    ) -> Arc<crate::chat::hooks::PromptHookRegistry::PromptHookRegistry> {
        self.prompt_hooks.clone()
    }

    /// Returns this runtime's summary hook registry.
    pub fn summary_hooks(
        &self,
    ) -> Arc<crate::chat::hooks::SummaryHookRegistry::SummaryHookRegistry> {
        self.summary_hooks.clone()
    }
}

#[cfg(test)]
mod chat_configuration_descriptor_tests {
    use super::{
        ChatConfigurationDisplayResult, ChatConfigurationPurpose, ChatConfigurationRequest,
        ChatConfigurationResult, PromptFunctionType, ProviderFunctionModelBinding,
    };
    use serde_json::{json, Value};

    /// Builds a complete neutral fixture with different opaque context and participant identities.
    fn descriptor_json() -> Value {
        let profile = json!({
            "id": "participant-1", "name": "Participant", "avatarUri": null,
            "introPrompt": "intro", "userPreferencesText": "preferences", "openingStatement": "opening",
            "modelBinding": { "providerId": "provider", "modelId": "model" }, "ttsConfigId": "voice",
            "toolAccess": { "enabled": true, "allowedBuiltinTools": ["explicit"], "allowedPackages": [], "allowedSkills": [], "allowedMcpServers": [] },
            "resources": [{ "key": "opaque/resource", "readable": true, "writable": false }]
        });
        json!({ "contextKey": "opaque/conversation", "historyPolicy":{"isolateParticipants":false,"labelUserMessages":false},"profile": profile, "participants": [profile], "executionData": { "actor": "participant-1", "voice": "voice", "profileRevision": "7" } })
    }

    /// Attaches an explicit native fixture owner before testing descriptor-specific validation errors.
    fn authenticated_descriptor(raw: Value) -> ChatConfigurationResult {
        let mut descriptor: ChatConfigurationResult = serde_json::from_value(raw).unwrap();
        descriptor.extensionOwner = "org.example.fixture".to_string();
        descriptor
    }

    /// Round-trips the full strict neutral descriptor without requiring domain prefixes.
    #[test]
    fn accepts_full_opaque_descriptor() {
        let raw = descriptor_json();
        let mut descriptor: ChatConfigurationResult = serde_json::from_value(raw.clone()).unwrap();
        assert!(descriptor.extensionOwner.is_empty());
        descriptor.extensionOwner = "org.example.fixture".to_string();
        descriptor.validate().unwrap();
        assert_eq!(serde_json::to_value(descriptor).unwrap(), raw);
    }

    /// Requires an explicit complete history policy instead of inferring participant isolation from domain identifiers.
    #[test]
    fn rejects_missing_or_incomplete_history_policy() {
        let mut raw = descriptor_json();
        raw.as_object_mut().unwrap().remove("historyPolicy");
        assert!(serde_json::from_value::<ChatConfigurationResult>(raw).is_err());
        for policy in [json!(null), json!({}), json!({"isolateParticipants":true}),
            json!({"isolateParticipants":true,"labelUserMessages":true,"group":true})] {
            let mut raw = descriptor_json();
            raw["historyPolicy"] = policy;
            assert!(serde_json::from_value::<ChatConfigurationResult>(raw).is_err());
        }
    }

    /// Rejects missing or non-object execution snapshots before runtime owner injection.
    #[test]
    fn rejects_invalid_execution_data() {
        let mut raw = descriptor_json();
        raw.as_object_mut().unwrap().remove("executionData");
        assert!(serde_json::from_value::<ChatConfigurationResult>(raw).is_err());
        for value in [json!(null), json!([]), json!("snapshot")] {
            let mut raw = descriptor_json();
            raw["executionData"] = value;
            assert!(serde_json::from_value::<ChatConfigurationResult>(raw).is_err());
        }
    }

    /// Rejects descriptors that have not acquired an authenticated runtime owner.
    #[test]
    fn rejects_unauthenticated_execution_owner() {
        let descriptor: ChatConfigurationResult =
            serde_json::from_value(descriptor_json()).unwrap();
        assert!(descriptor.validate().is_err());
    }

    /// Rejects empty contexts, missing participants and duplicate execution identities.
    #[test]
    fn rejects_invalid_context_or_participants() {
        let mut raw = descriptor_json();
        raw["contextKey"] = json!(" ");
        assert!(authenticated_descriptor(raw).validate().is_err());
        let mut raw = descriptor_json();
        raw["participants"] = json!([]);
        assert!(authenticated_descriptor(raw).validate().is_err());
        let mut raw = descriptor_json();
        let profile = raw["profile"].clone();
        raw["participants"] = json!([profile, profile]);
        assert!(authenticated_descriptor(raw).validate().is_err());
    }

    /// Rejects a selected profile that is not an exact declared participant.
    #[test]
    fn rejects_mismatched_selected_profile() {
        let mut raw = descriptor_json();
        raw["profile"]["ttsConfigId"] = json!("another-voice");
        assert!(authenticated_descriptor(raw).validate().is_err());
    }

    /// Rejects empty native execution bindings and duplicate opaque resource routes.
    #[test]
    fn rejects_invalid_native_bindings_and_routes() {
        let mut raw = descriptor_json();
        raw["participants"][0]["modelBinding"]["modelId"] = json!("");
        assert!(authenticated_descriptor(raw).validate().is_err());
        let mut raw = descriptor_json();
        raw["participants"][0]["resources"] = json!([
            {"key": "opaque", "readable": true, "writable": false},
            {"key": "opaque", "readable": false, "writable": true}
        ]);
        assert!(authenticated_descriptor(raw).validate().is_err());
    }

    /// Serializes owner-scoped current configuration requests without a second association token.
    #[test]
    fn configuration_request_rejects_legacy_selection() {
        let chatExtension = json!({"selection":{"kind":"opaque","id":"identity"}})
            .as_object()
            .unwrap()
            .clone();
        let request = ChatConfigurationRequest {
            purpose: ChatConfigurationPurpose::Execution,
            chatId: Some("chat-a".to_string()),
            chatExtension: Some(chatExtension.clone()),
            participantId: Some("participant-a".to_string()),
            promptFunctionType: PromptFunctionType::CHAT,
            defaultModelBinding: ProviderFunctionModelBinding {
                providerId: "provider".to_string(),
                modelId: "model".to_string(),
            },
            defaultTtsConfigId: "voice".to_string(),
        };
        let mut raw = serde_json::to_value(request).unwrap();
        let decoded: ChatConfigurationRequest = serde_json::from_value(raw.clone()).unwrap();
        assert_eq!(decoded.chatExtension, Some(chatExtension));
        assert!(raw.get("executionData").is_none());
        let mut historical = raw.clone(); historical["executionData"] = json!({"profile": {"id":"old"}});
        assert!(serde_json::from_value::<ChatConfigurationRequest>(historical).is_err());
        assert!(raw.get("selection").is_none());
        raw["selection"] = json!("legacy-token");
        assert!(serde_json::from_value::<ChatConfigurationRequest>(raw).is_err());
    }

    /// Supplies display-only initialization data without any execution profile, model, voice or tool binding.
    fn display_json() -> Value {
        json!({"contextKey":"opaque/display", "identity":{"title":"Conversation","avatarUri":null},
            "participants":[{"id":"b","name":"Second","avatarUri":null},{"id":"a","name":"First","avatarUri":null}],
            "initialMessages":[{"content":"Explicit first","displayName":"Opening B","participantId":"b"},
                {"content":"Explicit second","displayName":"Opening A","participantId":"a"}]})
    }

    /// Preserves plugin-declared participant and message order without requiring an execution snapshot.
    #[test]
    fn display_preserves_explicit_order_and_author_identities() {
        let raw=display_json();
        let mut display: ChatConfigurationDisplayResult=serde_json::from_value(raw.clone()).unwrap();
        display.extensionOwner="arbitrary.owner".into();
        display.validate().unwrap();
        assert_eq!(display.participants[0].id,"b");
        assert_eq!(display.initialMessages[0].content,"Explicit first");
        assert_eq!(display.initialMessages[0].participantId.as_deref(),Some("b"));
        assert_eq!(serde_json::to_value(&display).unwrap(),raw);
        assert!(serde_json::from_value::<ChatConfigurationResult>(raw).is_err());
        assert!(serde_json::from_value::<ChatConfigurationDisplayResult>(descriptor_json()).is_err());
    }

    /// Allows explicit unbound display and empty plugin-declared initialization lists without inventing defaults.
    #[test]
    fn display_accepts_explicit_unbound_and_empty_initialization() {
        for raw in [json!({"contextKey":null,"identity":null,"participants":[],"initialMessages":[]}),
            json!({"contextKey":"opaque","identity":{"title":"Empty","avatarUri":null},"participants":[],"initialMessages":[]})] {
            let mut display: ChatConfigurationDisplayResult=serde_json::from_value(raw).unwrap();
            assert!(display.validate().is_err());
            display.extensionOwner="native.owner".into();
            display.validate().unwrap();
        }
    }

    /// Rejects malformed display descriptors instead of accepting them as execution or unbound success.
    #[test]
    fn display_rejects_inconsistent_identity_and_duplicate_participants() {
        for (field,value) in [("contextKey",json!(null)),("identity",json!(null)),("contextKey",json!(" ")),
            ("participants",json!([{"id":"same","name":"A","avatarUri":null},{"id":"same","name":"B","avatarUri":null}]))] {
            let mut raw=display_json();raw[field]=value;
            let mut display: ChatConfigurationDisplayResult=serde_json::from_value(raw).unwrap();
            display.extensionOwner="native.owner".into();
            assert!(display.validate().is_err(),"{field}");
        }
        let mut raw=display_json();raw.as_object_mut().unwrap().remove("initialMessages");
        assert!(serde_json::from_value::<ChatConfigurationDisplayResult>(raw).is_err());
    }

    /// Requires an exact explicit purpose and rejects display calls carrying execution identities or historical configuration.
    #[test]
    fn request_purpose_is_required_and_cross_purpose_calls_are_errors() {
        let raw=json!({"purpose":"display","chatId":"actual-chat","chatExtension":null,
            "participantId":null,"promptFunctionType":"CHAT","defaultModelBinding":{"providerId":"provider","modelId":"model"},"defaultTtsConfigId":"voice"});
        let mut request: ChatConfigurationRequest=serde_json::from_value(raw.clone()).unwrap();
        request.requirePurpose(ChatConfigurationPurpose::Display).unwrap();
        assert!(request.requirePurpose(ChatConfigurationPurpose::Execution).is_err());
        request.participantId=Some("opaque".into());
        assert!(request.requirePurpose(ChatConfigurationPurpose::Display).is_err());
        let mut missing=raw.clone();missing.as_object_mut().unwrap().remove("purpose");
        assert!(serde_json::from_value::<ChatConfigurationRequest>(missing).is_err());
        let mut wrong=raw;wrong["purpose"]=json!("unknown");
        assert!(serde_json::from_value::<ChatConfigurationRequest>(wrong).is_err());
        let mut empty=authenticated_descriptor(descriptor_json());empty.executionData.clear();
        assert!(empty.validate().is_err());
    }

    /// Rejects unknown structured JSON fields before a configuration can reach production execution.
    #[test]
    fn rejects_unknown_descriptor_json_fields() {
        let mut raw = descriptor_json();
        raw["profile"]["unregisteredField"] = json!(true);
        assert!(serde_json::from_value::<ChatConfigurationResult>(raw).is_err());
    }
}
