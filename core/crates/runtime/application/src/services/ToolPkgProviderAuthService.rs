#![allow(non_snake_case)]

use std::collections::BTreeMap;
use std::sync::{Arc, Mutex, MutexGuard, OnceLock, Weak};

use serde::{Deserialize, Serialize};
use serde_json::Value;
use sha2::{Digest, Sha256};
use tokio::sync::Mutex as AsyncMutex;
use url::Url;
use uuid::Uuid;

use operit_host_api::RuntimeStorageHost;
use operit_model::ModelConfigData::ApiProviderType;
use operit_plugin_sdk::javascript::JsExecutionEngine;
use operit_plugin_sdk::toolpkg::ToolPkgCommonPluginConstants::{
    TOOLPKG_EVENT_AI_PROVIDER_AUTH_COMPLETE, TOOLPKG_EVENT_AI_PROVIDER_AUTH_REFRESH,
    TOOLPKG_EVENT_AI_PROVIDER_AUTH_START,
};
use operit_plugin_sdk::toolpkg::ToolPkgHooks::decodeToolPkgHookResult;
use operit_plugin_sdk::toolpkg::ToolPkgParser::{
    ToolPkgAiProviderAuthMethod, ToolPkgAiProviderHandlerRuntime,
};
use operit_store::PreferencesDataStore::{
    stringPreferencesKey, CoreNodeSecretStore, PreferencesDataStoreError,
};
use operit_tools::tools::AIToolHandler::AIToolHandler;
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;

use crate::data::preferences::ModelConfigManager::{ModelConfigError, ModelConfigManager};
use crate::plugins::toolpkg::ToolPkgAiProviderRegistry::{
    RegisteredToolPkgAiProvider, ToolPkgAiProviderRegistry,
};

const TOOLPKG_PROVIDER_AUTH_PREFERENCES_PATH: &str =
    "runtime/config/preferences/toolpkg_provider_auth_preferences.json";
const AUTH_STORE_SCHEMA_VERSION: u32 = 1;
const DEFAULT_EXPIRES_IN_SECONDS: i32 = 600;
const DEFAULT_INTERVAL_SECONDS: i32 = 5;
const MIN_INTERVAL_SECONDS: i32 = 1;
const MAX_INTERVAL_SECONDS: i32 = 300;
const MAX_EXPIRES_IN_SECONDS: i32 = 86_400;
const REFRESH_SKEW_MILLIS: i64 = 30_000;
const MAX_PUBLIC_URL_LENGTH: usize = 8 * 1024;
const MAX_TEXT_LENGTH: usize = 16 * 1024;
const MAX_TOKEN_LENGTH: usize = 128 * 1024;
const AUTH_HOOK_TIMEOUT_MILLIS: u64 = 60_000;
const PROVIDER_HOOK_TIMEOUT_MILLIS: u64 = 90_000;

/// Public authorization state. It deliberately contains no credential or device secret.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ToolPkgProviderAuthStatus {
    pub signedIn: bool,
    pub accountLabel: Option<String>,
}

/// Public authorization session data. The private OAuth state remains in Core memory.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ToolPkgProviderAuthSession {
    pub sessionId: String,
    pub url: String,
    pub instructions: Option<String>,
    pub userCode: Option<String>,
    pub intervalSeconds: i32,
    pub expiresInSeconds: i32,
}

/// One profile bound to its active package registration and selected auth method.
#[derive(Clone)]
pub struct AuthBinding {
    pub profileId: String,
    pub providerTypeId: String,
    pub pluginProviderId: String,
    pub containerPackageName: String,
    pub version: String,
    pub endpoint: String,
    pub method: ToolPkgAiProviderAuthMethod,
}

impl AuthBinding {
    pub(crate) fn eventPayload(&self) -> Value {
        serde_json::json!({
            "providerId": self.pluginProviderId,
            "authMethodId": self.method.id,
            "endpoint": self.endpoint,
        })
    }

    pub(crate) fn contextKey(&self) -> String {
        format!("toolpkg_main:{}", self.containerPackageName)
    }

    /// The base payload every provider hook receives beside its event-specific fields.
    pub(crate) fn baseProviderPayload(&self) -> Value {
        serde_json::json!({
            "providerId": self.pluginProviderId,
            "authMethodId": self.method.id,
            "endpoint": self.endpoint,
        })
    }

    fn requireOwner(&self, manager: &RuntimePackageManager, owner: &AuthOwner) -> Result<(), String> {
        let current = manager.findToolPkgExecutionEngine(&self.contextKey(), &self.containerPackageName);
        if !owner.matches(current.as_ref()) {
            return Err("ToolPkg provider authorization runtime was replaced or disabled".to_string());
        }
        Ok(())
    }
}

/// The SDK revokes the main realm on disable or source replacement. A weak
/// identity lets a session detect this without keeping an obsolete worker alive.
struct AuthOwner(Weak<dyn JsExecutionEngine>);

impl AuthOwner {
    fn matches(&self, current: Option<&Arc<dyn JsExecutionEngine>>) -> bool {
        current.is_some_and(|current| self.0.ptr_eq(&Arc::downgrade(current)))
    }
}

struct PendingAuthSession {
    owner: AuthOwner,
    state: Option<String>,
    expiresAtMillis: i64,
    intervalMillis: i64,
    lastPollAtMillis: Option<i64>,
    inFlight: bool,
}

enum AuthPhase {
    Starting,
    Pending(PendingAuthSession),
}

struct AuthFlow {
    binding: AuthBinding,
    phase: AuthPhase,
}

#[derive(Default)]
struct AuthState {
    // The public session id is also the reservation id while its start hook runs.
    flows: BTreeMap<String, AuthFlow>,
    refreshGates: BTreeMap<String, Weak<AsyncMutex<()>>>,
}

type AuthStateRegistry = Vec<(Weak<dyn RuntimeStorageHost>, Weak<Mutex<AuthState>>)>;


impl AuthState {
    fn start(&mut self, sessionId: String, binding: AuthBinding, now: i64) {
        self.flows.retain(|_, flow| {
            flow.binding.profileId != binding.profileId
                && !matches!(&flow.phase, AuthPhase::Pending(session) if session.expiresAtMillis <= now)
        });
        self.flows.insert(sessionId, AuthFlow { binding, phase: AuthPhase::Starting });
    }

