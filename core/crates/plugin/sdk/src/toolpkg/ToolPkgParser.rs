use std::collections::{BTreeMap, BTreeSet, HashMap};
use std::io::Cursor;

use operit_vfs::VisualFileSystem::VisualFileSystem;
use serde::{Deserialize, Serialize};
use serde_json::Value;

use crate::package::{LocalizedText, ToolPackage};
use crate::toolpkg::ToolPkgApiVersion::{
    defaultToolPkgApiVersionText, requireSupportedToolPkgApiVersion, ToolPkgApiVersion,
};
use crate::toolpkg::ToolPkgCommonPluginConstants::*;
use crate::toolpkg::ToolPkgTemplateModels::{
    ToolPkgManifestWorkspaceTemplate, ToolPkgWorkflowTemplateRuntime,
    ToolPkgWorkspaceTemplateRuntime,
};

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub enum ToolPkgSourceType {
    #[default]
    ASSET,
    MARKET,
    EXTERNAL,
}

#[derive(Clone, Debug, Default, PartialEq, Eq, Serialize, Deserialize)]
pub struct ToolPkgMarketOrigin {
    pub market: String,
    #[serde(rename = "toolpkgId")]
    pub toolpkgId: String,
    pub version: String,
    pub author: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgResourceRuntime {
    pub key: String,
    pub path: String,
    pub mime: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgWasmModuleRuntime {
    pub id: String,
    pub path: String,
    pub exports: Vec<String>,
    #[serde(rename = "sourceLanguage")]
    pub sourceLanguage: String,
    pub abi: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgUiModuleRuntime {
    pub id: String,
    pub runtime: String,
    pub screen: String,
    /// Identifies the exact exported function captured from a registered screen reference.
    #[serde(rename = "screenExport", default, skip_serializing_if = "Option::is_none")]
    pub screenExport: Option<String>,
    pub title: LocalizedText,
    #[serde(rename = "keepAlive")]
    pub keepAlive: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgUiRouteRuntime {
    pub id: String,
    #[serde(rename = "routeId")]
    pub routeId: String,
    pub runtime: String,
    pub screen: String,
    /// Identifies the exact exported function captured from a registered screen reference.
    #[serde(rename = "screenExport", default, skip_serializing_if = "Option::is_none")]
    pub screenExport: Option<String>,
    pub title: LocalizedText,
    #[serde(rename = "keepAlive")]
    pub keepAlive: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgChatComposerSlotRuntime {
    pub id: String,
    pub slot: String,
    pub screen: String,
    #[serde(rename = "screenExport", default, skip_serializing_if = "Option::is_none")]
    pub screenExport: Option<String>,
    pub order: i32,
    #[serde(rename = "keepAlive")]
    pub keepAlive: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgNavigationEntryRuntime {
    pub id: String,
    #[serde(rename = "routeId")]
    pub routeId: String,
    /// Preserves optional plugin-owned route input as JSON without host interpretation.
    pub params: Option<Value>,
    pub surface: String,
    pub title: LocalizedText,
    pub action: Option<ToolPkgNavigationActionHookRuntime>,
    pub icon: Option<String>,
    pub order: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgNavigationActionHookRuntime {
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgDesktopWidgetRuntime {
    pub id: String,
    #[serde(rename = "routeId")]
    pub routeId: String,
    #[serde(rename = "renderRouteId")]
    pub renderRouteId: String,
    pub title: LocalizedText,
    pub subtitle: LocalizedText,
    pub description: LocalizedText,
    pub icon: Option<String>,
    pub order: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgAppLifecycleHookRuntime {
    pub id: String,
    pub event: String,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgFunctionHookRuntime {
    pub id: String,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

/// Describes one declared argument of a ToolPkg Core command.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgCommandArgRuntime {
    pub name: String,
    #[serde(default = "defaultTrue")]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgCoreCommandRuntime {
    pub id: String,
    pub name: String,
    pub title: LocalizedText,
    pub description: LocalizedText,
    pub usage: String,
    #[serde(default)]
    pub args: Vec<ToolPkgCommandArgRuntime>,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgChatMessageMenuDialogRuntime {
    pub screen: String,
    #[serde(rename = "screenExport", default, skip_serializing_if = "Option::is_none")]
    pub screenExport: Option<String>,
    pub title: LocalizedText,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgChatMessageMenuItemRuntime {
    pub id: String,
    pub title: LocalizedText,
    pub icon: Option<String>,
    pub order: i32,
    pub senders: Vec<String>,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
    pub dialog: Option<ToolPkgChatMessageMenuDialogRuntime>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgHostEventHookRuntime {
    pub id: String,
    pub source: String,
    pub trigger: Value,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
    #[serde(default = "defaultTrue")]
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgAiProviderHandlerRuntime {
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgAiProviderEndpointOption {
    pub endpoint: String,
    pub label: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgAiProviderAuthMethod {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub start: Option<ToolPkgAiProviderHandlerRuntime>,
    #[serde(default)]
    pub complete: Option<ToolPkgAiProviderHandlerRuntime>,
    #[serde(default)]
    pub refresh: Option<ToolPkgAiProviderHandlerRuntime>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgAiProviderRuntime {
    pub id: String,
    #[serde(rename = "displayName")]
    pub displayName: String,
    pub description: String,
    #[serde(default)]
    pub category: String,
    #[serde(default)]
    pub displayNames: BTreeMap<String, String>,
    #[serde(default)]
    pub defaultEndpoint: String,
    #[serde(default)]
    pub endpointOptions: Vec<ToolPkgAiProviderEndpointOption>,
    #[serde(default)]
    pub authMethods: Vec<ToolPkgAiProviderAuthMethod>,
    #[serde(rename = "listModelsHandler")]
    pub listModelsHandler: ToolPkgAiProviderHandlerRuntime,
    #[serde(rename = "sendMessageHandler")]
    pub sendMessageHandler: ToolPkgAiProviderHandlerRuntime,
    #[serde(rename = "testConnectionHandler")]
    pub testConnectionHandler: ToolPkgAiProviderHandlerRuntime,
    #[serde(rename = "calculateInputTokensHandler")]
    pub calculateInputTokensHandler: ToolPkgAiProviderHandlerRuntime,
    /// Optional allowance reader shown on the Usage & Quota page.
    #[serde(rename = "usageHandler", default)]
    pub usageHandler: Option<ToolPkgAiProviderHandlerRuntime>,
    /// Optional vendor daily check-in (签到) hook.
    #[serde(rename = "checkinHandler", default)]
    pub checkinHandler: Option<ToolPkgAiProviderHandlerRuntime>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgTagFunctionHookRuntime {
    pub id: String,
    pub tag: String,
    pub function: String,
    #[serde(rename = "functionSource")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgSubpackageRuntime {
    #[serde(rename = "packageName")]
    pub packageName: String,
    #[serde(rename = "containerPackageName")]
    pub containerPackageName: String,
    #[serde(rename = "subpackageId")]
    pub subpackageId: String,
    #[serde(rename = "entryPath")]
    pub entryPath: String,
    #[serde(rename = "displayName")]
    pub displayName: LocalizedText,
    pub description: LocalizedText,
    #[serde(rename = "enabledByDefault")]
    pub enabledByDefault: bool,
    #[serde(rename = "toolCount")]
    pub toolCount: usize,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredUiModule {
    pub id: String,
    #[serde(default)]
    pub runtime: String,
    pub screen: String,
    /// Identifies the exact exported function captured from a registered screen reference.
    #[serde(rename = "screenExport", default, skip_serializing_if = "Option::is_none")]
    pub screenExport: Option<String>,
    #[serde(default)]
    pub title: LocalizedText,
    #[serde(rename = "keepAlive")]
    #[serde(default)]
    pub keepAlive: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredUiRoute {
    pub id: String,
    #[serde(rename = "routeId", alias = "route", default)]
    pub routeId: String,
    #[serde(default)]
    pub runtime: String,
    pub screen: String,
    /// Identifies the exact exported function captured from a registered screen reference.
    #[serde(rename = "screenExport", default, skip_serializing_if = "Option::is_none")]
    pub screenExport: Option<String>,
    #[serde(default)]
    pub title: LocalizedText,
    #[serde(rename = "keepAlive")]
    #[serde(default)]
    pub keepAlive: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredChatComposerSlot {
    pub id: String,
    pub slot: String,
    pub screen: String,
    #[serde(rename = "screenExport", default, skip_serializing_if = "Option::is_none")]
    pub screenExport: Option<String>,
    #[serde(default)]
    pub order: i32,
    #[serde(rename = "keepAlive")]
    #[serde(default)]
    pub keepAlive: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredNavigationEntry {
    pub id: String,
    #[serde(default)]
    pub surface: String,
    #[serde(rename = "routeId", alias = "route", default)]
    pub routeId: Option<String>,
    /// Retains the opaque JSON route input supplied by registerNavigationEntry.
    #[serde(default)]
    pub params: Option<Value>,
    #[serde(default)]
    pub action: Option<ToolPkgNavigationActionHookRuntime>,
    #[serde(default)]
    pub title: LocalizedText,
    #[serde(default)]
    pub subtitle: LocalizedText,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub order: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredDesktopWidget {
    pub id: String,
    #[serde(rename = "routeId", alias = "route", default)]
    pub routeId: String,
    #[serde(rename = "renderRouteId", alias = "render", default)]
    pub renderRouteId: String,
    #[serde(default)]
    pub title: LocalizedText,
    #[serde(default)]
    pub subtitle: LocalizedText,
    #[serde(default)]
    pub description: LocalizedText,
    #[serde(default)]
    pub icon: Option<String>,
    #[serde(default)]
    pub order: i32,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredAppLifecycleHook {
    pub id: String,
    pub event: String,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredFunctionHook {
    pub id: String,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

/// Describes one declared argument of a registered Core command.
#[derive(Clone, Debug, Serialize, Deserialize)]
pub struct ToolPkgRegisteredCommandArg {
    pub name: String,
    #[serde(default = "defaultTrue")]
    pub required: bool,
    #[serde(default)]
    pub options: Vec<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredCoreCommand {
    pub id: String,
    pub name: String,
    pub title: LocalizedText,
    pub description: LocalizedText,
    pub usage: String,
    #[serde(default)]
    pub args: Vec<ToolPkgRegisteredCommandArg>,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredChatMessageMenuDialog {
    pub screen: String,
    #[serde(rename = "screenExport", default, skip_serializing_if = "Option::is_none")]
    pub screenExport: Option<String>,
    #[serde(default)]
    pub title: LocalizedText,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredChatMessageMenuItem {
    pub id: String,
    #[serde(default)]
    pub title: LocalizedText,
    pub icon: Option<String>,
    #[serde(default)]
    pub order: i32,
    #[serde(default)]
    pub senders: Vec<String>,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
    pub dialog: Option<ToolPkgRegisteredChatMessageMenuDialog>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredHostEventHook {
    pub id: String,
    pub source: String,
    pub trigger: Value,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
    #[serde(default = "defaultTrue")]
    pub enabled: bool,
}
/// Returns the default enabled value used by omitted manifest flags.
fn defaultTrue() -> bool {
    true
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredAiProviderHandler {
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredAiProviderAuthMethod {
    pub id: String,
    pub kind: String,
    pub label: String,
    #[serde(default)]
    pub labels: BTreeMap<String, String>,
    #[serde(default)]
    pub start: Option<ToolPkgRegisteredAiProviderHandler>,
    #[serde(default)]
    pub complete: Option<ToolPkgRegisteredAiProviderHandler>,
    #[serde(default)]
    pub refresh: Option<ToolPkgRegisteredAiProviderHandler>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredAiProvider {
    pub id: String,
    #[serde(rename = "displayName")]
    #[serde(default)]
    pub displayName: String,
    #[serde(default)]
    pub description: String,
    #[serde(default)]
    pub category: Option<String>,
    #[serde(default)]
    pub displayNames: BTreeMap<String, String>,
    #[serde(default)]
    pub defaultEndpoint: String,
    #[serde(default)]
    pub endpointOptions: Vec<ToolPkgAiProviderEndpointOption>,
    #[serde(default)]
    pub authMethods: Option<Vec<ToolPkgRegisteredAiProviderAuthMethod>>,
    #[serde(rename = "listModelsHandler", alias = "listModels", default)]
    pub listModelsHandler: ToolPkgRegisteredAiProviderHandler,
    #[serde(rename = "sendMessageHandler", alias = "sendMessage", default)]
    pub sendMessageHandler: ToolPkgRegisteredAiProviderHandler,
    #[serde(rename = "testConnectionHandler", alias = "testConnection", default)]
    pub testConnectionHandler: ToolPkgRegisteredAiProviderHandler,
    #[serde(
        rename = "calculateInputTokensHandler",
        alias = "calculateInputTokens",
        default
    )]
    pub calculateInputTokensHandler: ToolPkgRegisteredAiProviderHandler,
    /// Optional allowance reader shown on the Usage & Quota page.
    #[serde(rename = "usageHandler", alias = "usage", default)]
    pub usageHandler: Option<ToolPkgRegisteredAiProviderHandler>,
    /// Optional vendor daily check-in (签到) hook.
    #[serde(rename = "checkinHandler", alias = "checkin", default)]
    pub checkinHandler: Option<ToolPkgRegisteredAiProviderHandler>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredManifestExtension {
    pub key: String,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgRegisteredTagFunctionHook {
    pub id: String,
    pub tag: String,
    pub function: String,
    #[serde(rename = "functionSource", alias = "function_source")]
    pub functionSource: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgMainRegistration {
    #[serde(rename = "marketOrigin", default)]
    pub marketOrigin: Option<ToolPkgMarketOrigin>,
    #[serde(rename = "toolboxUiModules", default)]
    pub toolboxUiModules: Vec<ToolPkgRegisteredUiModule>,
    #[serde(rename = "uiRoutes", default)]
    pub uiRoutes: Vec<ToolPkgRegisteredUiRoute>,
    #[serde(rename = "chatComposerSlots", default)]
    pub chatComposerSlots: Vec<ToolPkgRegisteredChatComposerSlot>,
    #[serde(rename = "navigationEntries", default)]
    pub navigationEntries: Vec<ToolPkgRegisteredNavigationEntry>,
    #[serde(rename = "desktopWidgets", default)]
    pub desktopWidgets: Vec<ToolPkgRegisteredDesktopWidget>,
    #[serde(rename = "appLifecycleHooks", default)]
    pub appLifecycleHooks: Vec<ToolPkgRegisteredAppLifecycleHook>,
    #[serde(rename = "messageProcessingPlugins", default)]
    pub messageProcessingPlugins: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "xmlRenderPlugins", default)]
    pub xmlRenderPlugins: Vec<ToolPkgRegisteredTagFunctionHook>,
    #[serde(rename = "inputMenuTogglePlugins", default)]
    pub inputMenuTogglePlugins: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "chatInputHooks", default)]
    pub chatInputHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "chatViewHooks", default)]
    pub chatViewHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "chatMessageHooks", default)]
    pub chatMessageHooks: Vec<ToolPkgRegisteredFunctionHook>,
    /// Declares awaited message text transformations.
    #[serde(rename = "messageTransformHooks", default)]
    pub messageTransformHooks: Vec<ToolPkgRegisteredFunctionHook>,
    /// Declares native display-program preparation handlers.
    #[serde(default)]
    pub messageStreamTransforms: Vec<ToolPkgRegisteredFunctionHook>,
    /// Declares one lifecycle initializer for the package-owned conversation namespace.
    #[serde(rename = "chatLifecycleHooks", default)]
    pub chatLifecycleHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "chatMessageMenuItems", default)]
    pub chatMessageMenuItems: Vec<ToolPkgRegisteredChatMessageMenuItem>,
    #[serde(rename = "chatRuntimeHooks", default)]
    pub chatRuntimeHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "chatResponseHooks", default)]
    pub chatResponseHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "hostEventHooks", default)]
    pub hostEventHooks: Vec<ToolPkgRegisteredHostEventHook>,
    #[serde(rename = "toolLifecycleHooks", default)]
    pub toolLifecycleHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(default)]
    pub toolPermissionHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "promptInputHooks", default)]
    pub promptInputHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "promptHistoryHooks", default)]
    pub promptHistoryHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "promptEstimateHistoryHooks", default)]
    pub promptEstimateHistoryHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "systemPromptComposeHooks", default)]
    pub systemPromptComposeHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "toolPromptComposeHooks", default)]
    pub toolPromptComposeHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "promptFinalizeHooks", default)]
    pub promptFinalizeHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "promptEstimateFinalizeHooks", default)]
    pub promptEstimateFinalizeHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "summaryGenerateHooks", default)]
    pub summaryGenerateHooks: Vec<ToolPkgRegisteredFunctionHook>,
    #[serde(rename = "coreCommands", default)]
    pub coreCommands: Vec<ToolPkgRegisteredCoreCommand>,
    #[serde(rename = "aiProviders", default)]
    pub aiProviders: Vec<ToolPkgRegisteredAiProvider>,
    #[serde(rename = "manifestExtensions", default)]
    pub manifestExtensions: Vec<ToolPkgRegisteredManifestExtension>,
    #[serde(rename = "publicApis", default)]
    pub publicApis: Vec<ToolPkgRegisteredFunctionHook>,
}

#[derive(Clone, Debug, Serialize, Deserialize)]
pub enum ToolPkgMainRegistrationParseResult {
    Success {
        registration: ToolPkgMainRegistration,
    },
    Failure {
        message: String,
    },
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgContainerRuntime {
    #[serde(rename = "packageName")]
    pub packageName: String,
    #[serde(rename = "displayName")]
    pub displayName: LocalizedText,
    pub description: LocalizedText,
    pub version: String,
    #[serde(rename = "apiVersion")]
    pub apiVersion: String,
    #[serde(default, skip_serializing_if = "Option::is_none")]
    pub supportedPlatforms: Option<Vec<String>>,
    /// Marks a plugin as deprecated without changing activation or dependencies.
    #[serde(default)]
    pub deprecated: bool,
    /// Identifies the recommended successor by its exact ToolPkg ID.
    #[serde(default)]
    pub replacement: Option<String>,
    #[serde(rename = "publicApi", default)]
    pub publicApi: Option<String>,
    #[serde(rename = "publicApis", default)]
    pub publicApis: Vec<ToolPkgRegisteredFunctionHook>,
    pub requires: Vec<ToolPkgManifestRequirement>,
    /// Suspends these containers and their dependents while this container is executable.
    #[serde(default)]
    pub suspends: Vec<String>,
    /// Public API providers that may be absent or disabled without blocking this package.
    #[serde(rename = "optional_requires", default)]
    pub optionalRequires: Vec<ToolPkgManifestRequirement>,
    #[serde(rename = "dependencyIssues", default)]
    pub dependencyIssues: Vec<ToolPkgDependencyIssue>,
    #[serde(rename = "manifestExtensions", default)]
    pub manifestExtensions: BTreeMap<String, Value>,
    pub author: Vec<String>,
    #[serde(rename = "mainEntry")]
    pub mainEntry: String,
    /// Retains each declared theme template for capability consumers.
    #[serde(default)]
    pub themes: Vec<ToolPkgManifestTheme>,
    #[serde(default)]
    pub license: Option<String>,
    #[serde(rename = "sourceType")]
    pub sourceType: ToolPkgSourceType,
    #[serde(rename = "sourcePath")]
    pub sourcePath: String,
    pub subpackages: Vec<ToolPkgSubpackageRuntime>,
    pub resources: Vec<ToolPkgResourceRuntime>,
    #[serde(rename = "wasmModules")]
    pub wasmModules: Vec<ToolPkgWasmModuleRuntime>,
    /// Retains the legacy runtime field while workflow template semantics live in manifest extensions.
    #[serde(rename = "workflowTemplates")]
    pub workflowTemplates: Vec<ToolPkgWorkflowTemplateRuntime>,
    #[serde(rename = "workspaceTemplates")]
    pub workspaceTemplates:
        Vec<crate::toolpkg::ToolPkgTemplateModels::ToolPkgWorkspaceTemplateRuntime>,
    #[serde(rename = "uiModules")]
    pub uiModules: Vec<ToolPkgUiModuleRuntime>,
    #[serde(rename = "uiRoutes")]
    pub uiRoutes: Vec<ToolPkgUiRouteRuntime>,
    #[serde(rename = "chatComposerSlots")]
    pub chatComposerSlots: Vec<ToolPkgChatComposerSlotRuntime>,
    #[serde(rename = "navigationEntries")]
    pub navigationEntries: Vec<ToolPkgNavigationEntryRuntime>,
    #[serde(rename = "desktopWidgets")]
    pub desktopWidgets: Vec<ToolPkgDesktopWidgetRuntime>,
    #[serde(rename = "appLifecycleHooks")]
    pub appLifecycleHooks: Vec<ToolPkgAppLifecycleHookRuntime>,
    #[serde(rename = "messageProcessingPlugins")]
    pub messageProcessingPlugins: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "xmlRenderPlugins")]
    pub xmlRenderPlugins: Vec<ToolPkgTagFunctionHookRuntime>,
    #[serde(rename = "inputMenuTogglePlugins")]
    pub inputMenuTogglePlugins: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "chatInputHooks")]
    pub chatInputHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "chatViewHooks")]
    pub chatViewHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "chatMessageHooks")]
    pub chatMessageHooks: Vec<ToolPkgFunctionHookRuntime>,
    /// Contains validated text transformation handlers in registration order.
    #[serde(rename = "messageTransformHooks")]
    pub messageTransformHooks: Vec<ToolPkgFunctionHookRuntime>,
    /// Contains validated native display-program preparation handlers.
    #[serde(default)]
    pub messageStreamTransforms: Vec<ToolPkgFunctionHookRuntime>,
    /// Retains the actual exported creation handler validated at package registration.
    #[serde(rename = "chatLifecycleHooks")]
    pub chatLifecycleHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "chatMessageMenuItems")]
    pub chatMessageMenuItems: Vec<ToolPkgChatMessageMenuItemRuntime>,
    #[serde(rename = "chatRuntimeHooks")]
    pub chatRuntimeHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "chatResponseHooks", default)]
    pub chatResponseHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "hostEventHooks")]
    pub hostEventHooks: Vec<ToolPkgHostEventHookRuntime>,
    #[serde(rename = "toolLifecycleHooks")]
    pub toolLifecycleHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(default)]
    pub toolPermissionHooks: Vec<ToolPkgFunctionHookRuntime>,
    /// The manifest's `network.tls_profiles`: whether this package's HTTP calls may name a TLS profile.
    #[serde(rename = "networkTlsProfiles", default)]
    pub networkTlsProfiles: bool,
    #[serde(rename = "promptInputHooks")]
    pub promptInputHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "promptHistoryHooks")]
    pub promptHistoryHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "promptEstimateHistoryHooks")]
    pub promptEstimateHistoryHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "systemPromptComposeHooks")]
    pub systemPromptComposeHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "toolPromptComposeHooks")]
    pub toolPromptComposeHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "promptFinalizeHooks")]
    pub promptFinalizeHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "promptEstimateFinalizeHooks")]
    pub promptEstimateFinalizeHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "summaryGenerateHooks")]
    pub summaryGenerateHooks: Vec<ToolPkgFunctionHookRuntime>,
    #[serde(rename = "coreCommands")]
    pub coreCommands: Vec<ToolPkgCoreCommandRuntime>,
    #[serde(rename = "aiProviders")]
    pub aiProviders: Vec<ToolPkgAiProviderRuntime>,
    #[serde(rename = "manifestExtensionHandlers", default)]
    pub manifestExtensionHandlers: Vec<ToolPkgRegisteredManifestExtension>,
    #[serde(rename = "logoResource")]
    pub logoResource: Option<ToolPkgResourceRuntime>,
    #[serde(rename = "marketOrigin", default)]
    pub marketOrigin: Option<ToolPkgMarketOrigin>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgLoadResult {
    #[serde(rename = "containerPackage")]
    pub containerPackage: ToolPackage,
    #[serde(rename = "subpackagePackages")]
    pub subpackagePackages: Vec<ToolPackage>,
    #[serde(rename = "containerRuntime")]
    pub containerRuntime: ToolPkgContainerRuntime,
    #[serde(rename = "marketOrigin", default)]
    pub marketOrigin: Option<ToolPkgMarketOrigin>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgManifest {
    #[serde(rename = "schema_version", default = "defaultSchemaVersion")]
    pub schemaVersion: i32,
    #[serde(rename = "toolpkg_id")]
    pub toolpkgId: String,
    #[serde(default)]
    pub version: String,
    #[serde(rename = "api_version", default = "defaultToolPkgApiVersionText")]
    pub apiVersion: String,
    #[serde(rename = "supported_platforms", default, skip_serializing_if = "Option::is_none")]
    pub supportedPlatforms: Option<Vec<String>>,
    /// Marks a plugin as deprecated without changing activation or dependencies.
    #[serde(default)]
    pub deprecated: bool,
    /// Identifies the recommended successor by its exact ToolPkg ID.
    #[serde(default)]
    pub replacement: Option<String>,
    /// Names the self-contained TypeScript client distributed to dependent packages.
    #[serde(rename = "public_api", default)]
    pub publicApi: Option<String>,
    #[serde(default)]
    pub requires: Vec<ToolPkgManifestRequirement>,
    /// Declares containers temporarily excluded by this package's working environment.
    #[serde(default)]
    pub suspends: Vec<String>,
    /// Public API providers that may be absent or disabled without blocking this package.
    #[serde(rename = "optional_requires", default)]
    pub optionalRequires: Vec<ToolPkgManifestRequirement>,
    #[serde(default)]
    pub main: String,
    #[serde(rename = "display_name", default)]
    pub displayName: LocalizedText,
    #[serde(default)]
    pub description: LocalizedText,
    #[serde(default, deserialize_with = "deserializeStringOrStringList")]
    pub author: Vec<String>,
    #[serde(default)]
    pub logo: Option<String>,
    /// References an agreement text distributed inside this ToolPkg archive.
    #[serde(default)]
    pub license: Option<String>,
    #[serde(rename = "enabled_by_default", default = "defaultEnabledByDefault")]
    pub enabledByDefault: bool,
    #[serde(rename = "market_only", default)]
    pub marketOnly: bool,
    /// Restricts installation to one explicit device or space scope.
    #[serde(rename = "installation_scope", default)]
    pub installationScope: Option<crate::javascript::ToolPkgConfigScope>,
    #[serde(default)]
    pub subpackages: Vec<ToolPkgManifestSubpackage>,
    /// Declares theme templates alongside the other ToolPkg capabilities.
    #[serde(default)]
    pub themes: Vec<ToolPkgManifestTheme>,
    #[serde(default)]
    pub resources: Vec<ToolPkgManifestResource>,
    #[serde(rename = "wasm_modules", alias = "wasmModules", default)]
    pub wasmModules: Vec<ToolPkgManifestWasmModule>,
    #[serde(rename = "workspace_templates", default)]
    pub workspaceTemplates: Vec<ToolPkgManifestWorkspaceTemplate>,
    /// Network capabilities beyond plain HTTP that the package asks for.
    #[serde(default)]
    pub network: Option<ToolPkgManifestNetwork>,
    #[serde(flatten)]
    pub extensionFields: BTreeMap<String, Value>,
}

/// The network capabilities a package declares in its manifest.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgManifestNetwork {
    /// Lets the package's `http_request` calls name a TLS profile (`tls_profile`): the
    /// ClientHello of another program's TLS client, which the Host then presents.
    #[serde(rename = "tls_profiles", default)]
    pub tlsProfiles: bool,
}

