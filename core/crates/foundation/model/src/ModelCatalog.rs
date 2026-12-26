#[path = "../collects/ModelCatalog.rs"]
mod ModelCatalogRows;

use once_cell::race::OnceBox;
use std::collections::HashMap;

use crate::BillingMode::BillingMode;
use crate::ModelConfigData::{
    BuiltinToolExclusivity, BuiltinToolRequestFormat, BuiltinToolType, ModelBuiltinTool,
    ModelCapabilities, ModelCatalogEntry, ModelContextSpec, ModelPricing, ModelRequestSpec,
    OfficialPricingSchedule, PricingCurrency, ProviderCatalogEntry, ProviderEndpointOption,
    ProviderOperationResultSpec, ProviderOperationSpec,
};

/// Built-in providers: display metadata, endpoints, operations, and fixed model lists.
/// Other models are described by the models.dev catalog (`ModelsDevCatalog`).
pub struct ModelCatalog;

/// Publishes the first completed parse of the fixed model rows.
static FIXED_MODELS: OnceBox<Vec<ModelCatalogEntry>> = OnceBox::new();

// Columns: ID | legacy name | category | en | zh | fr | ru | logo filename | colored | default endpoint | endpoint options | operations
const MODEL_CATALOG_PROVIDER_ROWS: &str = r#"
OPENAI|OpenAI|vendor|OpenAI|OpenAI|OpenAI|OpenAI|OPENAI.svg|false|https://api.openai.com/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
XAI|xAI|vendor|xAI|xAI|xAI|xAI|XAI.svg|false|https://api.x.ai/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
OPENAI_RESPONSES|OpenAI Responses|vendor|OpenAI Responses|OpenAI Responses|OpenAI Responses|OpenAI Responses|OPENAI_RESPONSES.svg|false|https://api.openai.com/v1/responses||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
OPENAI_CODEX|OpenAI Codex|subscription|OpenAI Codex|OpenAI Codex|OpenAI Codex|OpenAI Codex|OPENAI_CODEX.svg|false|https://chatgpt.com/backend-api/codex/responses||list_models:GET:/backend-api/codex/models:$.models:$.slug::::::$.context_window:$.input_modalities~image:false:false::true:true:true
OPENAI_GENERIC|OpenAI Generic|custom|OpenAI compatible|OpenAI 兼容|Compatible OpenAI|Совместимый с OpenAI|OPENAI_GENERIC.svg|false|||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
OPENAI_RESPONSES_GENERIC|OpenAI Responses Generic|custom|OpenAI Responses|OpenAI Responses|OpenAI Responses|OpenAI Responses|OPENAI_RESPONSES_GENERIC.svg|false|||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
ANTHROPIC|Anthropic|vendor|Anthropic|Anthropic|Anthropic|Anthropic|ANTHROPIC.svg|false|https://api.anthropic.com/v1/messages||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
ANTHROPIC_GENERIC|Anthropic Generic|custom|Anthropic compatible|Anthropic 兼容|Compatible Anthropic|Совместимый с Anthropic|ANTHROPIC_GENERIC.svg|false|||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
GOOGLE|Google Gemini|vendor|Google Gemini|Google Gemini|Google Gemini|Google Gemini|GOOGLE.svg|false|https://generativelanguage.googleapis.com/v1beta/models||list_models:GET:/v1beta/models:$.models:$.name:::::::::::::true
GEMINI_GENERIC|Gemini Generic|custom|Gemini compatible|Gemini 兼容|Compatible Gemini|Совместимый с Gemini|GEMINI_GENERIC.svg|false|||list_models:GET:/v1beta/models:$.models:$.name:::::::::::::true
BAIDU|Baidu Qianfan|vendor|Baidu Qianfan|百度千帆|Baidu Qianfan|Baidu Qianfan|BAIDU.svg|false|https://qianfan.baidubce.com/v2/chat/completions|https://qianfan.baidubce.com/v2/chat/completions~Pay as you go;https://qianfan.baidubce.com/v2/tokenplan/personal/chat/completions~Token Plan Personal;https://qianfan.baidubce.com/v2/tokenplan/team/chat/completions~Token Plan Enterprise|list_models:GET:/v2/models:$.data:$.id:::::::::::::true
ALIYUN|Qwen|vendor|Qwen|通义千问|Qwen|Qwen|ALIYUN.svg|false|https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions|https://dashscope.aliyuncs.com/compatible-mode/v1/chat/completions~China (dashscope.aliyuncs.com);https://dashscope-intl.aliyuncs.com/compatible-mode/v1/chat/completions~International (dashscope-intl.aliyuncs.com)|list_models:GET:/compatible-mode/v1/models:$.data:$.id:::::::::::::true
XUNFEI|Xunfei|vendor|Xunfei|讯飞|Xunfei|Xunfei|XUNFEI.svg|false|https://spark-api-open.xf-yun.com/v2/chat/completions||
ZHIPU|Zhipu GLM|vendor|Zhipu GLM|智谱 GLM|Zhipu GLM|Zhipu GLM|ZHIPU.svg|false|https://open.bigmodel.cn/api/paas/v4/chat/completions|https://open.bigmodel.cn/api/paas/v4/chat/completions~China · Pay as you go (bigmodel.cn);https://open.bigmodel.cn/api/coding/paas/v4/chat/completions~China · Coding Plan (bigmodel.cn);https://api.z.ai/api/paas/v4/chat/completions~International · Pay as you go (z.ai);https://api.z.ai/api/coding/paas/v4/chat/completions~International · Coding Plan (z.ai)|list_models:GET:/api/paas/v4/models:$.data:$.id:::::::::::::true
MOONSHOT|Kimi|vendor|Kimi|Kimi|Kimi|Kimi|MOONSHOT.svg|false|https://api.moonshot.cn/v1/chat/completions|https://api.moonshot.cn/v1/chat/completions~China (moonshot.cn);https://api.moonshot.ai/v1/chat/completions~International (moonshot.ai);https://api.kimi.com/coding/v1/chat/completions~Kimi Code · China (kimi.com);https://api.kimi.ai/coding/v1/chat/completions~Kimi Code · International (kimi.ai)|list_models:GET:/v1/models:$.data:$.id:::::::::::::true
MIMO|Xiaomi MiMo|vendor|Xiaomi MiMo|MiMo|Xiaomi MiMo|Xiaomi MiMo|MIMO.svg|false|https://api.xiaomimimo.com/v1/chat/completions|https://api.xiaomimimo.com/v1/chat/completions~Pay as you go (xiaomimimo.com);https://token-plan-cn.xiaomimimo.com/v1/chat/completions~Token Plan · China;https://token-plan-sgp.xiaomimimo.com/v1/chat/completions~Token Plan · Singapore;https://token-plan-ams.xiaomimimo.com/v1/chat/completions~Token Plan · Europe|list_models:GET:/v1/models:$.data:$.id:::::::::::::true
DEEPSEEK|DeepSeek|vendor|DeepSeek|DeepSeek|DeepSeek|DeepSeek|DEEPSEEK.svg|false|https://api.deepseek.com/v1/chat/completions|https://api.deepseek.com/v1/chat/completions~Chat Completions;https://api.deepseek.com/v1/responses~Responses|list_models:GET:/v1/models:$.data:$.id:::::::::::::true,balance:GET:/user/balance:$.balance_infos[0].total_balance:$.balance_infos[0].currency:true
MISTRAL|Mistral|vendor|Mistral|Mistral|Mistral|Mistral|MISTRAL.svg|false|https://api.mistral.ai/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
SILICONFLOW|SiliconFlow|relay|SiliconFlow|硅基流动|SiliconFlow|SiliconFlow|SILICONFLOW.svg|false|https://api.siliconflow.cn/v1/chat/completions|https://api.siliconflow.cn/v1/chat/completions~China (siliconflow.cn);https://api.siliconflow.com/v1/chat/completions~International (siliconflow.com)|list_models:GET:/v1/models:$.data:$.id:::::::::::::true,balance:GET:/v1/user/info:$.data.balance::true
OPENROUTER|OpenRouter|relay|OpenRouter|OpenRouter|OpenRouter|OpenRouter|OPENROUTER.svg|false|https://openrouter.ai/api/v1/chat/completions||list_models:GET:/api/v1/models:$.data:$.id:$.pricing.prompt:$.pricing.input_cache_read:$.pricing.completion::USD:$.context_length:$.architecture.input_modalities~image:$.architecture.input_modalities~audio:$.architecture.input_modalities~video::$.supported_parameters~tools:$.supported_parameters~tools:true,balance:GET:/api/v1/credits:$.data.total_credits::true
OPENCODE|OpenCode|relay|OpenCode|OpenCode|OpenCode|OpenCode|OPENCODE.svg|false|https://opencode.ai/zen|https://opencode.ai/zen~Zen;https://opencode.ai/zen/go~Go|list_models:GET:/v1/models:$.data:$.id:::::::::::::false
NOUS_PORTAL|Nous Portal|relay|Nous Portal|Nous Portal|Nous Portal|Nous Portal|NOUS_PORTAL.svg|false|https://inference-api.nousresearch.com/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
INFINIAI|InfiniAI|relay|InfiniAI|无问芯穹|InfiniAI|InfiniAI|INFINIAI.png|true|https://cloud.infini-ai.com/maas/v1/chat/completions||list_models:GET:/maas/v1/models:$.data:$.id:::::::::::::true
DOUBAO|Volcengine Ark|vendor|Volcengine Ark|火山方舟|Volcengine Ark|Volcengine Ark|DOUBAO.svg|false|https://ark.cn-beijing.volces.com/api/v3/chat/completions|https://ark.cn-beijing.volces.com/api/v3/chat/completions~Pay as you go;https://ark.cn-beijing.volces.com/api/coding/v3/chat/completions~Coding Plan;https://ark.cn-beijing.volces.com/api/plan/v3/chat/completions~Agent Plan|list_models:GET:/api/v3/models:$.data:$.id:::::::::::::true
NVIDIA|NVIDIA|relay|NVIDIA|NVIDIA|NVIDIA|NVIDIA|NVIDIA.svg|false|https://integrate.api.nvidia.com/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
LMSTUDIO|LM Studio|local|LM Studio|LM Studio|LM Studio|LM Studio|LMSTUDIO.svg|false|http://localhost:1234/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::false
OLLAMA|Ollama|local|Ollama|Ollama|Ollama|Ollama|OLLAMA.svg|false|http://localhost:11434/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::false
OPENAI_LOCAL|OpenAI Local|local|OpenAI Local|OpenAI 本地|OpenAI Local|Локальный OpenAI|OPENAI_LOCAL.svg|false|http://localhost:8000/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::false
LOCAL_MODEL|Local Models|local|Local model|本地模型|Modèle local|Локальная модель||false|||
LOCAL_GATEWAY|Local Gateway|local|Local gateway|本地网关|Passerelle locale|Локальный шлюз|LOCAL_GATEWAY.svg|false|http://localhost:8000/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::false
PPINFRA|PPInfra|relay|PPInfra|PPInfra|PPInfra|PPInfra|PPINFRA.svg|false|https://api.ppinfra.com/openai/v1/chat/completions||list_models:GET:/openai/v1/models:$.data:$.id:::::::::::::true
NOVITA|Novita AI|relay|Novita AI|Novita AI|Novita AI|Novita AI|NOVITA.svg|false|https://api.novita.ai/openai/v1/chat/completions|https://api.novita.ai/openai/v1/chat/completions~OpenAI-compatible;https://api.novita.ai/anthropic/v1/messages~Anthropic-compatible|list_models:GET:/openai/v1/models:$.data:$.id:::::::::::::true
MINIMAX|MiniMax|vendor|MiniMax|MiniMax|MiniMax|MiniMax|MINIMAX.svg|false|https://api.minimaxi.com/v1/chat/completions|https://api.minimaxi.com/v1/chat/completions~China (minimaxi.com);https://api.minimax.io/v1/chat/completions~International (minimax.io)|list_models:GET:/v1/models:$.data:$.id:::::::::::::true
STEPFUN|StepFun|vendor|StepFun|阶跃星辰|StepFun|StepFun|STEPFUN.svg|false|https://api.stepfun.com/step_plan/v1/chat/completions|https://api.stepfun.com/step_plan/v1/chat/completions~Step Plan · China (stepfun.com);https://api.stepfun.com/v1/chat/completions~Pay as you go · China (stepfun.com);https://api.stepfun.ai/step_plan/v1/chat/completions~Step Plan · International (stepfun.ai);https://api.stepfun.ai/v1/chat/completions~Pay as you go · International (stepfun.ai)|list_models:GET:/step_plan/v1/models:$.data:$.id:::::::::::::true
LONGCAT|LongCat|vendor|LongCat|LongCat|LongCat|LongCat|LONGCAT.svg|false|https://api.longcat.chat/openai/v1/chat/completions||list_models:GET:/openai/v1/models:$.data:$.id:::::::::::::true
TENCENT_CLOUD|Tencent Cloud|vendor|Tencent Cloud|腾讯云|Tencent Cloud|Tencent Cloud|TENCENT_CLOUD.svg|false|https://tokenhub.tencentmaas.com/v1/chat/completions|https://tokenhub.tencentmaas.com/v1/chat/completions~Pay as you go · China;https://tokenhub-intl.tencentmaas.com/v1/chat/completions~Pay as you go · Global;https://tokenhub.tencentmaas.com/plan/v3/chat/completions~Plan · China;https://tokenhub-intl.tencentmaas.com/plan/v3/chat/completions~Enterprise plan · Global|list_models:GET:/v1/models:$.data:$.id:::::::::::::true
HUAWEICLOUD|Huawei Cloud|vendor|Huawei Cloud|华为云|Huawei Cloud|Huawei Cloud|HUAWEICLOUD.svg|false|https://api.modelarts-maas.com/openai/v1/chat/completions|https://api.modelarts-maas.com/openai/v1/chat/completions~Pay as you go;https://api.modelarts-maas.com/plan/v2/chat/completions~Token Plan|list_models:GET:/openai/v1/models:$.data:$.id:::::::::::::true
QWEN_TOKEN_PLAN|Qwen Token Plan|vendor|Qwen Token Plan|通义千问 Token Plan|Qwen Token Plan|Qwen Token Plan|ALIYUN.svg|false|https://token-plan.maas.qianwenaiapi.com/compatible-mode/v1/chat/completions||list_models:GET:/compatible-mode/v1/models:$.data:$.id:::::::::::::true
BAILIAN_TOKEN_PLAN|Bailian Token Plan|vendor|Bailian Token Plan|百炼 Token Plan|Bailian Token Plan|Bailian Token Plan|ALIYUN.svg|false|https://token-plan.cn-beijing.maas.aliyuncs.com/compatible-mode/v1/chat/completions||list_models:GET:/compatible-mode/v1/models:$.data:$.id:::::::::::::true
ALIBABA_TOKEN_PLAN|Alibaba Cloud Token Plan|vendor|Alibaba Cloud Token Plan|阿里云 Token Plan|Alibaba Cloud Token Plan|Alibaba Cloud Token Plan|ALIBABACLOUD.svg|false|https://token-plan.ap-southeast-1.maas.aliyuncs.com/compatible-mode/v1/chat/completions||list_models:GET:/compatible-mode/v1/models:$.data:$.id:::::::::::::true
QWEN_CLOUD|Qwen Cloud|vendor|Qwen Cloud|Qwen Cloud|Qwen Cloud|Qwen Cloud|ALIYUN.svg|false|https://ap-southeast-1.maas.qwencloudapi.com/compatible-mode/v1/chat/completions|https://ap-southeast-1.maas.qwencloudapi.com/compatible-mode/v1/chat/completions~Singapore (ap-southeast-1);https://us-east-1.maas.qwencloudapi.com/compatible-mode/v1/chat/completions~US East (us-east-1);https://eu-central-1.maas.qwencloudapi.com/compatible-mode/v1/chat/completions~Europe (eu-central-1);https://ap-northeast-1.maas.qwencloudapi.com/compatible-mode/v1/chat/completions~Japan (ap-northeast-1);https://cn-hongkong.maas.qwencloudapi.com/compatible-mode/v1/chat/completions~Hong Kong (cn-hongkong);https://cn-beijing.maas.qwencloudapi.com/compatible-mode/v1/chat/completions~China (cn-beijing)|list_models:GET:/compatible-mode/v1/models:$.data:$.id:::::::::::::true
GROQ|Groq|vendor|Groq|Groq|Groq|Groq|GROQ.svg|false|https://api.groq.com/openai/v1/chat/completions||list_models:GET:/openai/v1/models:$.data:$.id:::::::::::::true
OLLAMA_CLOUD|Ollama Cloud|vendor|Ollama Cloud|Ollama Cloud|Ollama Cloud|Ollama Cloud|OLLAMA_CLOUD.svg|false|https://ollama.com/v1/chat/completions||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
OTHER|Other|custom|Other|其他|Autre|Другой||false|||list_models:GET:/v1/models:$.data:$.id:::::::::::::true
"#;

