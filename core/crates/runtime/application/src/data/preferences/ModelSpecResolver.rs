#![allow(non_snake_case)]
//! Works out the pricing, context, capabilities and request shape a configured model runs with.
//!
//! What the user set wins, field by field. A field the user did not set takes what the model
//! catalog says of the model's id: the fixed list of a provider without a model-list
//! endpoint, otherwise the models.dev catalog downloaded on this device. A field the catalog
//! does not give takes what the provider's model list said when the model was added, then the
//! default. Pricing can additionally use the model maker's original catalog price across
//! channels when neither the channel catalog nor its model list supplies a price.
//! Installed local models are described by their local runtime alone, which takes an
//! on/off thinking switch for every model.
//!
//! Thinking controls are one field: the user's description of them replaces the catalog's
//! whole. A model's thinking controls come from models.dev even when a fixed list describes
//! the rest of it.

use std::sync::Arc;

use operit_model::ModelCatalog::ModelCatalog;
use operit_model::ModelConfigData::{
    AnthropicPromptCachePolicy, ApiProviderType, AvailableProviderModel,
    AvailableProviderModelSource, ModelBuiltinTool, ModelCapabilities, ModelCapabilityOverrides,
    ModelCatalogEntry, ModelConfigDefaults, ModelContextSpec, ModelListedSpec, ModelPricing,
    ModelProfile, ModelRequestOverrides, ModelRequestSpec, ProviderProfile,
};
use operit_model::ModelThinking::{ModelThinkingSpec, ThinkingSpecSource};
use operit_model::ModelsDevCatalog::{contextSpec, ModelsDevCatalog};

use super::ModelConfigManager::ModelConfigError;
use crate::services::ModelCatalogService;

/// What the model catalog says of one model.
#[derive(Clone, Debug)]
pub(crate) struct CatalogSpec {
    pub(crate) catalogModelId: String,
    pub(crate) pricing: Option<ModelPricing>,
    pub(crate) context: Option<ModelContextSpec>,
    pub(crate) capabilities: ModelCapabilities,
    pub(crate) supportsStructuredTools: bool,
    pub(crate) builtinTools: Vec<ModelBuiltinTool>,
    /// The thinking controls a host serves the model with, `None` when the catalog names none.
    pub(crate) thinking: Option<ModelThinkingSpec>,
}

/// What a model takes before what the user set; `None` where nothing says.
#[derive(Clone, Debug)]
pub(crate) struct InheritedSpec {
    pub(crate) anthropicCache: AnthropicPromptCachePolicy,
    pub(crate) catalog: Option<CatalogSpec>,
    pub(crate) pricing: Option<ModelPricing>,
    pub(crate) context: Option<ModelContextSpec>,
    pub(crate) capabilities: Option<ModelCapabilities>,
    pub(crate) supportsStructuredTools: Option<bool>,
}

/// The thinking controls a configured model runs with, and where they come from.
#[derive(Clone, Debug)]
pub(crate) struct ResolvedThinking {
    pub(crate) spec: ModelThinkingSpec,
    pub(crate) source: ThinkingSpecSource,
    /// What the catalog says, `None` when it does not describe the model's thinking.
    pub(crate) catalog: Option<ModelThinkingSpec>,
}

impl InheritedSpec {
    fn effectiveContext(&self) -> ModelContextSpec {
        self.context.clone().unwrap_or_default()
    }

    fn effectiveCapabilities(&self) -> ModelCapabilities {
        self.capabilities.clone().unwrap_or_default()
    }

    fn effectiveStructuredTools(&self) -> bool {
        self.supportsStructuredTools.unwrap_or(false)
    }
}

/// The settings a model runs with.
#[derive(Clone, Debug)]
pub(crate) struct ResolvedSpec {
    pub(crate) pricing: Option<ModelPricing>,
    pub(crate) inheritedPricing: Option<ModelPricing>,
    pub(crate) pricingFromOverride: bool,
    pub(crate) context: ModelContextSpec,
    pub(crate) capabilities: ModelCapabilities,
    pub(crate) request: ModelRequestSpec,
    pub(crate) thinking: ResolvedThinking,
}