/// Describes one unsatisfied prerequisite declared by a ToolPkg manifest.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[allow(non_snake_case)]
pub struct ToolPkgDependencyIssue {
    pub id: String,
    pub code: String,
    pub requiredMinVersion: Option<String>,
    pub requiredMaxVersion: Option<String>,
    pub installedVersion: Option<String>,
    pub enabled: bool,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgManifestRequirement {
    pub id: String,
    #[serde(default)]
    pub description: String,
    #[serde(rename = "min_version", default)]
    pub minVersion: Option<String>,
    #[serde(rename = "max_version", default)]
    pub maxVersion: Option<String>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgManifestSubpackage {
    pub id: String,
    pub entry: String,
}

/// Describes one declarative theme contributed by a ToolPkg container.
#[derive(Clone, Debug, Default, Serialize, Deserialize)]
#[serde(deny_unknown_fields)]
pub struct ToolPkgManifestTheme {
    pub id: String,
    pub path: String,
    pub preview: String,
    #[serde(default)]
    pub files: Vec<operit_plugin_theme::ManifestFile>,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgManifestResource {
    pub key: String,
    pub path: String,
    #[serde(default)]
    pub mime: String,
}

#[derive(Clone, Debug, Default, Serialize, Deserialize)]
pub struct ToolPkgManifestWasmModule {
    pub id: String,
    pub path: String,
    #[serde(default)]
    pub exports: Vec<String>,
    #[serde(rename = "source_language", alias = "sourceLanguage", default)]
    pub sourceLanguage: String,
    #[serde(default)]
    pub abi: String,
}

#[derive(Clone, Debug, Default)]
pub struct ToolPkgEntryIndex {
    pub entryNames: BTreeSet<String>,
    entryNamesByNormalizedLowercase: BTreeMap<String, String>,
}

impl ToolPkgEntryIndex {
    /// Returns whether an archive entry exists after path normalization.
    #[allow(non_snake_case)]
    pub fn containsEntry(&self, rawPath: &str) -> bool {
        self.resolveEntryName(rawPath).is_some()
    }

    /// Resolves a normalized archive path to its original entry name.
    #[allow(non_snake_case)]
    pub fn resolveEntryName(&self, rawPath: &str) -> Option<String> {
        let normalizedPath = ToolPkgArchiveParser::normalizeZipEntryPath(rawPath)?;
        self.entryNamesByNormalizedLowercase
            .get(&normalizedPath.to_ascii_lowercase())
            .cloned()
    }

    /// Returns whether the index contains entries below a directory path.
    #[allow(non_snake_case)]
    pub fn containsEntriesUnderDirectory(&self, rawDirectoryPath: &str) -> bool {
        let normalizedDirectoryPath =
            match ToolPkgArchiveParser::normalizeResourcePath(rawDirectoryPath) {
                Some(value) => value,
                None => return false,
            };
        let prefix = format!("{}/", normalizedDirectoryPath.trim_end_matches('/'));
        self.entryNames.iter().any(|entryName| {
            entryName
                .to_ascii_lowercase()
                .starts_with(&prefix.to_ascii_lowercase())
        })
    }
}

#[derive(Clone, Debug)]
pub struct ToolPkgManifestPreview {
    pub entryName: String,
    pub manifest: ToolPkgManifest,
}

pub struct ToolPkgParser;

pub struct ToolPkgArchiveParser;

impl ToolPkgArchiveParser {
    /// Reads activation metadata before touching executable entries or their resource payloads.
    #[allow(non_snake_case)]
    pub fn readToolPkgManifest(archiveBytes: &[u8]) -> Result<ToolPkgManifest, String> {
        let mut archive = zip::ZipArchive::new(Cursor::new(archiveBytes))
            .map_err(|error| error.to_string())?;
        let index = Self::buildZipEntryIndex(&mut archive);
        let entry = findManifestEntry(&index.entryNames).ok_or("ToolPkg manifest is missing")?;
        let text = Self::readZipEntryText(&mut archive, &index, &entry)
            .ok_or("Cannot read ToolPkg manifest")?;
        let manifest = parseToolPkgManifest(&text, &entry)?;
        if manifest.toolpkgId.trim().is_empty() {
            return Err("manifest.toolpkg_id is required".into());
        }
        Ok(manifest)
    }

    /// Reads installed-package metadata without evaluating scripts or inflating unrelated resources.
    #[allow(non_snake_case)]
    pub fn readToolPkgCatalog(
        archiveBytes: &[u8],
        sourceType: ToolPkgSourceType,
        sourcePath: &str,
        isBuiltIn: bool,
    ) -> Result<ToolPkgLoadResult, String> {
        let mut archive = zip::ZipArchive::new(Cursor::new(archiveBytes))
            .map_err(|error| error.to_string())?;
        let index = Self::buildZipEntryIndex(&mut archive);
        let preview = Self::indexedManifest(&mut archive, &index)?;
        Self::indexedCatalog(&mut archive, &index, &preview, sourceType, sourcePath, isBuiltIn)
    }

    /// Reads the manifest from the captured index and preserves validation diagnostics.
    pub(super) fn indexedManifest<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>, index: &ToolPkgEntryIndex,
    ) -> Result<ToolPkgManifestPreview, String> {
        let entry = findManifestEntry(&index.entryNames).ok_or("ToolPkg manifest is missing")?;
        let text = Self::readZipEntryText(archive, index, &entry).ok_or("Cannot read ToolPkg manifest")?;
        let manifest = parseIndexedToolPkgManifest(&text, &entry, index)?;
        Ok(ToolPkgManifestPreview { entryName: entry, manifest })
    }

    /// Validates the catalog without reopening the ZIP or rebuilding its entry map.
    pub(super) fn indexedCatalog<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>, index: &ToolPkgEntryIndex, preview: &ToolPkgManifestPreview,
        sourceType: ToolPkgSourceType, sourcePath: &str, isBuiltIn: bool,
    ) -> Result<ToolPkgLoadResult, String> {
        let entry = &preview.entryName;
        let manifest = preview.manifest.clone();
        if manifest.toolpkgId.trim().is_empty() {
            return Err("manifest.toolpkg_id is required".into());
        }
        let apiVersion = requireSupportedToolPkgApiVersion(&manifest.apiVersion)?;
        let mut requires = normalizeRequirements("manifest.requires", &manifest.requires)?;
        let optionalRequires = normalizeRequirements("manifest.optional_requires", &manifest.optionalRequires)?;
        if optionalRequires.iter().any(|optional| requires.iter().any(|required| required.id.eq_ignore_ascii_case(&optional.id))) {
            return Err("A dependency cannot appear in both requires and optional_requires".to_string());
        }
        applyCompatibilityRequirements(apiVersion, &manifest.toolpkgId, &mut requires)?;
        let base = entry.rsplit_once('/').map(|(base, _)| base).unwrap_or("");
        let mut subpackagePackages = Vec::new();
        let mut subpackages = Vec::new();
        for child in &manifest.subpackages {
            if child.id.trim().is_empty() || child.entry.trim().is_empty() {
                return Err("ToolPkg subpackage id and entry are required".into());
            }
            let path = Self::resolveManifestRelativeZipEntryPath(base, &child.entry)
                .ok_or("Invalid subpackage entry")?;
            let source = Self::readZipEntryText(archive, index, &path)
                .ok_or_else(|| format!("Cannot read subpackage entry: {}", child.entry))?;
            let metadata = crate::JsPackageLoader::JsPackageLoader::extract_metadata(&source);
            let package = crate::JsPackageLoader::JsPackageLoader::parse_metadata_with_default_api_version(&metadata, "", &apiVersion.to_string())?;
            let displayName = if hasLocalizedTextContent(&package.display_name) {
                package.display_name.clone()
            } else {
                localizedTextOf(&package.name)
            };
            subpackages.push(ToolPkgSubpackageRuntime {
                packageName: child.id.trim().into(),
                containerPackageName: manifest.toolpkgId.clone(),
                subpackageId: child.id.trim().into(),
                entryPath: path,
                displayName,
                description: package.description.clone(),
                enabledByDefault: package.enabled_by_default,
                toolCount: package.tools.len(),
            });
            subpackagePackages.push(ToolPackage {
                name: child.id.trim().into(), api_version: apiVersion.to_string(), is_built_in: isBuiltIn, ..package
            });
        }
        let resources = manifest.resources.iter().map(|resource| {
            Ok(ToolPkgResourceRuntime {
                key: resource.key.clone(),
                path: Self::resolveManifestRelativeResourcePath(base, &resource.path)
                    .ok_or("Invalid resource path")?,
                mime: resource.mime.clone(),
            })
        }).collect::<Result<Vec<_>, String>>()?;
        let logoResource = resolveLogoResource(manifest.logo.as_deref(), &resources)?;
        let displayName = if hasLocalizedTextContent(&manifest.displayName) {
            manifest.displayName.clone()
        } else {
            localizedTextOf(&manifest.toolpkgId)
        };
        let description = if hasLocalizedTextContent(&manifest.description) {
            manifest.description.clone()
        } else {
            displayName.clone()
        };
        let mut manifestExtensions = manifest.extensionFields.clone();
        if let Some(scope) = manifest.installationScope {
            manifestExtensions.insert("installation_scope".into(),
                serde_json::to_value(scope).map_err(|error| error.to_string())?);
        }
        let mainEntry = if manifest.main.is_empty() {
            String::new()
        } else {
            Self::resolveManifestRelativeZipEntryPath(base, &manifest.main)
                .ok_or("Invalid manifest.main path")?
        };
        let marketOrigin = if manifest.main.is_empty() {
            manifest.extensionFields.get("market_origin")
                .map(|value| serde_json::from_value::<ToolPkgMarketOrigin>(value.clone()))
                .transpose().map_err(|error| error.to_string())?
        } else if matches!(sourceType, ToolPkgSourceType::MARKET | ToolPkgSourceType::EXTERNAL) {
            let source = Self::readZipEntryText(archive, index, &mainEntry)
                .ok_or("Cannot read marketplace provenance from main entry")?;
            crate::toolpkg::ToolPkgProtection::readMainScriptMarketOrigin(&source, &manifest.toolpkgId)?
        } else {
            None
        };
        if manifest.main.is_empty() {
            if let Some(origin) = &marketOrigin {
                if origin.toolpkgId != manifest.toolpkgId || origin.version != manifest.version || origin.author != manifest.author {
                    return Err("ToolPkg market origin differs from its manifest".into());
                }
            }
        }
        Ok(ToolPkgLoadResult {
            containerPackage: ToolPackage {
                api_version: apiVersion.to_string(),
                supported_platforms: manifest.supportedPlatforms.clone(),
                name: manifest.toolpkgId.clone(), display_name: displayName.clone(),
                description: description.clone(), author: manifest.author.clone(),
                enabled_by_default: manifest.enabledByDefault, is_built_in: isBuiltIn,
                category: "ToolPkg".into(), ..Default::default()
            },
            subpackagePackages,
            containerRuntime: ToolPkgContainerRuntime {
                packageName: manifest.toolpkgId, displayName, description,
                version: manifest.version, apiVersion: apiVersion.to_string(), requires, optionalRequires,
                supportedPlatforms: manifest.supportedPlatforms,
                deprecated: manifest.deprecated,
                replacement: manifest.replacement,
                suspends: manifest.suspends,
                author: manifest.author, sourceType, sourcePath: sourcePath.into(),
                mainEntry, subpackages, resources, logoResource, manifestExtensions,
                themes: manifest.themes, license: manifest.license,
                marketOrigin: marketOrigin.clone(), ..Default::default()
            },
            marketOrigin,
        })
    }

    /// Reads installation restrictions before any registration script can create scoped data.
    #[allow(non_snake_case)]
    pub fn readInstallationScope(archiveBytes: &[u8]) -> Result<Option<crate::javascript::ToolPkgConfigScope>, String> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(archiveBytes))
            .map_err(|error| error.to_string())?;
        let index = Self::buildZipEntryIndex(&mut archive);
        let entry = findManifestEntry(&index.entryNames).ok_or("ToolPkg manifest is missing")?;
        let text = Self::readZipEntryText(&mut archive, &index, &entry).ok_or("Cannot read ToolPkg manifest")?;
        Ok(parseToolPkgManifest(&text, &entry)?.installationScope)
    }

    /// Resolves ordinary ToolPkg metadata once and validates its declared theme templates.
    #[allow(non_snake_case)]
    pub fn readThemeTemplates(archiveBytes: &[u8]) -> Result<Vec<operit_plugin_theme::ValidatedThemeTemplate>, String> {
        let mut archive = zip::ZipArchive::new(std::io::Cursor::new(archiveBytes)).map_err(|error| error.to_string())?;
        let index = Self::buildZipEntryIndex(&mut archive);
        let preview = Self::readToolPkgManifestPreview(&mut archive, &index).ok_or("ToolPkg manifest is missing or invalid")?;
        Self::indexedThemeTemplates(&mut archive, &index, &preview, archiveBytes)
    }

    /// Uses the same archive for template validation and script registration.
    pub(super) fn indexedThemeTemplates<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>, index: &ToolPkgEntryIndex,
        preview: &ToolPkgManifestPreview, bytes: &[u8],
    ) -> Result<Vec<operit_plugin_theme::ValidatedThemeTemplate>, String> {
        let text = Self::readZipEntryText(archive, index, &preview.entryName).ok_or("Cannot read ToolPkg manifest")?;
        let value = parseToolPkgManifestValue(&text, &preview.entryName)?;
        operit_plugin_theme::validate_indexed_theme_templates(archive, bytes, &preview.entryName, text.as_bytes(), &value)
            .map_err(|error| error.to_string())
    }

    /// Parses and validates a ToolPkg container from an indexed archive source.
    #[allow(non_snake_case)]
    pub async fn parseToolPkgFromIndexedEntries<
        FReadEntryText,
        FReadEntryProtectionHeader,
        FParseJsPackage,
        FParseMainRegistration,
        FRegistration,
        FReportPackageLoadError,
    >(
        entryIndex: &ToolPkgEntryIndex,
        mut readEntryText: FReadEntryText,
        mut readEntryProtectionHeader: FReadEntryProtectionHeader,
        sourceType: ToolPkgSourceType,
        sourcePath: &str,
        isBuiltIn: bool,
        mut parseJsPackage: FParseJsPackage,
        mut parseMainRegistration: FParseMainRegistration,
        mut reportPackageLoadError: FReportPackageLoadError,
    ) -> Result<ToolPkgLoadResult, String>
    where
        FReadEntryText: FnMut(&str) -> Option<String>,
        FReadEntryProtectionHeader: FnMut(&str) -> Option<Vec<u8>>,
        FParseJsPackage: FnMut(&str, &str, &mut dyn FnMut(String, String)) -> Option<ToolPackage>,
        FParseMainRegistration: FnMut(String, String, String, String, Vec<String>) -> FRegistration,
        FRegistration: std::future::Future<Output = ToolPkgMainRegistrationParseResult>,
        FReportPackageLoadError: FnMut(String, String),
    {
        let manifestEntryName = findManifestEntry(&entryIndex.entryNames)
            .ok_or_else(|| "manifest.hjson or manifest.json not found".to_string())?;
        let manifestText = readEntryText(&manifestEntryName)
            .ok_or_else(|| "Failed to read manifest entry".to_string())?;
        let manifest = parseIndexedToolPkgManifest(&manifestText, &manifestEntryName, entryIndex)?;
        let apiVersion = requireSupportedToolPkgApiVersion(&manifest.apiVersion)?;
        let apiVersionText = apiVersion.to_string();
        let mut requires = normalizeRequirements("manifest.requires", &manifest.requires)?;
        let optionalRequires = normalizeRequirements("manifest.optional_requires", &manifest.optionalRequires)?;
        if optionalRequires.iter().any(|optional| requires.iter().any(|required| required.id.eq_ignore_ascii_case(&optional.id))) {
            return Err("A dependency cannot appear in both requires and optional_requires".to_string());
        }
        applyCompatibilityRequirements(apiVersion, &manifest.toolpkgId, &mut requires)?;
        validateProtectedEntryPolicy(
            &manifest,
            &manifestEntryName,
            entryIndex,
            &mut readEntryProtectionHeader,
            &sourceType,
        )?;
        let manifestBasePath = manifestEntryName
            .rsplit_once('/')
            .map(|(base, _)| base.to_string())
            .unwrap_or_default();

        if manifest.toolpkgId.trim().is_empty() {
            return Err("manifest.toolpkg_id is required".to_string());
        }
        let publicApi = match manifest.publicApi.as_deref() {
            Some(path) => {
                if path != path.trim() || path.starts_with('/') || path.starts_with('\\') || path.split(['/', '\\']).any(|part| part == ".." || part.contains(':')) {
                    return Err("manifest.public_api must be a safe relative file path".to_string());
                }
                let normalized = Self::resolveManifestRelativeZipEntryPath(&manifestBasePath, path)
                    .ok_or_else(|| "manifest.public_api must be a safe relative file path".to_string())?;
                if !normalized.ends_with(".ts") || !entryIndex.containsEntry(&normalized) {
                    return Err(format!("manifest.public_api must reference an existing TypeScript file: {path}"));
                }
                let source = readEntryText(&normalized)
                    .ok_or_else(|| format!("Cannot read manifest.public_api: {path}"))?;
                if source.trim().is_empty() {
                    return Err("manifest.public_api must not be empty".to_string());
                }
                Some(normalized)
            }
            None => None,
        };
        let mut themeIds = BTreeSet::new();
        for theme in &manifest.themes {
            if theme.id.trim().is_empty() || theme.id.contains(':') || !themeIds.insert(theme.id.clone()) {
                return Err("manifest.themes requires unique nonempty ids".to_string());
            }
            for path in [&theme.path, &theme.preview] {
                validateDeclaredPackagePath(path)?;
                let entry = Self::resolveManifestRelativeZipEntryPath(&manifestBasePath, path)
                    .ok_or_else(|| "Theme resources must use safe relative paths".to_string())?;
                if !entryIndex.containsEntry(&entry) {
                    return Err(format!("Cannot find theme resource '{path}'"));
                }
            }
        }
        let (normalizedMainEntry, mainScriptText) = if manifest.main.is_empty() {
            if publicApi.is_some() || !manifest.subpackages.is_empty() {
                return Err("Script APIs and subpackages require manifest.main".to_string());
            }
            (String::new(), None)
        } else {
            let entry = Self::resolveManifestRelativeZipEntryPath(&manifestBasePath, &manifest.main)
                .ok_or_else(|| "manifest.main must be a safe relative path".to_string())?;
            if !entryIndex.containsEntry(&entry) {
                return Err(format!("Cannot find manifest.main entry '{}'", manifest.main));
            }
            let source = readEntryText(&entry)
                .ok_or_else(|| format!("Failed to read manifest.main entry '{}'", manifest.main))?;
            (entry, Some(source))
        };

        let mut subpackagePackages = Vec::new();
        let mut subpackageRuntimes = Vec::new();
        for subpackage in &manifest.subpackages {
            let rawSubpackageId = subpackage.id.trim();
            let subpackageErrorKey = if rawSubpackageId.is_empty() {
                format!("{}:unknown_subpackage", manifest.toolpkgId)
            } else {
                rawSubpackageId.to_string()
            };

            if rawSubpackageId.is_empty() {
                reportPackageLoadError(
                    subpackageErrorKey,
                    format!("{sourcePath}: subpackage.id is required"),
                );
                continue;
            }
            if subpackage.entry.trim().is_empty() {
                reportPackageLoadError(
                    subpackageErrorKey,
                    format!("{sourcePath}: subpackage.entry is required for '{rawSubpackageId}'"),
                );
                continue;
            }

            let normalizedSubpackageId = rawSubpackageId.to_string();
            let packageName = normalizedSubpackageId.clone();
            let result = (|| {
                let normalizedSubpackageEntry =
                    Self::resolveManifestRelativeZipEntryPath(&manifestBasePath, &subpackage.entry)
                        .ok_or_else(|| {
                            format!("Invalid subpackage entry '{}'", subpackage.entry)
                        })?;
                let jsContent = readEntryText(&normalizedSubpackageEntry).ok_or_else(|| {
                    format!("Cannot find subpackage entry '{}'", subpackage.entry)
                })?;
                let mut parserErrorReporter = |_: String, error: String| {
                    reportPackageLoadError(
                        packageName.clone(),
                        format!("{sourcePath}:{}: {error}", subpackage.entry),
                    );
                };
                let parsedPackage = parseJsPackage(&jsContent, &apiVersionText, &mut parserErrorReporter)
                    .ok_or_else(|| {
                        format!("Failed to parse subpackage script '{}'", subpackage.entry)
                    })?;
                let resolvedDescription = parsedPackage.description.clone();
                let resolvedDisplayName = if hasLocalizedTextContent(&parsedPackage.display_name) {
                    parsedPackage.display_name.clone()
                } else {
                    localizedTextOf(&parsedPackage.name)
                };
                let normalizedPackage = ToolPackage {
                    api_version: apiVersionText.clone(),
                    name: packageName.clone(),
                    is_built_in: isBuiltIn,
                    ..parsedPackage
                };
                let runtime = ToolPkgSubpackageRuntime {
                    packageName: packageName.clone(),
                    containerPackageName: manifest.toolpkgId.clone(),
                    subpackageId: normalizedSubpackageId.clone(),
                    entryPath: normalizedSubpackageEntry,
                    displayName: resolvedDisplayName,
                    description: resolvedDescription,
                    enabledByDefault: normalizedPackage.enabled_by_default,
                    toolCount: normalizedPackage.tools.len(),
                };
                Ok::<(ToolPackage, ToolPkgSubpackageRuntime), String>((normalizedPackage, runtime))
            })();
            match result {
                Ok((package, runtime)) => {
                    subpackagePackages.push(package);
                    subpackageRuntimes.push(runtime);
                }
                Err(error) => {
                    reportPackageLoadError(
                        packageName,
                        format!("{sourcePath}:{}: {error}", subpackage.entry),
                    );
                }
            }
        }

        if !manifest.subpackages.is_empty() && subpackagePackages.is_empty() {
            return Err(format!(
                "No valid subpackages were loaded from toolpkg '{}'",
                manifest.toolpkgId
            ));
        }

        let mut resources = Vec::new();
        for resource in &manifest.resources {
            if resource.key.trim().is_empty() {
                return Err("resource.key is required".to_string());
            }
            if resource.path.trim().is_empty() {
                return Err(format!(
                    "resource.path is required for key '{}'",
                    resource.key
                ));
            }
            let normalizedPath =
                Self::resolveManifestRelativeResourcePath(&manifestBasePath, &resource.path)
                    .ok_or_else(|| format!("Invalid resource path: {}", resource.path))?;
            if Self::isDirectoryResourceMime(Some(&resource.mime)) {
                if !entryIndex.containsEntriesUnderDirectory(&normalizedPath) {
                    return Err(format!(
                        "Cannot find resource directory '{}'",
                        resource.path
                    ));
                }
            } else if !entryIndex.containsEntry(&normalizedPath) {
                return Err(format!("Cannot find resource path '{}'", resource.path));
            }
            resources.push(ToolPkgResourceRuntime {
                key: resource.key.clone(),
                path: normalizedPath,
                mime: resource.mime.clone(),
            });
        }

        let resourceByKey = resources
            .iter()
            .map(|resource| (resource.key.to_ascii_lowercase(), resource))
            .collect::<BTreeMap<_, _>>();
        let logoResource = resolveLogoResource(manifest.logo.as_deref(), &resources)?;

        let mut wasmModuleIds = BTreeSet::new();
        let mut wasmModules = Vec::new();
        for (index, module) in manifest.wasmModules.iter().enumerate() {
            let id = module.id.trim().to_string();
            if id.is_empty() {
                return Err(format!("wasm_modules[{index}].id is required"));
            }
            if !wasmModuleIds.insert(id.to_ascii_lowercase()) {
                return Err(format!("Duplicate wasm module id: {id}"));
            }
            let path = module.path.trim();
            if path.is_empty() {
                return Err(format!("wasm_modules[{index}].path is required"));
            }
            let normalizedPath = Self::resolveManifestRelativeZipEntryPath(&manifestBasePath, path)
                .ok_or_else(|| format!("Invalid wasm module path: {path}"))?;
            let extension = normalizedPath
                .rsplit_once('.')
                .map(|(_, extension)| extension.to_ascii_lowercase())
                .unwrap_or_default();
            if extension != "wasm" {
                return Err(format!(
                    "wasm_modules[{index}].path must reference a .wasm file"
                ));
            }
            if !entryIndex.containsEntry(&normalizedPath) {
                return Err(format!("Cannot find wasm module path '{path}'"));
            }
            let sourceLanguage = module.sourceLanguage.trim().to_string();
            if sourceLanguage.is_empty() {
                return Err(format!("wasm_modules[{index}].source_language is required"));
            }
            let abi = module.abi.trim().to_ascii_lowercase();
            if abi.is_empty() {
                return Err(format!("wasm_modules[{index}].abi is required"));
            }
            if abi != "scalar" && abi != "memory" {
                return Err(format!("wasm_modules[{index}].abi is unsupported: {abi}"));
            }
            let mut exportNames = BTreeSet::new();
            let mut exports = Vec::new();
            for (exportIndex, exportName) in module.exports.iter().enumerate() {
                let exportName = exportName.trim().to_string();
                if exportName.is_empty() {
                    return Err(format!(
                        "wasm_modules[{index}].exports[{exportIndex}] is required"
                    ));
                }
                if !exportNames.insert(exportName.clone()) {
                    return Err(format!(
                        "Duplicate wasm export '{exportName}' in module '{id}'"
                    ));
                }
                exports.push(exportName);
            }
            if exports.is_empty() {
                return Err(format!("wasm_modules[{index}].exports is required"));
            }
            wasmModules.push(ToolPkgWasmModuleRuntime {
                id,
                path: normalizedPath,
                exports,
                sourceLanguage,
                abi,
            });
        }

        let mut workspaceTemplateIds = BTreeSet::new();
        let mut workspaceTemplates = Vec::new();
        for (index, template) in manifest.workspaceTemplates.iter().enumerate() {
            let templateId = template.id.trim().to_string();
            if templateId.is_empty() {
                return Err(format!("workspace_templates[{index}].id is required"));
            }
            if !workspaceTemplateIds.insert(templateId.to_ascii_lowercase()) {
                return Err(format!("Duplicate workspace template id: {templateId}"));
            }
            let resourceKey = template.resource_key.trim().to_string();
            if resourceKey.is_empty() {
                return Err(format!(
                    "workspace_templates[{index}].resource_key is required"
                ));
            }
            let resource = resourceByKey.get(&resourceKey.to_ascii_lowercase()).ok_or_else(|| {
                format!("workspace_templates[{index}].resource_key not found in manifest.resources: {resourceKey}")
            })?;
            if !Self::isDirectoryResourceMime(Some(&resource.mime)) {
                return Err(format!(
                    "workspace_templates[{index}].resource_key must reference a directory resource: {resourceKey}"
                ));
            }
            workspaceTemplates.push(ToolPkgWorkspaceTemplateRuntime {
                id: templateId,
                display_name: template.display_name.clone(),
                description: template.description.clone(),
                resource_key: resource.key.clone(),
                project_type: template.project_type.trim().to_string(),
            });
        }

        let containerDisplayName = if hasLocalizedTextContent(&manifest.displayName) {
            manifest.displayName.clone()
        } else {
            localizedTextOf(&manifest.toolpkgId)
        };
        let mainRegistration = match mainScriptText {
            None => {
                let marketOrigin = manifest.extensionFields.get("market_origin")
                    .map(|value| serde_json::from_value::<ToolPkgMarketOrigin>(value.clone()))
                    .transpose().map_err(|error| error.to_string())?;
                if let Some(origin) = &marketOrigin {
                    if origin.toolpkgId != manifest.toolpkgId || origin.version != manifest.version || origin.author != manifest.author {
                        return Err("Declarative ToolPkg market origin differs from its manifest".to_string());
                    }
                }
                ToolPkgMainRegistration { marketOrigin, ..Default::default() }
            },
            Some(source) => match parseMainRegistration(
                source,
                manifest.toolpkgId.clone(),
                normalizedMainEntry.clone(),
                apiVersionText.clone(),
                subpackagePackages
                    .iter()
                    .flat_map(|package| package.env.iter().map(|variable| variable.name.clone()))
                    .collect::<Vec<_>>(),
            ).await {
                ToolPkgMainRegistrationParseResult::Success { registration } => registration,
                ToolPkgMainRegistrationParseResult::Failure { message } => {
                    return Err(format!("Failed to parse main registration from '{}': {message}", manifest.main));
                }
            },
        };

        if !mainRegistration.publicApis.is_empty() && publicApi.is_none() {
            return Err("registerApi requires manifest.public_api".to_string());
        }
        let mut publicApiNames = BTreeSet::new();
        for api in &mainRegistration.publicApis {
            if !publicApiNames.insert(api.id.clone()) {
                return Err(format!("Duplicate public API: {}", api.id));
            }
        }
        let mut registeredUiRoutes = Vec::new();
        for module in &mainRegistration.toolboxUiModules {
            registeredUiRoutes.push(ToolPkgRegisteredUiRoute {
                id: module.id.clone(),
                routeId: buildToolPkgRouteId(&manifest.toolpkgId, &module.id),
                runtime: module.runtime.clone(),
                screen: module.screen.clone(),
                screenExport: module.screenExport.clone(),
                title: module.title.clone(),
                keepAlive: module.keepAlive,
            });
        }
        registeredUiRoutes.extend(mainRegistration.uiRoutes.clone());

        let mut registeredNavigationEntries = Vec::new();
        for (index, module) in mainRegistration.toolboxUiModules.iter().enumerate() {
            registeredNavigationEntries.push(ToolPkgRegisteredNavigationEntry {
                id: format!("toolbox_{}", module.id),
                routeId: Some(buildToolPkgRouteId(&manifest.toolpkgId, &module.id)),
                surface: TOOLPKG_NAV_SURFACE_TOOLBOX.to_string(),
                title: module.title.clone(),
                order: index as i32,
                ..Default::default()
            });
        }
        registeredNavigationEntries.extend(mainRegistration.navigationEntries.clone());

        let mut uiModules = Vec::new();
        let mut uiRoutes = Vec::new();
        let mut uiModuleIds = BTreeSet::new();
        let mut routeIds = BTreeSet::new();
        for (index, module) in registeredUiRoutes.iter().enumerate() {
            let id = module.id.trim().to_string();
            if id.is_empty() {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_UI_ROUTE}[{index}].id is required"
                ));
            }
            if !uiModuleIds.insert(id.to_ascii_lowercase()) {
                return Err(format!("Duplicate toolpkg ui route id: {id}"));
            }
            let runtimeName = module.runtime.trim();
            let runtimeName = if runtimeName.is_empty() {
                TOOLPKG_RUNTIME_COMPOSE_DSL.to_string()
            } else {
                runtimeName.to_string()
            };
            let routeId = module.routeId.trim().to_string();
            if routeId.is_empty() {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_UI_ROUTE}[{index}].route is required"
                ));
            }
            if !routeIds.insert(routeId.to_ascii_lowercase()) {
                return Err(format!("Duplicate toolpkg route id: {routeId}"));
            }
            let normalizedScreenPath =
                Self::normalizeZipEntryPath(&module.screen).ok_or_else(|| {
                    format!(
                        "{TOOLPKG_REGISTRATION_UI_ROUTE}[{index}].screen is invalid: {}",
                        module.screen
                    )
                })?;
            if !entryIndex.containsEntry(&normalizedScreenPath) {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_UI_ROUTE}[{index}].screen not found: {}",
                    module.screen
                ));
            }
            uiModules.push(ToolPkgUiModuleRuntime {
                id: id.clone(),
                runtime: runtimeName.clone(),
                screen: normalizedScreenPath.clone(),
                screenExport: module.screenExport.clone(),
                title: module.title.clone(),
                keepAlive: module.keepAlive,
            });
            uiRoutes.push(ToolPkgUiRouteRuntime {
                id,
                routeId,
                runtime: runtimeName,
                screen: normalizedScreenPath,
                screenExport: module.screenExport.clone(),
                title: module.title.clone(),
                keepAlive: module.keepAlive,
            });
        }

        let mut manifestExtensions = manifest.extensionFields.clone();
        if let Some(scope) = manifest.installationScope {
            manifestExtensions.insert("installation_scope".to_string(), serde_json::to_value(scope)
                .map_err(|error| error.to_string())?);
        }
        if !manifest.workspaceTemplates.is_empty() {
            manifestExtensions.insert(
                "workspace_templates".to_string(),
                serde_json::to_value(&manifest.workspaceTemplates)
                    .map_err(|error| format!("workspace_templates cannot be serialized: {error}"))?,
            );
        }

        let mut chatComposerSlots = Vec::new();
        let mut chatComposerSlotIds = BTreeSet::new();
        for (index, contribution) in mainRegistration.chatComposerSlots.iter().enumerate() {
            let id = contribution.id.trim().to_string();
            let slot = contribution.slot.trim().to_ascii_lowercase();
            if id.is_empty() {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_CHAT_COMPOSER_SLOT}[{index}].id is required"
                ));
            }
            if !chatComposerSlotIds.insert(id.to_ascii_lowercase()) {
                return Err(format!("Duplicate ToolPkg chat composer slot id: {id}"));
            }
            if slot != TOOLPKG_CHAT_COMPOSER_SLOT_ABOVE_INPUT {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_CHAT_COMPOSER_SLOT}[{index}].slot is unsupported: {slot}"
                ));
            }
            let screen = Self::normalizeZipEntryPath(&contribution.screen).ok_or_else(|| {
                format!(
                    "{TOOLPKG_REGISTRATION_CHAT_COMPOSER_SLOT}[{index}].screen is invalid: {}",
                    contribution.screen
                )
            })?;
            if !entryIndex.containsEntry(&screen) {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_CHAT_COMPOSER_SLOT}[{index}].screen not found: {}",
                    contribution.screen
                ));
            }
            chatComposerSlots.push(ToolPkgChatComposerSlotRuntime {
                id,
                slot,
                screen,
                screenExport: contribution.screenExport.clone(),
                order: contribution.order,
                keepAlive: contribution.keepAlive,
            });
        }

        let mut navigationEntries = Vec::new();
        let mut navigationEntryIds = BTreeSet::new();
        for (index, entry) in registeredNavigationEntries.iter().enumerate() {
            let id = entry.id.trim().to_string();
            let routeId = entry.routeId.clone().unwrap_or_default().trim().to_string();
            let surface = entry.surface.clone();
            requireToolPkgNavigationSurface(&surface).map_err(|error| {
                format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].surface {error}")
            })?;
            if surface == TOOLPKG_NAV_SURFACE_CHAT_ATTACHMENTS || isToolPkgEmbeddedUiSurface(&surface) {
                if entry.action.is_some() {
                    return Err(format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].action is unsupported for {surface}"));
                }
                if routeId.is_empty() {
                    return Err(format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].route is required for {surface}"));
                }
            }
            if isToolPkgEmbeddedUiSurface(&surface) {
                if !routeId.starts_with(&format!("toolpkg:{}:ui:", manifest.toolpkgId)) {
                    return Err(format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].route must belong to this package for {surface}: {routeId}"));
                }
                let matching = uiRoutes.iter().filter(|route| route.routeId == routeId).collect::<Vec<_>>();
                if matching.is_empty() {
                    return Err(format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].route not found: {routeId}"));
                }
                if matching.len() != 1 {
                    return Err(format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].route is duplicated for {surface}: {routeId}"));
                }
                if matching[0].runtime != TOOLPKG_RUNTIME_COMPOSE_DSL {
                    return Err(format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].route must use compose_dsl for {surface}: {routeId}"));
                }
            }
            if id.is_empty() {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].id is required"
                ));
            }
            if !navigationEntryIds.insert(id.to_ascii_lowercase()) {
                return Err(format!("Duplicate toolpkg navigation entry id: {id}"));
            }
            if routeId.is_empty() && entry.action.is_none() {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].route or action is required"
                ));
            }
            if !routeId.is_empty()
                && !uiRoutes
                    .iter()
                    .any(|route| route.routeId == routeId)
            {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[{index}].route not found: {routeId}"
                ));
            }
            navigationEntries.push(ToolPkgNavigationEntryRuntime {
                id,
                routeId,
                params: entry.params.clone(),
                surface,
                title: entry.title.clone(),
                action: entry.action.clone(),
                icon: entry.icon.clone(),
                order: entry.order,
            });
        }

        let desktopWidgets = validateDesktopWidgets(&mainRegistration, &uiRoutes)?;
        let appLifecycleHooks = validateFunctionHooksWithEvent(
            &mainRegistration.appLifecycleHooks,
            TOOLPKG_REGISTRATION_APP_LIFECYCLE_HOOK,
        )?;
        let messageProcessingPlugins = validateFunctionHooks(
            &mainRegistration.messageProcessingPlugins,
            TOOLPKG_REGISTRATION_MESSAGE_PROCESSING_PLUGIN,
        )?;
        let xmlRenderPlugins = validateTagFunctionHooks(
            &mainRegistration.xmlRenderPlugins,
            TOOLPKG_REGISTRATION_XML_RENDER_PLUGIN,
        )?;
        let inputMenuTogglePlugins = validateFunctionHooks(
            &mainRegistration.inputMenuTogglePlugins,
            TOOLPKG_REGISTRATION_INPUT_MENU_TOGGLE_PLUGIN,
        )?;
        let chatInputHooks = validateFunctionHooks(
            &mainRegistration.chatInputHooks,
            TOOLPKG_REGISTRATION_CHAT_INPUT_HOOK,
        )?;
        let chatViewHooks = validateFunctionHooks(
            &mainRegistration.chatViewHooks,
            TOOLPKG_REGISTRATION_CHAT_VIEW_HOOK,
        )?;
        if mainRegistration.chatLifecycleHooks.len() > 1 {
            return Err(format!("Duplicate chat lifecycle hook owner: {}", manifest.toolpkgId));
        }
        let chatLifecycleHooks = validateFunctionHooks(
            &mainRegistration.chatLifecycleHooks,
            TOOLPKG_REGISTRATION_CHAT_LIFECYCLE_HOOK,
        )?;
        let chatMessageHooks = validateFunctionHooks(
            &mainRegistration.chatMessageHooks,
            TOOLPKG_REGISTRATION_CHAT_MESSAGE_HOOK,
        )?;
        let messageTransformHooks = validateFunctionHooks(
            &mainRegistration.messageTransformHooks,
            TOOLPKG_REGISTRATION_MESSAGE_TRANSFORM_HOOK,
        )?;
        let messageStreamTransforms = validateFunctionHooks(
            &mainRegistration.messageStreamTransforms,
            TOOLPKG_REGISTRATION_MESSAGE_STREAM_TRANSFORM,
        )?;
        let chatMessageMenuItems =
            validateChatMessageMenuItems(&mainRegistration.chatMessageMenuItems, entryIndex)?;
        let chatRuntimeHooks = validateFunctionHooks(
            &mainRegistration.chatRuntimeHooks,
            TOOLPKG_REGISTRATION_CHAT_RUNTIME_HOOK,
        )?;
        let chatResponseHooks = validateFunctionHooks(
            &mainRegistration.chatResponseHooks,
            TOOLPKG_REGISTRATION_CHAT_RESPONSE_HOOK,
        )?;
        let hostEventHooks = validateHostEventHooks(
            &mainRegistration.hostEventHooks,
            TOOLPKG_REGISTRATION_HOST_EVENT_HOOK,
        )?;
        let toolLifecycleHooks = validateFunctionHooks(
            &mainRegistration.toolLifecycleHooks,
            TOOLPKG_REGISTRATION_TOOL_LIFECYCLE_HOOK,
        )?;
        let toolPermissionHooks = validateFunctionHooks(
            &mainRegistration.toolPermissionHooks,
            TOOLPKG_REGISTRATION_TOOL_PERMISSION_HOOK,
        )?;
        let promptInputHooks = validateFunctionHooks(
            &mainRegistration.promptInputHooks,
            TOOLPKG_REGISTRATION_PROMPT_INPUT_HOOK,
        )?;
        let promptHistoryHooks = validateFunctionHooks(
            &mainRegistration.promptHistoryHooks,
            TOOLPKG_REGISTRATION_PROMPT_HISTORY_HOOK,
        )?;
        let promptEstimateHistoryHooks = validateFunctionHooks(
            &mainRegistration.promptEstimateHistoryHooks,
            TOOLPKG_REGISTRATION_PROMPT_ESTIMATE_HISTORY_HOOK,
        )?;
        let systemPromptComposeHooks = validateFunctionHooks(
            &mainRegistration.systemPromptComposeHooks,
            TOOLPKG_REGISTRATION_SYSTEM_PROMPT_COMPOSE_HOOK,
        )?;
        let toolPromptComposeHooks = validateFunctionHooks(
            &mainRegistration.toolPromptComposeHooks,
            TOOLPKG_REGISTRATION_TOOL_PROMPT_COMPOSE_HOOK,
        )?;
        let promptFinalizeHooks = validateFunctionHooks(
            &mainRegistration.promptFinalizeHooks,
            TOOLPKG_REGISTRATION_PROMPT_FINALIZE_HOOK,
        )?;
        let promptEstimateFinalizeHooks = validateFunctionHooks(
            &mainRegistration.promptEstimateFinalizeHooks,
            TOOLPKG_REGISTRATION_PROMPT_ESTIMATE_FINALIZE_HOOK,
        )?;
        let summaryGenerateHooks = validateFunctionHooks(
            &mainRegistration.summaryGenerateHooks,
            TOOLPKG_REGISTRATION_SUMMARY_GENERATE_HOOK,
        )?;
        let coreCommands = validateCoreCommands(&mainRegistration.coreCommands)?;
        let aiProviders = validateAiProviders(&mainRegistration.aiProviders, &manifest.toolpkgId)?;

        let containerDescription = if hasLocalizedTextContent(&manifest.description) {
            manifest.description.clone()
        } else if hasLocalizedTextContent(&manifest.displayName) {
            manifest.displayName.clone()
        } else {
            localizedTextOf(&manifest.toolpkgId)
        };
        let containerPackage = ToolPackage {
            api_version: apiVersionText.clone(),
            supported_platforms: manifest.supportedPlatforms.clone(),
            name: manifest.toolpkgId.clone(),
            description: containerDescription.clone(),
            tools: Vec::new(),
            is_built_in: isBuiltIn,
            enabled_by_default: manifest.enabledByDefault,
            display_name: containerDisplayName.clone(),
            category: "ToolPkg".to_string(),
            author: manifest.author.clone(),
            ..Default::default()
        };
        let runtime = ToolPkgContainerRuntime {
            packageName: manifest.toolpkgId.clone(),
            displayName: containerDisplayName,
            description: containerDescription,
            version: manifest.version.clone(),
            apiVersion: apiVersionText,
            supportedPlatforms: manifest.supportedPlatforms,
            deprecated: manifest.deprecated,
            replacement: manifest.replacement,
            publicApi,
            publicApis: mainRegistration.publicApis.clone(),
            requires,
            suspends: manifest.suspends.clone(),
            optionalRequires,
            dependencyIssues: Vec::new(),
            manifestExtensions,
            author: manifest.author.clone(),
            mainEntry: normalizedMainEntry,
            themes: manifest.themes.clone(),
            license: manifest.license.clone(),
            sourceType,
            sourcePath: sourcePath.to_string(),
            subpackages: subpackageRuntimes,
            resources,
            wasmModules,
            workflowTemplates: Vec::new(),
            workspaceTemplates,
            uiModules,
            uiRoutes,
            chatComposerSlots,
            navigationEntries,
            desktopWidgets,
            appLifecycleHooks,
            messageProcessingPlugins,
            xmlRenderPlugins,
            inputMenuTogglePlugins,
            chatInputHooks,
            chatViewHooks,
            chatMessageHooks,
            messageTransformHooks,
            messageStreamTransforms,
            chatLifecycleHooks,
            chatMessageMenuItems,
            chatRuntimeHooks,
            chatResponseHooks,
            hostEventHooks,
            toolLifecycleHooks,
            toolPermissionHooks,
            networkTlsProfiles: manifest.network.as_ref().is_some_and(|network| network.tlsProfiles),
            promptInputHooks,
            promptHistoryHooks,
            promptEstimateHistoryHooks,
            systemPromptComposeHooks,
            toolPromptComposeHooks,
            promptFinalizeHooks,
            promptEstimateFinalizeHooks,
            summaryGenerateHooks,
            coreCommands,
            aiProviders,
            manifestExtensionHandlers: mainRegistration.manifestExtensions,
            logoResource,
            marketOrigin: mainRegistration.marketOrigin.clone(),
        };
        Ok(ToolPkgLoadResult {
            containerPackage,
            subpackagePackages,
            containerRuntime: runtime,
            marketOrigin: mainRegistration.marketOrigin,
        })
    }

    /// Builds a normalized entry index from an open ZIP archive.
    #[allow(non_snake_case)]
    pub fn buildZipEntryIndex<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>,
    ) -> ToolPkgEntryIndex {
        let mut normalizedEntryNames = BTreeSet::new();
        let mut entryNamesByNormalizedLowercase = BTreeMap::new();
        for index in 0..archive.len() {
            let Ok(entry) = archive.by_index(index) else {
                continue;
            };
            if entry.is_dir() {
                continue;
            }
            let Some(normalizedName) = Self::normalizeZipEntryPath(entry.name()) else {
                continue;
            };
            normalizedEntryNames.insert(normalizedName.clone());
            let key = normalizedName.to_ascii_lowercase();
            entryNamesByNormalizedLowercase
                .entry(key)
                .or_insert_with(|| entry.name().to_string());
        }
        ToolPkgEntryIndex {
            entryNames: normalizedEntryNames,
            entryNamesByNormalizedLowercase,
        }
    }

    /// Builds a normalized entry index from an extracted ToolPkg directory.
    #[allow(non_snake_case)]
    pub fn buildDirectoryEntryIndex(
        filesystem: &VisualFileSystem,
        rootDir: &str,
    ) -> ToolPkgEntryIndex {
        let mut normalizedEntryNames = BTreeSet::new();
        let mut entryNamesByNormalizedLowercase = BTreeMap::new();
        let Ok(rootInfo) = filesystem.fileExists(rootDir) else {
            return ToolPkgEntryIndex::default();
        };
        if !rootInfo.exists || !rootInfo.isDirectory {
            return ToolPkgEntryIndex::default();
        }
        collectDirectoryEntryIndex(
            filesystem,
            rootDir,
            rootDir,
            &mut normalizedEntryNames,
            &mut entryNamesByNormalizedLowercase,
        );
        ToolPkgEntryIndex {
            entryNames: normalizedEntryNames,
            entryNamesByNormalizedLowercase,
        }
    }

    /// Normalizes a ZIP entry path and rejects unsafe traversal segments.
    #[allow(non_snake_case)]
    pub fn normalizeZipEntryPath(rawPath: &str) -> Option<String> {
        let normalized = rawPath
            .replace('\\', "/")
            .trim()
            .trim_start_matches('/')
            .to_string();
        if normalized.trim().is_empty() || normalized.contains("..") {
            return None;
        }
        Some(normalized)
    }

    /// Resolves a path relative to the ToolPkg manifest entry.
    #[allow(non_snake_case)]
    pub fn resolveManifestRelativeZipEntryPath(
        manifestBasePath: &str,
        rawPath: &str,
    ) -> Option<String> {
        let normalized = Self::normalizeZipEntryPath(rawPath)?;
        if manifestBasePath.trim().is_empty() {
            return Some(normalized);
        }
        Self::normalizeZipEntryPath(&format!("{manifestBasePath}/{normalized}"))
    }

    /// Normalizes a resource path used by ToolPkg runtime APIs.
    #[allow(non_snake_case)]
    pub fn normalizeResourcePath(rawPath: &str) -> Option<String> {
        let normalized = Self::normalizeZipEntryPath(rawPath)?;
        let trimmed = normalized.trim_end_matches('/').to_string();
        if trimmed.is_empty() {
            return None;
        }
        Some(trimmed)
    }

    /// Resolves a resource path relative to the ToolPkg manifest entry.
    #[allow(non_snake_case)]
    pub fn resolveManifestRelativeResourcePath(
        manifestBasePath: &str,
        rawPath: &str,
    ) -> Option<String> {
        let normalized = Self::normalizeResourcePath(rawPath)?;
        if manifestBasePath.trim().is_empty() {
            return Some(normalized);
        }
        Self::normalizeResourcePath(&format!("{manifestBasePath}/{normalized}"))
    }

    /// Returns whether a resource MIME type represents a directory archive.
    #[allow(non_snake_case)]
    pub fn isDirectoryResourceMime(mime: Option<&str>) -> bool {
        matches!(
            mime.unwrap_or_default()
                .trim()
                .to_ascii_lowercase()
                .as_str(),
            "vnd.android.document/directory" | "inode/directory" | "application/x-directory"
        )
    }

    /// Reads one indexed ZIP entry as UTF-8 text.
    #[allow(non_snake_case)]
    pub fn readZipEntryText<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>,
        entryIndex: &ToolPkgEntryIndex,
        rawPath: &str,
    ) -> Option<String> {
        let archiveEntryName = entryIndex.resolveEntryName(rawPath)?;
        let mut entry = archive.by_name(&archiveEntryName).ok()?;
        let mut bytes = Vec::new();
        std::io::Read::read_to_end(&mut entry, &mut bytes).ok()?;
        crate::toolpkg::ToolPkgProtection::decodeUtf8(&bytes).ok()
    }

    /// Reads at most one fixed-size protection header from an indexed ZIP entry.
    #[allow(non_snake_case)]
    pub fn readZipEntryPrefix<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>,
        entryIndex: &ToolPkgEntryIndex,
        rawPath: &str,
        byteCount: usize,
    ) -> Option<Vec<u8>> {
        let archiveEntryName = entryIndex.resolveEntryName(rawPath)?;
        let mut entry = archive.by_name(&archiveEntryName).ok()?;
        let mut bytes = vec![0u8; byteCount];
        let mut offset = 0usize;
        while offset < bytes.len() {
            let count = std::io::Read::read(&mut entry, &mut bytes[offset..]).ok()?;
            if count == 0 {
                break;
            }
            offset += count;
        }
        bytes.truncate(offset);
        Some(bytes)
    }

    /// Reads the ToolPkg manifest entry and returns the parsed manifest plus entry path.
    #[allow(non_snake_case)]
    pub fn readToolPkgManifestPreview<R: std::io::Read + std::io::Seek>(
        archive: &mut zip::ZipArchive<R>,
        entryIndex: &ToolPkgEntryIndex,
    ) -> Option<ToolPkgManifestPreview> {
        Self::indexedManifest(archive, entryIndex).ok()
    }

    /// Reads one indexed directory entry as UTF-8 text.
    #[allow(non_snake_case)]
    pub fn readDirectoryEntryText(
        filesystem: &VisualFileSystem,
        rootDir: &str,
        entryIndex: &ToolPkgEntryIndex,
        rawPath: &str,
    ) -> Option<String> {
        let relativePath = entryIndex.resolveEntryName(rawPath)?;
        let bytes = filesystem
            .readFileBytes(&joinToolPkgHostPath(rootDir, &relativePath))
            .ok()?;
        crate::toolpkg::ToolPkgProtection::decodeUtf8(&bytes).ok()
    }

    /// Extracts normalized ToolPkg entries from an external ZIP file.
    #[allow(non_snake_case)]
    pub fn extractZipEntriesFromExternal(
        filesystem: &VisualFileSystem,
        zipFilePath: &str,
        destinationDir: &str,
    ) -> bool {
        let Ok(bytes) = filesystem.readFileBytes(zipFilePath) else {
            return false;
        };
        Self::extractZipEntriesFromReader(Cursor::new(bytes), filesystem, destinationDir)
    }

    /// Extracts normalized ToolPkg entries from embedded archive bytes.
    #[allow(non_snake_case)]
    pub fn extractZipEntriesFromAssetBytes(
        bytes: &[u8],
        filesystem: &VisualFileSystem,
        destinationDir: &str,
    ) -> bool {
        Self::extractZipEntriesFromReader(Cursor::new(bytes), filesystem, destinationDir)
    }

    /// Extracts normalized ToolPkg entries from a generic seekable reader.
    #[allow(non_snake_case)]
    fn extractZipEntriesFromReader<R: std::io::Read + std::io::Seek>(
        reader: R,
        filesystem: &VisualFileSystem,
        destinationDir: &str,
    ) -> bool {
        let Ok(mut archive) = zip::ZipArchive::new(reader) else {
            return false;
        };
        for index in 0..archive.len() {
            let Ok(mut entry) = archive.by_index(index) else {
                return false;
            };
            if entry.is_dir() {
                continue;
            }
            let Some(normalizedEntry) = Self::normalizeZipEntryPath(entry.name()) else {
                continue;
            };
            let mut content = Vec::new();
            if std::io::Read::read_to_end(&mut entry, &mut content).is_err() {
                return false;
            }
            if filesystem
                .writeFileBytes(
                    &joinToolPkgHostPath(destinationDir, &normalizedEntry),
                    &content,
                )
                .is_err()
            {
                return false;
            }
        }
        true
    }
}