    fn requireStarting(&self, sessionId: &str) -> Result<(), String> {
        match self.flows.get(sessionId).map(|flow| &flow.phase) {
            Some(AuthPhase::Starting) => Ok(()),
            _ => Err("ToolPkg provider auth session was superseded or cancelled".to_string()),
        }
    }

    fn publish(&mut self, sessionId: &str, session: PendingAuthSession) -> Result<(), String> {
        self.requireStarting(sessionId)?;
        self.flows.get_mut(sessionId).expect("reserved auth flow").phase = AuthPhase::Pending(session);
        Ok(())
    }

    fn pending(
        &mut self,
        sessionId: &str,
        now: i64,
    ) -> Result<(&AuthBinding, &mut PendingAuthSession), String> {
        if self.flows.get(sessionId).is_some_and(|flow| {
            matches!(&flow.phase, AuthPhase::Pending(session) if session.expiresAtMillis <= now)
        }) {
            self.flows.remove(sessionId);
            return Err("ToolPkg provider auth session has expired".to_string());
        }
        match self.flows.get_mut(sessionId) {
            Some(AuthFlow { binding, phase: AuthPhase::Pending(session) }) => Ok((binding, session)),
            _ => Err("ToolPkg provider auth session is unavailable".to_string()),
        }
    }

    fn claimPoll(
        &mut self,
        sessionId: &str,
        now: i64,
    ) -> Result<bool, String> {
        let (_, session) = self.pending(sessionId, now)?;
        if session.inFlight
            || session.lastPollAtMillis.is_some_and(|last| now.saturating_sub(last) < session.intervalMillis)
        {
            return Ok(false);
        }
        session.inFlight = true;
        session.lastPollAtMillis = Some(now);
        Ok(true)
    }

    fn refreshGate(&mut self, profileId: &str) -> Arc<AsyncMutex<()>> {
        self.refreshGates.retain(|_, gate| gate.strong_count() > 0);
        if let Some(gate) = self.refreshGates.get(profileId).and_then(Weak::upgrade) {
            return gate;
        }
        let gate = Arc::new(AsyncMutex::new(()));
        self.refreshGates.insert(profileId.to_string(), Arc::downgrade(&gate));
        gate
    }

    fn clearProfiles(
        &mut self,
        secretStore: &CoreNodeSecretStore,
        providerIds: &[String],
    ) -> Result<(), String> {
        if providerIds.is_empty() {
            return Ok(());
        }
        self.flows.retain(|_, flow| !providerIds.contains(&flow.binding.profileId));
        secretStore.edit(|preferences| {
            for providerId in providerIds {
                preferences.remove(&credentialKey(providerId));
            }
        }).map_err(|error| error.to_string())
    }
}

#[derive(Clone, Copy)]
enum AuthAttemptKind {
    Start,
    Complete,
}

/// Cleans up failed or dropped futures, scoped to the particular reservation or poll.
struct AuthAttempt<'a> {
    authState: &'a Mutex<AuthState>,
    sessionId: &'a str,
    kind: AuthAttemptKind,
}

impl Drop for AuthAttempt<'_> {
    fn drop(&mut self) {
        let Ok(mut state) = self.authState.lock() else { return; };
        let remove = match state.flows.get_mut(self.sessionId) {
            Some(flow) => match (self.kind, &mut flow.phase) {
                (AuthAttemptKind::Start, AuthPhase::Starting) => true,
                (AuthAttemptKind::Complete, AuthPhase::Pending(session)) => {
                    session.inFlight = false;
                    false
                }
                _ => false,
            },
            None => false,
        };
        if remove {
            state.flows.remove(self.sessionId);
        }
    }
}

/// Node-local credential record. This type never crosses a proxy or sync boundary.
#[derive(Serialize, Deserialize)]
#[allow(non_snake_case)]
struct StoredToolPkgProviderCredential {
    // A new login may return the same token and metadata. Each write needs a distinct CAS value.
    #[serde(default)]
    revision: String,
    providerId: String,
    providerTypeId: String,
    containerPackageName: String,
    version: String,
    endpoint: String,
    authMethodId: String,
    #[serde(default)]
    authMethodRevision: String,
    accessToken: String,
    refreshToken: Option<String>,
    expiresAtMillis: Option<i64>,
    accountLabel: Option<String>,
    /// Opaque plugin-owned account facts (a vendor user id, a tenant domain).
    #[serde(default)]
    pluginData: Option<Value>,
}

impl StoredToolPkgProviderCredential {
    fn new(binding: &AuthBinding, authorized: AuthorizedResult) -> Self {
        Self {
            revision: Uuid::new_v4().to_string(),
            providerId: binding.profileId.clone(),
            providerTypeId: binding.providerTypeId.clone(),
            containerPackageName: binding.containerPackageName.clone(),
            version: binding.version.clone(),
            endpoint: binding.endpoint.clone(),
            authMethodId: binding.method.id.clone(),
            authMethodRevision: authMethodRevision(&binding.method),
            accessToken: authorized.accessToken,
            refreshToken: authorized.refreshToken,
            expiresAtMillis: authorized.expiresAtMillis,
            accountLabel: authorized.accountLabel,
            pluginData: authorized.pluginData,
        }
    }
}

struct AuthorizedResult {
    accessToken: String,
    refreshToken: Option<String>,
    expiresAtMillis: Option<i64>,
    accountLabel: Option<String>,
    pluginData: Option<Value>,
}

enum HookAuthorizationResult {
    Pending,
    Authorized(AuthorizedResult),
}

/// The signed-in facts a provider hook is handed besides its access token.
#[derive(Clone, Debug, Default)]
pub struct ToolPkgProviderAuthContext {
    /// The access token, or the declared keyless marker (empty) for a `none` method.
    pub accessToken: Option<String>,
    pub accountLabel: Option<String>,
    pub pluginData: Option<Value>,
}

/// The auth method and account facts a profile's hooks receive beside its token.
#[derive(Debug, Clone)]
pub struct ToolPkgProviderAuthFacts {
    pub authMethodId: String,
    pub accountLabel: Option<String>,
    pub pluginData: Option<Value>,
}

enum AuthHookAttempt<'a> {
    Start(&'a str),
    Complete(&'a str),
    Refresh(&'a Value),
}

impl AuthHookAttempt<'_> {
    fn event(&self) -> &'static str {
        match self {
            Self::Start(_) => TOOLPKG_EVENT_AI_PROVIDER_AUTH_START,
            Self::Complete(_) => TOOLPKG_EVENT_AI_PROVIDER_AUTH_COMPLETE,
            Self::Refresh(_) => TOOLPKG_EVENT_AI_PROVIDER_AUTH_REFRESH,
        }
    }
}