/// Resolves the models of one provider against the model catalog.
pub(crate) struct ModelSpecResolver {
    anthropicCache: AnthropicPromptCachePolicy,
    recognizesModels: bool,
    localRuntime: bool,
    fixedModels: Vec<ModelCatalogEntry>,
    catalog: Option<Arc<ModelsDevCatalog>>,
    catalogProviderIds: Vec<String>,
}

impl ModelSpecResolver {
    /// Prepares a complete catalog before resolving a remote provider's capabilities.
    pub(crate) fn new(provider: &ProviderProfile) -> Result<Self, ModelConfigError> {
        // ToolPkg models are described by the active runtime service. They remain recognized
        // models (so unknown runtime models get normal defaults), but do not require the
        // models.dev HTTP catalog. Only installed local models use the local-runtime branch.
        let localRuntime = provider.providerType == ApiProviderType::LOCAL_MODEL;
        let recognizesModels = !localRuntime;
        let dynamicProvider = ApiProviderType::isToolPkgProviderTypeId(&provider.providerTypeId);
        let catalog = if recognizesModels && !dynamicProvider {
            Some(ModelCatalogService::requireCatalog().map_err(ModelConfigError::ModelCatalog)?)
        } else {
            None
        };
        let catalogProviderIds = catalog
            .as_ref()
            .map(|catalog| catalog.providerIdsFor(&provider.providerTypeId, &provider.endpoint))
            .unwrap_or_default();
        Ok(Self {
            recognizesModels,
            localRuntime,
            fixedModels: ModelCatalog::fixedModels(&provider.providerTypeId),
            anthropicCache: provider.anthropicPromptCachePolicy,
            catalog,
            catalogProviderIds,
        })
    }

    /// Returns what the catalog says of the model this id names, `None` when it does not know it.
    pub(crate) fn catalogSpec(&self, modelId: &str) -> Option<CatalogSpec> {
        if !self.recognizesModels {
            return None;
        }
        if let Some(entry) = self
            .fixedModels
            .iter()
            .find(|entry| entry.modelId.eq_ignore_ascii_case(modelId.trim()))
        {
            return Some(CatalogSpec {
                catalogModelId: entry.modelId.clone(),
                pricing: entry.pricing.clone(),
                context: entry.context.clone(),
                capabilities: entry.capabilities.clone().unwrap_or_default(),
                supportsStructuredTools: entry
                    .request
                    .as_ref()
                    .is_some_and(|request| request.supportsStructuredTools),
                builtinTools: entry.builtinTools.clone(),
                thinking: self.catalog.as_ref().and_then(|catalog| {
                    catalog
                        .facts(&self.catalogProviderIds, modelId)
                        .and_then(|facts| facts.thinking)
                }),
            });
        }
        let catalog = self.catalog.as_ref()?;
        let facts = catalog.facts(&self.catalogProviderIds, modelId)?;
        Some(CatalogSpec {
            pricing: catalog.price(&self.catalogProviderIds, modelId),
            context: facts.contextTokens.map(contextSpec),
            supportsStructuredTools: facts.capabilities.toolCall,
            capabilities: facts.capabilities,
            catalogModelId: facts.catalogModelId,
            builtinTools: Vec::new(),
            thinking: facts.thinking,
        })
    }

    /// Returns what a configured model takes before what the user set.
    pub(crate) fn inherited(&self, model: &ModelProfile) -> InheritedSpec {
        let catalog = self.catalogSpec(&model.id);
        self.inheritedFrom(&model.id, catalog, model.listed.as_ref())
    }

