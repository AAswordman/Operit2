use std::collections::HashMap;

use serde::{Deserialize, Serialize};

use crate::ApiKeyInfo::ApiKeyInfo;
use super::BillingMode::BillingMode;
use super::ModelParameter::ModelParameter;
use crate::ModelThinking::{ModelThinkingSpec, ThinkingLevel};

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_camel_case_types)]
pub enum ApiProviderType {
    OPENAI,
    XAI,
    OPENAI_RESPONSES,
    OPENAI_CODEX,
    OPENAI_RESPONSES_GENERIC,
    OPENAI_GENERIC,
    ANTHROPIC,
    ANTHROPIC_GENERIC,
    GOOGLE,
    GEMINI_GENERIC,
    BAIDU,
    ALIYUN,
    XUNFEI,
    ZHIPU,
    BAICHUAN,
    MOONSHOT,
    MIMO,
    DEEPSEEK,
    MISTRAL,
    SILICONFLOW,
    OPENROUTER,
    OPENCODE,
    FOUR_ROUTER,
    NOUS_PORTAL,
    INFINIAI,
    ALIPAY_BAILING,
    DOUBAO,
    NVIDIA,
    LMSTUDIO,
    OLLAMA,
    OPENAI_LOCAL,
    LOCAL_MODEL,
    LOCAL_GATEWAY,
    PPINFRA,
    NOVITA,
    MINIMAX,
    STEPFUN,
    LONGCAT,
    TENCENT_CLOUD,
    HUAWEICLOUD,
    QWEN_TOKEN_PLAN,
    BAILIAN_TOKEN_PLAN,
    ALIBABA_TOKEN_PLAN,
    QWEN_CLOUD,
    GROQ,
    OLLAMA_CLOUD,
    OTHER,
}

impl ApiProviderType {
    #[allow(non_snake_case)]
    /// Parses a stable provider type id into its enum representation.
    pub fn fromProviderTypeId(providerTypeId: &str) -> Option<Self> {
        match providerTypeId.trim().to_ascii_uppercase().as_str() {
            "OPENAI" => Some(Self::OPENAI),
            "XAI" => Some(Self::XAI),
            "OPENAI_RESPONSES" => Some(Self::OPENAI_RESPONSES),
            "OPENAI_CODEX" => Some(Self::OPENAI_CODEX),
            "OPENAI_RESPONSES_GENERIC" => Some(Self::OPENAI_RESPONSES_GENERIC),
            "OPENAI_GENERIC" => Some(Self::OPENAI_GENERIC),
            "ANTHROPIC" => Some(Self::ANTHROPIC),
            "ANTHROPIC_GENERIC" => Some(Self::ANTHROPIC_GENERIC),
            "GOOGLE" => Some(Self::GOOGLE),
            "GEMINI_GENERIC" => Some(Self::GEMINI_GENERIC),
            "BAIDU" => Some(Self::BAIDU),
            "ALIYUN" => Some(Self::ALIYUN),
            "XUNFEI" => Some(Self::XUNFEI),
            "ZHIPU" => Some(Self::ZHIPU),
            "BAICHUAN" => Some(Self::BAICHUAN),
            "MOONSHOT" => Some(Self::MOONSHOT),
            "MIMO" => Some(Self::MIMO),
            "DEEPSEEK" => Some(Self::DEEPSEEK),
            "MISTRAL" => Some(Self::MISTRAL),
            "SILICONFLOW" => Some(Self::SILICONFLOW),
            "OPENROUTER" => Some(Self::OPENROUTER),
            "OPENCODE" => Some(Self::OPENCODE),
            "FOUR_ROUTER" => Some(Self::FOUR_ROUTER),
            "NOUS_PORTAL" => Some(Self::NOUS_PORTAL),
            "INFINIAI" => Some(Self::INFINIAI),
            "ALIPAY_BAILING" => Some(Self::ALIPAY_BAILING),
            "DOUBAO" => Some(Self::DOUBAO),
            "NVIDIA" => Some(Self::NVIDIA),
            "LMSTUDIO" => Some(Self::LMSTUDIO),
            "OLLAMA" => Some(Self::OLLAMA),
            "OPENAI_LOCAL" => Some(Self::OPENAI_LOCAL),
            "LOCAL_MODEL" => Some(Self::LOCAL_MODEL),
            "LOCAL_GATEWAY" => Some(Self::LOCAL_GATEWAY),
            "PPINFRA" => Some(Self::PPINFRA),
            "NOVITA" => Some(Self::NOVITA),
            "MINIMAX" => Some(Self::MINIMAX),
            "STEPFUN" => Some(Self::STEPFUN),
            "LONGCAT" => Some(Self::LONGCAT),
            "TENCENT_CLOUD" => Some(Self::TENCENT_CLOUD),
            "HUAWEICLOUD" => Some(Self::HUAWEICLOUD),
            "QWEN_TOKEN_PLAN" => Some(Self::QWEN_TOKEN_PLAN),
            "BAILIAN_TOKEN_PLAN" => Some(Self::BAILIAN_TOKEN_PLAN),
            "ALIBABA_TOKEN_PLAN" => Some(Self::ALIBABA_TOKEN_PLAN),
            "QWEN_CLOUD" => Some(Self::QWEN_CLOUD),
            "GROQ" => Some(Self::GROQ),
            "OLLAMA_CLOUD" => Some(Self::OLLAMA_CLOUD),
            "OTHER" => Some(Self::OTHER),
            _ if Self::isToolPkgProviderTypeId(providerTypeId) => Some(Self::OTHER),
            _ => None,
        }
    }