/// Owns ToolPkg provider authorization sessions and Core-node-only credentials.
#[derive(Clone)]
pub struct ToolPkgProviderAuthService {
    packageManager: Arc<Mutex<RuntimePackageManager>>,
    storage: Arc<dyn RuntimeStorageHost>,
    secretStore: CoreNodeSecretStore,
    authState: Arc<Mutex<AuthState>>,
}

impl ToolPkgProviderAuthService {
    /// Serializes binding edits and credential invalidation with interactive auth and refresh commits.
    pub(crate) fn editProviderProfiles<T>(
        storage: &Arc<dyn RuntimeStorageHost>,
        edit: impl FnOnce() -> Result<(T, Vec<String>), ModelConfigError>,
    ) -> Result<T, ModelConfigError> {
        let state = authStateFor(storage);
        let mut state = lockAuthState(&state).map_err(ModelConfigError::ToolPkgProviderAuth)?;
        let (result, staleProviderIds) = edit()?;
        if !staleProviderIds.is_empty() {
            state.clearProfiles(&authSecretStore(storage.clone()), &staleProviderIds)
                .map_err(ModelConfigError::ToolPkgProviderAuth)?;
        }
        Ok(result)
    }

    /// Creates an authorization service with the application's package manager and storage host.
    pub fn new(
        packageManager: Arc<Mutex<RuntimePackageManager>>,
        storage: Arc<dyn RuntimeStorageHost>,
    ) -> Self {
        Self {
            packageManager,
            secretStore: authSecretStore(storage.clone()),
            authState: authStateFor(&storage),
            storage,
        }
    }

    /// Publishes the application's service for preference-only callers (quota, check-in).
    pub fn registerShared(service: &Self) {
        sharedServices().lock().expect("Provider runtime registry poisoned")
            .insert(storageKey(&service.storage), service.clone());
    }

    /// Resolves authorization strictly from the requesting runtime's storage identity.
    pub(crate) fn sharedFor(storage: &Arc<dyn RuntimeStorageHost>) -> Result<Self, String> {
        sharedServices().lock().expect("Provider runtime registry poisoned")
            .get(&storageKey(storage)).cloned()
            .ok_or_else(|| "Provider authorization is not initialized for this runtime".into())
    }

    /// Builds a service for callers that already own the application's ToolPkg handler.
    pub fn fromToolHandler(toolHandler: &AIToolHandler) -> Self {
        Self::new(
            toolHandler.getOrCreatePackageManager(),
            toolHandler
                .getContext()
                .runtimeStorageHost
                .clone()
                .expect("ToolPkg provider authorization requires runtime storage"),
        )
    }

    pub(crate) fn modelConfig(&self) -> ModelConfigManager {
        ModelConfigManager::withStorage(self.storage.clone())
    }

    /// Returns public sign-in state without refreshing or returning a token.
    #[allow(non_snake_case)]
    pub fn getAuthStatus(&self, providerId: &str) -> Result<ToolPkgProviderAuthStatus, String> {
        let _state = lockAuthState(&self.authState)?;
        let manager = self.lockPackageManager()?;
        let binding = self.resolveBinding(&manager, providerId)?;
        match binding.method.kind.as_str() {
            "none" => Ok(ToolPkgProviderAuthStatus { signedIn: true, accountLabel: None }),
            "api_key" => Ok(ToolPkgProviderAuthStatus::default()),
            "oauth" | "device_code" => {
                let Some((_, credential)) = loadCredential(&self.secretStore, providerId)? else {
                    return Ok(ToolPkgProviderAuthStatus::default());
                };
                if !credentialMatchesBinding(&credential, &binding)
                    || credential.accessToken.trim().is_empty()
                    || credential.expiresAtMillis.is_some_and(|expiresAt| expiresAt <= currentTimeMillis())
                {
                    return Ok(ToolPkgProviderAuthStatus::default());
                }
                Ok(ToolPkgProviderAuthStatus { signedIn: true, accountLabel: credential.accountLabel })
            }
            _ => Err(format!("Unsupported ToolPkg provider auth method: {}", binding.method.id)),
        }
    }

    /// Starts one browser or device-code flow and replaces an older flow for this profile.
    #[allow(non_snake_case)]
    pub async fn startAuth(&self, providerId: String) -> Result<ToolPkgProviderAuthSession, String> {
        let sessionId = Uuid::new_v4().to_string();
        let binding = {
            let mut state = lockAuthState(&self.authState)?;
            let manager = self.lockPackageManager()?;
            let binding = self.resolveBinding(&manager, &providerId)?;
            if !matches!(binding.method.kind.as_str(), "oauth" | "device_code") {
                return Err(format!(
                    "ToolPkg provider auth method does not support interactive sign-in: {}",
                    binding.method.id
                ));
            }
            if binding.method.complete.is_none() {
                return Err("ToolPkg provider auth complete hook is unavailable".to_string());
            }
            state.start(sessionId.clone(), binding.clone(), currentTimeMillis());
            binding
        };
        let attempt = AuthAttempt {
            authState: &self.authState,
            sessionId: &sessionId,
            kind: AuthAttemptKind::Start,
        };
        let start = binding.method.start.as_ref()
            .ok_or_else(|| "ToolPkg provider auth start hook is unavailable".to_string())?;
        let (raw, owner) = self.invokeAuthHook(
            &binding,
            start,
            AuthHookAttempt::Start(&sessionId),
            binding.eventPayload(),
        ).await?;
        let value = raw.as_object()
            .ok_or_else(|| "ToolPkg provider auth start returned an invalid object".to_string())?;
        let url = requiredText(value, "url", MAX_PUBLIC_URL_LENGTH)?;
        validateAuthorizationUrl(&url)?;
        let privateState = optionalText(value, "state", MAX_TEXT_LENGTH)?;
        let instructions = optionalText(value, "instructions", MAX_TEXT_LENGTH)?;
        let userCode = optionalText(value, "userCode", MAX_TEXT_LENGTH)?;
        let expiresInSeconds = boundedSeconds(
            value.get("expiresInSeconds"), DEFAULT_EXPIRES_IN_SECONDS, 1, MAX_EXPIRES_IN_SECONDS,
        )?;
        let intervalSeconds = boundedSeconds(
            value.get("intervalSeconds"), DEFAULT_INTERVAL_SECONDS, MIN_INTERVAL_SECONDS, MAX_INTERVAL_SECONDS,
        )?;
        let session = PendingAuthSession {
            owner,
            state: privateState,
            expiresAtMillis: currentTimeMillis().saturating_add(i64::from(expiresInSeconds) * 1_000),
            intervalMillis: i64::from(intervalSeconds) * 1_000,
            lastPollAtMillis: None,
            inFlight: false,
        };
        {
            let mut state = lockAuthState(&self.authState)?;
            let manager = self.lockPackageManager()?;
            self.requireCurrentBinding(&manager, &binding)?;
            binding.requireOwner(&manager, &session.owner)?;
            state.publish(&sessionId, session)?;
        }
        drop(attempt);
        Ok(ToolPkgProviderAuthSession { sessionId, url, instructions, userCode, intervalSeconds, expiresInSeconds })
    }