    /// Sets addition-time defaults from the context window and known tool capabilities.
    pub(crate) fn initializeNewModel(&self, model: &mut ModelProfile) {
        let inherited = self.inherited(model);
        let contextKiloTokens = inherited.effectiveContext().kilo_tokens();
        model.summary.summaryTokenThreshold = if contextKiloTokens > 300.0 {
            ((30_000.0 / contextKiloTokens).floor() / 100.0) as f32
        } else {
            ModelConfigDefaults::DEFAULT_SUMMARY_TOKEN_THRESHOLD
        };
        if self.recognizesModels && inherited.catalog.is_none() {
            let toolCall = match &inherited.capabilities {
                Some(capabilities) => capabilities.toolCall,
                None => {
                    model.capabilitiesOverride.toolCall = Some(true);
                    true
                }
            };
            if inherited.supportsStructuredTools.is_none() {
                model.requestOverride.supportsStructuredTools = Some(toolCall);
            }
        }
    }

    /// Returns the thinking controls a configured model runs with.
    pub(crate) fn thinking(&self, model: &ModelProfile, inherited: &InheritedSpec) -> ResolvedThinking {
        let catalog = inherited
            .catalog
            .as_ref()
            .and_then(|spec| spec.thinking.clone());
        let listed = model.listed.as_ref().and_then(|listed| listed.thinking.clone());
        let (spec, source) = match (&model.thinkingOverride, &catalog, &listed) {
            (Some(declared), _, _) => (declared.clone(), ThinkingSpecSource::Declared),
            (None, _, _) if self.localRuntime => {
                (ModelThinkingSpec::switchable(), ThinkingSpecSource::LocalRuntime)
            }
            (None, Some(spec), _) => (spec.clone(), ThinkingSpecSource::Catalog),
            // A plugin's model list says what the vendor serves the model with.
            (None, None, Some(spec)) => (spec.clone(), ThinkingSpecSource::Listed),
            (None, None, None) => (ModelThinkingSpec::default(), ThinkingSpecSource::Unknown),
        };
        ResolvedThinking {
            spec,
            source,
            catalog: catalog.or(listed),
        }
    }

    /// Returns the settings a configured model runs with.
    pub(crate) fn resolve(&self, model: &ModelProfile) -> ResolvedSpec {
        let inherited = self.inherited(model);
        let thinking = self.thinking(model, &inherited);
        let capabilities = inherited.effectiveCapabilities();
        let cache = model.requestOverride.anthropicPromptCachePolicy.unwrap_or(inherited.anthropicCache);
        let overrides = &model.capabilitiesOverride;
        ResolvedSpec {
            pricing: model.pricingOverride.clone().or(inherited.pricing.clone()),
            inheritedPricing: inherited.pricing.clone(),
            pricingFromOverride: model.pricingOverride.is_some(),
            context: model
                .contextOverride
                .clone()
                .unwrap_or_else(|| inherited.effectiveContext()),
            capabilities: ModelCapabilities {
                directImage: overrides.directImage.unwrap_or(capabilities.directImage),
                directAudio: overrides.directAudio.unwrap_or(capabilities.directAudio),
                directVideo: overrides.directVideo.unwrap_or(capabilities.directVideo),
                toolCall: overrides.toolCall.unwrap_or(capabilities.toolCall),
            },
            request: ModelRequestSpec {
                supportsStructuredTools: model
                    .requestOverride
                    .supportsStructuredTools
                    .unwrap_or(inherited.effectiveStructuredTools()),
                anthropicPromptCachePolicy: cache,
            },
            thinking,
        }
    }