#[allow(non_snake_case)]
/// Keeps the parser signature stable while ToolPkg artifacts use standard ZIP entries.
fn validateProtectedEntryPolicy<FReadEntryProtectionHeader>(
    _manifest: &ToolPkgManifest,
    _manifestEntryName: &str,
    _entryIndex: &ToolPkgEntryIndex,
    _readEntryProtectionHeader: &mut FReadEntryProtectionHeader,
    _sourceType: &ToolPkgSourceType,
) -> Result<(), String>
where
    FReadEntryProtectionHeader: FnMut(&str) -> Option<Vec<u8>>,
{
    Ok(())
}

#[allow(non_snake_case)]
/// Validates desktop widgets against declared UI routes.
fn validateDesktopWidgets(
    registration: &ToolPkgMainRegistration,
    uiRoutes: &[ToolPkgUiRouteRuntime],
) -> Result<Vec<ToolPkgDesktopWidgetRuntime>, String> {
    let mut desktopWidgets = Vec::new();
    let mut desktopWidgetIds = BTreeSet::new();
    for (index, widget) in registration.desktopWidgets.iter().enumerate() {
        let id = widget.id.trim().to_string();
        let routeId = widget.routeId.trim().to_string();
        let renderRouteId = widget.renderRouteId.trim().to_string();
        if id.is_empty() {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_DESKTOP_WIDGET}[{index}].id is required"
            ));
        }
        if !desktopWidgetIds.insert(id.to_ascii_lowercase()) {
            return Err(format!("Duplicate toolpkg desktop widget id: {id}"));
        }
        if routeId.is_empty() {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_DESKTOP_WIDGET}[{index}].route is required"
            ));
        }
        if !uiRoutes
            .iter()
            .any(|route| route.routeId.eq_ignore_ascii_case(&routeId))
        {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_DESKTOP_WIDGET}[{index}].route not found: {routeId}"
            ));
        }
        if renderRouteId.is_empty() {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_DESKTOP_WIDGET}[{index}].render is required"
            ));
        }
        if !uiRoutes
            .iter()
            .any(|route| route.routeId.eq_ignore_ascii_case(&renderRouteId))
        {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_DESKTOP_WIDGET}[{index}].render not found: {renderRouteId}"
            ));
        }
        desktopWidgets.push(ToolPkgDesktopWidgetRuntime {
            id,
            routeId,
            renderRouteId,
            title: widget.title.clone(),
            subtitle: widget.subtitle.clone(),
            description: widget.description.clone(),
            icon: widget.icon.clone(),
            order: widget.order,
        });
    }
    Ok(desktopWidgets)
}