    /// Tests the reserved namespace, not whether an id is canonical or currently registered.
    #[allow(non_snake_case)]
    pub fn isToolPkgProviderTypeId(providerTypeId: &str) -> bool {
        providerTypeId
            .trim()
            .split_once(':')
            .is_some_and(|(namespace, value)| {
                namespace.eq_ignore_ascii_case("toolpkg") && !value.trim().is_empty()
            })
    }

    /// Returns the stable provider type id used in persisted configuration.
    pub fn name(&self) -> &'static str {
        match self {
            Self::OPENAI => "OPENAI",
            Self::XAI => "XAI",
            Self::OPENAI_RESPONSES => "OPENAI_RESPONSES",
            Self::OPENAI_CODEX => "OPENAI_CODEX",
            Self::OPENAI_RESPONSES_GENERIC => "OPENAI_RESPONSES_GENERIC",
            Self::OPENAI_GENERIC => "OPENAI_GENERIC",
            Self::ANTHROPIC => "ANTHROPIC",
            Self::ANTHROPIC_GENERIC => "ANTHROPIC_GENERIC",
            Self::GOOGLE => "GOOGLE",
            Self::GEMINI_GENERIC => "GEMINI_GENERIC",
            Self::BAIDU => "BAIDU",
            Self::ALIYUN => "ALIYUN",
            Self::XUNFEI => "XUNFEI",
            Self::ZHIPU => "ZHIPU",
            Self::BAICHUAN => "BAICHUAN",
            Self::MOONSHOT => "MOONSHOT",
            Self::MIMO => "MIMO",
            Self::DEEPSEEK => "DEEPSEEK",
            Self::MISTRAL => "MISTRAL",
            Self::SILICONFLOW => "SILICONFLOW",
            Self::OPENROUTER => "OPENROUTER",
            Self::OPENCODE => "OPENCODE",
            Self::FOUR_ROUTER => "FOUR_ROUTER",
            Self::NOUS_PORTAL => "NOUS_PORTAL",
            Self::INFINIAI => "INFINIAI",
            Self::ALIPAY_BAILING => "ALIPAY_BAILING",
            Self::DOUBAO => "DOUBAO",
            Self::NVIDIA => "NVIDIA",
            Self::LMSTUDIO => "LMSTUDIO",
            Self::OLLAMA => "OLLAMA",
            Self::OPENAI_LOCAL => "OPENAI_LOCAL",
            Self::LOCAL_MODEL => "LOCAL_MODEL",
            Self::LOCAL_GATEWAY => "LOCAL_GATEWAY",
            Self::PPINFRA => "PPINFRA",
            Self::NOVITA => "NOVITA",
            Self::MINIMAX => "MINIMAX",
            Self::STEPFUN => "STEPFUN",
            Self::LONGCAT => "LONGCAT",
            Self::TENCENT_CLOUD => "TENCENT_CLOUD",
            Self::HUAWEICLOUD => "HUAWEICLOUD",
            Self::QWEN_TOKEN_PLAN => "QWEN_TOKEN_PLAN",
            Self::BAILIAN_TOKEN_PLAN => "BAILIAN_TOKEN_PLAN",
            Self::ALIBABA_TOKEN_PLAN => "ALIBABA_TOKEN_PLAN",
            Self::QWEN_CLOUD => "QWEN_CLOUD",
            Self::GROQ => "GROQ",
            Self::OLLAMA_CLOUD => "OLLAMA_CLOUD",
            Self::OTHER => "OTHER",
        }
    }
}

impl Default for ApiProviderType {
    fn default() -> Self {
        Self::DEEPSEEK
    }
}

pub struct ModelConfigDefaults;