impl ModelCatalog {
    /// Reads a vendor's declared pricing schedule from the bundled catalog.
    pub fn pricingSchedule(providerTypeId: &str) -> Option<&'static OfficialPricingSchedule> {
        static SCHEDULES: OnceBox<HashMap<String, OfficialPricingSchedule>> = OnceBox::new();
        let schedules = SCHEDULES.get_or_init(|| {
            let schedules: HashMap<String, OfficialPricingSchedule> =
                serde_json::from_str(ModelCatalogRows::MODEL_CATALOG_PRICING_SCHEDULES)
                    .expect("built-in pricing schedules must parse");
            for schedule in schedules.values() {
                crate::ProviderQuota::validate_rate_windows(&schedule.rateWindows)
                    .expect("built-in pricing windows must be valid");
                assert!(chrono::FixedOffset::east_opt(schedule.utcOffsetMinutes * 60).is_some());
                for date in &schedule.excludedDates {
                    chrono::NaiveDate::parse_from_str(date, "%Y-%m-%d")
                        .expect("built-in excluded dates must be valid");
                }
            }
            Box::new(schedules)
        });
        schedules.get(providerTypeId)
    }

    pub fn provider(providerTypeId: &str) -> Result<ProviderCatalogEntry, String> {
        providerCatalog()?
            .iter()
            .find(|provider| provider.providerTypeId.eq_ignore_ascii_case(providerTypeId))
            .cloned()
            .ok_or_else(|| format!("catalog provider not found: {providerTypeId}"))
    }

    /// Returns supplemental built-in model metadata for the provider.
    #[allow(non_snake_case)]
    pub fn fixedModels(providerTypeId: &str) -> Vec<ModelCatalogEntry> {
        fixedModelRows()
            .iter()
            .filter(|model| model.providerTypeId.eq_ignore_ascii_case(providerTypeId))
            .cloned()
            .collect()
    }

    pub fn providers() -> Result<Vec<ProviderCatalogEntry>, String> {
        providerCatalog().cloned()
    }
}