#[allow(non_snake_case)]
/// Validates function-based hook registrations and duplicate identifiers.
fn validateFunctionHooks(
    hooks: &[ToolPkgRegisteredFunctionHook],
    registryName: &str,
) -> Result<Vec<ToolPkgFunctionHookRuntime>, String> {
    let mut runtimes = Vec::new();
    let mut ids = BTreeSet::new();
    for (index, hook) in hooks.iter().enumerate() {
        let id = hook.id.trim().to_string();
        if id.is_empty() {
            return Err(format!("{registryName}[{index}].id is required"));
        }
        if !ids.insert(id.to_ascii_lowercase()) {
            return Err(format!(
                "Duplicate {} id: {id}",
                duplicateLabel(registryName)
            ));
        }
        let function = hook.function.trim().to_string();
        if function.is_empty() {
            return Err(format!("{registryName}[{index}].function is required"));
        }
        runtimes.push(ToolPkgFunctionHookRuntime {
            id,
            function,
            functionSource: hook.functionSource.clone(),
        });
    }
    Ok(runtimes)
}

#[allow(non_snake_case)]
/// Validates command registrations and produces executable runtime records.
fn validateCoreCommands(
    commands: &[ToolPkgRegisteredCoreCommand],
) -> Result<Vec<ToolPkgCoreCommandRuntime>, String> {
    let mut runtimes = Vec::new();
    let mut ids = BTreeSet::new();
    let mut names = BTreeSet::new();
    for (index, command) in commands.iter().enumerate() {
        let id = command.id.trim().to_string();
        if !ids.insert(id.to_ascii_lowercase()) {
            return Err(format!("Duplicate core command id: {id}"));
        }
        let name = command.name.trim().to_string();
        if name
            .chars()
            .any(|character| character == '/' || character.is_whitespace())
        {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_CORE_COMMAND}[{index}].name must not contain '/' or whitespace"
            ));
        }
        if !names.insert(name.to_ascii_lowercase()) {
            return Err(format!("Duplicate core command name: {name}"));
        }
        let args = command
            .args
            .iter()
            .enumerate()
            .map(|(argIndex, arg)| {
                let argName = arg.name.trim().to_string();
                if argName.is_empty() {
                    return Err(format!(
                        "{TOOLPKG_REGISTRATION_CORE_COMMAND}[{index}].args[{argIndex}].name is required"
                    ));
                }
                Ok(ToolPkgCommandArgRuntime {
                    name: argName,
                    required: arg.required,
                    options: arg.options.clone(),
                })
            })
            .collect::<Result<Vec<_>, String>>()?;
        runtimes.push(ToolPkgCoreCommandRuntime {
            id,
            name,
            title: command.title.clone(),
            description: command.description.clone(),
            usage: command.usage.trim().to_string(),
            args,
            function: command.function.trim().to_string(),
            functionSource: command.functionSource.clone(),
        });
    }
    Ok(runtimes)
}