    /// Completes one browser callback or one rate-limited device-code poll.
    #[allow(non_snake_case)]
    pub async fn completeAuth(
        &self,
        sessionId: String,
        code: Option<String>,
    ) -> Result<ToolPkgProviderAuthStatus, String> {
        let code = normalizeCode(code)?;
        let (binding, privateState) = {
            let mut state = lockAuthState(&self.authState)?;
            let (binding, session) = state.pending(&sessionId, currentTimeMillis())?;
            let binding = binding.clone();
            let privateState = session.state.clone();
            let manager = self.lockPackageManager()?;
            let current = self.requireCurrentBinding(&manager, &binding)
                .and_then(|_| binding.requireOwner(&manager, &session.owner));
            if let Err(error) = current {
                state.flows.remove(&sessionId);
                return Err(error);
            }
            if !state.claimPoll(&sessionId, currentTimeMillis())? {
                return Ok(ToolPkgProviderAuthStatus::default());
            }
            (binding, privateState)
        };
        let _attempt = AuthAttempt {
            authState: &self.authState,
            sessionId: &sessionId,
            kind: AuthAttemptKind::Complete,
        };
        let complete = binding.method.complete.as_ref()
            .ok_or_else(|| "ToolPkg provider auth complete hook is unavailable".to_string())?;
        let mut payload = binding.eventPayload();
        if let Some(privateState) = privateState {
            payload["state"] = Value::String(privateState);
        }
        payload["code"] = serde_json::json!(code);
        let result = self.invokeAuthHook(&binding, complete, AuthHookAttempt::Complete(&sessionId), payload)
            .await
            .and_then(|(value, _)| parseAuthorizationResult(&value));

        let mut state = lockAuthState(&self.authState)?;
        let manager = self.lockPackageManager()?;
        // The hook can outlive expiry, cancellation, or replacement by a newer start.
        let (_, session) = state.pending(&sessionId, currentTimeMillis())?;
        let current = self.requireCurrentBinding(&manager, &binding)
            .and_then(|_| binding.requireOwner(&manager, &session.owner));
        if let Err(error) = current {
            state.flows.remove(&sessionId);
            return Err(error);
        }
        match result? {
            HookAuthorizationResult::Pending => Ok(ToolPkgProviderAuthStatus::default()),
            HookAuthorizationResult::Authorized(authorized) => {
                let credential = StoredToolPkgProviderCredential::new(&binding, authorized);
                writeCredential(&self.secretStore, &credential, None)?;
                state.flows.remove(&sessionId);
                Ok(ToolPkgProviderAuthStatus { signedIn: true, accountLabel: credential.accountLabel })
            }
        }
    }

    /// Cancels a session. It is idempotent so a closed UI cannot resurrect a flow.
    #[allow(non_snake_case)]
    pub fn cancelAuth(&self, sessionId: &str) -> Result<(), String> {
        if sessionId.trim().is_empty() {
            return Err("ToolPkg provider auth session id is empty".to_string());
        }
        lockAuthState(&self.authState)?.flows.remove(sessionId);
        Ok(())
    }

    /// Clears only the selected profile's Core-node credential and active login sessions.
    #[allow(non_snake_case)]
    pub fn clearAuth(&self, providerId: &str) -> Result<(), String> {
        let mut state = lockAuthState(&self.authState)?;
        let profile = self.modelConfig().getProviderProfile(providerId).map_err(|error| error.to_string())?;
        if profile.providerType != ApiProviderType::OTHER
            || !ApiProviderType::isToolPkgProviderTypeId(&profile.providerTypeId)
        {
            return Err(format!("Provider profile is not a ToolPkg provider: {}", profile.providerTypeId));
        }
        state.clearProfiles(&self.secretStore, &[providerId.to_string()])
    }

    /// Resolves the credential used by provider execution. `None` means the legacy API-key path;
    /// `Some("")` is the declared keyless method and a non-empty value is an OAuth access token.
    #[allow(non_snake_case)]
    pub async fn providerCredential(
        &self,
        providerTypeId: &str,
        providerId: &str,
        endpoint: &str,
    ) -> Result<Option<String>, String> {
        let binding = {
            let _state = lockAuthState(&self.authState)?;
            let manager = self.lockPackageManager()?;
            self.resolveBinding(&manager, providerId)?
        };
        if !binding.providerTypeId.eq_ignore_ascii_case(providerTypeId.trim()) {
            return Err("ToolPkg provider type changed while resolving credentials".to_string());
        }
        if binding.endpoint != endpoint {
            return Err("ToolPkg provider endpoint changed while resolving credentials".to_string());
        }
        match binding.method.kind.as_str() {
            "api_key" => Ok(None),
            "none" => Ok(Some(String::new())),
            "oauth" | "device_code" => self.authorizedCredential(binding).await.map(Some),
            _ => Err(format!("Unsupported ToolPkg provider auth method: {}", binding.method.id)),
        }
    }