/// Publishes the first completed parse of the built-in providers.
fn providerCatalog() -> Result<&'static Vec<ProviderCatalogEntry>, String> {
    static PROVIDERS: OnceBox<Result<Vec<ProviderCatalogEntry>, String>> = OnceBox::new();
    PROVIDERS
        .get_or_init(|| {
            Box::new(dataLines(MODEL_CATALOG_PROVIDER_ROWS).map(parseProviderRow).collect())
        })
        .as_ref()
        .map_err(Clone::clone)
}

fn parseProviderRow(line: &str) -> Result<ProviderCatalogEntry, String> {
    let columns: Vec<_> = line.split('|').map(str::trim).collect();
    let &[id, name, category, en, zh, fr, ru, logo, colored, endpoint, options, operations] =
        columns.as_slice()
    else {
        return Err(format!("invalid provider catalog row: {line}"));
    };
    if !matches!(category, "subscription" | "vendor" | "relay" | "local" | "custom") {
        return Err(format!("invalid provider category `{category}` for {id}"));
    }
    let localizedNames = [("en", en), ("zh", zh), ("fr", fr), ("ru", ru)];
    if let Some((locale, _)) = localizedNames.iter().find(|(_, name)| name.is_empty()) {
        return Err(format!("missing {locale} provider display name for {id}"));
    }
    Ok(ProviderCatalogEntry {
        providerTypeId: id.to_string(),
        displayName: name.to_string(),
        category: category.to_string(),
        displayNames: localizedNames
            .into_iter()
            .map(|(locale, name)| (locale.to_string(), name.to_string()))
            .collect(),
        logoAsset: (!logo.is_empty()).then(|| format!("assets/model_logos/{logo}")),
        logoColored: parseBool(colored, "logo colored", line)?,
        pluginPackageName: None,
        authMethods: Vec::new(),
        defaultEndpoint: endpoint.to_string(),
        endpointOptions: parseEndpointOptions(options)?,
        operations: parseOperations(operations)?,
        models: ModelCatalog::fixedModels(id),
        officialPricingSchedule: ModelCatalog::pricingSchedule(id).cloned(),
    })
}