#[allow(non_snake_case)]
/// Validates event-scoped function hook registrations.
fn validateFunctionHooksWithEvent(
    hooks: &[ToolPkgRegisteredAppLifecycleHook],
    registryName: &str,
) -> Result<Vec<ToolPkgAppLifecycleHookRuntime>, String> {
    let mut runtimes = Vec::new();
    let mut ids = BTreeSet::new();
    for (index, hook) in hooks.iter().enumerate() {
        let id = hook.id.trim().to_string();
        if id.is_empty() {
            return Err(format!("{registryName}[{index}].id is required"));
        }
        if !ids.insert(id.to_ascii_lowercase()) {
            return Err(format!("Duplicate app lifecycle hook id: {id}"));
        }
        let event = hook.event.trim().to_ascii_lowercase();
        let function = hook.function.trim().to_string();
        if event.is_empty() {
            return Err(format!("{registryName}[{index}].event is required"));
        }
        if function.is_empty() {
            return Err(format!("{registryName}[{index}].function is required"));
        }
        runtimes.push(ToolPkgAppLifecycleHookRuntime {
            id,
            event,
            function,
            functionSource: hook.functionSource.clone(),
        });
    }
    Ok(runtimes)
}

#[allow(non_snake_case)]
/// Validates host event hook declarations and trigger payloads.
fn validateHostEventHooks(
    hooks: &[ToolPkgRegisteredHostEventHook],
    registryName: &str,
) -> Result<Vec<ToolPkgHostEventHookRuntime>, String> {
    let mut runtimes = Vec::new();
    let mut ids = BTreeSet::new();
    for (index, hook) in hooks.iter().enumerate() {
        let id = hook.id.trim().to_string();
        if id.is_empty() {
            return Err(format!("{registryName}[{index}].id is required"));
        }
        if !ids.insert(id.to_ascii_lowercase()) {
            return Err(format!(
                "Duplicate {} id: {id}",
                duplicateLabel(registryName)
            ));
        }
        let source = hook.source.trim().to_string();
        if source.is_empty() {
            return Err(format!("{registryName}[{index}].source is required"));
        }
        let function = hook.function.trim().to_string();
        if function.is_empty() {
            return Err(format!("{registryName}[{index}].function is required"));
        }
        runtimes.push(ToolPkgHostEventHookRuntime {
            id,
            source,
            trigger: hook.trigger.clone(),
            function,
            functionSource: hook.functionSource.clone(),
            enabled: hook.enabled,
        });
    }
    Ok(runtimes)
}

#[allow(non_snake_case)]
/// Validates tag-scoped function hook registrations.
fn validateTagFunctionHooks(
    hooks: &[ToolPkgRegisteredTagFunctionHook],
    registryName: &str,
) -> Result<Vec<ToolPkgTagFunctionHookRuntime>, String> {
    let mut runtimes = Vec::new();
    let mut ids = BTreeSet::new();
    for (index, hook) in hooks.iter().enumerate() {
        let id = hook.id.trim().to_string();
        if id.is_empty() {
            return Err(format!("{registryName}[{index}].id is required"));
        }
        if !ids.insert(id.to_ascii_lowercase()) {
            return Err(format!(
                "Duplicate {} id: {id}",
                duplicateLabel(registryName)
            ));
        }
        let tag = hook.tag.trim().to_ascii_lowercase();
        let function = hook.function.trim().to_string();
        if tag.is_empty() {
            return Err(format!("{registryName}[{index}].tag is required"));
        }
        if function.is_empty() {
            return Err(format!("{registryName}[{index}].function is required"));
        }
        runtimes.push(ToolPkgTagFunctionHookRuntime {
            id,
            tag,
            function,
            functionSource: hook.functionSource.clone(),
        });
    }
    Ok(runtimes)
}

#[allow(non_snake_case)]
/// Validates chat message menu items and their optional dialog screens.
fn validateChatMessageMenuItems(
    items: &[ToolPkgRegisteredChatMessageMenuItem],
    entryIndex: &ToolPkgEntryIndex,
) -> Result<Vec<ToolPkgChatMessageMenuItemRuntime>, String> {
    let mut runtimes = Vec::new();
    let mut ids = BTreeSet::new();
    for (index, item) in items.iter().enumerate() {
        let id = item.id.trim().to_string();
        if id.is_empty() {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_CHAT_MESSAGE_MENU_ITEM}[{index}].id is required"
            ));
        }
        if !ids.insert(id.to_ascii_lowercase()) {
            return Err(format!("Duplicate chat message menu item id: {id}"));
        }
        let function = item.function.trim().to_string();
        if function.is_empty() {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_CHAT_MESSAGE_MENU_ITEM}[{index}].function is required"
            ));
        }
        let mut senders = Vec::new();
        let mut senderSet = BTreeSet::new();
        for sender in &item.senders {
            let normalized = sender.trim().to_ascii_lowercase();
            if normalized.is_empty() {
                continue;
            }
            if normalized != "user" && normalized != "ai" {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_CHAT_MESSAGE_MENU_ITEM}[{index}].senders contains unsupported sender: {normalized}"
                ));
            }
            if senderSet.insert(normalized.clone()) {
                senders.push(normalized);
            }
        }
        let dialog = match &item.dialog {
            Some(dialog) => {
                let normalizedScreenPath = ToolPkgArchiveParser::normalizeZipEntryPath(
                    &dialog.screen,
                )
                .ok_or_else(|| {
                    format!(
                        "{TOOLPKG_REGISTRATION_CHAT_MESSAGE_MENU_ITEM}[{index}].dialog.screen is invalid: {}",
                        dialog.screen
                    )
                })?;
                if !entryIndex.containsEntry(&normalizedScreenPath) {
                    return Err(format!(
                        "{TOOLPKG_REGISTRATION_CHAT_MESSAGE_MENU_ITEM}[{index}].dialog.screen not found: {}",
                        dialog.screen
                    ));
                }
                Some(ToolPkgChatMessageMenuDialogRuntime {
                    screen: normalizedScreenPath,
                    screenExport: dialog.screenExport.clone(),
                    title: dialog.title.clone(),
                })
            }
            None => None,
        };
        runtimes.push(ToolPkgChatMessageMenuItemRuntime {
            id,
            title: item.title.clone(),
            icon: item.icon.clone(),
            order: item.order,
            senders,
            function,
            functionSource: item.functionSource.clone(),
            dialog,
        });
    }
    Ok(runtimes)
}

