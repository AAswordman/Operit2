//! Single-model interchange for portable provider profiles.
#![allow(non_snake_case)]

use std::collections::HashSet;
use std::io::{Read, Write};

use operit_model::ModelConfigData::{
    AnthropicPromptCachePolicy, ApiProviderType, ModelBuiltinTool, ModelCapabilityOverrides,
    ModelContextSpec, ModelListedSpec, ModelPricing, ModelProfile, ModelRequestOverrides,
    ModelSummarySettings, ProviderProfile,
};
use operit_model::ModelParameter::{ModelParameter, ParameterValueType};
use operit_model::ModelThinking::{ModelThinkingSpec, ThinkingLevel};
use operit_model::StandardModelParameters::StandardModelParameters;
use serde::{Deserialize, Serialize};
use serde_json::{Number, Value};
use url::Url;

use crate::data::preferences::ModelConfigManager::ModelConfigManager;

const ARCHIVE_TYPE: &str = "operit.model";
const FORMAT_VERSION: u32 = 1;

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ModelArchive {
    archiveType: String,
    formatVersion: u32,
    provider: ArchiveProvider,
    model: ArchiveModel,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ArchiveProvider {
    name: String,
    providerTypeId: ApiProviderType,
    endpoint: String,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ArchiveModel {
    id: String,
    custom: bool,
    pricingOverride: Option<ModelPricing>,
    contextOverride: Option<ModelContextSpec>,
    capabilitiesOverride: ModelCapabilityOverrides,
    builtinToolsOverride: Option<Vec<ArchiveTool>>,
    requestOverride: ModelRequestOverrides,
    listed: Option<ModelListedSpec>,
    thinkingOverride: Option<ModelThinkingSpec>,
    thinkingLevel: Option<ThinkingLevel>,
    parameters: Vec<ArchiveParameter>,
    summary: ModelSummarySettings,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ArchiveTool {
    toolType: operit_model::ModelConfigData::BuiltinToolType,
    displayName: String,
    enabled: bool,
    requestFormat: operit_model::ModelConfigData::BuiltinToolRequestFormat,
    exclusivity: operit_model::ModelConfigData::BuiltinToolExclusivity,
}

#[derive(Deserialize, Serialize)]
#[serde(deny_unknown_fields)]
struct ArchiveParameter {
    id: String,
    currentValue: Number,
    isEnabled: bool,
}

impl ArchiveModel {
    /// Projects a saved profile onto the model fields that can be exchanged.
    fn fromProfile(profile: ModelProfile) -> Result<Self, String> {
        let definitions = StandardModelParameters::DEFINITIONS();
        let parameters = profile
            .parameters
            .into_iter()
            .filter(|parameter| {
                !parameter.isCustom
                    && definitions.iter().any(|definition| {
                        definition.id == parameter.id
                            && definition.apiName == parameter.apiName
                            && definition.valueType == parameter.valueType
                    })
            })
            .map(|parameter| {
                let Value::Number(currentValue) = parameter.currentValue else {
                    return Err("Standard model parameter must be numeric".to_string());
                };
                Ok(ArchiveParameter {
                    id: parameter.id,
                    currentValue,
                    isEnabled: parameter.isEnabled,
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        Ok(Self {
            id: profile.id,
            custom: profile.custom,
            pricingOverride: profile.pricingOverride,
            contextOverride: profile.contextOverride,
            capabilitiesOverride: profile.capabilitiesOverride,
            builtinToolsOverride: profile.builtinToolsOverride.map(|tools| {
                tools
                    .into_iter()
                    .map(|tool| ArchiveTool {
                        toolType: tool.toolType,
                        displayName: tool.displayName,
                        enabled: tool.enabled,
                        requestFormat: tool.requestFormat,
                        exclusivity: tool.exclusivity,
                    })
                    .collect()
            }),
            requestOverride: profile.requestOverride,
            listed: profile.listed,
            thinkingOverride: profile.thinkingOverride,
            thinkingLevel: profile.thinkingLevel,
            parameters,
            summary: profile.summary,
        })
    }

    /// Reconstructs a model using local defaults for runtime details and parameter metadata.
    fn intoProfile(self) -> Result<ModelProfile, String> {
        let definitions = StandardModelParameters::DEFINITIONS();
        let mut parameterIds = HashSet::new();
        let mut parameters = Vec::with_capacity(self.parameters.len());
        for parameter in self.parameters {
            let Some(definition) = definitions
                .iter()
                .find(|definition| definition.id == parameter.id)
            else {
                return Err("Unknown standard model parameter".to_string());
            };
            if !parameterIds.insert(definition.id) {
                return Err("Duplicate standard model parameter".to_string());
            }
            let value = parameter
                .currentValue
                .as_f64()
                .filter(|value| value.is_finite())
                .ok_or_else(|| "Invalid standard model parameter value".to_string())?;
            if (definition.valueType == ParameterValueType::INT
                && parameter
                    .currentValue
                    .as_i64()
                    .and_then(|value| i32::try_from(value).ok())
                    .is_none())
                || definition
                    .minValue
                    .as_ref()
                    .and_then(Value::as_f64)
                    .is_some_and(|min| value < min)
                || definition
                    .maxValue
                    .as_ref()
                    .and_then(Value::as_f64)
                    .is_some_and(|max| value > max)
            {
                return Err("Standard model parameter value is out of range".to_string());
            }
            parameters.push(ModelParameter {
                id: parameter.id,
                name: definition.name.to_string(),
                apiName: definition.apiName.to_string(),
                description: definition.description.to_string(),
                defaultValue: definition.defaultValue.clone(),
                currentValue: Value::Number(parameter.currentValue),
                isEnabled: parameter.isEnabled,
                valueType: definition.valueType.clone(),
                minValue: definition.minValue.clone(),
                maxValue: definition.maxValue.clone(),
                category: definition.category.clone(),
                isCustom: false,
            });
        }
        Ok(ModelProfile {
            custom: self.custom,
            pricingOverride: self.pricingOverride,
            contextOverride: self.contextOverride,
            capabilitiesOverride: self.capabilitiesOverride,
            builtinToolsOverride: self.builtinToolsOverride.map(|tools| {
                tools
                    .into_iter()
                    .map(|tool| ModelBuiltinTool {
                        toolType: tool.toolType,
                        displayName: tool.displayName,
                        enabled: tool.enabled,
                        requestFormat: tool.requestFormat,
                        exclusivity: tool.exclusivity,
                        config: serde_json::json!({}),
                    })
                    .collect()
            }),
            requestOverride: self.requestOverride,
            listed: self.listed,
            thinkingOverride: self.thinkingOverride,
            thinkingLevel: self.thinkingLevel,
            parameters,
            summary: self.summary,
            ..ModelProfile::new(self.id)
        })
    }
}

/// Checks names and IDs without changing what the provider or the user supplied.
fn validateText(value: &str) -> Result<(), String> {
    if value.is_empty() || value.trim() != value || value.chars().any(char::is_control) {
        return Err("Model archive names and IDs must be nonempty, trimmed text".to_string());
    }
    Ok(())
}

/// Accepts an HTTP endpoint without URL user information, queries, or fragment data.
fn validateEndpoint(endpoint: &str) -> Result<(), String> {
    let invalid = || {
        "Model endpoint must be an absolute HTTP(S) URL without credentials, query or fragment data"
            .to_string()
    };
    let (_, address) = endpoint.split_once("://").ok_or_else(invalid)?;
    let authority = address.split(['/', '?', '#']).next().ok_or_else(invalid)?;
    if authority.is_empty()
        || authority.contains('@')
        || endpoint
            .chars()
            .any(|c| c == '\\' || c.is_whitespace() || c.is_control())
    {
        return Err(invalid());
    }
    let url = Url::parse(endpoint).map_err(|_| invalid())?;
    if !matches!(url.scheme(), "http" | "https")
        || url.host_str().is_none()
        || url.query().is_some()
        || url.fragment().is_some_and(|fragment| !fragment.is_empty())
    {
        return Err(invalid());
    }
    Ok(())
}

/// Rejects built-in providers that depend on a node binding or shared sign-in.
fn validateProviderType(providerType: &ApiProviderType) -> Result<(), String> {
    if matches!(
        providerType,
        ApiProviderType::LOCAL_MODEL
            | ApiProviderType::LOCAL_GATEWAY
            | ApiProviderType::OPENAI_CODEX
    ) {
        return Err("Provider protocol requires local runtime state or sign-in".to_string());
    }
    Ok(())
}

/// Decodes the typed model fields directly from the buffered file.
fn readArchive(reader: impl Read) -> Result<(ArchiveProvider, ModelProfile), String> {
    let archive: ModelArchive = serde_json::from_reader(reader)
        .map_err(|_| "Invalid Operit model archive JSON".to_string())?;
    validateArchive(&archive)?;
    Ok((archive.provider, archive.model.intoProfile()?))
}

/// Checks the identity and endpoint before either publishing or importing a model.
fn validateArchive(archive: &ModelArchive) -> Result<(), String> {
    if archive.archiveType != ARCHIVE_TYPE || archive.formatVersion != FORMAT_VERSION {
        return Err("Unsupported Operit model archive type or version".to_string());
    }
    validateText(&archive.provider.name)?;
    validateText(&archive.model.id)?;
    if let Some(name) = archive
        .model
        .listed
        .as_ref()
        .and_then(|listed| listed.name.as_deref())
    {
        validateText(name)?;
    }
    validateProviderType(&archive.provider.providerTypeId)?;
    validateEndpoint(&archive.provider.endpoint)
}

/// Writes a validated portable model.
fn writeArchive(
    provider: ArchiveProvider,
    model: ModelProfile,
    writer: impl Write,
) -> Result<(), String> {
    let archive = ModelArchive {
        archiveType: ARCHIVE_TYPE.to_string(),
        formatVersion: FORMAT_VERSION,
        provider,
        model: ArchiveModel::fromProfile(model)?,
    };
    validateArchive(&archive)?;
    serde_json::to_writer_pretty(writer, &archive).map_err(|error| error.to_string())
}

/// Exports one configured model and its provider's portable connection information.
pub(crate) async fn exportModel(
    manager: &ModelConfigManager,
    providerId: &str,
    modelId: &str,
    writer: impl Write,
) -> Result<(), String> {
    let provider = manager
        .getProviderProfile(providerId).await
        .map_err(|error| error.to_string())?;
    writeModel(&provider, modelId, writer)
}

/// Requires a built-in protocol that works without a local binding or shared login.
fn validateSourceProvider(provider: &ProviderProfile) -> Result<(), String> {
    if provider.providerTypeId != provider.providerType.name() {
        return Err("Provider protocol is not supported by the model archive".to_string());
    }
    validateProviderType(&provider.providerType)
}

/// Excludes non-portable providers from bulk selection before the user chooses a file.
pub(crate) fn canExportProvider(provider: &ProviderProfile) -> bool {
    validateSourceProvider(provider).is_ok()
        && validateText(&provider.name).is_ok()
        && validateEndpoint(&provider.endpoint).is_ok()
}

/// Exports only the selected model from a loaded provider profile.
pub(crate) fn writeModel(
    provider: &ProviderProfile,
    modelId: &str,
    writer: impl Write,
) -> Result<(), String> {
    validateSourceProvider(provider)?;
    let mut model = provider
        .models
        .iter()
        .find(|model| model.id == modelId)
        .cloned()
        .ok_or_else(|| "Model not found in provider".to_string())?;
    if provider.anthropicPromptCachePolicy != AnthropicPromptCachePolicy::default() {
        model
            .requestOverride
            .anthropicPromptCachePolicy
            .get_or_insert(provider.anthropicPromptCachePolicy.clone());
    }
    writeArchive(
        ArchiveProvider {
            name: provider.name.clone(),
            providerTypeId: provider.providerType.clone(),
            endpoint: provider.endpoint.clone(),
        },
        model,
        writer,
    )
}

/// Returns the model's display name, using its API model ID for an unnamed model.
pub(crate) fn inspectModel(reader: impl Read) -> Result<String, String> {
    let (_, model) = readArchive(reader)?;
    Ok(model
        .listed
        .and_then(|listed| listed.name)
        .unwrap_or(model.id))
}

/// Atomically inserts a provider with exactly one model and returns the new provider ID.
pub(crate) async fn importModel(
    manager: &ModelConfigManager,
    transaction: &mut crate::services::ToolPkgProviderAuthService::ProviderProfileEdit,
    reader: impl Read,
) -> Result<String, String> {
    let (source, model) = readArchive(reader)?;
    let id = uuid::Uuid::new_v4().to_string();
    let mut provider = ProviderProfile::new(
        id.clone(),
        source.name,
        source.providerTypeId,
        source.endpoint,
    );
    provider.models.push(model);
    manager.importProviderProfilesIn(transaction, vec![provider]).await?;
    Ok(id)
}

#[cfg(test)]
mod tests {
    use super::*;
    use operit_host_native_storage::NativeRuntimeStorageHost;
    use std::sync::Arc;

    /// Rejects invalid archive metadata and private input fields.
    #[test]
    fn model_json_validation() {
        let mut bytes = Vec::new();
        writeArchive(
            ArchiveProvider {
                name: "Example".into(),
                providerTypeId: ApiProviderType::OPENAI_GENERIC,
                endpoint: "https://example.test/v1".into(),
            },
            ModelProfile::new("example-chat".into()),
            &mut bytes,
        )
        .unwrap();
        assert_eq!(inspectModel(bytes.as_slice()).unwrap(), "example-chat");
        let archive: Value = serde_json::from_slice(&bytes).unwrap();
        assert_eq!(archive["archiveType"], ARCHIVE_TYPE);
        assert_eq!(archive["formatVersion"], FORMAT_VERSION);
        assert_eq!(archive["provider"]["providerTypeId"], "OPENAI_GENERIC");
        assert_eq!(archive["provider"]["endpoint"], "https://example.test/v1");
        for (path, field, value) in [
            ("", "archiveType", serde_json::json!("other")),
            ("", "formatVersion", serde_json::json!(2)),
            (
                "provider",
                "endpoint",
                serde_json::json!("https://example.test/v1?api_key=private"),
            ),
            (
                "provider",
                "endpoint",
                serde_json::json!("https://private@example.test/v1"),
            ),
            ("provider", "apiKey", serde_json::json!("private")),
            (
                "model",
                "localRuntime",
                serde_json::json!({"inferenceBindingKey":"private"}),
            ),
        ] {
            let mut invalid = archive.clone();
            let object = if path.is_empty() {
                &mut invalid
            } else {
                &mut invalid[path]
            };
            object[field] = value;
            assert!(inspectModel(serde_json::to_vec(&invalid).unwrap().as_slice()).is_err());
        }
    }

    /// Exercises the selection boundary and verifies that two portable models share one file.
    #[tokio::test]
    async fn model_json_batch_selection() {
        use crate::data::backup::JsonBatch;
        use std::io::Cursor;

        let mut provider = ProviderProfile::new(
            "source".into(),
            "Example".into(),
            ApiProviderType::OPENAI_GENERIC,
            "https://example.test/v1".into(),
        );
        provider.apiKey = "private-key".into();
        provider.models = vec![ModelProfile::new("a".into()), ModelProfile::new("b".into())];
        assert!(canExportProvider(&provider));
        let mut bytes = Vec::new();
        JsonBatch::write(&mut bytes, vec!["b", "a"], &mut provider, |out, provider, id| {
            Box::pin(async move { writeModel(provider, id, out) })
        })
        .await
        .unwrap();
        assert!(!std::str::from_utf8(&bytes).unwrap().contains("private-key"));
        let mut file = Cursor::new(bytes);
        let summary = JsonBatch::inspect(&mut file).unwrap();
        assert_eq!((summary.kind.as_str(), summary.itemCount), ("models", 2));
        let models = JsonBatch::import(&mut file, async |_, input| inspectModel(input))
            .await
            .unwrap();
        assert_eq!(models, ["b", "a"]);
        provider.providerType = ApiProviderType::LOCAL_GATEWAY;
        provider.providerTypeId = provider.providerType.name().into();
        assert!(!canExportProvider(&provider));
    }

    /// Checks that imports are independent and carry model settings without provider credentials.
    #[tokio::test]
    async fn model_json_round_trip_is_independent() {
        let root = std::env::temp_dir().join(format!("operit-model-json-{}", uuid::Uuid::new_v4()));
        let storage: Arc<dyn operit_host_api::RuntimeStorageHost> = Arc::new(NativeRuntimeStorageHost::new(
            root.join("runtime"),
            root.join("workspaces"),
        ));
        let manager = ModelConfigManager::withStorage(storage.clone());
        let endpoint = "https://example.test/v1/chat/completions";
        let mut provider = ProviderProfile::new(
            "original".into(),
            "Example".into(),
            ApiProviderType::OPENAI_GENERIC,
            endpoint.into(),
        );
        provider.apiKey = "private-key".into();
        provider.customHeaders = r#"{"Authorization":"private-header"}"#.into();
        let mut model = ModelProfile::new("example-chat".into());
        model.custom = true;
        model.contextOverride = Some(ModelContextSpec {
            maxContextTokens: 32768,
        });
        model.thinkingLevel = Some(ThinkingLevel::High);
        model.parameters.push(ModelParameter::new(
            "temperature".into(),
            "Temperature".into(),
            "temperature".into(),
            serde_json::json!(1.0),
            serde_json::json!(0.7),
            true,
            ParameterValueType::FLOAT,
        ));
        model.localRuntime.inferenceBindingKey = "private-binding".into();
        provider.models.push(model);
        provider
            .models
            .push(ModelProfile::new("other-model".into()));
        let initial = serde_json::to_string(&[provider]).unwrap();
        manager
            .importAllProvidersFromBackupContent(&initial).await
            .unwrap();

        let mut archive = Vec::new();
        exportModel(&manager, "original", "example-chat", &mut archive).await.unwrap();
        assert_eq!(inspectModel(archive.as_slice()).unwrap(), "example-chat");
        assert!(!std::str::from_utf8(&archive).unwrap().contains("private-"));
        let mut transaction = crate::services::ToolPkgProviderAuthService::ToolPkgProviderAuthService::beginProfileEdit(&storage).await;
        let first = importModel(&manager, &mut transaction, archive.as_slice()).await.unwrap();
        let second = importModel(&manager, &mut transaction, archive.as_slice()).await.unwrap();
        assert_ne!(first, "original");
        assert_ne!(first, second);
        let imported = manager.getProviderProfile(&first).await.unwrap();
        assert_eq!(imported.endpoint, endpoint);
        assert_eq!(imported.providerType, ApiProviderType::OPENAI_GENERIC);
        assert_eq!(imported.name, "Example1");
        assert_eq!(
            manager.getProviderProfile(&second).await.unwrap().name,
            "Example2"
        );
        assert!(imported.apiKey.is_empty());
        assert_eq!(imported.customHeaders, "{}");
        assert_eq!(imported.models.len(), 1);
        assert_eq!(imported.models[0].id, "example-chat");
        assert_eq!(
            imported.models[0]
                .contextOverride
                .as_ref()
                .unwrap()
                .maxContextTokens,
            32768
        );
        assert_eq!(imported.models[0].thinkingLevel, Some(ThinkingLevel::High));
        assert_eq!(
            imported.models[0].parameters[0].currentValue,
            serde_json::json!(0.7)
        );
        assert!(imported.models[0].parameters[0].isEnabled);
        assert!(imported.models[0]
            .localRuntime
            .inferenceBindingKey
            .is_empty());
        assert_eq!(
            manager.getProviderProfile("original").await.unwrap().apiKey,
            "private-key"
        );
        drop(manager);
        std::fs::remove_dir_all(root).unwrap();
    }
}