/// Returns the parsed fixed model rows; the rows are built in, so a malformed one is a build defect.
#[allow(non_snake_case)]
fn fixedModelRows() -> &'static [ModelCatalogEntry] {
    FIXED_MODELS.get_or_init(|| {
        Box::new(
            parseModelRows(ModelCatalogRows::MODEL_CATALOG_MODEL_ROWS)
                .expect("built-in fixed model rows must parse"),
        )
    })
}

fn dataLines(rows: &str) -> impl Iterator<Item = &str> {
    rows.lines().map(str::trim).filter(|line| !line.is_empty())
}

/// Parses selectable endpoint entries from a provider catalog row.
#[allow(non_snake_case)]
fn parseEndpointOptions(value: &str) -> Result<Vec<ProviderEndpointOption>, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    trimmed.split(';').map(parseEndpointOption).collect()
}

/// Parses one selectable endpoint entry from endpoint and label text.
#[allow(non_snake_case)]
fn parseEndpointOption(value: &str) -> Result<ProviderEndpointOption, String> {
    let Some((endpoint, label)) = value.split_once('~') else {
        return Err(format!("invalid provider endpoint option: {value}"));
    };
    let endpoint = endpoint.trim();
    let label = label.trim();
    if endpoint.is_empty() || label.is_empty() {
        return Err(format!("invalid provider endpoint option: {value}"));
    }
    Ok(ProviderEndpointOption {
        endpoint: endpoint.to_string(),
        label: label.to_string(),
    })
}