#[allow(non_snake_case)]
/// Validates ToolPkg AI provider declarations and required handlers.
fn validateAiProviders(
    providers: &[ToolPkgRegisteredAiProvider],
    containerPackageName: &str,
) -> Result<Vec<ToolPkgAiProviderRuntime>, String> {
    if !providers.is_empty()
        && (containerPackageName.trim().is_empty()
            || containerPackageName.trim() != containerPackageName
            || containerPackageName.contains(':'))
    {
        return Err("AI provider container package identity is invalid for the toolpkg: namespace".to_string());
    }
    let mut runtimes = Vec::new();
    let mut ids = BTreeSet::new();
    for (index, provider) in providers.iter().enumerate() {
        let id = provider.id.trim().to_string();
        if id.is_empty() {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].id is required"
            ));
        }
        if id.contains(':') {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].id must not contain ':'"
            ));
        }
        if !ids.insert(id.to_lowercase()) {
            return Err(format!("Duplicate ai provider id: {id}"));
        }

        let displayName = {
            let value = provider.displayName.trim();
            if value.is_empty() { id.clone() } else { value.to_string() }
        };
        let displayNames = normalizedAiProviderLocaleMap(&provider.displayNames, &displayName);
        let category = provider.category.as_deref().unwrap_or("custom").trim().to_ascii_lowercase();
        let category = if category.is_empty() { "custom".to_string() } else { category };
        if !matches!(category.as_str(), "vendor" | "relay" | "local" | "custom") {
            return Err(format!(
                "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].category must be vendor, relay, local, or custom"
            ));
        }

        let mut endpointOptions = Vec::new();
        let mut endpoints = BTreeSet::new();
        for (option_index, option) in provider.endpointOptions.iter().enumerate() {
            let endpoint = option.endpoint.trim().to_string();
            let label = option.label.trim().to_string();
            if endpoint.is_empty() || label.is_empty() {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].endpointOptions[{option_index}] requires endpoint and label"
                ));
            }
            if !endpoints.insert(endpoint.clone()) {
                return Err(format!(
                    "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].endpointOptions contains duplicate endpoint: {endpoint}"
                ));
            }
            endpointOptions.push(ToolPkgAiProviderEndpointOption { endpoint, label });
        }

        let authMethods = match provider.authMethods.as_deref() {
            None => vec![ToolPkgAiProviderAuthMethod {
                id: "api_key".to_string(),
                kind: "api_key".to_string(),
                label: "API Key".to_string(),
                labels: BTreeMap::from([
                    ("en".to_string(), "API Key".to_string()),
                    ("fr".to_string(), "Clé API".to_string()),
                    ("zh".to_string(), "API 密钥".to_string()),
                ]),
                start: None,
                complete: None,
                refresh: None,
            }],
            Some(methods) => {
                if methods.is_empty() {
                    return Err(format!(
                        "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].authMethods must not be empty"
                    ));
                }
                let mut authIds = BTreeSet::new();
                let mut runtimes = Vec::with_capacity(methods.len());
                for (method_index, method) in methods.iter().enumerate() {
                    let methodId = method.id.trim().to_string();
                    if methodId.is_empty() || methodId.contains(':') {
                        return Err(format!(
                            "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].authMethods[{method_index}].id is required and must not contain ':'"
                        ));
                    }
                    if !authIds.insert(methodId.to_lowercase()) {
                        return Err(format!(
                            "Duplicate AI provider auth method id: {methodId}"
                        ));
                    }
                    let kind = method.kind.trim().to_ascii_lowercase();
                    if !matches!(kind.as_str(), "api_key" | "none" | "oauth" | "device_code") {
                        return Err(format!(
                            "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].authMethods[{method_index}].kind is unsupported: {kind}"
                        ));
                    }
                    let label = method.label.trim().to_string();
                    if label.is_empty() {
                        return Err(format!(
                            "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].authMethods[{method_index}].label is required"
                        ));
                    }
                    let hooksPresent = method.start.is_some() || method.complete.is_some() || method.refresh.is_some();
                    match kind.as_str() {
                        "oauth" | "device_code" if method.start.is_none() || method.complete.is_none() => {
                            return Err(format!(
                                "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].authMethods[{method_index}] requires start and complete hooks"
                            ));
                        }
                        "api_key" | "none" if hooksPresent => {
                            return Err(format!(
                                "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].authMethods[{method_index}] kind '{kind}' does not allow hooks"
                            ));
                        }
                        _ => {}
                    }
                    runtimes.push(ToolPkgAiProviderAuthMethod {
                        id: methodId,
                        kind,
                        label: label.clone(),
                        labels: normalizedAiProviderLocaleMap(&method.labels, &label),
                        start: method.start.as_ref().map(|handler| {
                            buildAiProviderHandler(index, "authMethods.start", handler)
                        }).transpose()?,
                        complete: method.complete.as_ref().map(|handler| {
                            buildAiProviderHandler(index, "authMethods.complete", handler)
                        }).transpose()?,
                        refresh: method.refresh.as_ref().map(|handler| {
                            buildAiProviderHandler(index, "authMethods.refresh", handler)
                        }).transpose()?,
                    });
                }
                runtimes
            }
        };

        runtimes.push(ToolPkgAiProviderRuntime {
            id: id.clone(),
            displayName,
            description: provider.description.trim().to_string(),
            category,
            displayNames,
            defaultEndpoint: provider.defaultEndpoint.trim().to_string(),
            endpointOptions,
            authMethods,
            listModelsHandler: buildAiProviderHandler(
                index,
                "listModels",
                &provider.listModelsHandler,
            )?,
            sendMessageHandler: buildAiProviderHandler(
                index,
                "sendMessage",
                &provider.sendMessageHandler,
            )?,
            testConnectionHandler: buildAiProviderHandler(
                index,
                "testConnection",
                &provider.testConnectionHandler,
            )?,
            calculateInputTokensHandler: buildAiProviderHandler(
                index,
                "calculateInputTokens",
                &provider.calculateInputTokensHandler,
            )?,
            usageHandler: match provider.usageHandler.as_ref() {
                Some(handler) => Some(buildAiProviderHandler(index, "usage", handler)?),
                None => None,
            },
            checkinHandler: match provider.checkinHandler.as_ref() {
                Some(handler) => Some(buildAiProviderHandler(index, "checkin", handler)?),
                None => None,
            },
        });
    }
    Ok(runtimes)
}

#[allow(non_snake_case)]
/// Completes the fixed provider locale set using the provider display name when a locale is empty.
fn normalizedAiProviderLocaleMap(
    localized: &BTreeMap<String, String>,
    displayName: &str,
) -> BTreeMap<String, String> {
    ["en", "fr", "zh", "ru"]
        .into_iter()
        .map(|language| {
            let value = localized.get(language).map(String::as_str).unwrap_or("").trim();
            (language.to_string(), if value.is_empty() { displayName.to_string() } else { value.to_string() })
        })
        .collect()
}

/// Plugin provider names preserve Russian declarations and cover the application locale set.
#[test]
fn provider_names_preserve_russian() {
    let names = normalizedAiProviderLocaleMap(&BTreeMap::from([("ru".into(), "Название".into())]), "Provider");
    assert_eq!(names["ru"], "Название");
    for locale in ["en", "fr", "ru", "zh"] { assert!(!names[locale].is_empty()); }
}

#[allow(non_snake_case)]
/// Builds one normalized AI provider handler from manifest fields.
fn buildAiProviderHandler(
    index: usize,
    fieldName: &str,
    handler: &ToolPkgRegisteredAiProviderHandler,
) -> Result<ToolPkgAiProviderHandlerRuntime, String> {
    let function = handler.function.trim().to_string();
    if function.is_empty() {
        return Err(format!(
            "{TOOLPKG_REGISTRATION_AI_PROVIDER}[{index}].{fieldName} is required"
        ));
    }
    Ok(ToolPkgAiProviderHandlerRuntime {
        function,
        functionSource: handler.functionSource.clone(),
    })
}

#[allow(non_snake_case)]
/// Normalizes ToolPkg manifest requirement declarations.
fn normalizeRequirements(
    fieldName: &str,
    requirements: &[ToolPkgManifestRequirement],
) -> Result<Vec<ToolPkgManifestRequirement>, String> {
    let mut normalized = Vec::new();
    let mut ids = BTreeSet::new();
    for (index, requirement) in requirements.iter().enumerate() {
        let id = requirement.id.trim().to_string();
        if id.is_empty() {
            return Err(format!("{fieldName}[{index}].id is required"));
        }
        if !ids.insert(id.to_ascii_lowercase()) {
            return Err(format!("{fieldName} cannot contain duplicate package IDs"));
        }
        let minVersion = normalizeRequirementVersion(
            fieldName,
            index,
            "min_version",
            requirement.minVersion.as_deref(),
        )?;
        let maxVersion = normalizeRequirementVersion(
            fieldName,
            index,
            "max_version",
            requirement.maxVersion.as_deref(),
        )?;
        normalized.push(ToolPkgManifestRequirement {
            id,
            description: requirement.description.trim().to_string(),
            minVersion,
            maxVersion,
        });
    }
    Ok(normalized)
}

/// Identifies the workflow provider required by admitted v1 contracts.
const V1_WORKFLOW_PREREQUISITE: &str = "com.operit.workflow";
/// Identifies the first workflow release exposing the compatibility API.
const V1_WORKFLOW_MIN_VERSION: &str = "0.2.0";
/// Identifies the role and memory provider required by admitted v1 contracts.
const V1_CHARACTER_PREREQUISITE: &str = "com.operit.character_cards";
/// Identifies the role provider release exposing the domain APIs used by v1.
const V1_CHARACTER_MIN_VERSION: &str = "0.1.0";

/// Adds explicit compatibility providers without relaxing authored version bounds.
#[allow(non_snake_case)]
fn applyCompatibilityRequirements(
    apiVersion: ToolPkgApiVersion,
    packageId: &str,
    requirements: &mut Vec<ToolPkgManifestRequirement>,
) -> Result<(), String> {
    if apiVersion.major != 1 {
        return Ok(());
    }
    for (provider, minimumVersion) in [
        (V1_WORKFLOW_PREREQUISITE, V1_WORKFLOW_MIN_VERSION),
        (V1_CHARACTER_PREREQUISITE, V1_CHARACTER_MIN_VERSION),
    ] {
        if packageId.trim().eq_ignore_ascii_case(provider) {
            return Err(format!("The compatibility provider {provider} must not itself use the v1 contract"));
        }
        let minimum = ToolPkgApiVersion::parse(minimumVersion)?;
        match requirements.iter_mut().find(|item| item.id.eq_ignore_ascii_case(provider)) {
            Some(requirement) => {
                let effectiveMinimum = match requirement.minVersion.as_deref() {
                    Some(value) => ToolPkgApiVersion::parse(value)?.max(minimum),
                    None => minimum,
                };
                if let Some(maximum) = requirement.maxVersion.as_deref() {
                    if ToolPkgApiVersion::parse(maximum)? < effectiveMinimum {
                        return Err(format!(
                            "v1 compatibility prerequisite {provider} version bounds conflict: >= {effectiveMinimum}, <= {maximum}"
                        ));
                    }
                }
                requirement.id = provider.to_string();
                requirement.minVersion = Some(effectiveMinimum.to_string());
            }
            None => requirements.push(ToolPkgManifestRequirement {
                id: provider.to_string(),
                description: "Required by the ToolPkg v1 compatibility contract".to_string(),
                minVersion: Some(minimumVersion.to_string()),
                maxVersion: None,
            }),
        }
    }
    Ok(())
}

#[allow(non_snake_case)]
/// Normalizes and validates one optional package version constraint.
fn normalizeRequirementVersion(
    fieldName: &str,
    index: usize,
    versionFieldName: &str,
    value: Option<&str>,
) -> Result<Option<String>, String> {
    let Some(value) = value else {
        return Ok(None);
    };
    let normalized = value.trim();
    if normalized.is_empty() {
        return Ok(None);
    }
    validatePackageVersionText(normalized)
        .map_err(|error| format!("{fieldName}[{index}].{versionFieldName} is invalid: {error}"))?;
    Ok(Some(normalized.to_string()))
}

#[allow(non_snake_case)]
/// Validates a major.minor.patch package version constraint.
fn validatePackageVersionText(value: &str) -> Result<(), String> {
    let parts = value.split('.').collect::<Vec<_>>();
    if parts.len() != 3 || parts.iter().any(|part| part.is_empty()) {
        return Err(format!(
            "Package version must use major.minor.patch format: '{value}'"
        ));
    }
    for part in parts {
        if !part.chars().all(|character| character.is_ascii_digit()) {
            return Err(format!(
                "Package version must use major.minor.patch format: '{value}'"
            ));
        }
        part.parse::<u32>().map_err(|_| {
            format!("Package version contains an out-of-range component: '{value}'")
        })?;
    }
    Ok(())
}

#[allow(non_snake_case)]
/// Resolves and validates the manifest logo resource.
fn resolveLogoResource(
    logoResourceKey: Option<&str>,
    resources: &[ToolPkgResourceRuntime],
) -> Result<Option<ToolPkgResourceRuntime>, String> {
    let key = logoResourceKey.map(str::trim).unwrap_or_default();
    if key.is_empty() {
        return Ok(None);
    }
    let resource = resources
        .iter()
        .find(|resource| resource.key.eq_ignore_ascii_case(key))
        .ok_or_else(|| format!("manifest.logo must reference an existing resource key: {key}"))?;
    if ToolPkgArchiveParser::isDirectoryResourceMime(Some(&resource.mime)) {
        return Err(format!(
            "manifest.logo must reference a file resource: {key}"
        ));
    }
    let extension = resource
        .path
        .rsplit_once('.')
        .map(|(_, extension)| extension.to_ascii_lowercase())
        .unwrap_or_default();
    let mime = resolveLogoMime(&resource.mime, &extension);
    if !isSupportedLogoExtension(&extension) && !isSupportedLogoMime(&mime) {
        return Err(format!(
            "manifest.logo must reference an SVG, PNG, JPEG or WebP resource: {key}"
        ));
    }
    let mut logoResource = resource.clone();
    logoResource.mime = mime;
    Ok(Some(logoResource))
}

#[allow(non_snake_case)]
/// Resolves the display MIME type for one validated ToolPkg logo resource.
fn resolveLogoMime(declaredMime: &str, extension: &str) -> String {
    let mime = declaredMime.trim().to_ascii_lowercase();
    match () {
        _ if mime == "image/svg+xml" || extension == "svg" => "image/svg+xml".to_string(),
        _ if mime == "image/png" || extension == "png" => "image/png".to_string(),
        _ if mime == "image/jpeg" || extension == "jpg" || extension == "jpeg" => {
            "image/jpeg".to_string()
        }
        _ if mime == "image/webp" || extension == "webp" => "image/webp".to_string(),
        _ => mime,
    }
}

#[allow(non_snake_case)]
/// Returns whether a file extension is accepted for ToolPkg logos.
fn isSupportedLogoExtension(extension: &str) -> bool {
    matches!(extension, "svg" | "png" | "jpg" | "jpeg" | "webp")
}

#[allow(non_snake_case)]
/// Returns whether a MIME type is accepted for ToolPkg logos.
fn isSupportedLogoMime(mime: &str) -> bool {
    matches!(
        mime,
        "image/svg+xml" | "image/png" | "image/jpeg" | "image/webp"
    )
}

#[allow(non_snake_case)]
/// Returns the human-readable label used for duplicate registration errors.
fn duplicateLabel(registryName: &str) -> &'static str {
    match registryName {
        TOOLPKG_REGISTRATION_MESSAGE_PROCESSING_PLUGIN => "message processing plugin",
        TOOLPKG_REGISTRATION_XML_RENDER_PLUGIN => "xml render plugin",
        TOOLPKG_REGISTRATION_INPUT_MENU_TOGGLE_PLUGIN => "input menu toggle plugin",
        TOOLPKG_REGISTRATION_CHAT_INPUT_HOOK => "chat input hook",
        TOOLPKG_REGISTRATION_CHAT_VIEW_HOOK => "chat view hook",
        TOOLPKG_REGISTRATION_CHAT_MESSAGE_HOOK => "chat message hook",
        TOOLPKG_REGISTRATION_CHAT_LIFECYCLE_HOOK => "chat lifecycle hook",
        TOOLPKG_REGISTRATION_CHAT_MESSAGE_MENU_ITEM => "chat message menu item",
        TOOLPKG_REGISTRATION_CHAT_RUNTIME_HOOK => "chat runtime hook",
        TOOLPKG_REGISTRATION_HOST_EVENT_HOOK => "host event hook",
        TOOLPKG_REGISTRATION_TOOL_LIFECYCLE_HOOK => "tool lifecycle hook",
        TOOLPKG_REGISTRATION_PROMPT_INPUT_HOOK => "prompt input hook",
        TOOLPKG_REGISTRATION_PROMPT_HISTORY_HOOK => "prompt history hook",
        TOOLPKG_REGISTRATION_PROMPT_ESTIMATE_HISTORY_HOOK => "prompt estimate history hook",
        TOOLPKG_REGISTRATION_SYSTEM_PROMPT_COMPOSE_HOOK => "system prompt compose hook",
        TOOLPKG_REGISTRATION_TOOL_PROMPT_COMPOSE_HOOK => "tool prompt compose hook",
        TOOLPKG_REGISTRATION_PROMPT_FINALIZE_HOOK => "prompt finalize hook",
        TOOLPKG_REGISTRATION_PROMPT_ESTIMATE_FINALIZE_HOOK => "prompt estimate finalize hook",
        TOOLPKG_REGISTRATION_SUMMARY_GENERATE_HOOK => "summary generate hook",
        _ => "hook",
    }
}

#[allow(non_snake_case)]
/// Recursively adds directory entries to a normalized ToolPkg entry index.
fn collectDirectoryEntryIndex(
    filesystem: &VisualFileSystem,
    rootDir: &str,
    currentDir: &str,
    normalizedEntryNames: &mut BTreeSet<String>,
    entryNamesByNormalizedLowercase: &mut BTreeMap<String, String>,
) {
    let Ok(entries) = filesystem.listFiles(currentDir) else {
        return;
    };
    for entry in entries {
        let path = joinToolPkgHostPath(currentDir, &entry.name);
        if entry.isDirectory {
            collectDirectoryEntryIndex(
                filesystem,
                rootDir,
                &path,
                normalizedEntryNames,
                entryNamesByNormalizedLowercase,
            );
        } else {
            let Some(relativePath) = path
                .strip_prefix(rootDir.trim_end_matches(['/', '\\']))
                .map(|value| value.trim_start_matches(['/', '\\']).replace('\\', "/"))
            else {
                continue;
            };
            let Some(normalizedName) = ToolPkgArchiveParser::normalizeZipEntryPath(&relativePath)
            else {
                continue;
            };
            normalizedEntryNames.insert(normalizedName.clone());
            entryNamesByNormalizedLowercase
                .entry(normalizedName.to_ascii_lowercase())
                .or_insert(relativePath);
        }
    }
}

/// Joins a normalized ToolPkg entry beneath one host-owned directory path.
fn joinToolPkgHostPath(rootDir: &str, entryPath: &str) -> String {
    format!("{}/{}", rootDir.trim_end_matches(['/', '\\']), entryPath)
}

#[allow(non_snake_case)]
/// Finds the supported ToolPkg manifest entry in an archive index.
fn findManifestEntry(entryNames: &BTreeSet<String>) -> Option<String> {
    if let Some(entry) = entryNames
        .iter()
        .find(|entry| entry.eq_ignore_ascii_case("manifest.hjson"))
    {
        return Some(entry.clone());
    }
    if let Some(entry) = entryNames
        .iter()
        .find(|entry| entry.eq_ignore_ascii_case("manifest.json"))
    {
        return Some(entry.clone());
    }
    if let Some(entry) = entryNames.iter().find(|entry| {
        entry
            .rsplit('/')
            .next()
            .is_some_and(|fileName| fileName.eq_ignore_ascii_case("manifest.hjson"))
    }) {
        return Some(entry.clone());
    }
    entryNames
        .iter()
        .find(|entry| {
            entry
                .rsplit('/')
                .next()
                .is_some_and(|fileName| fileName.eq_ignore_ascii_case("manifest.json"))
        })
        .cloned()
}

/// Rejects unsafe declared resource paths without rewriting the manifest spelling.
#[allow(non_snake_case)]
fn validateDeclaredPackagePath(path: &str) -> Result<(), String> {
    if path.is_empty() || path != path.trim() || path.starts_with('/') || path.contains(['\\', ':']) ||
        path.split('/').any(|part| part.is_empty() || part == "." || part == "..") {
        return Err(format!("Invalid ToolPkg resource reference '{path}'"));
    }
    Ok(())
}

#[allow(non_snake_case)]
/// Parses the manifest as declared by the author.
fn parseToolPkgManifest(content: &str, manifestEntryName: &str) -> Result<ToolPkgManifest, String> {
    let manifest: ToolPkgManifest = serde_json::from_value(parseToolPkgManifestValue(content, manifestEntryName)?)
        .map_err(|error| error.to_string())?;
    if let Some(id) = &manifest.replacement {
        if !manifest.deprecated || id.is_empty() || id.trim() != id || id == &manifest.toolpkgId {
            return Err("manifest.replacement requires deprecated=true and another ToolPkg ID".into());
        }
    }
    let mut targets = BTreeSet::new();
    for target in &manifest.suspends {
        if target.trim().is_empty() || target.trim() != target || target == &manifest.toolpkgId
            || !targets.insert(target) || manifest.requires.iter().any(|required| &required.id == target) {
            return Err("manifest.suspends must contain unique exact package IDs outside self and required dependencies".into());
        }
    }
    Ok(manifest)
}

