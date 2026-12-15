use std::collections::{BTreeMap, BTreeSet};
use std::sync::{Arc, Mutex, OnceLock, Weak};

use operit_host_api::RuntimeStorageHost;
use operit_model::ModelConfigData::{
    ProviderAuthMethod, ProviderCatalogEntry, ProviderEndpointOption, ProviderOperationResultSpec,
    ProviderOperationSpec,
};
use operit_plugin_sdk::toolpkg::ToolPkgHooks::ToolPkgAiProviderRegistration;
use operit_plugin_sdk::toolpkg::ToolPkgParser::{ToolPkgAiProviderRuntime, ToolPkgContainerRuntime};
use operit_tools::tools::packTool::RuntimePackageManager::RuntimePackageManager;

type RegistrySources = Vec<(Weak<dyn RuntimeStorageHost>, Weak<Mutex<RuntimePackageManager>>)>;

/// One active provider declaration, bound to the real installed package identity and version.
#[derive(Clone, Debug)]
#[allow(non_snake_case)]
pub struct RegisteredToolPkgAiProvider {
    pub providerTypeId: String,
    pub containerPackageName: String,
    pub version: String,
    pub definition: ToolPkgAiProviderRuntime,
}

pub struct ToolPkgAiProviderRegistry;

impl ToolPkgAiProviderRegistry {
    /// Binds preference-only callers to the package manager for their own storage namespace.
    pub(crate) fn bind(
        storage: &Arc<dyn RuntimeStorageHost>,
        manager: &Arc<Mutex<RuntimePackageManager>>,
    ) {
        let mut sources = registrySources().lock().expect("ToolPkg provider sources poisoned");
        sources.retain(|(owner, manager)| owner.strong_count() != 0 && manager.strong_count() != 0);
        let owner = Arc::downgrade(storage);
        sources.retain(|(registered, _)| !registered.ptr_eq(&owner));
        sources.push((owner, Arc::downgrade(manager)));
    }

    pub(crate) fn entry(
        storage: &Arc<dyn RuntimeStorageHost>,
        providerTypeId: &str,
    ) -> Option<RegisteredToolPkgAiProvider> {
        let owner = Arc::downgrade(storage);
        let manager = registrySources()
            .lock()
            .expect("ToolPkg provider sources poisoned")
            .iter()
            .find(|(registered, _)| registered.ptr_eq(&owner))
            .and_then(|(_, manager)| manager.upgrade())?;
        let manager = manager.lock().expect("package manager poisoned");
        Self::activeEntry(&manager, providerTypeId)
    }

    pub(crate) fn activeEntry(
        manager: &RuntimePackageManager,
        providerTypeId: &str,
    ) -> Option<RegisteredToolPkgAiProvider> {
        manager.packageRegistryReadiness().require_ready().ok()?;
        let mut entries = Self::collectEntries(&manager.getEnabledToolPkgContainerRuntimes());
        entries.remove(&providerLookupKey(providerTypeId))
    }

    /// Reads the canonical published catalog, not the asynchronously delivered hook snapshot.
    pub(crate) fn activeEntries(manager: &RuntimePackageManager) -> Result<Vec<RegisteredToolPkgAiProvider>, String> {
        manager.packageRegistryReadiness().require_ready()?;
        Ok(Self::collectEntries(&manager.getEnabledToolPkgContainerRuntimes())
            .into_values()
            .collect())
    }

    fn collectEntries(
        activeContainers: &[ToolPkgContainerRuntime],
    ) -> BTreeMap<String, RegisteredToolPkgAiProvider> {
        let mut providers = BTreeMap::new();
        let mut conflicts = BTreeSet::new();
        for runtime in activeContainers {
            let owner = runtime.packageName.as_str();
            // The colon is the provider-type namespace delimiter. Package identity is bound
            // from the authenticated active container, never from a registration payload.
            if owner.trim().is_empty() || owner.trim() != owner || owner.contains(':') {
                continue;
            }
            for definition in &runtime.aiProviders {
                let localId = definition.id.trim();
                if localId.is_empty() || localId.contains(':') {
                    continue;
                }
                let providerTypeId = format!("toolpkg:{owner}:{}", localId.to_ascii_lowercase());
                let key = providerLookupKey(&providerTypeId);
                if conflicts.contains(&key) {
                    continue;
                }
                let entry = RegisteredToolPkgAiProvider {
                    providerTypeId,
                    containerPackageName: runtime.packageName.clone(),
                    version: runtime.version.clone(),
                    definition: definition.clone(),
                };
                if providers.contains_key(&key) {
                    // Never let a duplicate namespace silently replace an active provider.
                    providers.remove(&key);
                    conflicts.insert(key);
                } else {
                    providers.insert(key, entry);
                }
            }
        }
        providers
    }
}