#[allow(non_snake_case)]
fn parseModelRows(rows: &str) -> Result<Vec<ModelCatalogEntry>, String> {
    dataLines(rows).map(parseModelRow).collect()
}

#[allow(non_snake_case)]
fn parseModelRow(line: &str) -> Result<ModelCatalogEntry, String> {
    let parts: Vec<&str> = line.split('|').collect();
    if parts.len() != 15 {
        return Err(format!("invalid model catalog row: {line}"));
    }
    let billingMode = BillingMode::fromString(parts[2])?;
    let inputPricePerMillion = parseF64(parts[3], "input price", line)?;
    let cachedInputPricePerMillion = parseOptionalF64(parts[4], "cached input price", line)?;
    let outputPricePerMillion = parseF64(parts[5], "output price", line)?;
    let pricePerRequest = parseF64(parts[6], "request price", line)?;
    let currency = parseCurrency(parts[7])?;
    Ok(ModelCatalogEntry {
        providerTypeId: parts[0].trim().to_string(),
        modelId: parts[1].trim().to_string(),
        aliases: Vec::new(),
        pricing: Some(ModelPricing {
            billingMode,
            inputPricePerMillion,
            cachedInputPricePerMillion,
            cacheWritePricePerMillion: None,
            outputPricePerMillion,
            pricePerRequest,
            currency,
        }),
        context: Some(ModelContextSpec {
            maxContextTokens: ModelContextSpec::from_kilo_tokens(f64::from(parseF32(
                parts[8],
                "max context length",
                line,
            )?)),
        }),
        capabilities: Some(ModelCapabilities {
            directImage: parseBool(parts[9], "direct image", line)?,
            directAudio: parseBool(parts[10], "direct audio", line)?,
            directVideo: parseBool(parts[11], "direct video", line)?,
            toolCall: parseBool(parts[13], "tool call", line)?,
        }),
        builtinTools: parseCatalogBuiltinTools(parts[0], parts[12], line)?,
        request: Some(ModelRequestSpec {
            supportsStructuredTools: parseBool(parts[14], "structured tools", line)?,
            ..ModelRequestSpec::default()
        }),
    })
}