#[allow(non_snake_case)]
/// Exposes optional agreement metadata only when it names a safe file in the package.
fn parseIndexedToolPkgManifest(
    content: &str,
    manifestEntryName: &str,
    entryIndex: &ToolPkgEntryIndex,
) -> Result<ToolPkgManifest, String> {
    let mut manifest = parseToolPkgManifest(content, manifestEntryName)?;
    let base = manifestEntryName.rsplit_once('/').map_or("", |(base, _)| base);
    manifest.license = manifest.license.filter(|path| {
        validateDeclaredPackagePath(path).is_ok()
            && ToolPkgArchiveParser::resolveManifestRelativeZipEntryPath(base, path)
                .is_some_and(|entry| entryIndex.containsEntry(&entry))
    });
    Ok(manifest)
}

/// Parses the ordinary manifest syntax while retaining all declared extension fields.
#[allow(non_snake_case)]
pub fn parseToolPkgManifestValue(content: &str, manifestEntryName: &str) -> Result<Value, String> {
    if manifestEntryName.to_ascii_lowercase().ends_with(".hjson") {
        json5::from_str(&normalizeHjsonLike(content)).map_err(|error| error.to_string())
    } else {
        serde_json::from_str(content).map_err(|error| error.to_string())
    }
}

#[allow(non_snake_case)]
/// Normalizes HJSON-like manifest text before structured parsing.
fn normalizeHjsonLike(content: &str) -> String {
    content
        .lines()
        .filter(|line| !line.trim_start().starts_with("//"))
        .collect::<Vec<_>>()
        .join("\n")
}

#[allow(non_snake_case)]
/// Returns whether a localized text value contains any visible content.
fn hasLocalizedTextContent(text: &LocalizedText) -> bool {
    text.values.values().any(|value| !value.trim().is_empty())
}

#[allow(non_snake_case)]
/// Creates a localized text value from one default-language string.
fn localizedTextOf(value: &str) -> LocalizedText {
    LocalizedText {
        values: HashMap::from([("default".to_string(), value.to_string())]),
    }
}

#[allow(non_snake_case)]
/// Returns the default ToolPkg manifest schema version.
fn defaultSchemaVersion() -> i32 {
    1
}

#[allow(non_snake_case)]
/// Returns the default enabled state for ToolPkg subpackages.
fn defaultEnabledByDefault() -> bool {
    true
}

#[allow(non_snake_case)]
/// Deserializes a manifest field that accepts either one string or a string list.
fn deserializeStringOrStringList<'de, D>(deserializer: D) -> Result<Vec<String>, D::Error>
where
    D: serde::Deserializer<'de>,
{
    let value = Value::deserialize(deserializer)?;
    if let Some(text) = value.as_str() {
        return Ok(vec![text.to_string()]);
    }
    if let Some(items) = value.as_array() {
        return Ok(items
            .iter()
            .filter_map(|item| item.as_str().map(ToString::to_string))
            .collect());
    }
    Ok(Vec::new())
}

/// Completes archive fixtures whose registration callbacks are immediately ready.
#[cfg(test)]
fn finishArchiveFixture<T>(future: impl std::future::Future<Output = T>) -> T {
    let mut future = std::pin::pin!(future);
    let mut context = std::task::Context::from_waker(std::task::Waker::noop());
    match future.as_mut().poll(&mut context) {
        std::task::Poll::Ready(value) => value,
        std::task::Poll::Pending => panic!("archive fixture unexpectedly suspended"),
    }
}