    /// Returns the auth method and stored account facts of a profile, whatever its kind.
    ///
    /// A profile that never signed in, or whose stored credential belongs to another
    /// binding, has no account facts; the method id still tells the plugin how the
    /// profile authenticates (a typed key, a keyless public credential, a sign-in).
    pub async fn providerAuthFacts(
        &self,
        providerTypeId: &str,
        providerId: &str,
        endpoint: &str,
    ) -> Result<ToolPkgProviderAuthFacts, String> {
        let binding = {
            let _state = lockAuthState(&self.authState)?;
            let manager = self.lockPackageManager()?;
            self.resolveBinding(&manager, providerId)?
        };
        if !binding.providerTypeId.eq_ignore_ascii_case(providerTypeId.trim()) {
            return Err("ToolPkg provider type changed while resolving credentials".to_string());
        }
        if binding.endpoint != endpoint {
            return Err("ToolPkg provider endpoint changed while resolving credentials".to_string());
        }
        let stored = loadCredential(&self.secretStore, providerId)?;
        let (account_label, plugin_data) = match stored.and_then(|(_, credential)| {
            credentialMatchesBinding(&credential, &binding).then_some(credential)
        }) {
            Some(credential) => (credential.accountLabel, credential.pluginData),
            None => (None, None),
        };
        Ok(ToolPkgProviderAuthFacts {
            authMethodId: binding.method.id,
            accountLabel: account_label,
            pluginData: plugin_data,
        })
    }

    /// Returns the signed-in context for a profile without exposing it across the proxy boundary.
    pub async fn authContext(
        &self,
        providerTypeId: &str,
        providerId: &str,
        endpoint: &str,
    ) -> Result<ToolPkgProviderAuthContext, String> {
        let credential = self.providerCredential(providerTypeId, providerId, endpoint).await;
        let (binding, stored) = {
            let _state = lockAuthState(&self.authState)?;
            let manager = self.lockPackageManager()?;
            let binding = self.resolveBinding(&manager, providerId)?;
            let stored = loadCredential(&self.secretStore, providerId)?;
            (binding, stored)
        };
        let (account_label, plugin_data) = match stored.and_then(|(_, credential)| {
            credentialMatchesBinding(&credential, &binding).then_some(credential)
        }) {
            Some(credential) => (credential.accountLabel, credential.pluginData),
            None => (None, None),
        };
        Ok(ToolPkgProviderAuthContext {
            accessToken: credential?,
            accountLabel: account_label,
            pluginData: plugin_data,
        })
    }

    /// Invokes one provider hook of a profile's active registration with its signed-in context.
    ///
    /// The payload is the caller's; `config.apiKey` is set to the access token (empty for
    /// a keyless method) and `auth.pluginData` to the account facts the plugin stored at
    /// sign-in.
    pub async fn invokeProviderHook(
        &self,
        providerId: &str,
        handler: &ToolPkgAiProviderHandlerRuntime,
        event: &str,
        payload: Value,
    ) -> Result<Value, String> {
        let binding = {
            let _state = lockAuthState(&self.authState)?;
            let manager = self.lockPackageManager()?;
            self.resolveBinding(&manager, providerId)?
        };
        let auth = self.authContext(&binding.providerTypeId, &binding.profileId, &binding.endpoint).await?;
        // A key method reads the profile's own key; a signed-in method its access token.
        let access_token = match auth.accessToken {
            Some(token) => token,
            None => self.modelConfig().getProviderProfile(providerId).map_err(|error| error.to_string())?.apiKey,
        };
        let manager = self.lockPackageManager()?.clone();
        let context_key = binding.contextKey();
        let engine = manager.getToolPkgExecutionEngine(&context_key, &binding.containerPackageName)
            .map_err(|_| "ToolPkg provider hook failed".to_string())?;
        let owner = AuthOwner(Arc::downgrade(&engine));
        let mut payload = payload;
        if let Value::Object(object) = &mut payload {
            let config = object.entry("config").or_insert_with(|| Value::Object(Default::default()));
            if let Value::Object(config) = config {
                config.insert("apiKey".to_string(), Value::String(access_token));
            }
            object.insert("auth".to_string(), serde_json::json!({
                "authMethodId": binding.method.id,
                "accountLabel": auth.accountLabel,
                "pluginData": auth.pluginData,
            }));
        }
        let pending = manager.runToolPkgMainHookWithTimeoutMillis(
            &binding.containerPackageName,
            &handler.function,
            event,
            Some(event),
            Some(&binding.pluginProviderId),
            handler.functionSource.as_deref(),
            payload,
            Some(&context_key),
            Some("provider"),
            None,
            PROVIDER_HOOK_TIMEOUT_MILLIS,
        );
        {
            let _state = lockAuthState(&self.authState)?;
            let manager = self.lockPackageManager()?;
            self.requireCurrentBinding(&manager, &binding)?;
            binding.requireOwner(&manager, &owner)?;
        }
        let raw = pending.await.map_err(|_| "ToolPkg provider hook failed".to_string())?;
        decodeToolPkgHookResult(raw)
            .ok_or_else(|| "ToolPkg provider hook returned no result".to_string())
    }

    /// Builds the base payload a provider hook receives for a profile: identity, endpoint,
    /// and the public profile fields (never the key, which `invokeProviderHook` adds).
    pub(crate) fn binding_base_payload(&self, providerId: &str) -> Result<Value, String> {
        let _state = lockAuthState(&self.authState)?;
        let manager = self.lockPackageManager()?;
        let binding = self.resolveBinding(&manager, providerId)?;
        let profile = self.modelConfig().getProviderProfile(providerId).map_err(|error| error.to_string())?;
        let mut payload = binding.baseProviderPayload();
        payload["config"] = serde_json::json!({
            "providerId": profile.id,
            "providerName": profile.name,
            "apiProviderTypeId": profile.providerTypeId,
            "apiEndpoint": profile.endpoint,
        });
        Ok(payload)
    }

    /// Reads the active registration of a ToolPkg provider profile.
    pub fn activeRegistration(&self, providerId: &str) -> Result<RegisteredToolPkgAiProvider, String> {
        let _state = lockAuthState(&self.authState)?;
        let manager = self.lockPackageManager()?;
        let binding = self.resolveBinding(&manager, providerId)?;
        ToolPkgAiProviderRegistry::activeEntry(&manager, &binding.providerTypeId)
            .ok_or_else(|| format!("ToolPkg provider package is unavailable: {}", binding.providerTypeId))
    }