#[allow(non_snake_case)]
/// Parses the provider-specific built-in web-search capability.
fn parseCatalogBuiltinTools(
    providerTypeId: &str,
    value: &str,
    line: &str,
) -> Result<Vec<ModelBuiltinTool>, String> {
    if !parseBool(value, "builtin web search", line)? {
        return Ok(Vec::new());
    }
    let (requestFormat, exclusivity) = match providerTypeId.trim() {
        "OPENAI_RESPONSES" | "OPENAI_RESPONSES_GENERIC" | "DEEPSEEK" | "OPENAI_CODEX" => (
            BuiltinToolRequestFormat::OpenAiWebSearch,
            BuiltinToolExclusivity::CanMixWithExternalTools,
        ),
        "GOOGLE" | "GEMINI_GENERIC" => (
            BuiltinToolRequestFormat::GeminiGoogleSearch,
            BuiltinToolExclusivity::ExclusiveWithExternalTools,
        ),
        provider => {
            return Err(format!(
                "provider {provider} declares unsupported builtin web search: {line}"
            ));
        }
    };
    Ok(vec![ModelBuiltinTool::disabled(
        BuiltinToolType::WebSearch,
        "内置联网搜索".to_string(),
        requestFormat,
        exclusivity,
    )])
}

#[allow(non_snake_case)]
fn parseOperations(value: &str) -> Result<Vec<ProviderOperationSpec>, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        return Ok(Vec::new());
    }
    trimmed.split(',').map(parseOperation).collect()
}