/// Rejects ambiguous environment exclusions before registration or execution.
#[cfg(test)]
#[test]
fn suspension_manifest_requires_exact_distinct_non_dependency_ids() {
    for (targets, required) in [
        (serde_json::json!([""]), serde_json::json!([])),
        (serde_json::json!([" target"]), serde_json::json!([])),
        (serde_json::json!(["coding"]), serde_json::json!([])),
        (serde_json::json!(["target", "target"]), serde_json::json!([])),
        (serde_json::json!(["target"]), serde_json::json!([{"id":"target"}])),
    ] {
        let manifest = serde_json::json!({"toolpkg_id":"coding", "suspends":targets, "requires":required});
        assert!(parseToolPkgManifest(&manifest.to_string(), "manifest.json").is_err());
    }
    let manifest = parseToolPkgManifest(r#"{"toolpkg_id":"coding","suspends":["characters"]}"#, "manifest.json").unwrap();
    assert_eq!(manifest.suspends, ["characters"]);
}

#[cfg(test)]
mod logo_tests {
    use super::{resolveLogoResource, ToolPkgResourceRuntime};

    /// Verifies a logo MIME type is inferred from a supported resource extension.
    #[test]
    fn infers_logo_mime_from_resource_path() {
        let resources = vec![ToolPkgResourceRuntime {
            key: "brand".to_string(),
            path: "assets/brand.png".to_string(),
            mime: String::new(),
        }];

        let logo = resolveLogoResource(Some("brand"), &resources)
            .expect("logo resource should resolve")
            .expect("logo resource should exist");

        assert_eq!(logo.path, "assets/brand.png");
        assert_eq!(logo.mime, "image/png");
    }

    /// Verifies an extension selects the same logo MIME type used by the legacy publisher.
    #[test]
    fn resource_extension_selects_logo_mime() {
        let resources = vec![ToolPkgResourceRuntime {
            key: "brand".to_string(),
            path: "assets/brand.webp".to_string(),
            mime: "image/png".to_string(),
        }];

        let logo = resolveLogoResource(Some("brand"), &resources)
            .expect("logo resource should resolve")
            .expect("logo resource should exist");

        assert_eq!(logo.mime, "image/png");
    }
}

#[cfg(test)]
mod module_export_tests {
    use super::*;

    /// Named dialog and composer exports must survive archive loading and persisted runtime metadata.
    #[test]
    fn preserves_named_exports_for_embedded_screens() {
        let entries = BTreeMap::from([
            ("manifest.json".to_string(), r#"{"schema_version":1,"toolpkg_id":"exports_fixture","api_version":"2.0.0","main":"main.js"}"#.to_string()),
            ("main.js".to_string(), "exports.registerToolPkg = function() {};".to_string()),
            ("screen.ui.js".to_string(), "exports.Composer = function() {}; exports.Dialog = function() {};".to_string()),
        ]);
        let index = ToolPkgEntryIndex {
            entryNames: entries.keys().cloned().collect(),
            entryNamesByNormalizedLowercase: entries.keys().map(|name| (name.clone(), name.clone())).collect(),
        };
        let loaded = finishArchiveFixture(ToolPkgArchiveParser::parseToolPkgFromIndexedEntries(
            &index, |name| entries.get(name).cloned(), |_| None,
            ToolPkgSourceType::EXTERNAL, "exports_fixture.toolpkg", false,
            |_, _, _| panic!("fixture does not contain subpackages"),
            |_, _, _, _, _| std::future::ready(ToolPkgMainRegistrationParseResult::Success {
                registration: serde_json::from_value(serde_json::json!({
                    "chatComposerSlots": [{"id": "composer", "slot": "above_input", "screen": "screen.ui.js", "screenExport": "Composer"}],
                    "chatMessageMenuItems": [{"id": "menu", "function": "menu", "dialog": {"screen": "screen.ui.js", "screenExport": "Dialog"}}]
                })).unwrap(),
            }),
            |name, message| panic!("unexpected package error {name}: {message}"),
        )).unwrap();
        let runtime = loaded.containerRuntime;
        assert_eq!(runtime.chatComposerSlots[0].screenExport.as_deref(), Some("Composer"));
        assert_eq!(runtime.chatMessageMenuItems[0].dialog.as_ref().unwrap().screenExport.as_deref(), Some("Dialog"));
        let restored: ToolPkgContainerRuntime = serde_json::from_slice(&serde_json::to_vec(&runtime).unwrap()).unwrap();
        assert_eq!(restored.chatComposerSlots[0].screenExport.as_deref(), Some("Composer"));
        assert_eq!(restored.chatMessageMenuItems[0].dialog.as_ref().unwrap().screenExport.as_deref(), Some("Dialog"));
    }
}

#[cfg(test)]
mod api_compatibility_tests {
    use super::*;

    /// Verifies omitted and explicit API contracts reach registration, runtime metadata, and prerequisites.
    #[test]
    fn loads_omitted_and_explicit_api_contracts() {
        for (declared, version) in [
            (None, "1.0.0"),
            (Some("1.0.0"), "1.0.0"),
            (Some("1.0.1"), "1.0.1"),
            (Some("2.0.0"), "2.0.0"),
            (Some("2.0.1"), "2.0.1"),
        ] {
            let mut manifest = serde_json::json!({
                "schema_version": 1,
                "toolpkg_id": "compat_fixture",
                "deprecated": true,
                "replacement": "successor",
                "supported_platforms": ["ios", "macos"],
                "main": "main.js",
                "subpackages": [{"id": "child", "entry": "sub.js"}]
            });
            if let Some(declared) = declared {
                manifest["api_version"] = serde_json::json!(declared);
            }
            let manifest = manifest.to_string();
            let entries = BTreeMap::from([
                ("manifest.json".to_string(), manifest),
                ("main.js".to_string(), "exports.registerToolPkg = function() {};".to_string()),
                ("sub.js".to_string(), "/* METADATA {name: child, tools: [{name: run}]} */ exports.run = function() {};".to_string()),
            ]);
            let index = ToolPkgEntryIndex {
                entryNames: entries.keys().cloned().collect(),
                entryNamesByNormalizedLowercase: entries.keys().map(|name| (name.clone(), name.clone())).collect(),
            };
            let loaded = finishArchiveFixture(ToolPkgArchiveParser::parseToolPkgFromIndexedEntries(
                &index,
                |name| entries.get(name).cloned(),
                |_| None,
                ToolPkgSourceType::EXTERNAL,
                "compat_fixture.toolpkg",
                false,
                |script, inherited, _| {
                    assert_eq!(inherited, version);
                    let package = crate::JsPackageLoader::JsPackageLoader::parse_with_default_api_version(script, inherited).unwrap();
                    assert_eq!(package.api_version, version);
                    Some(package)
                },
                |_, id, path, declared, _environment| {
                    assert_eq!(id, "compat_fixture");
                    assert_eq!(path, "main.js");
                    assert_eq!(declared, version);
                    std::future::ready(ToolPkgMainRegistrationParseResult::Success {
                        registration: ToolPkgMainRegistration::default(),
                    })
                },
                |name, message| panic!("unexpected package error {name}: {message}"),
            ))
            .expect("supported manifest must load");
            assert_eq!(loaded.containerRuntime.apiVersion, version);
            assert_eq!(loaded.containerRuntime.supportedPlatforms, Some(vec!["ios".into(), "macos".into()]));
            assert_eq!(loaded.containerPackage.api_version, version);
            assert_eq!(loaded.subpackagePackages[0].api_version, version);
            // The catalog path parses metadata without executing registration.
            use std::io::Write;
            let mut writer = zip::ZipWriter::new(std::io::Cursor::new(Vec::new()));
            for (name, source) in &entries {
                writer.start_file(name, zip::write::SimpleFileOptions::default()).unwrap();
                writer.write_all(source.as_bytes()).unwrap();
            }
            let archive = writer.finish().unwrap().into_inner();
            let catalog = ToolPkgArchiveParser::readToolPkgCatalog(&archive, ToolPkgSourceType::EXTERNAL, "compat_fixture.toolpkg", false).unwrap();
            assert_eq!(catalog.subpackagePackages[0].api_version, version);
            assert_eq!(catalog.containerRuntime.supportedPlatforms, loaded.containerRuntime.supportedPlatforms);
            for runtime in [&catalog.containerRuntime, &loaded.containerRuntime] {
                assert!(runtime.deprecated);
                assert_eq!(runtime.replacement.as_deref(), Some("successor"));
            }
            let requirements = &loaded.containerRuntime.requires;
            if version.starts_with("2.") {
                assert!(requirements.is_empty());
            } else {
                assert_eq!(requirements.len(), 2);
                assert_eq!(requirements[0].id, V1_WORKFLOW_PREREQUISITE);
                assert_eq!(requirements[0].minVersion.as_deref(), Some(V1_WORKFLOW_MIN_VERSION));
                assert_eq!(requirements[1].id, V1_CHARACTER_PREREQUISITE);
                assert_eq!(requirements[1].minVersion.as_deref(), Some(V1_CHARACTER_MIN_VERSION));
            }
        }
    }

    /// Preserves stricter author constraints, raises weak minimums, and rejects incompatible maximums.
    #[test]
    fn merges_v1_workflow_prerequisite_without_duplicates() {
        let version = ToolPkgApiVersion::parse("1.0.1").unwrap();
        for (declared, effective) in [(None, "0.2.0"), (Some("0.1.0"), "0.2.0"), (Some("0.3.0"), "0.3.0")] {
            let mut requirements = vec![ToolPkgManifestRequirement {
                id: V1_WORKFLOW_PREREQUISITE.to_string(),
                description: "Author requirement".to_string(),
                minVersion: declared.map(str::to_string),
                maxVersion: Some("0.4.0".to_string()),
            }];
            applyCompatibilityRequirements(version, "consumer", &mut requirements).unwrap();
            applyCompatibilityRequirements(version, "consumer", &mut requirements).unwrap();
            assert_eq!(requirements.len(), 2);
            assert_eq!(requirements[0].minVersion.as_deref(), Some(effective));
            assert_eq!(requirements[0].maxVersion.as_deref(), Some("0.4.0"));
            assert_eq!(requirements[0].description, "Author requirement");
        }
        let mut requirements = vec![ToolPkgManifestRequirement {
            id: V1_WORKFLOW_PREREQUISITE.to_string(),
            maxVersion: Some("0.1.0".to_string()),
            ..Default::default()
        }];
        assert!(applyCompatibilityRequirements(version, "consumer", &mut requirements).is_err());
        assert!(applyCompatibilityRequirements(version, V1_WORKFLOW_PREREQUISITE, &mut Vec::new()).is_err());
    }

    /// Preserves role-provider bounds, canonicalizes its identity, and rejects incompatible requirements.
    #[test]
    fn merges_v1_character_prerequisite_without_duplicates() {
        let version = ToolPkgApiVersion::parse("1.0.0").unwrap();
        for (declared, effective) in [(None, "0.1.0"), (Some("0.0.1"), "0.1.0"), (Some("0.3.0"), "0.3.0")] {
            let mut requirements = vec![ToolPkgManifestRequirement {
                id: "COM.OPERIT.CHARACTER_CARDS".to_string(),
                description: "Author role requirement".to_string(),
                minVersion: declared.map(str::to_string),
                maxVersion: Some("0.4.0".to_string()),
            }];
            applyCompatibilityRequirements(version, "consumer", &mut requirements).unwrap();
            applyCompatibilityRequirements(version, "consumer", &mut requirements).unwrap();
            assert_eq!(requirements.len(), 2);
            assert_eq!(requirements[0].id, V1_CHARACTER_PREREQUISITE);
            assert_eq!(requirements[0].minVersion.as_deref(), Some(effective));
            assert_eq!(requirements[0].maxVersion.as_deref(), Some("0.4.0"));
            assert_eq!(requirements[0].description, "Author role requirement");
        }
        let mut requirements = vec![ToolPkgManifestRequirement {
            id: V1_CHARACTER_PREREQUISITE.to_string(),
            maxVersion: Some("0.0.1".to_string()),
            ..Default::default()
        }];
        assert!(applyCompatibilityRequirements(version, "consumer", &mut requirements).is_err());
        assert!(applyCompatibilityRequirements(version, V1_CHARACTER_PREREQUISITE, &mut Vec::new()).is_err());
    }

    /// Loads declarative theme and agreement references without invoking a JavaScript registration callback.
    #[test]
    fn loads_declarative_theme_and_agreement_without_main() {
        let mut manifest = serde_json::json!({
            "schema_version": 1, "toolpkg_id": "theme_fixture", "version": "1",
            "license": "licenses/agreement.txt",
            "themes": [{"id":"default", "path":"theme.json", "preview":"preview.png"}]
        });
        for (api, missing, expected_license) in [
            ("1.0.0", None, Ok(Some("licenses/agreement.txt"))),
            ("1.0.0", Some("licenses/agreement.txt"), Ok(None)),
            ("1.0.1", Some("licenses/agreement.txt"), Ok(None)),
            ("2.0.0", None, Ok(Some("licenses/agreement.txt"))),
            ("2.0.0", Some("licenses/agreement.txt"), Ok(None)),
            ("1.0.0", Some("theme.json"), Err("theme.json")),
            ("1.0.0", Some("preview.png"), Err("preview.png")),
        ] {
            manifest["api_version"] = serde_json::json!(api);
            let mut entries = BTreeMap::from([
                ("manifest.json".to_string(), manifest.to_string()),
                ("theme.json".to_string(), "{}".to_string()),
                ("preview.png".to_string(), "image".to_string()),
                ("licenses/agreement.txt".to_string(), "Custom terms, not an SPDX enum".to_string()),
            ]);
            if let Some(missing) = missing { entries.remove(missing); }
            let index = ToolPkgEntryIndex {
                entryNames: entries.keys().cloned().collect(),
                entryNamesByNormalizedLowercase: entries.keys().map(|name| (name.clone(), name.clone())).collect(),
            };
            let loaded = finishArchiveFixture(ToolPkgArchiveParser::parseToolPkgFromIndexedEntries(
                &index, |name| entries.get(name).cloned(), |_| None,
                ToolPkgSourceType::EXTERNAL, "theme_fixture.toolpkg", false,
                |_, _, _| panic!("declarative theme has no scripts"),
                |_, _, _, _, _| async { panic!("declarative theme must not execute registration") },
                |_, _| panic!("declarative theme has no subpackages"),
            ));
            match expected_license {
                Ok(license) => {
                    let loaded = loaded.unwrap();
                    assert!(loaded.containerRuntime.mainEntry.is_empty());
                    assert!(loaded.containerPackage.tools.is_empty());
                    assert_eq!(loaded.containerRuntime.version, "1");
                    assert_eq!(loaded.containerRuntime.themes[0].id, "default");
                    assert_eq!(loaded.containerRuntime.license.as_deref(), license);
                }
                Err(message) => assert!(loaded.unwrap_err().contains(message)),
            }
        }
    }

    /// Allows ordinary declarative resources without inventing a theme-specific package class.
    #[test]
    fn loads_declared_resources_without_main_or_themes() {
        let entries = BTreeMap::from([
            ("manifest.json".to_string(), serde_json::json!({
                "toolpkg_id": "resource_fixture", "resources": [{"key":"text", "path":"data.txt", "mime":"text/plain"}]
            }).to_string()),
            ("data.txt".to_string(), "Resource data".to_string()),
        ]);
        let index = ToolPkgEntryIndex {
            entryNames: entries.keys().cloned().collect(),
            entryNamesByNormalizedLowercase: entries.keys().map(|name| (name.clone(), name.clone())).collect(),
        };
        let loaded = finishArchiveFixture(ToolPkgArchiveParser::parseToolPkgFromIndexedEntries(
            &index, |name| entries.get(name).cloned(), |_| None,
            ToolPkgSourceType::EXTERNAL, "resource_fixture.toolpkg", false,
            |_, _, _| panic!("no executable declarations"), |_, _, _, _, _| async { panic!("no main entry") },
            |_, _| panic!("resource declarations must load"),
        )).unwrap();
        assert!(loaded.containerRuntime.mainEntry.is_empty());
        assert!(loaded.containerRuntime.themes.is_empty());
        assert_eq!(loaded.containerRuntime.resources[0].path, "data.txt");
    }

    /// Uses the shared HJSON manifest resolver for a mixed package with templates in a nested root.
    #[test]
    fn reads_theme_templates_through_the_ordinary_manifest_parser() {
        use std::io::{Cursor, Read, Write};
        let mut preview = Cursor::new(Vec::new());
        image::RgbaImage::from_pixel(1280, 800, image::Rgba([1, 2, 3, 255]))
            .write_to(&mut preview, image::ImageFormat::Png).unwrap();
        let authored = operit_plugin_theme::export_toolpkg_from_theme(&operit_plugin_theme::ThemeExportDraft {
            toolpkg_id: "org.operit.mixed".into(), version: "1".into(), display_name: "Mixed".into(),
            author_name: "Creator".into(), theme_json: b"{}".to_vec(), preview_png: preview.into_inner(),
            agreement_text: String::new(), description: None, assets: Vec::new(),
        }).unwrap();
        let mut input = zip::ZipArchive::new(Cursor::new(authored)).unwrap();
        let mut output = Vec::new();
        let mut writer = zip::ZipWriter::new(Cursor::new(&mut output));
        for index in 0..input.len() {
            let mut entry = input.by_index(index).unwrap();
            let name = entry.name().to_string();
            let mut bytes = Vec::new(); entry.read_to_end(&mut bytes).unwrap();
            if name == "manifest.json" {
                let mut manifest: Value = serde_json::from_slice(&bytes).unwrap();
                manifest["main"] = Value::String("main.js".into());
                manifest["display_name"] = serde_json::json!({"values":{"zh":"混合包","en":"Mixed"}});
                writer.start_file("bundle/manifest.hjson", zip::write::SimpleFileOptions::default()).unwrap();
                writer.write_all(manifest.to_string().as_bytes()).unwrap();
            } else {
                writer.start_file(format!("bundle/{name}"), zip::write::SimpleFileOptions::default()).unwrap();
                writer.write_all(&bytes).unwrap();
            }
        }
        writer.start_file("bundle/main.js", zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(b"exports.registerToolPkg = function() {};").unwrap();
        writer.start_file("resources/site/manifest.json", zip::write::SimpleFileOptions::default()).unwrap();
        writer.write_all(b"{\"name\":\"unrelated web resource\"}").unwrap();
        writer.finish().unwrap();
        let templates = ToolPkgArchiveParser::readThemeTemplates(&output).unwrap();
        assert_eq!(templates.len(), 1);
        assert_eq!(templates[0].metadata().theme_id, "org.operit.mixed:default");
        assert_eq!(templates[0].metadata().version, "1");
        assert!(templates[0].file_bytes("main.js").is_none());
    }

    /// Defaults omitted manifest versions to the original contract and rejects unadmitted future versions.
    #[test]
    fn defaults_manifest_to_v1_and_rejects_future_contracts() {
        let manifest = parseToolPkgManifest(
            r#"{"toolpkg_id":"legacy_fixture","main":"main.js"}"#,
            "manifest.json",
        )
        .expect("legacy manifest must parse");
        assert_eq!(manifest.apiVersion, "1.0.0");
        for version in ["1.0.2", "2.0.2", "3.0.0"] {
            assert!(requireSupportedToolPkgApiVersion(version).is_err());
        }
    }
}

#[cfg(test)]
mod public_api_tests {
    use super::*;

    /// Loads a minimal indexed package using actual public API manifest validation.
    fn load_public_fixture(path: Option<&str>, source: Option<&str>, methods: usize) -> Result<ToolPkgLoadResult, String> {
        let mut manifest = serde_json::json!({
            "toolpkg_id": "public_fixture", "api_version": "2.0.0", "main": "main.js"
        });
        if let Some(path) = path {
            manifest["public_api"] = Value::String(path.to_string());
        }
        let mut entries = BTreeMap::from([
            ("manifest.json".to_string(), manifest.to_string()),
            ("main.js".to_string(), "exports.registerToolPkg = function() {};".to_string()),
        ]);
        if let Some(source) = source {
            entries.insert("sdk/api.ts".to_string(), source.to_string());
        }
        let index = ToolPkgEntryIndex {
            entryNames: entries.keys().cloned().collect(),
            entryNamesByNormalizedLowercase: entries.keys().map(|name| (name.clone(), name.clone())).collect(),
        };
        finishArchiveFixture(ToolPkgArchiveParser::parseToolPkgFromIndexedEntries(
            &index, |name| entries.get(name).cloned(), |_| None,
            ToolPkgSourceType::EXTERNAL, "public_fixture.toolpkg", false,
            |_, _, _| panic!("fixture has no subpackages"),
            |_, _, _, _, _| std::future::ready(ToolPkgMainRegistrationParseResult::Success {
                registration: ToolPkgMainRegistration {
                    publicApis: (0..methods).map(|_| ToolPkgRegisteredFunctionHook {
                        id: "run".to_string(), function: "runExport".to_string(), ..Default::default()
                    }).collect(),
                    ..Default::default()
                },
            }),
            |name, message| panic!("unexpected package error {name}: {message}"),
        ))
    }

    /// Verifies the distributed client and callable metadata survive archive loading.
    #[test]
    fn loads_declared_client_and_public_method() {
        let loaded = load_public_fixture(Some("sdk/api.ts"), Some("export interface Api {}"), 1).unwrap();
        assert_eq!(loaded.containerRuntime.publicApi.as_deref(), Some("sdk/api.ts"));
        assert_eq!(loaded.containerRuntime.publicApis[0].function, "runExport");
        assert!(!loaded.containerRuntime.manifestExtensions.contains_key("public_api"));
    }

    /// Rejects missing, empty, unsafe clients and duplicate public names before enabling the package.
    #[test]
    fn rejects_invalid_public_contracts() {
        for path in ["../api.ts", "/sdk/api.ts", "C:/api.ts", "sdk/missing.ts", "sdk/api.js"] {
            assert!(load_public_fixture(Some(path), Some("export {}"), 1).is_err());
        }
        assert!(load_public_fixture(Some("sdk/api.ts"), None, 1).is_err());
        assert!(load_public_fixture(Some("sdk/api.ts"), Some(""), 1).is_err());
        assert!(load_public_fixture(None, None, 1).is_err());
        assert!(load_public_fixture(Some("sdk/api.ts"), Some("export {}"), 2).is_err());
    }
}


#[cfg(test)]
mod navigation_registration_tests {
    use super::*;

    /// Loads an indexed package through the real archive parser using declared registration metadata only.
    fn load_navigation_entry(surface: &str, route: &str, params: Option<Value>, action: Option<ToolPkgNavigationActionHookRuntime>) -> Result<ToolPkgLoadResult, String> {
        let manifest = serde_json::json!({ "toolpkg_id": "arbitrary_package", "api_version": "2.0.0", "main": "main.js" });
        let sources = BTreeMap::from([
            ("manifest.json".to_string(), manifest.to_string()),
            ("main.js".to_string(), "exports.registerToolPkg = function() {};".to_string()),
            ("ui/picker.js".to_string(), "exports.screen = function() {};".to_string()),
        ]);
        let index = ToolPkgEntryIndex {
            entryNames: sources.keys().cloned().collect(),
            entryNamesByNormalizedLowercase: sources.keys().map(|name| (name.clone(), name.clone())).collect(),
        };
        let registration = ToolPkgMainRegistration {
            uiRoutes: vec![ToolPkgRegisteredUiRoute {
                id: "picker".to_string(), routeId: "toolpkg:arbitrary_package:ui:picker".to_string(),
                runtime: "compose_dsl".to_string(), screen: "ui/picker.js".to_string(), ..Default::default()
            }],
            navigationEntries: vec![ToolPkgRegisteredNavigationEntry {
                id: "custom-attachment".to_string(), surface: surface.to_string(), routeId: Some(route.to_string()),
                params, action, icon: Some("attachment".to_string()), order: 9, ..Default::default()
            }],
            ..Default::default()
        };
        finishArchiveFixture(ToolPkgArchiveParser::parseToolPkgFromIndexedEntries(
            &index, |name| sources.get(name).cloned(), |_| None,
            ToolPkgSourceType::EXTERNAL, "arbitrary_package.toolpkg", false,
            |_, _, _| panic!("navigation unit input has no subpackages"),
            |_, _, _, _, _| std::future::ready(ToolPkgMainRegistrationParseResult::Success { registration: registration.clone() }),
            |name, message| panic!("unexpected package error {name}: {message}"),
        ))
    }

    /// Preserves the full registered attachment descriptor when validating the package's own route.
    #[test]
    fn retains_attachment_surface_and_opaque_params_in_runtime() {
        let params = serde_json::json!({ "opaque": ["9223372036854775807", null, true, { "nested": 2.5 }] });
        let loaded = load_navigation_entry("chat_attachments", "toolpkg:arbitrary_package:ui:picker", Some(params.clone()), None).unwrap();
        let entry = &loaded.containerRuntime.navigationEntries[0];
        assert_eq!(entry.surface, "chat_attachments");
        assert_eq!(entry.routeId, "toolpkg:arbitrary_package:ui:picker");
        assert_eq!(entry.params.as_ref(), Some(&params));
        assert_eq!(entry.icon.as_deref(), Some("attachment"));
        assert_eq!(entry.order, 9);
    }

    /// Rejects missing, foreign, and differently cased routes rather than allowing another package's UI.
    #[test]
    fn rejects_unregistered_or_foreign_attachment_routes() {
        for route in ["toolpkg:other_package:ui:picker", "toolpkg:arbitrary_package:ui:missing", "toolpkg:arbitrary_package:ui:PICKER"] {
            let error = load_navigation_entry("chat_attachments", route, None, None).unwrap_err();
            assert_eq!(error, format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[0].route not found: {route}"));
        }
        assert_eq!(load_navigation_entry("chat_attachments", "", None, None).unwrap_err(), format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[0].route is required for chat_attachments"));
    }

    /// Rejects case and whitespace variants through the archive loader as well as the registration parser.
    #[test]
    fn archive_requires_exact_navigation_surface() {
        for surface in ["CHAT_ATTACHMENTS", " chat_attachments", "chat_attachments ", "attachments"] {
            assert_eq!(load_navigation_entry(surface, "toolpkg:arbitrary_package:ui:picker", None, None).unwrap_err(), format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[0].surface is unsupported: {surface}"));
        }
    }

    /// Rejects attachment actions in archive validation while retaining valid toolbox route-and-action entries.
    #[test]
    fn archive_rejects_attachment_actions_without_restricting_toolbox_actions() {
        let action = ToolPkgNavigationActionHookRuntime { function: "existingAction".to_string(), functionSource: None };
        let route = "toolpkg:arbitrary_package:ui:picker";
        let error = load_navigation_entry("chat_attachments", route, None, Some(action.clone())).unwrap_err();
        assert_eq!(error, format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[0].action is unsupported for chat_attachments"));
        let loaded = load_navigation_entry("toolbox", route, None, Some(action)).unwrap();
        assert_eq!(loaded.containerRuntime.navigationEntries[0].action.as_ref().unwrap().function, "existingAction");
    }

    /// Runs sidebar metadata through the real archive validation with explicit route inputs and no host or UI implementation.
    fn load_sidebar_navigation(routes: Vec<ToolPkgRegisteredUiRoute>, entry: ToolPkgRegisteredNavigationEntry) -> Result<ToolPkgLoadResult, String> {
        let manifest = serde_json::json!({ "toolpkg_id": "arbitrary_package", "api_version": "2.0.0", "main": "main.js" });
        let sources = BTreeMap::from([
            ("manifest.json".to_string(), manifest.to_string()),
            ("main.js".to_string(), "exports.registerToolPkg = function() {};".to_string()),
            ("ui/panel.js".to_string(), "exports.screen = function() {};".to_string()),
        ]);
        let index = ToolPkgEntryIndex {
            entryNames: sources.keys().cloned().collect(),
            entryNamesByNormalizedLowercase: sources.keys().map(|name| (name.clone(), name.clone())).collect(),
        };
        let registration = ToolPkgMainRegistration { uiRoutes: routes, navigationEntries: vec![entry], ..Default::default() };
        finishArchiveFixture(ToolPkgArchiveParser::parseToolPkgFromIndexedEntries(
            &index, |name| sources.get(name).cloned(), |_| None,
            ToolPkgSourceType::EXTERNAL, "arbitrary_package.toolpkg", false,
            |_, _, _| panic!("sidebar archive input declares no subpackages"),
            |_, _, _, _, _| std::future::ready(ToolPkgMainRegistrationParseResult::Success { registration: registration.clone() }),
            |name, message| panic!("unexpected package error {name}: {message}"),
        ))
    }

    /// Supplies one actual Compose route and sidebar descriptor while keeping all plugin params opaque.
    fn sidebar_archive_input() -> (ToolPkgRegisteredUiRoute, ToolPkgRegisteredNavigationEntry) {
        let route = ToolPkgRegisteredUiRoute {
            id: "panel".to_string(), routeId: "toolpkg:arbitrary_package:ui:panel".to_string(),
            runtime: TOOLPKG_RUNTIME_COMPOSE_DSL.to_string(), screen: "ui/panel.js".to_string(), ..Default::default()
        };
        let entry = ToolPkgRegisteredNavigationEntry {
            id: "panel-tab".to_string(), surface: TOOLPKG_NAV_SURFACE_CHAT_SIDEBAR_TABS.to_string(), routeId: Some(route.routeId.clone()),
            params: Some(serde_json::json!({ "opaque": ["9223372036854775807", null, true] })), icon: Some("Dashboard".to_string()), order: 27,
            ..Default::default()
        };
        (route, entry)
    }

    /// Preserves the registered route, icon, order and opaque params in the actual archive runtime model.
    #[test]
    fn sidebar_archive_retains_owned_route_and_params() {
        let (route, entry) = sidebar_archive_input();
        let loaded = load_sidebar_navigation(vec![route], entry.clone()).unwrap();
        let retained = &loaded.containerRuntime.navigationEntries[0];
        assert_eq!(retained.surface, "chat_sidebar_tabs");
        assert_eq!(retained.routeId, "toolpkg:arbitrary_package:ui:panel");
        assert_eq!(retained.params, entry.params); assert_eq!(retained.icon, entry.icon); assert_eq!(retained.order, entry.order);
        assert!(retained.action.is_none());
    }

    /// Rejects explicit foreign owners, missing route registrations and sidebar callbacks at archive validation.
    #[test]
    fn sidebar_archive_rejects_foreign_missing_and_action_routes() {
        let (route, entry) = sidebar_archive_input();
        for (requested, expected) in [
            ("toolpkg:foreign:ui:panel", "route must belong to this package for chat_sidebar_tabs: toolpkg:foreign:ui:panel"),
            ("toolpkg:arbitrary_package:ui:missing", "route not found: toolpkg:arbitrary_package:ui:missing"),
        ] {
            let mut invalid = entry.clone(); invalid.routeId = Some(requested.to_string());
            assert_eq!(load_sidebar_navigation(vec![route.clone()], invalid).unwrap_err(), format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[0].{expected}"));
        }
        let mut action = entry; action.action = Some(ToolPkgNavigationActionHookRuntime { function: "callback".to_string(), functionSource: None });
        assert_eq!(load_sidebar_navigation(vec![route], action).unwrap_err(), format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[0].action is unsupported for chat_sidebar_tabs"));
    }

    /// Requires a unique Compose route even when archive metadata bypasses main-script parsing.
    #[test]
    fn sidebar_archive_rejects_duplicate_and_unsupported_runtime_routes() {
        let (route, entry) = sidebar_archive_input();
        assert_eq!(load_sidebar_navigation(vec![route.clone(), route.clone()], entry.clone()).unwrap_err(), "Duplicate toolpkg ui route id: panel");
        let mut invalid = route; invalid.runtime = "unsupported".to_string();
        assert_eq!(load_sidebar_navigation(vec![invalid], entry).unwrap_err(), format!("{TOOLPKG_REGISTRATION_NAVIGATION_ENTRY}[0].route must use compose_dsl for chat_sidebar_tabs: toolpkg:arbitrary_package:ui:panel"));
    }

    /// Applies the same owned Compose-route contract to the generic menu section slot.
    #[test]
    fn input_menu_sections_archive_requires_one_owned_compose_route_without_actions() {
        let (route, mut entry) = sidebar_archive_input();
        entry.surface = TOOLPKG_NAV_SURFACE_CHAT_INPUT_MENU_SECTIONS.to_string();
        assert!(load_sidebar_navigation(vec![route.clone()], entry.clone()).is_ok());
        let mut invalid = entry.clone();
        invalid.routeId = Some("toolpkg:foreign:ui:panel".to_string());
        assert!(load_sidebar_navigation(vec![route.clone()], invalid).unwrap_err().contains("route must belong to this package for chat_input_menu_sections"));
        let mut invalid = entry.clone();
        invalid.action = Some(ToolPkgNavigationActionHookRuntime { function: "action".to_string(), functionSource: None });
        assert!(load_sidebar_navigation(vec![route.clone()], invalid).unwrap_err().contains("action is unsupported for chat_input_menu_sections"));
        let mut invalid = route.clone(); invalid.runtime = "web".to_string();
        assert!(load_sidebar_navigation(vec![invalid], entry).unwrap_err().contains("route must use compose_dsl for chat_input_menu_sections"));
    }

}

#[cfg(test)]
mod installation_scope_tests {
    use super::*;
    /// Accepts exactly the declared device and space installation scopes.
    #[test]
    fn installation_scope_uses_the_strict_rust_scope_enum() {
        for (text, expected) in [("device", crate::javascript::ToolPkgConfigScope::Device), ("space", crate::javascript::ToolPkgConfigScope::Space)] {
            let manifest = parseToolPkgManifest(&serde_json::json!({"toolpkg_id":"scope.fixture", "main":"main.js", "installation_scope":text}).to_string(), "manifest.json").unwrap();
            assert_eq!(manifest.installationScope, Some(expected));
        }
        for scope in [serde_json::json!("workspace"), serde_json::json!("local"), serde_json::json!("SPACE"), serde_json::json!(true), serde_json::json!(1)] {
            assert!(parseToolPkgManifest(&serde_json::json!({"toolpkg_id":"scope.fixture", "main":"main.js", "installation_scope":scope}).to_string(), "manifest.json").is_err());
        }
    }
}