impl RegisteredToolPkgAiProvider {
    /// Model discovery is a runtime operation even though the catalog advertises it
    /// alongside built-in HTTP operations.
    pub(crate) fn intoCatalogEntry(self) -> ProviderCatalogEntry {
        let definition = self.definition;
        ProviderCatalogEntry {
            providerTypeId: self.providerTypeId,
            displayName: definition.displayName,
            category: "plugin".to_string(),
            displayNames: definition.displayNames.into_iter().collect(),
            logoAsset: None,
            logoColored: false,
            pluginPackageName: Some(self.containerPackageName),
            authMethods: definition
                .authMethods
                .into_iter()
                .map(|method| ProviderAuthMethod {
                    id: method.id,
                    kind: method.kind,
                    label: method.label,
                    labels: method.labels.into_iter().collect(),
                })
                .collect(),
            defaultEndpoint: definition.defaultEndpoint,
            endpointOptions: definition
                .endpointOptions
                .into_iter()
                .map(|option| ProviderEndpointOption {
                    endpoint: option.endpoint,
                    label: option.label,
                })
                .collect(),
            operations: vec![ProviderOperationSpec {
                operationType: "list_models".to_string(),
                handlerId: "toolpkg_runtime".to_string(),
                method: "RUNTIME".to_string(),
                path: "toolpkg_ai_provider_list_models".to_string(),
                requiresApiKey: false,
                result: ProviderOperationResultSpec {
                    itemsJsonPath: None,
                    itemIdJsonPath: None,
                    inputPricePerTokenJsonPath: None,
                    cachedInputPricePerTokenJsonPath: None,
                    outputPricePerTokenJsonPath: None,
                    pricePerRequestJsonPath: None,
                    currencyJsonPath: None,
                    maxContextLengthJsonPath: None,
                    directImageJsonPath: None,
                    directAudioJsonPath: None,
                    directVideoJsonPath: None,
                    toolCallJsonPath: None,
                    supportsStructuredToolsJsonPath: None,
                    amountJsonPath: None,
                    amountCurrencyJsonPath: None,
                },
            }],
            models: Vec::new(),
            officialPricingSchedule: None,
        }
    }

    pub(crate) fn handlerRegistration(&self) -> ToolPkgAiProviderRegistration {
        let entry = self;
        ToolPkgAiProviderRegistration {
            containerPackageName: entry.containerPackageName.clone(),
            containerVersion: entry.version.clone(),
            // Existing provider hooks continue to receive the plugin-local declaration id.
            providerId: entry.definition.id.clone(),
            displayName: entry.definition.displayName.clone(),
            description: entry.definition.description.clone(),
            listModelsFunctionName: entry.definition.listModelsHandler.function.clone(),
            listModelsFunctionSource: entry.definition.listModelsHandler.functionSource.clone(),
            sendMessageFunctionName: entry.definition.sendMessageHandler.function.clone(),
            sendMessageFunctionSource: entry.definition.sendMessageHandler.functionSource.clone(),
            testConnectionFunctionName: entry.definition.testConnectionHandler.function.clone(),
            testConnectionFunctionSource: entry.definition.testConnectionHandler.functionSource.clone(),
            calculateInputTokensFunctionName: entry.definition.calculateInputTokensHandler.function.clone(),
            calculateInputTokensFunctionSource: entry
                .definition
                .calculateInputTokensHandler
                .functionSource
                .clone(),
            usageFunctionName: entry.definition.usageHandler.as_ref().map(|h| h.function.clone()),
            usageFunctionSource: entry.definition.usageHandler.as_ref().and_then(|h| h.functionSource.clone()),
            checkinFunctionName: entry.definition.checkinHandler.as_ref().map(|h| h.function.clone()),
            checkinFunctionSource: entry.definition.checkinHandler.as_ref().and_then(|h| h.functionSource.clone()),
        }
    }
}

fn providerLookupKey(providerTypeId: &str) -> String {
    providerTypeId.trim().to_ascii_lowercase()
}

#[allow(non_snake_case)]
fn registrySources() -> &'static Mutex<RegistrySources> {
    static SOURCES: OnceLock<Mutex<RegistrySources>> = OnceLock::new();
    SOURCES.get_or_init(|| Mutex::new(Vec::new()))
}