    async fn authorizedCredential(&self, binding: AuthBinding) -> Result<String, String> {
        let gate = lockAuthState(&self.authState)?.refreshGate(&binding.profileId);
        let _refreshGuard = gate.lock().await;
        let (snapshot, credential) = {
            let _state = lockAuthState(&self.authState)?;
            let manager = self.lockPackageManager()?;
            self.requireCurrentBinding(&manager, &binding)?;
            loadCredential(&self.secretStore, &binding.profileId)?
                .ok_or_else(|| "ToolPkg provider authorization is required".to_string())?
        };
        // Inactive or mismatched bindings cannot use a saved token. Retain it for the exact
        // package version on re-enable. Only an explicit clear or profile edit removes it.
        if !credentialMatchesBinding(&credential, &binding) {
            return Err("ToolPkg provider authorization no longer matches its profile".to_string());
        }
        if credential.accessToken.trim().is_empty() {
            return Err("ToolPkg provider authorization has no access token".to_string());
        }
        if !credential.expiresAtMillis.is_some_and(|expiresAt| {
            expiresAt <= currentTimeMillis().saturating_add(REFRESH_SKEW_MILLIS)
        }) {
            return Ok(credential.accessToken);
        }
        let refreshToken = credential.refreshToken.as_ref()
            .filter(|token| !token.trim().is_empty())
            .ok_or_else(|| "ToolPkg provider authorization has expired".to_string())?;
        let refresh = binding.method.refresh.as_ref()
            .ok_or_else(|| "ToolPkg provider authorization has expired".to_string())?;
        let mut payload = binding.eventPayload();
        payload["refreshToken"] = serde_json::json!(refreshToken);
        payload["auth"] = serde_json::json!({
            "authMethodId": binding.method.id,
            "accountLabel": credential.accountLabel,
            "pluginData": credential.pluginData,
        });
        let (value, owner) = self.invokeAuthHook(&binding, refresh, AuthHookAttempt::Refresh(&snapshot), payload).await?;
        let mut authorized = parseAuthorizedResult(&value)?;
        authorized.refreshToken = authorized.refreshToken.or(credential.refreshToken);
        authorized.accountLabel = authorized.accountLabel.or(credential.accountLabel);
        authorized.pluginData = authorized.pluginData.or(credential.pluginData);
        let refreshed = StoredToolPkgProviderCredential::new(&binding, authorized);

        let _state = lockAuthState(&self.authState)?;
        let manager = self.lockPackageManager()?;
        self.requireCurrentBinding(&manager, &binding)?;
        binding.requireOwner(&manager, &owner)?;
        writeCredential(&self.secretStore, &refreshed, Some(&snapshot))?;
        Ok(refreshed.accessToken)
    }

    async fn invokeAuthHook(
        &self,
        binding: &AuthBinding,
        handler: &ToolPkgAiProviderHandlerRuntime,
        attempt: AuthHookAttempt<'_>,
        payload: Value,
    ) -> Result<(Value, AuthOwner), String> {
        let manager = self.lockPackageManager()?.clone();
        let contextKey = binding.contextKey();
        // Worker startup can call into the canonical package manager. Prepare outside
        // its lock; the main realm stays registered until the SDK revokes its owner.
        let engine = manager.getToolPkgExecutionEngine(&contextKey, &binding.containerPackageName)
            .map_err(|_| "ToolPkg provider authorization hook failed".to_string())?;
        let owner = AuthOwner(Arc::downgrade(&engine));
        let event = attempt.event();
        // The SDK builds {event, eventName, eventPayload} from this bare payload.
        let pending = manager.runToolPkgMainHookWithTimeoutMillis(
            &binding.containerPackageName,
            &handler.function,
            event,
            Some(event),
            Some(&binding.pluginProviderId),
            handler.functionSource.as_deref(),
            payload,
            Some(&contextKey),
            Some("provider"),
            None,
            AUTH_HOOK_TIMEOUT_MILLIS,
        );
        {
            let mut state = lockAuthState(&self.authState)?;
            let manager = self.lockPackageManager()?;
            self.requireCurrentBinding(&manager, binding)?;
            binding.requireOwner(&manager, &owner)?;
            match attempt {
                AuthHookAttempt::Start(sessionId) => state.requireStarting(sessionId)?,
                AuthHookAttempt::Complete(sessionId) => {
                    let (_, session) = state.pending(sessionId, currentTimeMillis())?;
                    binding.requireOwner(&manager, &session.owner)?;
                }
                AuthHookAttempt::Refresh(snapshot) => {
                    let preferences = self.secretStore.data().map_err(|error| error.to_string())?;
                    if !credentialSnapshotMatches(snapshot, preferences.get(&credentialKey(&binding.profileId))) {
                        return Err("ToolPkg provider authorization changed during refresh".to_string());
                    }
                }
            }
        }
        let raw = pending.await.map_err(|_| "ToolPkg provider authorization hook failed".to_string())?;
        let value = decodeToolPkgHookResult(raw)
            .ok_or_else(|| "ToolPkg provider authorization hook returned no result".to_string())?;
        Ok((value, owner))
    }

    fn lockPackageManager(&self) -> Result<MutexGuard<'_, RuntimePackageManager>, String> {
        self.packageManager.lock().map_err(|_| "ToolPkg package manager is unavailable".to_string())
    }

    pub(crate) fn resolveBinding(&self, manager: &RuntimePackageManager, providerId: &str) -> Result<AuthBinding, String> {
        if providerId.trim().is_empty() {
            return Err("ToolPkg provider profile id is empty".to_string());
        }
        let profile = self.modelConfig().getProviderProfile(providerId).map_err(|error| error.to_string())?;
        if profile.providerType != ApiProviderType::OTHER
            || !ApiProviderType::isToolPkgProviderTypeId(&profile.providerTypeId)
        {
            return Err(format!("Provider profile is not a ToolPkg provider: {}", profile.providerTypeId));
        }
        manager.packageRegistryReadiness().require_ready()?;
        let entry = ToolPkgAiProviderRegistry::activeEntry(manager, &profile.providerTypeId).ok_or_else(|| {
            format!("ToolPkg provider package is unavailable: {}", profile.providerTypeId)
        })?;
        let authMethodId = profile.authMethodId.as_deref()
            .ok_or_else(|| "ToolPkg provider auth method is not selected".to_string())?;
        let method = entry.definition.authMethods.into_iter().find(|method| method.id == authMethodId)
            .ok_or_else(|| format!("ToolPkg provider auth method is unavailable: {authMethodId}"))?;
        if profile.endpoint.trim().is_empty() {
            return Err("ToolPkg provider endpoint is empty".to_string());
        }
        if entry.containerPackageName.trim().is_empty() || entry.version.trim().is_empty() {
            return Err("ToolPkg provider package registration is incomplete".to_string());
        }
        Ok(AuthBinding {
            profileId: profile.id,
            providerTypeId: entry.providerTypeId,
            pluginProviderId: entry.definition.id,
            containerPackageName: entry.containerPackageName,
            version: entry.version,
            endpoint: profile.endpoint,
            method,
        })
    }

    fn requireCurrentBinding(&self, manager: &RuntimePackageManager, binding: &AuthBinding) -> Result<(), String> {
        let current = self.resolveBinding(manager, &binding.profileId)?;
        ensureSameBinding(binding, &current)
    }
}