    /// Describes a model the provider offers as it would be once added.
    pub(crate) fn available(
        &self,
        modelId: String,
        source: AvailableProviderModelSource,
        listed: Option<ModelListedSpec>,
    ) -> AvailableProviderModel {
        let catalog = self.catalogSpec(&modelId);
        let builtinTools = catalog
            .as_ref()
            .map(|spec| spec.builtinTools.clone())
            .unwrap_or_default();
        let inherited = self.inheritedFrom(&modelId, catalog, listed.as_ref());
        AvailableProviderModel {
            catalogModelId: inherited
                .catalog
                .as_ref()
                .map(|spec| spec.catalogModelId.clone()),
            modelId,
            source,
            pricing: inherited.pricing,
            context: inherited.context,
            capabilities: inherited.capabilities,
            builtinTools,
            request: inherited
                .supportsStructuredTools
                .map(|supportsStructuredTools| ModelRequestSpec {
                    supportsStructuredTools,
                    ..ModelRequestSpec::default()
                }),
            listed,
        }
    }

    /// Describes a configured model with the settings it runs with.
    pub(crate) fn configured(
        &self,
        model: &ModelProfile,
        source: AvailableProviderModelSource,
    ) -> AvailableProviderModel {
        let resolved = self.resolve(model);
        AvailableProviderModel {
            modelId: model.id.clone(),
            source,
            catalogModelId: self.inherited(model).catalog.map(|spec| spec.catalogModelId),
            pricing: resolved.pricing,
            context: Some(resolved.context),
            capabilities: Some(resolved.capabilities),
            builtinTools: model.builtinToolsOverride.clone().unwrap_or_default(),
            request: Some(resolved.request),
            listed: model.listed.clone(),
        }
    }

    /// Returns the ids of the other models the catalog lists for this provider.
    pub(crate) fn catalogModelIds(&self) -> Vec<String> {
        match &self.catalog {
            Some(catalog) => catalog
                .providerModels(&self.catalogProviderIds)
                .into_iter()
                .map(|model| model.modelId)
                .collect(),
            None => Vec::new(),
        }
    }

    /// Returns what a provider's model list said of one of its models, `None` when it said nothing.
    pub(crate) fn listedSpec(model: &AvailableProviderModel) -> Option<ModelListedSpec> {
        let listed = ModelListedSpec {
            pricing: model.pricing.clone(),
            context: model.context.clone(),
            capabilities: model.capabilities.clone(),
            supportsStructuredTools: model
                .request
                .as_ref()
                .map(|request| request.supportsStructuredTools),
            maxOutputTokens: model.listed.as_ref().and_then(|listed| listed.maxOutputTokens),
            thinking: model.listed.as_ref().and_then(|listed| listed.thinking.clone()),
            creditRate: model.listed.as_ref().and_then(|listed| listed.creditRate),
            name: model.listed.as_ref().and_then(|listed| listed.name.clone()),
        };
        (listed != ModelListedSpec::default()).then_some(listed)
    }

    /// Keeps, of submitted capabilities, the values that differ from what the model inherits.
    pub(crate) fn capabilityOverrides(
        inherited: &InheritedSpec,
        capabilities: &ModelCapabilities,
    ) -> ModelCapabilityOverrides {
        let inheritedCapabilities = inherited.effectiveCapabilities();
        let differing = |value: bool, inheritedValue: bool| (value != inheritedValue).then_some(value);
        ModelCapabilityOverrides {
            directImage: differing(capabilities.directImage, inheritedCapabilities.directImage),
            directAudio: differing(capabilities.directAudio, inheritedCapabilities.directAudio),
            directVideo: differing(capabilities.directVideo, inheritedCapabilities.directVideo),
            toolCall: differing(capabilities.toolCall, inheritedCapabilities.toolCall),
        }
    }

    /// Keeps a submitted context window unless it is the inherited one. The settings page shows
    /// windows in whole thousands of tokens, so one it shows unchanged rounds to the inherited one.
    pub(crate) fn contextOverride(
        inherited: &InheritedSpec,
        context: ModelContextSpec,
    ) -> Option<ModelContextSpec> {
        let inheritedContext = inherited.effectiveContext();
        (context.kilo_tokens().round() != inheritedContext.kilo_tokens().round())
            .then_some(context)
    }