#[allow(non_snake_case)]
fn parseOperation(value: &str) -> Result<ProviderOperationSpec, String> {
    let parts: Vec<&str> = value.split(':').collect();
    let operationType = parts[0].trim().to_string();
    let mut result = emptyOperationResult();
    match operationType.as_str() {
        "list_models" => {
            result.itemsJsonPath = optionalString(requiredOperationPart(&parts, 3, value)?);
            result.itemIdJsonPath = optionalString(requiredOperationPart(&parts, 4, value)?);
            result.inputPricePerTokenJsonPath = optionalOperationPart(&parts, 5);
            result.cachedInputPricePerTokenJsonPath = optionalOperationPart(&parts, 6);
            result.outputPricePerTokenJsonPath = optionalOperationPart(&parts, 7);
            result.pricePerRequestJsonPath = optionalOperationPart(&parts, 8);
            result.currencyJsonPath = optionalOperationPart(&parts, 9);
            result.maxContextLengthJsonPath = optionalOperationPart(&parts, 10);
            result.directImageJsonPath = optionalOperationPart(&parts, 11);
            result.directAudioJsonPath = optionalOperationPart(&parts, 12);
            result.directVideoJsonPath = optionalOperationPart(&parts, 13);
            result.toolCallJsonPath = optionalOperationPart(&parts, 15);
            result.supportsStructuredToolsJsonPath = optionalOperationPart(&parts, 16);
            requiredOperationPart(&parts, 17, value)?;
        }
        "balance" => {
            result.amountJsonPath = optionalString(requiredOperationPart(&parts, 3, value)?);
            result.amountCurrencyJsonPath =
                optionalString(requiredOperationPart(&parts, 4, value)?);
            requiredOperationPart(&parts, 5, value)?;
        }
        _ => return Err(format!("invalid provider operation type: {operationType}")),
    }
    let requiresApiKeyPartIndex = requiresApiKeyPartIndex(operationType.as_str());
    Ok(ProviderOperationSpec {
        operationType,
        handlerId: "http_json".to_string(),
        method: requiredOperationPart(&parts, 1, value)?.trim().to_string(),
        path: requiredOperationPart(&parts, 2, value)?.trim().to_string(),
        requiresApiKey: parseBool(
            requiredOperationPart(&parts, requiresApiKeyPartIndex, value)?,
            "requires api key",
            value,
        )?,
        result,
    })
}

#[allow(non_snake_case)]
fn requiresApiKeyPartIndex(operationType: &str) -> usize {
    match operationType {
        "list_models" => 17,
        "balance" => 5,
        _ => 0,
    }
}

#[allow(non_snake_case)]
fn emptyOperationResult() -> ProviderOperationResultSpec {
    ProviderOperationResultSpec {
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
    }
}

#[allow(non_snake_case)]
fn optionalOperationPart(parts: &[&str], index: usize) -> Option<String> {
    parts.get(index).and_then(|value| optionalString(value))
}

#[allow(non_snake_case)]
fn requiredOperationPart<'a>(
    parts: &'a [&str],
    index: usize,
    operation: &str,
) -> Result<&'a str, String> {
    parts
        .get(index)
        .copied()
        .ok_or_else(|| format!("invalid provider operation row: {operation}"))
}

#[allow(non_snake_case)]
fn optionalString(value: &str) -> Option<String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        None
    } else {
        Some(trimmed.to_string())
    }
}

#[allow(non_snake_case)]
fn parseCurrency(value: &str) -> Result<PricingCurrency, String> {
    match value.trim().to_ascii_uppercase().as_str() {
        "CNY" => Ok(PricingCurrency::CNY),
        "USD" => Ok(PricingCurrency::USD),
        other => Err(format!("invalid pricing currency: {other}")),
    }
}

#[allow(non_snake_case)]
fn parseF64(value: &str, field: &str, line: &str) -> Result<f64, String> {
    value
        .trim()
        .parse::<f64>()
        .map_err(|error| format!("invalid {field} in row `{line}`: {error}"))
}