fn ensureSameBinding(left: &AuthBinding, right: &AuthBinding) -> Result<(), String> {
    if left.profileId != right.profileId
        || left.providerTypeId != right.providerTypeId
        || left.pluginProviderId != right.pluginProviderId
        || left.containerPackageName != right.containerPackageName
        || left.version != right.version
        || left.endpoint != right.endpoint
        || left.method.id != right.method.id
        || authMethodRevision(&left.method) != authMethodRevision(&right.method)
    {
        return Err("ToolPkg provider authorization binding changed".to_string());
    }
    Ok(())
}

fn credentialMatchesBinding(credential: &StoredToolPkgProviderCredential, binding: &AuthBinding) -> bool {
    credential.providerId == binding.profileId
        && credential.providerTypeId.trim().eq_ignore_ascii_case(&binding.providerTypeId)
        && credential.containerPackageName == binding.containerPackageName
        && credential.version == binding.version
        && credential.endpoint == binding.endpoint
        && credential.authMethodId == binding.method.id
        && credential.authMethodRevision == authMethodRevision(&binding.method)
}

fn authMethodRevision(method: &ToolPkgAiProviderAuthMethod) -> String {
    let definition = serde_json::to_vec(&(&method.kind, &method.start, &method.complete, &method.refresh))
        .expect("ToolPkg auth method registration must be serializable");
    format!("{:x}", Sha256::digest(definition))
}

fn authStateFor(storage: &Arc<dyn RuntimeStorageHost>) -> Arc<Mutex<AuthState>> {
    static REGISTRY: OnceLock<Mutex<AuthStateRegistry>> = OnceLock::new();
    let mut registry = REGISTRY.get_or_init(|| Mutex::new(Vec::new()))
        .lock().expect("ToolPkg provider auth registry poisoned");
    let owner = Arc::downgrade(storage);
    registry.retain(|(owner, state)| owner.strong_count() > 0 && state.strong_count() > 0);
    if let Some(state) = registry.iter()
        .find(|(registered, _)| registered.ptr_eq(&owner))
        .and_then(|(_, state)| state.upgrade())
    {
        return state;
    }
    let state = Arc::new(Mutex::new(AuthState::default()));
    registry.push((owner, Arc::downgrade(&state)));
    state
}

fn lockAuthState(state: &Mutex<AuthState>) -> Result<MutexGuard<'_, AuthState>, String> {
    state.lock().map_err(|_| "ToolPkg provider auth session state is unavailable".to_string())
}

fn authSecretStore(storage: Arc<dyn RuntimeStorageHost>) -> CoreNodeSecretStore {
    CoreNodeSecretStore::newWithStorage(storage, TOOLPKG_PROVIDER_AUTH_PREFERENCES_PATH)
        .withSchema(AUTH_STORE_SCHEMA_VERSION, |version, _| match version {
            0 => Ok(()),
            from => Err(PreferencesDataStoreError::MissingMigration {
                from,
                to: from + 1,
            }),
        })
}

fn credentialKey(providerId: &str) -> operit_store::PreferencesDataStore::PreferencesKey {
    stringPreferencesKey(&format!("provider:{providerId}"))
}

fn loadCredential(
    secretStore: &CoreNodeSecretStore,
    providerId: &str,
) -> Result<Option<(Value, StoredToolPkgProviderCredential)>, String> {
    let preferences = secretStore.data().map_err(|error| error.to_string())?;
    let Some(snapshot) = preferences.get(&credentialKey(providerId)) else { return Ok(None); };
    let credential = serde_json::from_value(snapshot.clone()).map_err(|error| error.to_string())?;
    Ok(Some((snapshot.clone(), credential)))
}

fn writeCredential(
    secretStore: &CoreNodeSecretStore,
    credential: &StoredToolPkgProviderCredential,
    expected: Option<&Value>,
) -> Result<(), String> {
    let key = credentialKey(&credential.providerId);
    let encoded = serde_json::to_value(credential).map_err(|error| error.to_string())?;
    let stored = secretStore.edit_result(|preferences| {
        if expected.is_some_and(|snapshot| !credentialSnapshotMatches(snapshot, preferences.get(&key))) {
            return false;
        }
        preferences.set(&key, encoded);
        true
    }).map_err(|error| error.to_string())?;
    if !stored {
        return Err("ToolPkg provider authorization changed during refresh".to_string());
    }
    Ok(())
}

fn credentialSnapshotMatches(expected: &Value, current: Option<&Value>) -> bool {
    current == Some(expected)
}

fn currentTimeMillis() -> i64 {
    operit_host_api::TimeUtils::currentTimeMillis()
}

fn requiredText(
    object: &serde_json::Map<String, Value>,
    name: &str,
    maxLength: usize,
) -> Result<String, String> {
    let value = object
        .get(name)
        .and_then(Value::as_str)
        .ok_or_else(|| format!("ToolPkg provider auth result field {name} is required"))?;
    if value.trim().is_empty() || value.len() > maxLength {
        return Err(format!("ToolPkg provider auth result field {name} is invalid"));
    }
    Ok(value.to_string())
}

fn optionalText(
    object: &serde_json::Map<String, Value>,
    name: &str,
    maxLength: usize,
) -> Result<Option<String>, String> {
    match object.get(name) {
        None | Some(Value::Null) => Ok(None),
        Some(Value::String(value)) if value.len() <= maxLength => {
            Ok((!value.trim().is_empty()).then(|| value.to_string()))
        }
        _ => Err(format!("ToolPkg provider auth result field {name} is invalid")),
    }
}