impl ModelConfigDefaults {
    /// Default context for Operit1's persisted kilo-token field.
    pub const DEFAULT_MAX_CONTEXT_LENGTH: f32 = 200.0;
    /// Default model context window, in tokens.
    pub const DEFAULT_MAX_CONTEXT_TOKENS: i32 = 200_000;
    pub const DEFAULT_SUMMARY_TOKEN_THRESHOLD: f32 = 0.85;
    pub const DEFAULT_ENABLE_SUMMARY: bool = true;
    pub const DEFAULT_DEEPSEEK_ENDPOINT: &'static str =
        "https://api.deepseek.com/v1/chat/completions";
    pub const DEFAULT_DEEPSEEK_MODEL: &'static str = "deepseek-v4-flash";
    pub const DEFAULT_PROVIDER_ID: &'static str = "DEEPSEEK";
    pub const DEFAULT_MODEL_ID: &'static str = "deepseek-v4-flash";
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum PricingCurrency {
    CNY,
    USD,
}

impl PricingCurrency {
    pub fn code(&self) -> &'static str {
        match self {
            Self::CNY => "CNY",
            Self::USD => "USD",
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelPricing {
    pub billingMode: BillingMode,
    pub inputPricePerMillion: f64,
    pub cachedInputPricePerMillion: Option<f64>,
    pub cacheWritePricePerMillion: Option<f64>,
    pub outputPricePerMillion: f64,
    pub pricePerRequest: f64,
    pub currency: PricingCurrency,
}

impl ModelPricing {
    pub fn token(
        inputPricePerMillion: f64,
        cachedInputPricePerMillion: Option<f64>,
        outputPricePerMillion: f64,
        currency: PricingCurrency,
    ) -> Self {
        Self {
            billingMode: BillingMode::TOKEN,
            inputPricePerMillion,
            cachedInputPricePerMillion,
            cacheWritePricePerMillion: None,
            outputPricePerMillion,
            pricePerRequest: 0.0,
            currency,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelCapabilities {
    pub directImage: bool,
    pub directAudio: bool,
    pub directVideo: bool,
    pub toolCall: bool,
}

impl Default for ModelCapabilities {
    fn default() -> Self {
        Self {
            directImage: false,
            directAudio: false,
            directVideo: false,
            toolCall: false,
        }
    }
}

/// Capability values the user set for one model; `None` takes what the model catalog says.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelCapabilityOverrides {
    #[serde(default)]
    pub directImage: Option<bool>,
    #[serde(default)]
    pub directAudio: Option<bool>,
    #[serde(default)]
    pub directVideo: Option<bool>,
    #[serde(default)]
    pub toolCall: Option<bool>,
}

impl ModelCapabilityOverrides {
    /// Returns whether the user set none of the capabilities.
    #[allow(non_snake_case)]
    pub fn isEmpty(&self) -> bool {
        self.directImage.is_none()
            && self.directAudio.is_none()
            && self.directVideo.is_none()
            && self.toolCall.is_none()
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuiltinToolType {
    WebSearch,
    CodeExecution,
    UrlContext,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuiltinToolRequestFormat {
    GeminiGoogleSearch,
    AnthropicWebSearch,
    OpenAiWebSearch,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum BuiltinToolExclusivity {
    CanMixWithExternalTools,
    ExclusiveWithExternalTools,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelBuiltinTool {
    pub toolType: BuiltinToolType,
    pub displayName: String,
    pub enabled: bool,
    pub requestFormat: BuiltinToolRequestFormat,
    pub exclusivity: BuiltinToolExclusivity,
    pub config: serde_json::Value,
}

impl ModelBuiltinTool {
    pub fn disabled(
        toolType: BuiltinToolType,
        displayName: String,
        requestFormat: BuiltinToolRequestFormat,
        exclusivity: BuiltinToolExclusivity,
    ) -> Self {
        Self {
            toolType,
            displayName,
            enabled: false,
            requestFormat,
            exclusivity,
            config: serde_json::Value::Object(serde_json::Map::new()),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[serde(from = "ReadContextSpec", into = "WriteContextSpec")]
#[allow(non_snake_case)]
pub struct ModelContextSpec {
    pub maxContextTokens: i32,
}

impl Default for ModelContextSpec {
    fn default() -> Self {
        Self {
            maxContextTokens: ModelConfigDefaults::DEFAULT_MAX_CONTEXT_TOKENS,
        }
    }
}

impl ModelContextSpec {
    /// Keeps a token budget finite and within the runtime's signed range.
    pub fn normalize_tokens(value: f64) -> i32 {
        let value = if value.is_nan() {
            f64::from(ModelConfigDefaults::DEFAULT_MAX_CONTEXT_TOKENS)
        } else {
            value
        };
        value.round().clamp(1.0, f64::from(i32::MAX)) as i32
    }

    /// Converts the settings page's whole-thousand token value into exact tokens.
    pub fn from_kilo_tokens(value: f64) -> i32 {
        let value = if value.is_nan() {
            f64::from(ModelConfigDefaults::DEFAULT_MAX_CONTEXT_TOKENS) / 1000.0
        } else {
            value.clamp(1.0, f64::from(i32::MAX) / 1000.0)
        };
        Self::normalize_tokens(value * 1000.0)
    }

    /// Returns the whole-thousand token value the settings pages edit.
    pub fn kilo_tokens(&self) -> f64 {
        f64::from(self.maxContextTokens) / 1000.0
    }
}

/// Reads both the current token field and the previous kilo-token field.
#[derive(Deserialize)]
#[allow(non_snake_case)]
struct ReadContextSpec {
    #[serde(default)]
    maxContextTokens: Option<f64>,
    #[serde(default)]
    maxContextLength: Option<f64>,
}

impl From<ReadContextSpec> for ModelContextSpec {
    fn from(read: ReadContextSpec) -> Self {
        let maxContextTokens = read
            .maxContextTokens
            .map(Self::normalize_tokens)
            .or_else(|| read.maxContextLength.map(Self::from_kilo_tokens))
            .unwrap_or(ModelConfigDefaults::DEFAULT_MAX_CONTEXT_TOKENS);
        Self { maxContextTokens }
    }
}

/// Persists only the normalized token field.
#[derive(Serialize)]
#[allow(non_snake_case)]
struct WriteContextSpec {
    maxContextTokens: i32,
}

impl From<ModelContextSpec> for WriteContextSpec {
    fn from(spec: ModelContextSpec) -> Self {
        Self {
            maxContextTokens: ModelContextSpec::normalize_tokens(f64::from(spec.maxContextTokens)),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelSummarySettings {
    pub enableSummary: bool,
    #[serde(deserialize_with = "ModelSummarySettings::deserialize_threshold")]
    pub summaryTokenThreshold: f32,
}

impl Default for ModelSummarySettings {
    fn default() -> Self {
        Self {
            enableSummary: ModelConfigDefaults::DEFAULT_ENABLE_SUMMARY,
            summaryTokenThreshold: ModelConfigDefaults::DEFAULT_SUMMARY_TOKEN_THRESHOLD,
        }
    }
}

impl ModelSummarySettings {
    /// Recovers thresholds written as null while retaining legacy percentage semantics.
    fn deserialize_threshold<'de, D: serde::Deserializer<'de>>(deserializer: D) -> Result<f32, D::Error> {
        let value = Option::<f64>::deserialize(deserializer)?.unwrap_or(f64::from(ModelConfigDefaults::DEFAULT_SUMMARY_TOKEN_THRESHOLD));
        Ok(if value.is_nan() { ModelConfigDefaults::DEFAULT_SUMMARY_TOKEN_THRESHOLD } else { value.clamp(0.0, 100.0) as f32 })
    }

    /// Returns the threshold as a context ratio, accepting legacy percent values.
    #[allow(non_snake_case)]
    pub fn tokenThresholdRatio(&self) -> f64 {
        let threshold = f64::from(self.summaryTokenThreshold);
        if threshold > 1.0 {
            (threshold / 100.0).clamp(0.0, 1.0)
        } else {
            threshold.clamp(0.0, 1.0)
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct LocalModelRuntimeSettings {
    /// Opaque Binding selecting the device that owns the installed model weights.
    #[serde(default)]
    pub inferenceBindingKey: String,
    pub mnnForwardType: i32,
    pub mnnThreadCount: i32,
    pub llamaThreadCount: i32,
    pub llamaContextSize: i32,
    pub llamaBatchSize: i32,
    pub llamaUBatchSize: i32,
    pub llamaGpuLayers: i32,
    pub llamaUseMmap: bool,
    pub llamaFlashAttention: bool,
    pub llamaKvUnified: bool,
    pub llamaOffloadKqv: bool,
}

impl Default for LocalModelRuntimeSettings {
    fn default() -> Self {
        Self {
            inferenceBindingKey: String::new(),
            mnnForwardType: 0,
            mnnThreadCount: 4,
            llamaThreadCount: 4,
            llamaContextSize: 2048,
            llamaBatchSize: 512,
            llamaUBatchSize: 512,
            llamaGpuLayers: 0,
            llamaUseMmap: false,
            llamaFlashAttention: false,
            llamaKvUnified: true,
            llamaOffloadKqv: false,
        }
    }
}

/// Explicit cache breakpoints for Anthropic Messages requests.
#[derive(Clone, Copy, Debug, Default, PartialEq, Eq, Serialize)]
pub enum AnthropicPromptCachePolicy {
    Disabled,
    #[default]
    FiveMinutes,
    OneHour,
}

impl<'de> Deserialize<'de> for AnthropicPromptCachePolicy {
    /// Migrates the former TTL switch at the configuration boundary.
    fn deserialize<D: serde::Deserializer<'de>>(deserializer: D) -> Result<Self, D::Error> {
        #[derive(Deserialize)]
        #[serde(untagged)]
        enum Saved { Policy(String), Legacy(bool) }
        match Saved::deserialize(deserializer)? {
            Saved::Legacy(value) => Ok(Self::from_legacy(value)),
            Saved::Policy(value) => match value.as_str() {
                "Disabled" => Ok(Self::Disabled),
                "FiveMinutes" => Ok(Self::FiveMinutes),
                "OneHour" => Ok(Self::OneHour),
                _ => Err(serde::de::Error::unknown_variant(&value, &["Disabled", "FiveMinutes", "OneHour"])),
            },
        }
    }
}

impl AnthropicPromptCachePolicy {
    /// The legacy switch selected a TTL, not whether caching was enabled.
    pub fn from_legacy(one_hour: bool) -> Self {
        if one_hour {
            Self::OneHour
        } else {
            Self::FiveMinutes
        }
    }
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelRequestSpec {
    pub supportsStructuredTools: bool,
    #[serde(default, alias = "enableClaude1hPromptCache")]
    pub anthropicPromptCachePolicy: AnthropicPromptCachePolicy,
}

impl Default for ModelRequestSpec {
    fn default() -> Self {
        Self {
            supportsStructuredTools: false,
            anthropicPromptCachePolicy: AnthropicPromptCachePolicy::default(),
        }
    }
}

/// Request settings the user set for one model; `None` takes the catalog's value or the default.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelRequestOverrides {
    #[serde(default)]
    pub supportsStructuredTools: Option<bool>,
    #[serde(default, alias = "enableClaude1hPromptCache")]
    pub anthropicPromptCachePolicy: Option<AnthropicPromptCachePolicy>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderOperationResultSpec {
    pub itemsJsonPath: Option<String>,
    pub itemIdJsonPath: Option<String>,
    pub inputPricePerTokenJsonPath: Option<String>,
    pub cachedInputPricePerTokenJsonPath: Option<String>,
    pub outputPricePerTokenJsonPath: Option<String>,
    pub pricePerRequestJsonPath: Option<String>,
    pub currencyJsonPath: Option<String>,
    pub maxContextLengthJsonPath: Option<String>,
    pub directImageJsonPath: Option<String>,
    pub directAudioJsonPath: Option<String>,
    pub directVideoJsonPath: Option<String>,
    pub toolCallJsonPath: Option<String>,
    pub supportsStructuredToolsJsonPath: Option<String>,
    pub amountJsonPath: Option<String>,
    pub amountCurrencyJsonPath: Option<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderOperationSpec {
    pub operationType: String,
    pub handlerId: String,
    pub method: String,
    pub path: String,
    pub requiresApiKey: bool,
    pub result: ProviderOperationResultSpec,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelCatalogEntry {
    pub providerTypeId: String,
    pub modelId: String,
    pub aliases: Vec<String>,
    pub pricing: Option<ModelPricing>,
    pub context: Option<ModelContextSpec>,
    pub capabilities: Option<ModelCapabilities>,
    pub builtinTools: Vec<ModelBuiltinTool>,
    pub request: Option<ModelRequestSpec>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderEndpointOption {
    pub endpoint: String,
    pub label: String,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderAuthMethod {
    pub id: String,
    pub kind: String,
    pub label: String,
    pub labels: HashMap<String, String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderCatalogEntry {
    pub providerTypeId: String,
    pub displayName: String,
    /// One of `subscription`, `plugin`, `vendor`, `relay`, `local`, or `custom`.
    pub category: String,
    /// Display names keyed by `en`, `zh`, and `fr`.
    pub displayNames: HashMap<String, String>,
    pub logoAsset: Option<String>,
    pub logoColored: bool,
    #[serde(default)]
    pub pluginPackageName: Option<String>,
    #[serde(default)]
    pub authMethods: Vec<ProviderAuthMethod>,
    pub defaultEndpoint: String,
    pub endpointOptions: Vec<ProviderEndpointOption>,
    pub operations: Vec<ProviderOperationSpec>,
    pub models: Vec<ModelCatalogEntry>,
    #[serde(default)]
    pub officialPricingSchedule: Option<OfficialPricingSchedule>,
}

/// Vendor-supplied time multipliers and excluded dates, relative to its catalog prices.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct OfficialPricingSchedule {
    pub endpointHost: String,
    pub utcOffsetMinutes: i32,
    pub rateWindows: Vec<ProviderRateWindow>,
    #[serde(default)]
    pub excludedDates: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
pub enum AvailableProviderModelSource {
    Catalog,
    Remote,
    Local,
}

impl AvailableProviderModelSource {
    /// Returns whether this source is a live listing rather than catalog history.
    pub fn isFetched(&self) -> bool {
        !matches!(self, Self::Catalog)
    }
}

/// What a provider's own model list said of one model.
#[derive(Clone, Debug, Default, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelListedSpec {
    pub pricing: Option<ModelPricing>,
    pub context: Option<ModelContextSpec>,
    pub capabilities: Option<ModelCapabilities>,
    pub supportsStructuredTools: Option<bool>,
    /// The model's output limit in tokens, when the list says it.
    #[serde(default)]
    pub maxOutputTokens: Option<i32>,
    /// The reasoning controls the list says the model takes.
    #[serde(default)]
    pub thinking: Option<ModelThinkingSpec>,
    /// The multiple of a plan's credits a request costs; 0 for a model the plan serves free.
    #[serde(default)]
    pub creditRate: Option<f64>,
    /// The name the provider's own list gave the model, when it gave one other than its id
    /// (a ToolPkg provider's `name`, such as "Qwen3.8-Max" for `qmodel_38max`): what the UI
    /// shows in place of the formatted id.
    #[serde(default)]
    pub name: Option<String>,
}

/// One model a provider offers, described as it would be once added.
///
/// `pricing`, `context`, `capabilities` and `request` are `None` where neither the model
/// catalog nor the provider's list says. `catalogModelId` names the catalog model it was
/// recognized as, and `listed` keeps what the provider's list itself said.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct AvailableProviderModel {
    pub modelId: String,
    pub source: AvailableProviderModelSource,
    #[serde(default)]
    pub catalogModelId: Option<String>,
    pub pricing: Option<ModelPricing>,
    pub context: Option<ModelContextSpec>,
    pub capabilities: Option<ModelCapabilities>,
    pub builtinTools: Vec<ModelBuiltinTool>,
    pub request: Option<ModelRequestSpec>,
    #[serde(default)]
    pub listed: Option<ModelListedSpec>,
}

impl AvailableProviderModel {
    /// Returns whether this option came from a live provider listing or local runtime.
    pub fn isFetched(&self) -> bool {
        self.source.isFetched()
    }
}

/// Reports one function model binding adjusted when syncing a provider removes its target model.
#[derive(Clone, Debug, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelBindingAdjustment {
    pub functionType: crate::FunctionType::FunctionType,
    pub previousModelId: String,
    /// New model ID assigned on the same provider, or `None` when the provider has no models left.
    pub newModelId: Option<String>,
}

/// Reports the result of syncing a provider's configured models against its live listing.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderModelSyncResult {
    pub addedCount: i32,
    pub removedCount: i32,
    pub keptCustomCount: i32,
    pub totalCount: i32,
    pub bindingAdjustments: Vec<ModelBindingAdjustment>,
}

/// One configured model.
///
/// The `*Override` fields hold only what the user set. Every field left unset takes what
/// the model catalog says of the model `id` names, then what the provider's list said in
/// `listed`, then the defaults.
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelProfile {
    pub id: String,
    /// Whether the user added this model explicitly by ID rather than syncing from the provider list.
    #[serde(default)]
    pub custom: bool,
    pub pricingOverride: Option<ModelPricing>,
    pub contextOverride: Option<ModelContextSpec>,
    #[serde(default)]
    pub capabilitiesOverride: ModelCapabilityOverrides,
    pub builtinToolsOverride: Option<Vec<ModelBuiltinTool>>,
    #[serde(default)]
    pub requestOverride: ModelRequestOverrides,
    /// What the provider's model list said of the model when it was added.
    #[serde(default)]
    pub listed: Option<ModelListedSpec>,
    /// The thinking controls the user described the model with, replacing the catalog's.
    #[serde(default)]
    pub thinkingOverride: Option<ModelThinkingSpec>,
    /// The thinking level the user set on this model; `None` carries over the level last set
    /// on any model.
    #[serde(default)]
    pub thinkingLevel: Option<ThinkingLevel>,
    pub parameters: Vec<ModelParameter<serde_json::Value>>,
    pub summary: ModelSummarySettings,
    pub localRuntime: LocalModelRuntimeSettings,
}

impl ModelProfile {
    pub fn new(id: String) -> Self {
        Self {
            id,
            custom: false,
            pricingOverride: None,
            contextOverride: None,
            capabilitiesOverride: ModelCapabilityOverrides::default(),
            builtinToolsOverride: None,
            requestOverride: ModelRequestOverrides::default(),
            listed: None,
            thinkingOverride: None,
            thinkingLevel: None,
            parameters: Vec::new(),
            summary: ModelSummarySettings::default(),
            localRuntime: LocalModelRuntimeSettings::default(),
        }
    }

    /// Returns whether the user set any pricing, context, capability, tool-format or
    /// thinking-control value.
    #[allow(non_snake_case)]
    pub fn hasSpecOverrides(&self) -> bool {
        self.pricingOverride.is_some()
            || self.contextOverride.is_some()
            || !self.capabilitiesOverride.isEmpty()
            || self.requestOverride.supportsStructuredTools.is_some()
            || self.requestOverride.anthropicPromptCachePolicy.is_some()
            || self.thinkingOverride.is_some()
    }
}

/// Freshness of the model catalog downloaded on this device.
#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelCatalogStatus {
    /// When the catalog in use was downloaded, in Unix milliseconds; `None` before the first download.
    pub updatedAt: Option<i64>,
    /// Why the last download failed, when it did.
    pub lastError: Option<String>,
}

/// Time-of-day multiplier rule (e.g., peak 2x or off-peak discount).
#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderRateWindow {
    /// Weekdays 0 (Sunday) through 6 (Saturday); empty applies every day.
    #[serde(default)]
    pub days: Vec<i32>,
    pub start: String,
    pub end: String,
    pub rate: f64,
    /// Optional model IDs this window limits to; empty applies to all models.
    #[serde(default)]
    pub models: Vec<String>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderHttpOptions {
    pub gzipRequestBody: bool,
    pub connectTimeoutSeconds: u32,
    pub readTimeoutSeconds: u32,
    /// Overrides the provider default for waiting on the first model output.
    #[serde(default)]
    pub firstOutputTimeoutSeconds: Option<u32>,
    /// Omit unset overrides to preserve existing connection-test fingerprints.
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub streamIdleTimeoutSeconds: Option<u32>,
}

impl Default for ProviderHttpOptions {
    /// Retains the original provider transport settings for existing profiles.
    fn default() -> Self {
        Self {
            gzipRequestBody: false,
            connectTimeoutSeconds: 60,
            readTimeoutSeconds: 1000,
            firstOutputTimeoutSeconds: None,
            streamIdleTimeoutSeconds: None,
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderProfile {
    pub id: String,
    pub name: String,
    pub providerTypeId: String,
    pub providerType: ApiProviderType,
    /// The exact authentication method registered by a ToolPkg provider.
    #[serde(default)]
    pub authMethodId: Option<String>,
    pub endpoint: String,
    pub apiKey: String,
    pub useMultipleApiKeys: bool,
    pub apiKeyPool: Vec<ApiKeyInfo>,
    pub currentKeyIndex: i32,
    pub keyRotationMode: String,
    pub customHeaders: String,
    #[serde(default)]
    pub httpOptions: ProviderHttpOptions,
    pub requestLimitPerMinute: i32,
    pub maxConcurrentRequests: i32,
    /// Default for models without an explicit cache policy.
    #[serde(default)]
    pub anthropicPromptCachePolicy: AnthropicPromptCachePolicy,
    pub models: Vec<ModelProfile>,
    #[serde(default)]
    pub priceRate: Option<f64>,
    #[serde(default)]
    pub rateWindows: Vec<ProviderRateWindow>,
}

impl ProviderProfile {
    /// Creates a provider profile with no models.
    pub fn new(id: String, name: String, providerType: ApiProviderType, endpoint: String) -> Self {
        Self {
            id,
            name,
            providerTypeId: providerType.name().to_string(),
            providerType,
            authMethodId: None,
            endpoint,
            apiKey: String::new(),
            useMultipleApiKeys: false,
            apiKeyPool: Vec::new(),
            currentKeyIndex: 0,
            keyRotationMode: "STICKY_FAILOVER".to_string(),
            customHeaders: "{}".to_string(),
            httpOptions: ProviderHttpOptions::default(),
            requestLimitPerMinute: 0,
            maxConcurrentRequests: 0,
            anthropicPromptCachePolicy: AnthropicPromptCachePolicy::default(),
            models: Vec::new(),
            priceRate: None,
            rateWindows: Vec::new(),
        }
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ResolvedModelConfig {
    pub providerId: String,
    pub providerName: String,
    pub modelId: String,
    pub apiKey: String,
    pub apiEndpoint: String,
    pub apiProviderType: ApiProviderType,
    pub apiProviderTypeId: String,
    pub useMultipleApiKeys: bool,
    pub apiKeyPool: Vec<ApiKeyInfo>,
    pub currentKeyIndex: i32,
    pub keyRotationMode: String,
    pub customHeaders: String,
    #[serde(default)]
    pub httpOptions: ProviderHttpOptions,
    pub requestLimitPerMinute: i32,
    pub maxConcurrentRequests: i32,
    pub pricing: Option<ModelPricing>,
    pub context: ModelContextSpec,
    pub capabilities: ModelCapabilities,
    pub builtinTools: Vec<ModelBuiltinTool>,
    pub request: ModelRequestSpec,
    pub parameters: Vec<ModelParameter<serde_json::Value>>,
    /// The thinking controls the model accepts.
    pub thinking: ModelThinkingSpec,
    /// The thinking level requests ask for; `None` when requests cannot change how the
    /// model thinks.
    pub thinkingLevel: Option<ThinkingLevel>,
    pub summary: ModelSummarySettings,
    pub localRuntime: LocalModelRuntimeSettings,
    #[serde(default)]
    pub priceRate: Option<f64>,
    #[serde(default)]
    pub rateWindows: Vec<ProviderRateWindow>,
    #[serde(default)]
    pub pricingFromOverride: bool,
}

impl ResolvedModelConfig {
    pub fn providerModelLabel(&self) -> String {
        format!("{}:{}", self.apiProviderTypeId, self.modelId)
    }
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ProviderModelSummary {
    pub providerId: String,
    pub providerName: String,
    pub providerTypeId: String,
    pub endpoint: String,
    pub modelId: String,
    pub capabilities: ModelCapabilities,
    pub context: ModelContextSpec,
    pub pricing: Option<ModelPricing>,
    /// The thinking controls the model accepts.
    pub thinking: ModelThinkingSpec,
    /// The name the provider's own list gave the model (`listed.name`), when it gave one:
    /// what the UI shows in place of the formatted `modelId`.
    #[serde(default)]
    pub listedName: Option<String>,
    #[serde(default)]
    pub inheritedPricing: Option<ModelPricing>,
    #[serde(default)]
    pub hasPricingOverride: bool,
    #[serde(default)]
    pub providerPriceRate: Option<f64>,
}

#[derive(Clone, Debug, PartialEq, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ModelConnectionTestItem {
    pub r#type: String,
    pub success: bool,
    pub error: Option<String>,
}

pub fn default_deepseek_provider() -> ProviderProfile {
    let mut provider = ProviderProfile::new(
        ModelConfigDefaults::DEFAULT_PROVIDER_ID.to_string(),
        "DeepSeek".to_string(),
        ApiProviderType::DEEPSEEK,
        ModelConfigDefaults::DEFAULT_DEEPSEEK_ENDPOINT.to_string(),
    );
    provider.models.push(default_deepseek_model());
    provider
}

/// Builds the default DeepSeek model profile with optional Responses search.
///
/// Tool calling is set up front so the first chat can call tools before the model
/// catalog has been downloaded; the rest follows the catalog.
pub fn default_deepseek_model() -> ModelProfile {
    let mut model = ModelProfile::new(ModelConfigDefaults::DEFAULT_MODEL_ID.to_string());
    model.capabilitiesOverride.toolCall = Some(true);
    model.requestOverride.supportsStructuredTools = Some(true);
    model.builtinToolsOverride = Some(vec![ModelBuiltinTool::disabled(
        BuiltinToolType::WebSearch,
        "内置联网搜索".to_string(),
        BuiltinToolRequestFormat::OpenAiWebSearch,
        BuiltinToolExclusivity::CanMixWithExternalTools,
    )]);
    model
}

#[cfg(test)]
mod tests {
    #[test]
    fn provider_stream_idle_timeout_is_optional_and_persisted() {
        use super::ProviderProfile;
        let mut old = serde_json::to_value(super::default_deepseek_provider()).unwrap();
        old["httpOptions"] = serde_json::json!({
            "gzipRequestBody": true, "connectTimeoutSeconds": 7, "readTimeoutSeconds": 900,
            "firstOutputTimeoutSeconds": 240
        });
        let options = old["httpOptions"].clone();
        let mut profile: ProviderProfile = serde_json::from_value(old).unwrap();
        assert_eq!(profile.httpOptions.firstOutputTimeoutSeconds, Some(240));
        assert_eq!(profile.httpOptions.streamIdleTimeoutSeconds, None);
        assert_eq!(serde_json::to_value(&profile.httpOptions).unwrap(), options);
        profile.httpOptions.streamIdleTimeoutSeconds = Some(600);
        let saved = serde_json::to_value(&profile).unwrap();
        assert_eq!(saved["httpOptions"]["firstOutputTimeoutSeconds"], 240);
        assert_eq!(saved["httpOptions"]["streamIdleTimeoutSeconds"], 600);
        let restored: ProviderProfile = serde_json::from_value(saved).unwrap();
        assert_eq!(restored.httpOptions, profile.httpOptions);
    }

    #[test]
    fn anthropic_cache_defaults_and_legacy_ttls() {
        use super::{AnthropicPromptCachePolicy::*, ModelRequestSpec, ProviderProfile};
        let mut old = serde_json::to_value(super::default_deepseek_provider()).unwrap();
        old.as_object_mut()
            .unwrap()
            .remove("anthropicPromptCachePolicy");
        let mut profile: ProviderProfile = serde_json::from_value(old).unwrap();
        assert_eq!(profile.anthropicPromptCachePolicy, FiveMinutes);
        for policy in [Disabled, FiveMinutes, OneHour] {
            profile.anthropicPromptCachePolicy = policy;
            let json = serde_json::to_value(&profile).unwrap();
            let saved: ProviderProfile = serde_json::from_value(json).unwrap();
            assert_eq!(saved.anthropicPromptCachePolicy, policy);
        }
        for (legacy, policy) in [(false, FiveMinutes), (true, OneHour)] {
            let mut request: ModelRequestSpec = serde_json::from_value(serde_json::json!({
                "supportsStructuredTools": true, "enableClaude1hPromptCache": legacy
            }))
            .unwrap();
            assert_eq!(request.anthropicPromptCachePolicy, policy);
            request.anthropicPromptCachePolicy = Disabled;
            assert_eq!(request.anthropicPromptCachePolicy, Disabled);
        }
    }

    use super::*;

    #[test]
    fn context_budget_uses_exact_tokens() {
        assert_eq!(serde_json::from_str::<ModelContextSpec>(r#"{"maxContextTokens":null}"#).unwrap().maxContextTokens, ModelConfigDefaults::DEFAULT_MAX_CONTEXT_TOKENS);
        assert_eq!(serde_json::from_str::<ModelContextSpec>(r#"{"maxContextTokens":1e300}"#).unwrap().maxContextTokens, i32::MAX);
        assert_eq!(serde_json::from_str::<ModelContextSpec>(r#"{"maxContextTokens":-5}"#).unwrap().maxContextTokens, 1);
        assert_eq!(serde_json::from_str::<ModelContextSpec>(r#"{"maxContextTokens":128000}"#).unwrap().maxContextTokens, 128_000);
        assert_eq!(ModelContextSpec::from_kilo_tokens(0.0), 1_000);
        assert_eq!(ModelContextSpec::from_kilo_tokens(1048.576), 1_048_576);
        let kilo = ModelContextSpec {
            maxContextTokens: 1_048_576,
        }
        .kilo_tokens();
        assert!((kilo - 1048.576).abs() < 1e-9);
        assert_eq!(
            serde_json::from_str::<ModelContextSpec>(r#"{"maxContextLength":1048.576}"#)
                .unwrap()
                .maxContextTokens,
            1_048_576
        );
        let serialized =
            serde_json::to_value(ModelContextSpec { maxContextTokens: 1_048_576 }).unwrap();
        assert_eq!(serialized["maxContextTokens"], serde_json::json!(1_048_576));
        assert!(serialized.get("maxContextLength").is_none());
    }

    #[test]
    fn summary_threshold_accepts_ratio_and_legacy_percent() {
        let ratio = ModelSummarySettings {
            summaryTokenThreshold: 0.7,
            ..ModelSummarySettings::default()
        };
        assert!((ratio.tokenThresholdRatio() - 0.7).abs() < 1e-6);

        let percent = ModelSummarySettings {
            summaryTokenThreshold: 70.0,
            ..ModelSummarySettings::default()
        };
        assert!((percent.tokenThresholdRatio() - 0.7).abs() < 1e-6);
    }
}