#[allow(non_snake_case)]
fn parseOptionalF64(value: &str, field: &str, line: &str) -> Result<Option<f64>, String> {
    let trimmed = value.trim();
    if trimmed.is_empty() {
        Ok(None)
    } else {
        parseF64(trimmed, field, line).map(Some)
    }
}

#[allow(non_snake_case)]
fn parseF32(value: &str, field: &str, line: &str) -> Result<f32, String> {
    value
        .trim()
        .parse::<f32>()
        .map_err(|error| format!("invalid {field} in row `{line}`: {error}"))
}

#[allow(non_snake_case)]
fn parseBool(value: &str, field: &str, line: &str) -> Result<bool, String> {
    match value.trim() {
        "true" => Ok(true),
        "false" => Ok(false),
        other => Err(format!("invalid {field} bool `{other}` in row `{line}`")),
    }
}

#[cfg(test)]
mod tests {
    use super::ModelCatalog;
    use crate::ModelConfigData::ApiProviderType;

    /// Verifies provider translations and supplemental Codex metadata.
    #[test]
    fn provider_names_and_fixed_model_metadata() {
        for provider in ModelCatalog::providers().unwrap() {
            for locale in ["en", "fr", "ru", "zh"] { assert!(!provider.displayNames[locale].trim().is_empty()); }
        }
        assert!(!ModelCatalog::fixedModels("OPENAI_CODEX").is_empty());
        assert!(ModelCatalog::fixedModels("DEEPSEEK").is_empty());
        assert!(ModelCatalog::fixedModels("OPENROUTER").is_empty());
    }

    /// Verifies the generic provider can fetch OpenAI-compatible model lists.
    #[test]
    fn other_provider_has_model_list_operation() {
        let provider = ModelCatalog::provider("OTHER").expect("OTHER catalog entry");

        let operation = provider
            .operations
            .iter()
            .find(|operation| operation.operationType == "list_models")
            .expect("OTHER list_models operation");
        assert_eq!(operation.method, "GET");
        assert_eq!(operation.path, "/v1/models");
        assert!(operation.requiresApiKey);
        assert_eq!(operation.result.itemsJsonPath.as_deref(), Some("$.data"));
        assert_eq!(operation.result.itemIdJsonPath.as_deref(), Some("$.id"));
    }

    /// Verifies retired vendors left the catalog while their saved profiles still decode.
    #[test]
    fn retired_vendors_are_not_cataloged() {
        for id in ["BAICHUAN", "FOUR_ROUTER", "ALIPAY_BAILING"] {
            assert!(ModelCatalog::provider(id).is_err(), "{id} is still cataloged");
            assert!(ApiProviderType::fromProviderTypeId(id).is_some(), "{id} profiles must decode");
        }
    }

    /// Verifies the vendors ported from Magpie are cataloged with a model list.
    #[test]
    fn ported_vendors_are_cataloged() {
        for id in [
            "STEPFUN", "LONGCAT", "TENCENT_CLOUD", "HUAWEICLOUD", "QWEN_TOKEN_PLAN", "BAILIAN_TOKEN_PLAN",
            "ALIBABA_TOKEN_PLAN", "QWEN_CLOUD", "GROQ", "OLLAMA_CLOUD",
        ] {
            let entry = ModelCatalog::provider(id).unwrap_or_else(|_| panic!("{id} catalog entry"));
            assert_eq!(entry.category, "vendor");
            assert!(entry.operations.iter().any(|op| op.operationType == "list_models"), "{id} lists models");
        }
    }

    #[test]
    fn openai_codex_provider_has_catalog_models_with_fast_variants() {
        let provider = ModelCatalog::provider("OPENAI_CODEX").expect("OPENAI_CODEX catalog entry");
        assert_eq!(provider.category, "subscription");
        assert!(!provider.models.is_empty());
        assert!(provider.models.iter().any(|model| model.modelId == "gpt-5.5"));
        assert!(provider.models.iter().any(|model| model.modelId == "gpt-5.5-fast"));
        assert!(provider.models.iter().any(|model| model.modelId == "gpt-5.4"));
        assert!(provider.models.iter().any(|model| model.modelId == "gpt-5.4-fast"));
        assert!(provider.models.iter().any(|model| model.modelId == "gpt-6-astra"));
        assert!(provider.models.iter().any(|model| model.modelId == "gpt-6-astra-fast"));
    }
}