fn boundedSeconds(
    value: Option<&Value>,
    defaultValue: i32,
    minimum: i32,
    maximum: i32,
) -> Result<i32, String> {
    let Some(value) = value else {
        return Ok(defaultValue);
    };
    let value = value
        .as_f64()
        .filter(|value| value.is_finite() && value.fract() == 0.0)
        .ok_or_else(|| "ToolPkg provider auth timing value is invalid".to_string())?;
    if value < f64::from(minimum) || value > f64::from(maximum) {
        return Err("ToolPkg provider auth timing value is out of range".to_string());
    }
    Ok(value as i32)
}

fn normalizeCode(code: Option<String>) -> Result<Option<String>, String> {
    let Some(code) = code else {
        return Ok(None);
    };
    if code.len() > MAX_TEXT_LENGTH {
        return Err("ToolPkg provider auth code is too long".to_string());
    }
    let code = code.trim().to_string();
    Ok((!code.is_empty()).then_some(code))
}

fn validateAuthorizationUrl(value: &str) -> Result<(), String> {
    if value.len() > MAX_PUBLIC_URL_LENGTH {
        return Err("ToolPkg provider authorization URL is too long".to_string());
    }
    let url = Url::parse(value)
        .map_err(|_| "ToolPkg provider authorization URL is invalid".to_string())?;
    if url.scheme() != "https"
        || url.host_str().is_none()
        || !url.username().is_empty()
        || url.password().is_some()
    {
        return Err("ToolPkg provider authorization URL must be a public HTTPS URL".to_string());
    }
    let host = url
        .host_str()
        .ok_or_else(|| "ToolPkg provider authorization URL has no host".to_string())?;
    let normalizedHost = host.to_ascii_lowercase();
    if normalizedHost == "localhost"
        || normalizedHost.ends_with(".localhost")
        || normalizedHost.ends_with(".local")
    {
        return Err("ToolPkg provider authorization URL must not target a local host".to_string());
    }
    if isNonPublicIpLiteral(&normalizedHost) {
        return Err("ToolPkg provider authorization URL must target a public host".to_string());
    }
    Ok(())
}

/// Reports whether a URL host is an IP literal that never routes to the public Internet.
/// Works on the textual form because the host boundary rejects `std::net`; the `url`
/// crate has already normalized literals to dotted-quad IPv4 or bracketed, compressed IPv6.
fn isNonPublicIpLiteral(host: &str) -> bool {
    if let Some(v6) = host.strip_prefix('[').and_then(|h| h.strip_suffix(']')) {
        return isNonPublicIpv6(v6);
    }
    let octets: Vec<u8> = host
        .split('.')
        .map(|part| part.parse::<u8>())
        .collect::<Result<_, _>>()
        .unwrap_or_default();
    match octets.as_slice() {
        [a, b, _, _] => {
            *a == 0
                || *a == 10
                || *a == 127
                || *a >= 224
                || (*a == 169 && *b == 254)
                || (*a == 172 && (16..=31).contains(b))
                || (*a == 192 && *b == 168)
        }
        _ => false,
    }
}

/// Loopback `::1`, unspecified `::`, multicast `ff00::/8`, unique-local `fc00::/7` and
/// link-local `fe80::/10`.
fn isNonPublicIpv6(text: &str) -> bool {
    let text = text.to_ascii_lowercase();
    if text == "::1" || text == "::" {
        return true;
    }
    if text.starts_with(':') {
        return false;
    }
    let first_hextet = text
        .split([':', '.'])
        .find(|segment| !segment.is_empty())
        .unwrap_or_default();
    match u16::from_str_radix(first_hextet, 16) {
        Ok(hextet) => {
            hextet & 0xff00 == 0xff00
                || hextet & 0xfe00 == 0xfc00
                || hextet & 0xffc0 == 0xfe80
        }
        Err(_) => false,
    }
}

fn parseAuthorizationResult(value: &Value) -> Result<HookAuthorizationResult, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "ToolPkg provider auth complete returned an invalid object".to_string())?;
    match object.get("status").and_then(Value::as_str) {
        Some("pending") => Ok(HookAuthorizationResult::Pending),
        Some("authorized") => parseAuthorizedResult(value).map(HookAuthorizationResult::Authorized),
        _ => Err("ToolPkg provider auth complete returned an invalid status".to_string()),
    }
}

fn parseAuthorizedResult(value: &Value) -> Result<AuthorizedResult, String> {
    let object = value
        .as_object()
        .ok_or_else(|| "ToolPkg provider auth result is not an object".to_string())?;
    if object.get("status").and_then(Value::as_str) != Some("authorized") {
        return Err("ToolPkg provider auth result is not authorized".to_string());
    }
    let accessToken = requiredText(object, "accessToken", MAX_TOKEN_LENGTH)?;
    let refreshToken = optionalText(object, "refreshToken", MAX_TOKEN_LENGTH)?;
    let accountLabel = optionalText(object, "accountLabel", MAX_TEXT_LENGTH)?;
    let expiresAtMillis = match object.get("expiresAtMillis") {
        None | Some(Value::Null) => None,
        Some(value) => {
            let value = value
                .as_f64()
                .filter(|value| value.is_finite() && value.fract() == 0.0)
                .ok_or_else(|| "ToolPkg provider auth expiry is invalid".to_string())?;
            if !(0.0..=(i64::MAX as f64)).contains(&value) {
                return Err("ToolPkg provider auth expiry is out of range".to_string());
            }
            Some(value as i64)
        }
    };
    let pluginData = match object.get("pluginData") {
        None | Some(Value::Null) => None,
        Some(value @ Value::Object(_)) => Some(value.clone()),
        Some(_) => return Err("ToolPkg provider auth result field pluginData is invalid".to_string()),
    };
    Ok(AuthorizedResult {
        accessToken,
        refreshToken,
        expiresAtMillis,
        accountLabel,
        pluginData,
    })
}

/// Keys registered runtime authorization by its canonical storage host allocation.
fn storageKey(storage: &Arc<dyn RuntimeStorageHost>) -> usize {
    Arc::as_ptr(storage) as *const () as usize
}

/// Holds the explicitly published authorization service for each runtime.
fn sharedServices() -> &'static Mutex<BTreeMap<usize, ToolPkgProviderAuthService>> {
    static SERVICES: OnceLock<Mutex<BTreeMap<usize, ToolPkgProviderAuthService>>> = OnceLock::new();
    SERVICES.get_or_init(Default::default)
}