    /// Keeps, of submitted request settings, the values that differ from what the model inherits.
    pub(crate) fn requestOverrides(
        inherited: &InheritedSpec,
        request: &ModelRequestSpec,
    ) -> ModelRequestOverrides {
        ModelRequestOverrides {
            supportsStructuredTools: (request.supportsStructuredTools
                != inherited.effectiveStructuredTools())
            .then_some(request.supportsStructuredTools),
            anthropicPromptCachePolicy: (request.anthropicPromptCachePolicy
                != inherited.anthropicCache)
                .then_some(request.anthropicPromptCachePolicy),
        }
    }

    /// Combines the catalog's word with the provider list's, field by field.
    fn inheritedFrom(
        &self,
        modelId: &str,
        catalog: Option<CatalogSpec>,
        listed: Option<&ModelListedSpec>,
    ) -> InheritedSpec {
        InheritedSpec {
            anthropicCache: self.anthropicCache,
            pricing: catalog
                .as_ref()
                .and_then(|spec| spec.pricing.clone())
                .or_else(|| listed.and_then(|listed| listed.pricing.clone()))
                .or_else(|| self.catalog.as_ref().and_then(|catalog| catalog.originalPrice(modelId))),
            context: catalog
                .as_ref()
                .and_then(|spec| spec.context.clone())
                .or_else(|| listed.and_then(|listed| listed.context.clone())),
            capabilities: catalog
                .as_ref()
                .map(|spec| spec.capabilities.clone())
                .or_else(|| listed.and_then(|listed| listed.capabilities.clone())),
            supportsStructuredTools: catalog
                .as_ref()
                .map(|spec| spec.supportsStructuredTools)
                .or_else(|| listed.and_then(|listed| listed.supportsStructuredTools)),
            catalog,
        }
    }
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_model::ModelConfigData::PricingCurrency;

    /// Preserves explicit and channel tariffs before using the maker's reference price.
    #[test]
    fn cross_channel_pricing_keeps_manual_and_channel_precedence() {
        let catalog = ModelsDevCatalog::parse(br#"{
            "openai": {"models": {"gpt-6.3-astra": {
                "canonical_model_id": "openai/gpt-6.3-astra",
                "cost": {"input": 8, "cache_read": 0.4, "output": 40}
            }}},
            "relay": {"models": {"gpt-6.3-astra": {
                "cost": {"input": 2, "cache_read": 0.1, "output": 10}
            }}}
        }"#, b"{}").unwrap();
        let mut resolver = ModelSpecResolver {
            anthropicCache: AnthropicPromptCachePolicy::default(),
            recognizesModels: true,
            localRuntime: false,
            fixedModels: Vec::new(),
            catalog: Some(Arc::new(catalog)),
            catalogProviderIds: Vec::new(),
        };
        let mut model = ModelProfile::new("gpt-6.3-astra".into());
        let price = resolver.resolve(&model).pricing.unwrap();
        assert_eq!(price.inputPricePerMillion, 8.0);
        assert_eq!(price.cachedInputPricePerMillion, Some(0.4));
        assert_eq!(price.outputPricePerMillion, 40.0);
        model.listed = Some(ModelListedSpec {
            pricing: Some(ModelPricing::token(3.0, Some(0.15), 15.0, PricingCurrency::USD)),
            ..Default::default()
        });
        assert_eq!(resolver.resolve(&model).pricing.unwrap().inputPricePerMillion, 3.0);
        resolver.catalogProviderIds = vec!["relay".into()];
        assert_eq!(resolver.resolve(&model).pricing.unwrap().inputPricePerMillion, 2.0);
        model.pricingOverride = Some(ModelPricing::token(1.0, None, 5.0, PricingCurrency::USD));
        let resolved = resolver.resolve(&model);
        assert_eq!(resolved.pricing.unwrap().inputPricePerMillion, 1.0);
        assert!(resolved.pricingFromOverride);
        assert!(resolver.resolve(&ModelProfile::new("gpt-6.3-astra-mini".into())).pricing.is_none());
    }
}
